use axum::{extract::State, http::StatusCode, Json};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rand_core::{OsRng, RngCore};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::{auth::Caller, caller_username, AppState};

const ENTITLEMENTS_SCOPE: &str = "ace.entitlements.read";
const COSMETICS_SCOPE: &str = "ace.cosmetics.read";
const FRAME_IDS: [&str; 2] = ["passport-frame-amber", "passport-frame-indigo"];

struct Config {
    issuer: String,
    audience: String,
    key: SigningKey,
}

fn configured(name: &str) -> Result<String, StatusCode> {
    std::env::var(name).map_err(|_| StatusCode::NOT_FOUND)
}

impl Config {
    fn load() -> Result<Self, StatusCode> {
        let issuer = configured("AQUA_CEZEOS_ISSUER")?;
        let audience = configured("AQUA_CEZEOS_AUDIENCE")?;
        for origin in [&issuer, &audience] {
            let url = reqwest::Url::parse(origin).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            if url.scheme() != "https" || url.origin().ascii_serialization() != *origin {
                return Err(StatusCode::SERVICE_UNAVAILABLE);
            }
        }
        let mut bytes = [0; 32];
        hex::decode_to_slice(configured("AQUA_CEZEOS_SIGNING_SEED")?, &mut bytes)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        Ok(Self { issuer, audience, key: SigningKey::from_bytes(&bytes) })
    }

    fn subject(&self, identity: [u8; 32]) -> String {
        URL_SAFE_NO_PAD.encode(Sha256::new()
            .chain_update(b"aquamarine-cezeos-subject-v1\0")
            .chain_update(self.audience.as_bytes())
            .chain_update(identity)
            .finalize())
    }

    fn account_subject(&self, uid: &str) -> String {
        URL_SAFE_NO_PAD.encode(Sha256::new()
            .chain_update(b"aquamarine-cezeos-account-v1\0")
            .chain_update(self.audience.as_bytes())
            .chain_update(uid.as_bytes())
            .finalize())
    }

    fn sign(&self, domain: &str, claims: Value) -> String {
        let body = URL_SAFE_NO_PAD.encode(claims.to_string());
        let signature = self.key.sign(format!("{domain}.{body}").as_bytes());
        format!("{body}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
    }
}

fn now_ms() -> Result<u64, StatusCode> {
    let duration = SystemTime::now().duration_since(UNIX_EPOCH)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    u64::try_from(duration.as_millis()).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

#[derive(Deserialize)]
pub(crate) struct LinkRequest {
    challenge: String,
    audience: String,
    issuer: String,
    #[serde(default)]
    purpose: Option<String>,
    #[serde(default)]
    community: Option<String>,
    #[serde(default)]
    group: Option<String>,
}

pub(crate) async fn proof(
    State(state): State<AppState>,
    Caller(identity): Caller,
    Json(request): Json<LinkRequest>,
) -> Result<Json<Value>, StatusCode> {
    let config = Config::load()?;
    if request.issuer != config.issuer || request.audience != config.audience ||
        URL_SAFE_NO_PAD.decode(&request.challenge).map(|value| value.len()) != Ok(32) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let username = caller_username(&state, &identity).map_err(|(status, _)| status)?;
    let mut claims = json!({
        "iss": config.issuer, "aud": config.audience, "sub": config.subject(identity),
        "challenge": request.challenge, "exp": now_ms()? + 120_000
    });
    let domain = match request.purpose.as_deref() {
        None | Some("link") => {
            claims["purpose"] = json!("link");
            let uid = state.directory.uid_of(&username).filter(|uid| !uid.is_empty()).ok_or(StatusCode::NOT_FOUND)?;
            let subject = config.account_subject(&uid);
            let mut subjects = vec![subject.clone(), config.subject(identity)];
            for device in state.directory.devices(&username).into_iter().take(crate::directory::MAX_DEVICES) {
                if let Some(key) = hex::decode(device.dh).ok().and_then(|bytes| bytes.try_into().ok()) {
                    let alias = config.subject(key);
                    if !subjects.contains(&alias) { subjects.push(alias); }
                }
            }
            if let Some(primary) = state.directory.identity_for(&username) {
                let alias = config.subject(primary);
                if !subjects.contains(&alias) { subjects.push(alias); }
            }
            claims["account"] = json!({ "subject": subject, "subjects": subjects });
            claims["handle"] = json!(username);
            "aquamarine-cezeos-link-v1"
        }
        Some("profile-copy") => {
            let profile = state.directory.get_profile(&username).ok_or(StatusCode::NOT_FOUND)?;
            claims["purpose"] = json!("profile-copy");
            claims["profile"] = json!({ "name": if profile.display_name.trim().is_empty() {
                username.as_str()
            } else {
                profile.display_name.as_str()
            }, "bio": profile.about });
            "aquamarine-cezeos-profile-copy-v1"
        }
        Some("community-bind") => {
            let handle = request.community.as_deref().ok_or(StatusCode::BAD_REQUEST)?;
            let destination = request.group.as_deref().ok_or(StatusCode::BAD_REQUEST)?;
            if handle.is_empty() || handle.len() > 32 ||
                !handle.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'.') ||
                uuid::Uuid::parse_str(destination).is_err() {
                return Err(StatusCode::BAD_REQUEST);
            }
            let community = state.directory.group_by_name(handle).ok_or(StatusCode::NOT_FOUND)?;
            if community["admin"].as_str() != Some(username.as_str()) {
                return Err(StatusCode::FORBIDDEN);
            }
            let community_id = community["gid"].as_str().ok_or(StatusCode::BAD_REQUEST)?;
            if !community_id.starts_with("grp_") || community_id.len() > 64 ||
                !community_id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') {
                return Err(StatusCode::BAD_REQUEST);
            }
            claims["purpose"] = json!("community-bind");
            claims["community"] = json!(community_id);
            claims["handle"] = json!(handle);
            claims["group"] = json!(destination);
            "aquamarine-cezeos-community-bind-v1"
        }
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    Ok(Json(json!({ "proof": config.sign(domain, claims) })))
}

#[derive(Deserialize)]
struct Receipt {
    iss: String,
    aud: String,
    sub: String,
    nonce: String,
    scope: String,
    exp: u64,
    linked: bool,
    owned: Vec<String>,
    frame: Option<String>,
    #[serde(rename = "premiumUntil")]
    premium_until: Option<u64>,
}

fn verify_receipt(proof: &str, key: &VerifyingKey) -> Option<Receipt> {
    verify_signed_json(proof, key, "cezeos-ace-entitlements-v1")
}

fn verify_signed_json<T: serde::de::DeserializeOwned>(proof: &str, key: &VerifyingKey, domain: &str) -> Option<T> {
    if proof.len() > 4096 { return None; }
    let (body, signature) = proof.split_once('.')?;
    let signature = Signature::from_slice(&URL_SAFE_NO_PAD.decode(signature).ok()?).ok()?;
    key.verify_strict(format!("{domain}.{body}").as_bytes(), &signature).ok()?;
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(body).ok()?).ok()
}

fn pinned_cezeos_key() -> Result<VerifyingKey, StatusCode> {
    let raw = URL_SAFE_NO_PAD.decode(configured("AQUA_CEZEOS_PUBLIC_KEY")?)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    VerifyingKey::from_bytes(&raw.try_into().map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

#[derive(Deserialize)]
pub(crate) struct TelegramLookupRequest {
    intent: String,
}

#[derive(Deserialize)]
struct TelegramLookup {
    iss: String,
    aud: String,
    telegram_id: String,
    nonce: String,
    exp: u64,
}

pub(crate) async fn telegram_lookup(
    State(state): State<AppState>,
    Json(request): Json<TelegramLookupRequest>,
) -> Result<Json<Value>, StatusCode> {
    let config = Config::load()?;
    let pin = pinned_cezeos_key()?;
    let lookup: TelegramLookup = verify_signed_json(
        &request.intent, &pin, "cezeos-aquamarine-telegram-lookup-v1"
    ).ok_or(StatusCode::FORBIDDEN)?;
    let now = now_ms()?;
    if lookup.iss != config.audience || lookup.aud != config.issuer || lookup.exp <= now
        || lookup.exp > now + 30_000 || lookup.telegram_id.is_empty() || lookup.telegram_id.len() > 20
        || !lookup.telegram_id.bytes().all(|byte| byte.is_ascii_digit())
        || URL_SAFE_NO_PAD.decode(&lookup.nonce).map(|value| value.len()) != Ok(24) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let linked = state.directory.cezeos_telegram_link(&lookup.telegram_id)
        .map_err(|err| if matches!(err, crate::directory::DirError::Conflict) {
            StatusCode::CONFLICT
        } else { StatusCode::INTERNAL_SERVER_ERROR })?;
    let account = linked.map(|(handle, uid, devices)| {
        let subject = config.account_subject(&uid);
        let subjects: Vec<_> = std::iter::once(subject.clone())
            .chain(devices.into_iter().map(|identity| config.subject(identity))).collect();
        json!({ "handle": handle, "subject": subject, "subjects": subjects })
    });
    let claims = json!({
        "iss": config.issuer, "aud": config.audience, "nonce": lookup.nonce,
        "telegram_id": lookup.telegram_id, "exp": now + 30_000, "account": account
    });
    Ok(Json(json!({ "proof": config.sign("aquamarine-cezeos-telegram-link-v1", claims) })))
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CrosspostDestination {
    purpose: String,
    audience: String,
    issuer: String,
    group: String,
    community: String,
    community_id: String,
    binding: String,
    challenge: String,
    destination: String,
    closed: bool,
    exp: u64,
}

#[derive(Deserialize)]
pub(crate) struct CrosspostRequest {
    #[serde(flatten)]
    destination: CrosspostDestination,
    intent: String,
    body: String,
}

#[derive(Deserialize)]
struct CrosspostIntent {
    #[serde(flatten)]
    destination: CrosspostDestination,
    subject: String,
}

fn verify_intent(intent: &str, key: &VerifyingKey) -> Option<CrosspostIntent> {
    verify_signed_json(intent, key, "cezeos-aquamarine-crosspost-intent-v1")
}

fn upstream_client() -> Result<reqwest::Client, StatusCode> {
    reqwest::Client::builder().https_only(true).timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none()).build().map_err(|_| StatusCode::BAD_GATEWAY)
}

async fn bounded_response(mut response: reqwest::Response) -> Result<Value, StatusCode> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| StatusCode::BAD_GATEWAY)? {
        if bytes.len() + chunk.len() > 8192 { return Err(StatusCode::BAD_GATEWAY); }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| StatusCode::BAD_GATEWAY)
}

pub(crate) async fn crosspost(
    State(state): State<AppState>,
    Caller(identity): Caller,
    Json(request): Json<CrosspostRequest>,
) -> Result<Json<Value>, StatusCode> {
    let config = Config::load()?;
    let username = caller_username(&state, &identity).map_err(|(status, _)| status)?;
    let subject = config.subject(identity);
    let intent = verify_intent(&request.intent, &pinned_cezeos_key()?).ok_or(StatusCode::FORBIDDEN)?;
    let destination = request.destination;
    let now = now_ms()?;
    let body = request.body.trim();
    if intent.subject != subject || intent.destination != destination || destination.purpose != "community-crosspost" ||
        destination.audience != config.audience || destination.issuer != config.issuer ||
        destination.exp <= now || destination.exp > now + 600_000 || destination.closed ||
        body.is_empty() || body.encode_utf16().count() > 4000 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let community = state.directory.group_by_name(&destination.community).ok_or(StatusCode::NOT_FOUND)?;
    if community["admin"].as_str() != Some(username.as_str()) || community["gid"].as_str() != Some(destination.community_id.as_str()) {
        return Err(StatusCode::FORBIDDEN);
    }
    let proof = config.sign("aquamarine-cezeos-community-crosspost-v1", json!({
        "iss": config.issuer, "aud": config.audience, "sub": subject,
        "purpose": "community-crosspost", "group": destination.group, "community": destination.community_id,
        "binding": destination.binding, "closed": destination.closed, "operation": destination.challenge,
        "bodyHash": hex::encode(Sha256::digest(body.as_bytes())),
        "exp": (now + 30_000).min(destination.exp)
    }));
    let response = upstream_client()?.post(format!("{}/api/ecosystem-v1/crosspost", config.audience))
        .json(&json!({ "proof": proof, "body": body })).send().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
    if !response.status().is_success() {
        return Err(match response.status().as_u16() {
            403 => StatusCode::FORBIDDEN, 409 => StatusCode::CONFLICT,
            410 => StatusCode::GONE, 429 => StatusCode::TOO_MANY_REQUESTS,
            _ => StatusCode::BAD_GATEWAY,
        });
    }
    let receipt = bounded_response(response).await?;
    let post = receipt["post"].as_str().and_then(|id| uuid::Uuid::parse_str(id).ok()).ok_or(StatusCode::BAD_GATEWAY)?;
    Ok(Json(json!({"url": format!("{}/#post/{}", config.audience, post)})))
}

#[derive(Deserialize)]
pub(crate) struct ShareRequest { proof: String }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ShareReceipt {
    iss: String, aud: String, sub: String, nonce: String, scope: String, exp: u64,
    url: String, resource_id: String,
}

pub(crate) async fn share(
    State(state): State<AppState>,
    Caller(identity): Caller,
    Json(input): Json<ShareRequest>,
) -> Result<Json<Value>, StatusCode> {
    const SCOPE: &str = "share.public.verify";
    if input.proof.is_empty() || input.proof.len() > 4096 { return Err(StatusCode::BAD_REQUEST); }
    let config = Config::load()?;
    caller_username(&state, &identity).map_err(|(status, _)| status)?;
    let subject = config.subject(identity);
    let pin = pinned_cezeos_key()?;
    let mut random = [0; 32];
    OsRng.fill_bytes(&mut random);
    let nonce = URL_SAFE_NO_PAD.encode(random);
    let request = config.sign("aquamarine-cezeos-share-v1", json!({
        "iss": config.issuer, "aud": config.audience, "sub": subject,
        "scope": SCOPE, "nonce": nonce, "exp": now_ms()? + 30_000
    }));
    let response = upstream_client()?.post(format!("{}/api/ecosystem-v1/share/verify", config.audience))
        .json(&json!({"request":request,"proof":input.proof})).send().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
    if !response.status().is_success() {
        return Err(match response.status().as_u16() {
            403 => StatusCode::FORBIDDEN, 503 => StatusCode::SERVICE_UNAVAILABLE, _ => StatusCode::BAD_GATEWAY,
        });
    }
    let envelope = bounded_response(response).await?;
    let receipt: ShareReceipt = envelope["proof"].as_str()
        .and_then(|proof| verify_signed_json(proof, &pin, "cezeos-aquamarine-share-v1"))
        .ok_or(StatusCode::BAD_GATEWAY)?;
    let now = now_ms()?;
    let url = reqwest::Url::parse(&receipt.url).map_err(|_| StatusCode::BAD_GATEWAY)?;
    if receipt.iss != config.audience || receipt.aud != config.issuer || receipt.sub != subject ||
        receipt.nonce != nonce || receipt.scope != SCOPE || receipt.exp <= now || receipt.exp > now + 90_000 ||
        url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() ||
        url.query().is_some() || url.fragment().is_some() ||
        !(20..=128).contains(&receipt.resource_id.len()) ||
        !receipt.resource_id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') ||
        url.path() != format!("/share/{}", receipt.resource_id) {
        return Err(StatusCode::BAD_GATEWAY);
    }
    Ok(Json(json!({"url":url.as_str()})))
}

pub(crate) async fn cosmetics(
    State(state): State<AppState>,
    Caller(identity): Caller,
) -> Result<Json<Value>, StatusCode> {
    let config = Config::load()?;
    caller_username(&state, &identity).map_err(|(status, _)| status)?;
    let pin = pinned_cezeos_key()?;
    let mut random = [0; 32];
    OsRng.fill_bytes(&mut random);
    let nonce = URL_SAFE_NO_PAD.encode(random);
    let subject = config.subject(identity);
    let client = upstream_client()?;
    let mut scope = ENTITLEMENTS_SCOPE;
    let response = loop {
        let proof = config.sign("aquamarine-cezeos-entitlements-v1", json!({
            "iss": config.issuer, "aud": config.audience, "sub": subject,
            "scope": scope, "nonce": nonce, "exp": now_ms()? + 30_000
        }));
        let response = client.post(format!("{}/api/ace-entitlements", config.audience))
            .json(&json!({ "proof": proof })).send().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
        if response.status().as_u16() == 403 && scope == ENTITLEMENTS_SCOPE {
            scope = COSMETICS_SCOPE;
            continue;
        }
        break response;
    };
    if !response.status().is_success() {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let envelope = bounded_response(response).await?;
    let receipt = envelope["proof"].as_str().and_then(|value| verify_receipt(value, &pin))
        .ok_or(StatusCode::BAD_GATEWAY)?;
    let now = now_ms()?;
    if receipt.iss != config.audience || receipt.aud != config.issuer || receipt.sub != subject ||
        receipt.nonce != nonce || receipt.scope != scope || receipt.exp <= now || receipt.exp > now + 90_000 ||
        receipt.owned.len() > FRAME_IDS.len() || !receipt.owned.iter().all(|sku| FRAME_IDS.contains(&sku.as_str())) ||
        receipt.frame.as_ref().is_some_and(|sku| !receipt.owned.contains(sku)) ||
        (!receipt.linked && (!receipt.owned.is_empty() || receipt.premium_until.is_some())) ||
        (scope == COSMETICS_SCOPE && receipt.premium_until.is_some()) ||
        receipt.premium_until.is_some_and(|until| until > now + 367 * 86_400_000) {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let premium_until = receipt.premium_until.filter(|until| *until > now);
    Ok(Json(json!({ "linked": receipt.linked, "owned": receipt.owned, "frame": receipt.frame, "premiumUntil": premium_until })))
}
