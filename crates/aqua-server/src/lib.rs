//! Aquamarine signaling / relay server (library form).
//!
//! Exposes [`app`] so tests can spin the router up on an ephemeral port.
//! The `bin/main.rs` binary is a thin wrapper around this.

use std::{collections::VecDeque, sync::Arc};

use aqua_core::{
    file_transfer::hex_sha256,
    keys::{IdentityPublic, OneTimePreKeyPublic, PreKeyBundle, SignedPreKeyPublic},
};
use axum::{
    body::Bytes,
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        DefaultBodyLimit, Path, Query, State,
    },
    http::{header, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use dashmap::DashMap;
use futures_util::StreamExt;
use serde::Deserialize;
use tokio::sync::{mpsc, Mutex};

pub mod auth;
pub mod packs;
pub mod blobstore;
mod blob_upload;
mod paid;
pub mod fed;
pub mod replay;
pub mod games;
pub mod directory;
mod cezeos;
pub mod tgapi;
pub mod botx;
pub mod site;
pub mod public;
pub mod discovery;
pub mod journal;
pub mod datadir;
pub mod totp;
pub mod tglogin;
pub mod report;
pub mod music;
pub mod music_ext;
pub mod verify;
pub mod stars;
pub mod fedtunnel;
pub mod tgnet;
pub mod host;
pub mod selfupdate;
pub mod turnsrv;
pub mod botmaker;
pub mod quota;
pub mod push;
// Re-export the wire types so tests + external callers keep working.
pub use aqua_core::wire::{BundleUpload, PayloadKind, RelayMessage};
/// Release signatures for the updaters (also the server app's).
pub use aqua_core::release;
pub use auth::{AuthState, Caller};
pub use directory::Directory;

// ---------- App state --------------------------------------------------------

pub type UserId = String;

#[derive(Default)]
pub struct UserState {
    pub identity: Option<IdentityPublic>,
    pub signed_prekey: Option<SignedPreKeyPublic>,
    pub opks: VecDeque<OneTimePreKeyPublic>,
    /// Envelopes queued while the user is offline.
    pub inbox: VecDeque<RelayMessage>,
    /// One entry per connected device.
    /// Live connections of this address. Bounded (`WS_QUEUE`): a connection
    /// that doesn't keep up gets nothing more, and what it would have got
    /// waits in the on-disk inbox instead (AQUA-SEC-011: the channel was
    /// unbounded, so a stalled reader grew the relay's memory without end).
    pub tx: Vec<mpsc::Sender<RelayMessage>>,
}

/// One inbound message queued for a bot program to pick up via
/// `GET /v1/bot/updates`.
#[derive(Clone, serde::Serialize)]
pub struct BotUpdate {
    pub id: u64,
    pub from: String,
    pub text: String,
    pub ts: u64,
    /// The user picked a button of the bot's inline keyboard (Telegram API
    /// layer): its callback_data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub callback: Option<String>,
    /// Message the keyboard belonged to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub callback_msg: Option<i64>,
    /// Written by another bot (bot-to-bot, 1.2.0-4).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_bot: bool,
}

#[derive(Default)]
pub struct BotQueue {
    pub next_id: u64,
    pub updates: VecDeque<BotUpdate>,
    /// Wakes long polls when an update arrives.
    pub notify: Arc<tokio::sync::Notify>,
}

/// Token buckets for the bot API: per bot, and per bot → recipient.
#[derive(Default)]
pub struct BotLimits {
    buckets: DashMap<String, (f64, std::time::Instant)>,
}

impl BotLimits {
    /// Take one token from bucket `key` (capacity `cap`, `rate` per second).
    pub(crate) fn take(&self, key: &str, cap: f64, rate: f64) -> bool {
        let now = std::time::Instant::now();
        // AQUA-SEC-011: keys are per bot, per bot→recipient and per caller,
        // so the map grew forever. Past a size, drop buckets idle for 10
        // minutes (they'd be full again by then anyway at these rates).
        if self.buckets.len() > 50_000 {
            self.buckets.retain(|_, v| now.duration_since(v.1) < std::time::Duration::from_secs(600));
        }
        let mut e = self.buckets.entry(key.to_string()).or_insert((cap, now));
        let (ref mut tokens, ref mut at) = *e;
        *tokens = (*tokens + now.duration_since(*at).as_secs_f64() * rate).min(cap);
        *at = now;
        if *tokens >= 1.0 {
            *tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// Longest text a bot may send (Telegram's limit too).
pub const BOT_TEXT_LIMIT: usize = 4096;

#[derive(Clone)]
pub struct AppState {
    pub users: Arc<DashMap<UserId, Arc<Mutex<UserState>>>>,
    /// user_id → the DH public of the identity that first claimed it.
    /// Subsequent auth-protected requests for the same user_id must
    /// come from the same identity.
    pub bindings: Arc<DashMap<UserId, [u8; 32]>>,
    pub auth: Arc<AuthState>,
    /// Content-addressed encrypted blob store, keyed by SHA-256 hex.
    /// Values are opaque ciphertext — the server cannot read them.
    pub blobs: blobstore::BlobStore,
    /// Persistent registry of @usernames + public profile cards.
    pub directory: Arc<Directory>,
    /// Per-bot inbound message queues (bot username → queue). Ephemeral
    /// — bots are expected to be online and polling.
    pub bot_queues: Arc<DashMap<String, Arc<Mutex<BotQueue>>>>,
    /// Rate limits of the bot API.
    pub bot_limits: Arc<BotLimits>,
    /// Game catalogue (names + icons) for profiles.
    pub games: games::GameDb,
    /// When true, only usernames registered in the directory (email-verified)
    /// may upload a bundle or open a WebSocket. This makes email registration
    /// mandatory — no ephemeral unregistered handles. Toggle off for an open
    /// relay with `AQUA_OPEN_SIGNUP=1`.
    pub require_registration: bool,
    /// Admin panel state: access mode + registration allowlist, persisted
    /// to `aqua-admin.json`. Shared behind an RwLock; never held across await.
    pub admin: Arc<std::sync::RwLock<AdminConfig>>,
    /// Federation with other relays (None = standalone).
    pub fed: fed::FedSlot,
    /// Unix seconds the process started, for the uptime readout.
    pub started_unix: u64,
    /// Woken when a peer says "I changed something": pull from peers now.
    pub fed_kick: Arc<tokio::sync::Notify>,
    /// Telegram Bot API compatibility layer (keyboards, webhooks, ids).
    pub tg: Arc<tgapi::TgState>,
}

/// Admin-tunable server policy (the panel edits this).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct AdminConfig {
    /// "invite-only": only emails/usernames on `allow` may register.
    /// This is plain access control for your own relay (solo mode).
    #[serde(default)]
    pub invite_only: bool,
    /// Lower-cased emails and/or @usernames permitted to register when
    /// `invite_only` is on.
    #[serde(default)]
    pub allow: Vec<String>,
    /// Invitation codes for an invite-only relay (QR `aqua:join`): whoever
    /// signs up with one gets on `allow`, without the admin typing an email.
    #[serde(default)]
    pub invites: Vec<Invite>,
    /// Left from 1.2.0 (two-step verification required by the relay). Since
    /// 1.2.0-1 it is the user's own choice and the relay never asks for it;
    /// the field is only kept so old `aqua-admin.json` files still load.
    #[serde(default, skip_serializing)]
    pub optional_2fa: bool,
    /// Each level's share of this server (quota.rs); none: the defaults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quotas: Option<quota::Quotas>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Invite {
    pub code: String,
    /// Sign-ups left (0 = used up).
    pub uses: u32,
    /// Unix seconds; 0 = never.
    #[serde(default)]
    pub expires: i64,
    #[serde(default)]
    pub note: String,
}

const ADMIN_FILE: &str = "aqua-admin.json";

impl AdminConfig {
    fn load() -> Self {
        std::fs::read(ADMIN_FILE)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn save(&self) {
        if cfg!(test) { return; }
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(ADMIN_FILE, b);
        }
    }
    /// Use one sign-up of an invitation code for this email (it goes on
    /// `allow`). False if the code is unknown, used up or expired.
    fn redeem(&mut self, code: &str, email: &str) -> bool {
        let now = directory::now_secs() as i64;
        let code = code.trim();
        let Some(i) = self.invites.iter_mut().find(|i| !code.is_empty() && i.code == code && i.uses > 0 && (i.expires == 0 || i.expires > now)) else {
            return false;
        };
        i.uses -= 1;
        let e = email.trim().to_lowercase();
        if !self.allow.contains(&e) { self.allow.push(e); }
        self.save();
        true
    }

    /// Is this @username allowed to sign up? `allow` may list e-mails (old
    /// accounts) and @usernames (since 1.2.0-1, "@name" or "name").
    fn permits_name(&self, username: &str) -> bool {
        if !self.invite_only {
            return true;
        }
        let n = username.trim().trim_start_matches('@').to_lowercase();
        self.allow.iter().any(|a| a.trim().trim_start_matches('@').to_lowercase() == n)
    }

    /// May someone with a pass from `host` as `@user` sign up here?
    /// Rules on `allow` (1.2.0-4): `*@host` — anyone from that relay,
    /// `@user@host` — that one account.
    fn permits_pass(&self, user: &str, host: &str) -> bool {
        let host = host_of(host);
        let user = user.trim().trim_start_matches('@').to_lowercase();
        self.allow.iter().any(|a| {
            let a = a.trim().trim_start_matches('@').to_lowercase();
            match a.rsplit_once('@') {
                Some(("*", h)) => host_of(h) == host,
                Some((u, h)) => u == user && host_of(h) == host,
                None => false,
            }
        })
    }

    /// Is this email allowed to register?
    fn permits(&self, email: &str) -> bool {
        if !self.invite_only {
            return true;
        }
        let e = email.trim().to_lowercase();
        self.allow.iter().any(|a| a.trim().to_lowercase() == e)
    }
}

impl AppState {
    pub fn new() -> Self {
        // Registration is mandatory unless an operator opts into an open
        // relay. `AQUA_OPEN_SIGNUP=1` (or true/yes) disables the requirement.
        let open = std::env::var("AQUA_OPEN_SIGNUP")
            .ok()
            .map(|v| matches!(v.trim(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false);
        Self::build(!open)
    }

    /// Open-signup state for tests and open relays: any identity may claim
    /// any unclaimed username without registering.
    pub fn new_open() -> Self {
        Self::build(false)
    }

    /// A relay with its own in-memory directory, blob folder and
    /// federation settings — several can run in one process (tests).
    pub fn isolated(blob_dir: std::path::PathBuf, fed_cfg: Option<fed::FedConfig>) -> Self {
        let mut s = Self::build(true);
        s.directory = Arc::new(Directory::open_memory());
        s.blobs = blobstore::BlobStore::new(blob_dir, std::time::Duration::from_secs(3600));
        s.fed = Arc::new(std::sync::RwLock::new(fed_cfg.map(|c| fed::FedConfig { ephemeral: true, ..c }).and_then(fed::Fed::new)));
        s
    }

    fn build(require_registration: bool) -> Self {
        // AQUA-SEC-004: never fall back to a database in memory on its own.
        // It lost every account on the next restart while the relay said
        // "saved", and it also turned on dev codes (codes in API answers).
        // AQUA_ALLOW_MEMORY_DB=1 keeps the old behaviour for experiments.
        let directory = match Directory::open() {
            Ok(d) => Arc::new(d),
            Err(e) if std::env::var("AQUA_ALLOW_MEMORY_DB").is_ok_and(|v| v == "1") => {
                tracing::error!(error = %e, "failed to open user directory; AQUA_ALLOW_MEMORY_DB=1 — running WITHOUT persistence");
                Arc::new(Directory::open_memory())
            }
            Err(e) => {
                tracing::error!(error = %e, "failed to open the user directory — refusing to start without it (AQUA_DIR_DB / data folder)");
                panic!("aqua-server: the user directory can't be opened: {e}");
            }
        };
        let fed = fed::slot_from_config();
        // An offline config edit must not silently activate a mixed relay and
        // bypass protected memberships. Preserve standalone access and log.
        if directory.support_any_enabled() {
            let mut slot = fed.write().unwrap_or_else(|e| e.into_inner());
            if slot.is_some() {
                tracing::error!("federation disabled at startup: local device-authorization policies require standalone mode; disable policies explicitly before enabling federation");
                *slot = None;
            }
        }
        Self {
            users: Arc::new(DashMap::new()),
            bindings: Arc::new(DashMap::new()),
            auth: AuthState::new(),
            blobs: blobstore::BlobStore::from_env(),
            directory,
            bot_queues: Arc::new(DashMap::new()),
            bot_limits: Arc::new(BotLimits::default()),
            games: games::GameDb::default(),
            require_registration,
            admin: Arc::new(std::sync::RwLock::new(AdminConfig::load())),
            fed,
            started_unix: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            fed_kick: Arc::new(tokio::sync::Notify::new()),
            tg: Arc::new(tgapi::TgState::load()),
        }
    }

    pub fn bot_queue(&self, bot: &str) -> Arc<Mutex<BotQueue>> {
        self.bot_queues
            .entry(bot.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(BotQueue::default())))
            .clone()
    }

    pub fn user(&self, id: &str) -> Arc<Mutex<UserState>> {
        self.users
            .entry(id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(UserState::default())))
            .clone()
    }

    /// Enforce the user_id ↔ identity binding.
    ///
    /// * If `user_id` is unclaimed, claim it for `identity_dh_pub`.
    /// * If already claimed by the same identity, no-op.
    /// * If claimed by someone else, refuse.
    pub fn claim_or_check(
        &self,
        user_id: &str,
        identity_dh_pub: [u8; 32],
    ) -> Result<(), auth::AuthError> {
        // A registered @username (persisted in the directory) is only
        // usable by its owner identity, even across restarts.
        if self.directory.identity_for(user_id).is_some() {
            // The primary device or one of the account's extra devices.
            return if self.directory.device_role(user_id, &identity_dh_pub).is_some() {
                Ok(())
            } else {
                Err(auth::AuthError::UsernameTaken)
            };
        }
        // Not in the directory. With mandatory registration, refuse: the
        // client must complete email registration (which writes the
        // directory row) before it can publish a bundle or open a socket.
        if self.require_registration {
            return Err(auth::AuthError::NotRegistered);
        }
        match self.bindings.entry(user_id.to_string()) {
            dashmap::mapref::entry::Entry::Vacant(v) => {
                v.insert(identity_dh_pub);
                Ok(())
            }
            dashmap::mapref::entry::Entry::Occupied(o) => {
                if o.get() == &identity_dh_pub {
                    Ok(())
                } else {
                    Err(auth::AuthError::UsernameTaken)
                }
            }
        }
    }
}

impl AppState {
    /// Where envelopes for this device go. The primary device keeps the
    /// plain `user` address (what older clients send to); every extra device
    /// is `user~<device id>`. Call after [`Self::claim_or_check`] succeeded.
    pub fn address_for(&self, user_id: &str, identity_dh: &[u8; 32]) -> String {
        match self.directory.device_role(user_id, identity_dh) {
            Some(false) => format!("{user_id}~{}", directory::device_id(identity_dh)),
            _ => user_id.to_string(),
        }
    }

    /// Every address of an account: `user` plus `user~dev` per extra device.
    pub fn addresses_of(&self, user_id: &str) -> Vec<String> {
        let mut out = vec![user_id.to_string()];
        for d in self.directory.devices(user_id) {
            if let Ok(b) = hex::decode(&d.dh) {
                out.push(format!("{user_id}~{}", directory::device_id(&b)));
            }
        }
        out
    }
}

/// `alice~a1b2c3` → `alice`.
/// Unix time in milliseconds (the "sent at" stamp on relayed messages).
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// An account's @name changed: move what's in memory — keys, queued
/// envelopes and the identity binding, for the account and each of its
/// devices (old~dev → new~dev).
pub fn move_live(state: &AppState, old: &str, new: &str) {
    let keys: Vec<String> = state.users.iter().map(|e| e.key().clone()).filter(|k| base_user(k) == old).collect();
    for k in keys {
        let nk = format!("{new}{}", &k[old.len()..]);
        if let Some((_, v)) = state.users.remove(&k) { state.users.insert(nk.clone(), v); }
        if let Some((_, b)) = state.bindings.remove(&k) { state.bindings.insert(nk, b); }
    }
}

pub fn base_user(addr: &str) -> &str {
    addr.split('~').next().unwrap_or(addr)
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

// ---------- HTTP: prekey upload / fetch --------------------------------------

async fn upload_bundle(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    Path(user): Path<UserId>,
    Json(body): Json<BundleUpload>,
) -> Result<StatusCode, (StatusCode, String)> {
    let token_fp = short_hex(&dh_pub);
    let bundle_fp = short_hex(body.identity.dh_pub.as_bytes());
    tracing::info!(user = %user, token = %token_fp, bundle = %bundle_fp, "POST /v1/bundle");

    // The uploader must own the identity in the bundle.
    if body.identity.dh_pub.as_bytes() != &dh_pub {
        tracing::warn!(user = %user, token = %token_fp, bundle = %bundle_fp,
            "upload_bundle REJECT: bundle identity ≠ token identity");
        return Err((
            StatusCode::FORBIDDEN,
            format!("bundle identity {bundle_fp} does not match your token identity {token_fp}"),
        ));
    }
    // AQUA-SEC-001: the bundle's Ed25519 key (which signs the prekey and
    // that peers check) must be the one this X25519 key proved at sign-in.
    if state.directory.identity_sign(&dh_pub) != Some(*body.identity.sign_pub.as_bytes()) {
        tracing::warn!(user = %user, token = %token_fp, "upload_bundle REJECT: signing key ≠ the one proven at sign-in");
        return Err((StatusCode::FORBIDDEN, "the bundle's signing key is not the one this identity signed in with".into()));
    }
    // Claim the username on first upload or verify it's still ours.
    if let Err(e) = state.claim_or_check(&user, dh_pub) {
        let existing = state.bindings.get(&user).map(|r| short_hex(r.value()));
        tracing::warn!(user = %user, token = %token_fp, existing = ?existing, error = %e,
            "upload_bundle REJECT: claim_or_check failed");
        return Err((e.status(), e.to_string()));
    }

    body.signed_prekey.verify(&body.identity).map_err(|e| {
        tracing::warn!(user = %user, error = %e, "upload_bundle REJECT: bad SPK signature");
        (StatusCode::BAD_REQUEST, format!("bad SPK signature: {e}"))
    })?;
    // Each device publishes its own bundle under its own address.
    let user = state.address_for(&user, &dh_pub);
    let user_state = state.user(&user);
    let mut u = user_state.lock().await;
    u.identity = Some(body.identity);
    u.signed_prekey = Some(body.signed_prekey);
    let opk_count = body.one_time_prekeys.len();
    for opk in body.one_time_prekeys {
        u.opks.push_back(opk);
    }
    // Keep only the newest 200 one-time keys.
    while u.opks.len() > 200 {
        u.opks.pop_front();
    }
    persist_prekeys(&state, &user, &u);
    tracing::info!(user = %user, token = %token_fp, opk_count,
        "upload_bundle OK: bundle stored");
    Ok(StatusCode::NO_CONTENT)
}

/// One-time prekeys a signed-in caller may take: a burst of 30, then one
/// every 10 s (AQUA-SEC-007).
const OPK_BURST: f64 = 30.0;
const OPK_RATE: f64 = 0.1;

async fn fetch_bundle(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Path(user): Path<UserId>,
) -> Result<Json<PreKeyBundle>, StatusCode> {
    // AQUA-SEC-007: every bundle fetch used up one of the person's one-time
    // prekeys, with no sign-in — anyone could drain them all and leave new
    // sessions without the extra forward secrecy they give. A one-time
    // prekey now goes only to a signed-in caller, within a budget; anyone
    // else gets the bundle without one (X3DH works without it).
    let caller = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .and_then(|t| state.auth.verify_token(t.trim()).ok())
        // A banned account keeps an old token for up to an hour: it gets
        // no one-time prekeys (REV-003, as `Caller` and the WebSocket do).
        .filter(|dh| !state.directory.is_banned_dh(dh) && !state.directory.support_blocks(dh));
    let take_opk = caller.is_some_and(|dh| state.bot_limits.take(&format!("opk:{}", hex::encode(dh)), OPK_BURST, OPK_RATE));
    if let Some(b) = local_bundle_ex(&state, &user, take_opk).await {
        return Ok(Json(b));
    }
    // An old @username: the account's keys under its new one.
    if let Some(new) = state.directory.renamed_to(&user) {
        if let Some(b) = local_bundle_ex(&state, &new, take_opk).await {
            return Ok(Json(b));
        }
    }
    // Uploaded to another relay of the federation? Only for a signed-in
    // caller: the peer hands out a one-time prekey and can't tell who asks.
    if caller.is_none() {
        return Err(StatusCode::NOT_FOUND);
    }
    if let Some(f) = fed::current(&state) {
        if let Some(v) = f.fetch_bundle(&user).await {
            if let Ok(b) = serde_json::from_value::<PreKeyBundle>(v) {
                return Ok(Json(b));
            }
        }
    }
    Err(StatusCode::NOT_FOUND)
}

/// Prekeys as stored on disk.
#[derive(serde::Serialize, serde::Deserialize)]
struct StoredPrekeys {
    identity: IdentityPublic,
    signed_prekey: SignedPreKeyPublic,
    #[serde(default)]
    opks: Vec<OneTimePreKeyPublic>,
}

fn persist_prekeys(state: &AppState, user: &str, u: &UserState) {
    let (Some(identity), Some(signed_prekey)) = (u.identity, u.signed_prekey.clone()) else { return };
    let rec = StoredPrekeys { identity, signed_prekey, opks: u.opks.iter().cloned().collect() };
    if let Ok(json) = serde_json::to_string(&rec) {
        state.directory.prekeys_put(user, &json);
    }
}

pub(crate) async fn local_bundle(state: &AppState, user: &str) -> Option<PreKeyBundle> {
    local_bundle_ex(state, user, true).await
}

/// The bundle `user` uploaded here; `take_opk` hands out (and uses up) one
/// of its one-time prekeys.
pub(crate) async fn local_bundle_ex(state: &AppState, user: &str, take_opk: bool) -> Option<PreKeyBundle> {
    // Don't make an in-memory entry for every name anyone asks about
    // (AQUA-SEC-011): only for someone who uploaded keys.
    if !state.users.contains_key(user) && state.directory.prekeys_get(user).is_none() {
        return None;
    }
    let user_state = state.user(&user.to_string());
    let mut u = user_state.lock().await;
    if u.identity.is_none() {
        // After a restart: load what the user uploaded before.
        let rec: StoredPrekeys = serde_json::from_str(&state.directory.prekeys_get(user)?).ok()?;
        u.identity = Some(rec.identity);
        u.signed_prekey = Some(rec.signed_prekey);
        u.opks = rec.opks.into();
    }
    let identity = u.identity?;
    let signed_prekey = u.signed_prekey.clone()?;
    let one_time_prekey = if take_opk { u.opks.pop_front() } else { None };
    if one_time_prekey.is_some() {
        persist_prekeys(state, user, &u);
    }
    Some(PreKeyBundle { identity, signed_prekey, one_time_prekey })
}

// ---------- WebSocket relay --------------------------------------------------

#[derive(Debug, Deserialize)]
struct WsQuery {
    user: String,
    /// Bearer token from the /v1/auth/verify response.
    token: String,
    /// 1 = the client speaks acks (see `RelayMessage::id`).
    #[serde(default)]
    ack: u8,
}

async fn ws_upgrade(
    ws: WebSocketUpgrade,
    Query(q): Query<WsQuery>,
    State(state): State<AppState>,
) -> Result<axum::response::Response, (StatusCode, String)> {
    tracing::info!(user = %q.user, token_prefix = %&q.token.chars().take(12).collect::<String>(),
        "WS upgrade attempt");

    let dh_pub = match auth::verify_ws_token(&state, &q.token) {
        Ok(k) => k,
        Err(e) => {
            tracing::warn!(user = %q.user, error = %e, "WS REJECT: token verification failed");
            return Err((e.status(), e.to_string()));
        }
    };
    if state.directory.is_banned_dh(&dh_pub) {
        return Err((StatusCode::FORBIDDEN, auth::BANNED.into()));
    }
    if state.directory.support_blocks(&dh_pub) { return Err((StatusCode::FORBIDDEN,"trusted device approval required".into())); }
    let token_fp = short_hex(&dh_pub);
    tracing::info!(user = %q.user, token = %token_fp, "WS: token verified");

    // Claim this username for the token's identity on first use, or
    // verify it still belongs to us.
    if let Err(e) = state.claim_or_check(&q.user, dh_pub) {
        let existing = state.bindings.get(&q.user).map(|r| short_hex(r.value()));
        tracing::warn!(user = %q.user, token = %token_fp, existing = ?existing, error = %e,
            "WS REJECT: claim_or_check failed — username bound to different identity");
        return Err((e.status(), e.to_string()));
    }
    let me = state.address_for(&q.user, &dh_pub);
    tracing::info!(user = %q.user, addr = %me, token = %token_fp, "WS OK: upgrading to WebSocket");
    let acks = q.ack == 1;
    // REV/AQUA-SEC-011: one envelope can't be larger than WS_MAX_MESSAGE
    // (the library default was 64 MiB per message; files travel as blobs,
    // envelopes are text and key material).
    Ok(ws
        .max_message_size(WS_MAX_MESSAGE)
        .max_frame_size(WS_MAX_MESSAGE)
        .on_upgrade(move |sock| ws_run(sock, state, me, acks)))
}

/// A fresh delivery id (16 random bytes, hex).
pub(crate) fn new_msg_id() -> String {
    let mut b = [0u8; 16];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    hex::encode(b)
}

/// Hand `m` to an ack-speaking device: it stays in the on-disk inbox until
/// the device confirms it (`row` = it's already there), so a connection that
/// died without anyone noticing loses nothing — the next one gets it again.
async fn send_tracked(
    socket: &mut WebSocket,
    state: &AppState,
    me: &str,
    pending: &mut std::collections::HashMap<String, Vec<i64>>,
    mut m: RelayMessage,
    row: Option<i64>,
) -> bool {
    let id = m.id.get_or_insert_with(new_msg_id).clone();
    let Ok(bytes) = serde_json::to_vec(&m) else { return true };
    let row = match row {
        Some(r) => Some(r),
        None => state.directory.inbox_push(me, &bytes).ok(),
    };
    if let Some(r) = row {
        pending.entry(id).or_default().push(r);
    }
    socket.send(Message::Binary(bytes.into())).await.is_ok()
}

async fn ws_run(mut socket: WebSocket, state: AppState, me: UserId, acks: bool) {
    state.directory.touch_seen(base_user(&me));
    let user_state = state.user(&me);
    let (tx, mut rx) = mpsc::channel::<RelayMessage>(WS_QUEUE);
    // With acks: delivery id → inbox rows waiting for the device's "got it".
    let mut pending: std::collections::HashMap<String, Vec<i64>> = std::collections::HashMap::new();
    if acks {
        // "I confirm what you send and wait for your confirmations."
        if let Ok(bytes) = serde_json::to_vec(&RelayMessage::ack(None)) {
            let _ = socket.send(Message::Binary(bytes.into())).await;
        }
    }
    let person = base_user(&me).to_string();
    let is_bot = state.directory.is_bot(&person);
    if !is_bot && !person_live(&state, &person).await {
        journal::online(&person, me.split_once('~').map(|(_, d)| d).unwrap_or(""));
    }
    {
        // Only registering takes the person's lock: the backlog below used
        // to be sent with it held, and everybody writing to them meanwhile
        // waited (their apps gave up on the relay after 15 s). What arrives
        // now queues on `rx` and goes out after the backlog.
        let waiting: Vec<RelayMessage> = {
            let mut u = user_state.lock().await;
            u.tx.retain(|t| !t.is_closed());
            // At most WS_PER_ADDRESS live connections per device address:
            // the oldest go (dropping its sender ends that connection's loop).
            while u.tx.len() >= WS_PER_ADDRESS {
                u.tx.remove(0);
            }
            u.tx.push(tx);
            u.inbox.drain(..).collect()
        };
        for m in waiting {
            if acks {
                send_tracked(&mut socket, &state, &me, &mut pending, m, None).await;
            } else if let Ok(bytes) = serde_json::to_vec(&m) {
                let _ = socket.send(Message::Binary(bytes.into())).await;
            }
        }
        // Envelopes that waited on disk (also across server restarts).
        let disk = { let st = state.clone(); let me = me.clone(); tokio::task::spawn_blocking(move || st.directory.inbox_take(&me)).await.unwrap_or_default() };
        for (id, bytes) in disk {
            if acks {
                match serde_json::from_slice::<RelayMessage>(&bytes) {
                    Ok(m) => { send_tracked(&mut socket, &state, &me, &mut pending, m, Some(id)).await; }
                    Err(_) => state.directory.inbox_ack(id),
                }
            } else if socket.send(Message::Binary(bytes.into())).await.is_ok() {
                state.directory.inbox_ack(id);
            }
        }
    }
    // …and those that waited on other relays of the federation — in the
    // background. Asked here, before the loop below, a slow or unreachable
    // peer held the new connection for up to a minute: nothing it sent was
    // read or confirmed, its app gave up after 15 s and connected again —
    // into the same wait, over and over. They come through `tx` like any
    // live message (kept on disk if the device is gone by then).
    if let Some(f) = fed::current(&state) {
        let (state, me) = (state.clone(), me.clone());
        tokio::spawn(async move {
            for m in f.collect_inbox(&me).await {
                if deliver_local(&state, &m).await { continue; }
                if let Ok(bytes) = serde_json::to_vec(&m) { let _ = state.directory.inbox_push(&m.to, &bytes); }
            }
        });
    }

    // Phones vanish without closing the socket (Wi-Fi ↔ mobile data, a
    // tunnel): ping them, and drop a connection that has been silent too long
    // so it isn't counted as online and the client's reconnect gets a clean slot.
    let mut ping = tokio::time::interval(std::time::Duration::from_secs(25));
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping.tick().await;
    let mut heard = std::time::Instant::now();
    let wake_delay = std::time::Duration::from_secs(4);
    let mut wake_at = (!pending.is_empty()).then(|| tokio::time::Instant::now() + wake_delay);
    loop {
        if pending.is_empty() {
            wake_at = None;
        }
        tokio::select! {
            _ = async {
                match wake_at {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending::<()>().await,
                }
            } => {
                push::wake_unconfirmed(&state, &me);
                wake_at = None;
            }
            _ = ping.tick() => {
                if heard.elapsed() > std::time::Duration::from_secs(80) {
                    tracing::info!(user = %me, "WS: silent for 80 s, dropping");
                    break;
                }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
                continue;
            }
            m = rx.recv() => match m {
                Some(m) if acks => {
                    if !send_tracked(&mut socket, &state, &me, &mut pending, m, None).await {
                        break;
                    }
                    if !pending.is_empty() && wake_at.is_none() {
                        wake_at = Some(tokio::time::Instant::now() + wake_delay);
                    }
                }
                Some(m) => match serde_json::to_vec(&m) {
                    Ok(bytes) => {
                        if socket.send(Message::Binary(bytes.clone().into())).await.is_err() {
                            // Not lost: it waits on disk for the next connection.
                            let _ = state.directory.inbox_push(&me, &bytes);
                            break;
                        }
                    }
                    Err(e) => tracing::warn!(?e, "encode relay message"),
                },
                None => break,
            },
            frame = socket.next() => match { heard = std::time::Instant::now(); frame } {
                Some(Ok(Message::Binary(bytes))) => match serde_json::from_slice::<RelayMessage>(&bytes) {
                    Ok(m) => take_from_device(&mut socket, &state, &me, &mut pending, m).await,
                    Err(e) => tracing::warn!(?e, "decode relay message"),
                },
                Some(Ok(Message::Text(text))) => match serde_json::from_str::<RelayMessage>(&text) {
                    Ok(m) => take_from_device(&mut socket, &state, &me, &mut pending, m).await,
                    Err(e) => tracing::warn!(?e, "decode relay message (text)"),
                },
                Some(Ok(Message::Ping(p))) => {
                    let _ = socket.send(Message::Pong(p)).await;
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => {
                    tracing::warn!(?e, "ws recv error");
                    break;
                }
                None => break,
            }
        }
    }

    let mut u = user_state.lock().await;
    u.tx.retain(|t| !t.is_closed());
    drop(u);
    if !is_bot && !person_live(&state, &person).await {
        journal::offline(&person);
    }
    // Handed to this connection but never sent: keep them for the next one.
    rx.close();
    let mut has_pending = !pending.is_empty();
    while let Ok(m) = rx.try_recv() {
        if let Ok(bytes) = serde_json::to_vec(&m) {
            has_pending |= state.directory.inbox_push(&me, &bytes).is_ok();
        }
    }
    if has_pending {
        push::wake_unconfirmed(&state, &me);
    }
    state.directory.touch_seen(base_user(&me));
}

/// A frame from the device: a confirmation, or a message to pass on (which
/// we confirm once it's delivered or safely stored).
async fn take_from_device(
    socket: &mut WebSocket,
    state: &AppState,
    me: &str,
    pending: &mut std::collections::HashMap<String, Vec<i64>>,
    mut m: RelayMessage,
) {
    if m.kind == PayloadKind::Ack {
        if let Some(rows) = m.id.as_ref().and_then(|id| pending.remove(id)) {
            for r in rows {
                state.directory.inbox_ack(r);
            }
        }
        return;
    }
    m.from = me.to_string();
    m.ts = Some(now_ms());
    let from_client = m.id.clone();
    if m.id.is_none() {
        m.id = Some(new_msg_id());
    }
    deliver(state, m).await;
    if let Some(id) = from_client {
        if let Ok(bytes) = serde_json::to_vec(&RelayMessage::ack(Some(id))) {
            let _ = socket.send(Message::Binary(bytes.into())).await;
        }
    }
}

async fn deliver(state: &AppState, msg: RelayMessage) {
    // Sent to an old @username: it forwards to the account's new one.
    let mut msg = msg;
    let base = base_user(&msg.to).to_string();
    if !state.directory.user_exists(&base) {
        if let Some(new) = state.directory.renamed_to(&base) {
            msg.to = format!("{new}{}", &msg.to[base.len()..]);
        }
    }
    // A bot here: into its queue (bots pull GET /v1/bot/updates, no WebSocket).
    if deliver_to_bot(state, &msg).await {
        return;
    }

    if deliver_local(state, &msg).await {
        return;
    }
    // Kept on disk until the recipient connects (survives restarts; a peer
    // relay collects it if they connect there).
    let row = serde_json::to_vec(&msg).ok().and_then(|b| state.directory.inbox_push(&msg.to, &b).ok());
    // Its devices may be asleep: an optional wake signal (push.rs), nothing in it.
    if row.is_some() {
        push::wake(state, base_user(&msg.to));
    }
    // Federation: maybe they're connected to another relay. Asked in the
    // background: a slow or unreachable peer took up to ~40 s here, the
    // sender's connection waited for it (no reads, no confirmation), its app
    // gave up after 15 s, reconnected and sent everything again — every
    // message to someone offline crawled. Delivered there: our copy goes
    // (a copy that left here meanwhile is dropped by its id on the device).
    if let Some(f) = fed::current(state) {
        let state = state.clone();
        tokio::spawn(async move {
            if f.forward(&msg).await {
                if let Some(r) = row { state.directory.inbox_ack(r); }
                return;
            }
            match row {
                Some(_) => fed::queued_for_absent(&state),
                None => {
                    let u = state.user(&msg.to);
                    let mut u = u.lock().await;
                    u.inbox.push_back(msg);
                    while u.inbox.len() > MEM_INBOX { u.inbox.pop_front(); }
                }
            }
        });
        return;
    }
    if row.is_none() {
        // The disk inbox failed: memory, capped (AQUA-SEC-011).
        tracing::warn!(to = %msg.to, "inbox write failed — keeping the envelope in memory");
        let recipient = state.user(&msg.to);
        let mut r = recipient.lock().await;
        r.inbox.push_back(msg);
        while r.inbox.len() > MEM_INBOX { r.inbox.pop_front(); }
    }
}

/// The recipient is a bot of THIS relay: queue the (plaintext) text into its
/// bot queue — from a user here or, through the network (fed `deliver`), from
/// a user of another relay (owner: every bot works on every server).
pub(crate) async fn deliver_to_bot(state: &AppState, msg: &RelayMessage) -> bool {
    if msg.kind != PayloadKind::Plaintext || !state.directory.is_bot(&msg.to) {
        return false;
    }
    let mut msg = msg.clone();
    // Bots talk to accounts, not devices.
    msg.from = base_user(&msg.from).to_string();
    let text: String = String::from_utf8_lossy(&msg.payload).chars().take(BOT_TEXT_LIMIT).collect();
    // Writing to a bot lets it answer; /stop takes that back.
    if text.trim() == "/stop" {
        state.directory.bot_peer_remove(&msg.to, &msg.from);
    } else {
        state.directory.bot_peer_add(&msg.to, &msg.from);
    }
    // A Telegram-style bot's open inline keyboard: "2" / "Yes" picks a button.
    let callback = tgapi::classify(state, &msg.to, &msg.from, &text);
    let q = state.bot_queue(&msg.to);
    let mut q = q.lock().await;
    let id = q.next_id;
    q.next_id += 1;
    let from_bot = state.directory.is_bot(&msg.from);
    q.updates.push_back(BotUpdate {
        id,
        from_bot,
        from: msg.from.clone(),
        callback: callback.as_ref().map(|c| c.0.clone()),
        callback_msg: callback.map(|c| c.1),
        text,
        ts: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    });
    // Cap the queue so an idle bot doesn't grow unbounded.
    while q.updates.len() > 1000 { q.updates.pop_front(); }
    q.notify.notify_waiters();
    true
}

/// Hand an envelope to the recipient's live connections on THIS relay.
pub(crate) async fn deliver_local(state: &AppState, msg: &RelayMessage) -> bool {
    // Nobody connected under this address: don't make an in-memory entry
    // for it just to find that out (AQUA-SEC-011).
    let Some(recipient) = state.users.get(&msg.to).map(|r| r.value().clone()) else { return false };
    let mut r = recipient.lock().await;
    let mut delivered = false;
    r.tx.retain(|t| !t.is_closed());
    for t in &r.tx {
        // Full = that connection is behind; "not delivered" sends the
        // envelope to the on-disk inbox, where the next connection gets it.
        if t.try_send(msg.clone()).is_ok() {
            delivered = true;
        }
    }
    delivered
}

/// Largest WebSocket message a device may send.
pub const WS_MAX_MESSAGE: usize = 16 * 1024 * 1024;

/// Envelopes waiting for one connection before it counts as "behind".
pub const WS_QUEUE: usize = 1024;
/// Live connections one device address may hold at once.
pub const WS_PER_ADDRESS: usize = 4;
/// Envelopes kept in memory for an address when the disk inbox failed.
const MEM_INBOX: usize = 1000;

// ---------- Blob storage (encrypted file bodies) ---------------------------

/// Sanity cap on blob size accepted by the server. Larger blobs should
/// be broken into chunks by the client. Matches
/// `aqua_core::file_transfer::MAX_FILE_SIZE` plus AEAD tag headroom.
const BLOB_LIMIT: usize = 210 * 1024 * 1024;

#[derive(Deserialize, Default)]
struct BlobQuery {
    /// 1 = long-lived (group photo / banner), see `blobstore::KEEP_TTL`.
    #[serde(default)]
    keep: u8,
    /// 1 = a story's file: kept across restarts for its life (48 h at
    /// most), see `blobstore::STORY_TTL`. Older relays ignore it.
    #[serde(default)]
    story: u8,
    /// A coarse label for the admin panel (see `blobstore::KINDS`).
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    plain_size: Option<u64>,
}

async fn upload_blob(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    Path(cid): Path<String>,
    Query(q): Query<BlobQuery>,
    body: Bytes,
) -> Result<StatusCode, (StatusCode, String)> {
    if body.len() > BLOB_LIMIT {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "blob too large".into()));
    }
    // This account's share (quota.rs). Messages start with "quota:" — the
    // app shows them in its own words.
    let (owner, tier) = quota::caller(&state, &dh_pub).await;
    let limits = quota::quotas(&state);
    let lim = limits.of(tier);
    use aqua_core::file_transfer::{chunk_count, CHUNK_TAG, STREAM_CHUNK};
    let encrypted_len = body.len() as u64;
    let plaintext = match q.plain_size {
        Some(size) if size <= encrypted_len => {
            let single = size + CHUNK_TAG as u64;
            let streamed = size + chunk_count(size, STREAM_CHUNK) * CHUNK_TAG as u64;
            if encrypted_len != single && encrypted_len != streamed {
                return Err((StatusCode::BAD_REQUEST, "encrypted length doesn't match size".into()));
            }
            size
        }
        Some(_) => return Err((StatusCode::BAD_REQUEST, "invalid plaintext size".into())),
        None => encrypted_len.saturating_sub(CHUNK_TAG as u64),
    };
    if plaintext > lim.file_max {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, format!("quota: file_max {}", lim.file_max)));
    }
    let actual_cid = hex_sha256(&body);
    if actual_cid != cid {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("body sha256 = {actual_cid}, URL says {cid}"),
        ));
    }
    // Content-addressed: a duplicate just refreshes the file's age.
    let store = state.blobs.clone();
    // A story wins over `keep` (apps ask for both so older relays still
    // keep a small story photo).
    let shelf = if q.story == 1 { blobstore::Shelf::Story } else if q.keep == 1 { blobstore::Shelf::Keep } else { blobstore::Shelf::Cache };
    if shelf == blobstore::Shelf::Keep && body.len() > blobstore::KEEP_LIMIT {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "only files up to 4 MiB can be kept".into()));
    }
    let len = body.len() as u64;
    let limit = quota::files_limit(&limits, &owner, tier);
    tokio::task::spawn_blocking(move || {
        let io_error = |error: std::io::Error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
        match shelf {
            blobstore::Shelf::Story => store.put_story(&cid, &body).map_err(io_error)?,
            blobstore::Shelf::Keep => store.put_keep(&cid, &body).map_err(io_error)?,
            blobstore::Shelf::Cache => {
                // Keep admission and the committed charge together, including when
                // the HTTP client disconnects while the disk write is running.
                let _upload = quota::lock_upload(&owner);
                let (used, generation) = quota::usage_snapshot(&state, &owner);
                if len > limit.saturating_sub(used).saturating_sub(blob_upload::reserved(&store, &owner)) && !store.has_cached(&cid) {
                    return Err((StatusCode::INSUFFICIENT_STORAGE, format!("quota: files {used} {limit}")));
                }
                if store.put_owned(&cid, &body, &owner).map_err(io_error)? {
                    quota::add(&owner, len, generation);
                }
            }
        }
        if let Some(kind) = q.kind.as_deref() { store.set_kind(&cid, shelf, kind); }
        Ok(())
    }).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))??;
    Ok(StatusCode::NO_CONTENT)
}

/// `HEAD /v1/blob/:cid`: is it on this relay? Without reading it or asking
/// the federation — the author's app checks its live stories this way and
/// uploads the ones a cleared cache took away.
async fn has_blob(State(state): State<AppState>, Path(cid): Path<String>) -> StatusCode {
    let store = state.blobs.clone();
    let here = tokio::task::spawn_blocking(move || store.has(&cid)).await.unwrap_or(false);
    if here { StatusCode::OK } else { StatusCode::NOT_FOUND }
}

async fn fetch_blob(
    State(state): State<AppState>,
    Path(cid): Path<String>,
) -> Result<impl IntoResponse, StatusCode> {
    let store = state.blobs.clone();
    let local = { let (store, cid) = (store.clone(), cid.clone()); tokio::task::spawn_blocking(move || store.open_blob(&cid)).await.ok().flatten() };
    if let Some((file, len)) = local {
        return Ok(blob_upload::response(file, len));
    }
    let f = fed::current(&state).ok_or(StatusCode::NOT_FOUND)?;
    blob_upload::federated(&store, &f, &cid).await.ok_or(StatusCode::NOT_FOUND)

}

// ---------- User directory: email registration + search --------------------

#[derive(Deserialize)]
struct EmailRequestBody {
    email: String,
    /// "signup" | "signin" | "reset" (older clients send nothing): lets the
    /// relay say right away that the account exists / doesn't exist.
    #[serde(default)]
    purpose: String,
    /// A random string from the app: with it the e-mail carries an "It's me"
    /// link, and the app that sent it gets the code from `poll` once the
    /// link is tapped.
    #[serde(default)]
    nonce: String,
    /// An invitation code (QR `aqua:join?s=…&c=…`) for an invite-only relay.
    #[serde(default)]
    invite: String,
}

#[derive(serde::Serialize)]
struct EmailRequestResp {
    ok: bool,
    dev_code: Option<String>,
    /// The mail server refused: the code is in the server window / admin panel.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    delivery_failed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Where the "It's me" link in the e-mail points: the public address when the
/// operator set one (AQUA_PUBLIC_URL, the network's public URL, or the one
/// found by `public`), else the address the app used — but only when that
/// is a private/loopback address (LAN relays). AQUA-SEC-006: the request's
/// Host header was trusted as is, so anyone could have the real relay mail
/// a victim a link to the attacker's site and then read the code from it.
fn link_base(state: &AppState, headers: &axum::http::HeaderMap) -> Option<String> {
    if let Ok(u) = std::env::var("AQUA_PUBLIC_URL") {
        let u = u.trim();
        if u.starts_with("http") { return Some(u.trim_end_matches('/').to_string()); }
    }
    let configured = fed::registry(state).map(|f| f.cfg.public_url.clone()).filter(|u| u.starts_with("http"));
    let found = Some(public::url()).filter(|u| u.starts_with("http"));
    let host = headers.get(header::HOST)?.to_str().ok()?.trim().to_lowercase();
    if host.is_empty() || host.contains(['/', ' ', '"', '<', '>', '@', '\\']) { return None; }
    for known in [configured, found].into_iter().flatten() {
        if host_of(&known) == host {
            return Some(known.trim_end_matches('/').to_string());
        }
    }
    // "[v6]:port", "[v6]", "v4:port", "v4".
    let bare = match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or(""),
        None => host.split(':').next().unwrap_or(""),
    };
    let ip: std::net::IpAddr = bare.parse().ok()?;
    let local = match ip {
        std::net::IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        std::net::IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00,
    };
    local.then(|| format!("http://{host}"))
}

fn code_err(e: directory::DirError) -> (StatusCode, String) {
    match e {
        directory::DirError::TooManyCodes => (StatusCode::TOO_MANY_REQUESTS, e.to_string()),
        e => (StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn email_request(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(body): Json<EmailRequestBody>,
) -> Result<Json<EmailRequestResp>, (StatusCode, String)> {
    // Invite-only (solo) relays: refuse before sending a code.
    if !state.admin.read().map(|c| c.permits(&body.email)).unwrap_or(true)
        && !state.admin.write().map(|mut c| c.redeem(&body.invite, &body.email)).unwrap_or(false)
    {
        return Err((StatusCode::FORBIDDEN, "this relay is invite-only — ask the admin to add your email".into()));
    }
    let exists = state.directory.email_registered(&body.email);
    match body.purpose.as_str() {
        "signup" if exists => return Err((StatusCode::CONFLICT, directory::DirError::AccountExists.to_string())),
        "signin" | "reset" if !exists => return Err((StatusCode::NOT_FOUND, directory::DirError::NoAccount.to_string())),
        _ => {}
    }
    let nonce = (!body.nonce.is_empty()).then_some(body.nonce.as_str());
    let base = nonce.and_then(|_| link_base(&state, &headers));
    // No mail server here, but a relay of the network has one: it sends the
    // code (our SMTP-less relay never sees its password).
    if !state.directory.has_smtp() {
        if let Some(f) = fed::current(&state) {
            let (email, code, link) = state.directory.prepare_code(&body.email, nonce, base.as_deref())
                .map_err(code_err)?;
            if f.send_mail(&email, &code, link.as_deref()).await {
                return Ok(Json(EmailRequestResp { ok: true, dev_code: None, delivery_failed: false, error: None }));
            }
            return state.directory.deliver_code(email, code, link).await
                .map(|d| Json(EmailRequestResp { ok: true, dev_code: d.dev_code, delivery_failed: d.delivery_failed, error: d.error }))
                .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()));
        }
    }
    let (email, code, link) = state.directory.prepare_code(&body.email, nonce, base.as_deref())
        .map_err(code_err)?;
    let d = state.directory.deliver_code(email.clone(), code.clone(), link.clone()).await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    // Our own mail server couldn't be reached (the provider blocks the
    // port, a VPN…): a relay of the network with mail sends it instead.
    if d.delivery_failed {
        if let Some(f) = fed::current(&state) {
            if f.send_mail(&email, &code, link.as_deref()).await {
                state.directory.forget_unsent(&email, &code);
                return Ok(Json(EmailRequestResp { ok: true, dev_code: None, delivery_failed: false, error: None }));
            }
        }
    }
    Ok(Json(EmailRequestResp { ok: true, dev_code: d.dev_code, delivery_failed: d.delivery_failed, error: d.error }))
}

#[derive(Deserialize)]
struct EmailPollBody { email: String, nonce: String }

/// The app waits on its "It's me" link: `{ code }` once it was tapped.
async fn email_poll(State(state): State<AppState>, Json(body): Json<EmailPollBody>) -> Json<serde_json::Value> {
    Json(match state.directory.poll_link(&body.email, &body.nonce) {
        Some(code) => serde_json::json!({ "ok": true, "code": code }),
        None => serde_json::json!({ "ok": false }),
    })
}

fn link_page(title: &str, text: &str, button: bool) -> axum::response::Html<String> {
    let form = if button {
        r#"<form method="post"><button type="submit">Да, это я · It's me</button></form>"#
    } else { "" };
    axum::response::Html(format!(r#"<!doctype html><html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Aquamarine</title><style>
body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#06070C;color:#eef1f7;font:16px/1.5 Segoe UI,Roboto,Helvetica,Arial,sans-serif}}
.c{{max-width:380px;margin:24px;padding:28px;border:1px solid #2b3346;border-radius:18px;background:#0C0F17;text-align:center}}
h1{{font-size:20px;margin:0 0 10px}}p{{color:#aab2c5;margin:0 0 18px}}
button{{border:0;border-radius:12px;padding:13px 24px;font:800 15px inherit;color:#06070C;background:linear-gradient(135deg,#00E5C7,#7B5CFF);cursor:pointer}}
</style></head><body><div class="c"><h1>{title}</h1><p>{text}</p>{form}</div></body></html>"#))
}

/// The "It's me" page: a button (so a mail scanner opening the link doesn't
/// confirm it by itself).
async fn email_link_page(State(state): State<AppState>, axum::extract::Path(token): axum::extract::Path<String>) -> axum::response::Html<String> {
    match state.directory.link_email(&token) {
        Some(e) => link_page("Вход в Aquamarine", &format!("Подтвердите, что это вы входите с адресом {e}. Код подставится в приложении сам."), true),
        None => link_page("Ссылка устарела", "Запросите новый код в приложении.", false),
    }
}

async fn email_link_confirm(State(state): State<AppState>, axum::extract::Path(token): axum::extract::Path<String>) -> axum::response::Html<String> {
    if state.directory.confirm_link(&token) {
        link_page("Готово ✓", "Вернитесь в приложение — код уже там.", false)
    } else {
        link_page("Ссылка устарела", "Запросите новый код в приложении.", false)
    }
}

#[derive(Deserialize)]
struct EmailVerifyBody { email: String, code: String }

#[derive(serde::Serialize)]
struct EmailVerifyResp { ok: bool, ticket: String }

async fn email_verify(
    State(state): State<AppState>,
    Json(body): Json<EmailVerifyBody>,
) -> Result<Json<EmailVerifyResp>, (StatusCode, String)> {
    match state.directory.verify_code(&body.email, &body.code) {
        Ok(ticket) => Ok(Json(EmailVerifyResp { ok: true, ticket })),
        Err(e @ directory::DirError::TooManyTries) => Err((StatusCode::TOO_MANY_REQUESTS, e.to_string())),
        Err(e) => Err((StatusCode::BAD_REQUEST, e.to_string())),
    }
}

/// Accounts one address may make a day: `AQUA_SIGNUPS_PER_IP` (default 3;
/// 0 — no limit). It was 1 for good: a family on one home Wi-Fi, or
/// everyone behind a mobile operator's shared address, got only one
/// account. Joining with an account from another relay of the network
/// isn't a new account and isn't counted.
fn signups_per_ip() -> u32 {
    std::env::var("AQUA_SIGNUPS_PER_IP").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(3)
}

/// The caller's address: the connection's, or — behind a proxy on this
/// machine (nginx, Caddy) — the one it passes on.
pub(crate) fn client_ip(conn: Option<&axum::extract::ConnectInfo<std::net::SocketAddr>>, headers: &axum::http::HeaderMap) -> Option<std::net::IpAddr> {
    let peer = conn.map(|c| c.0.ip())?;
    if peer.is_loopback() {
        let fwd = headers.get("x-real-ip").and_then(|v| v.to_str().ok()).map(str::to_string)
            .or_else(|| headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()).and_then(|v| v.split(',').next()).map(|v| v.trim().to_string()));
        if let Some(ip) = fwd.and_then(|v| v.parse().ok()) {
            return Some(ip);
        }
    }
    Some(peer)
}

/// The address as the sign-up table keeps it: a hash, and a whole /64 for
/// IPv6 (one home gets a whole block of them).
fn ip_key(ip: std::net::IpAddr) -> String {
    use sha2::{Digest, Sha256};
    let text = match ip {
        std::net::IpAddr::V4(v) => v.to_string(),
        std::net::IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => { let s = v.segments(); format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3]) }
        },
    };
    hex::encode(&Sha256::digest(format!("aqua-signup-ip\0{text}").as_bytes())[..16])
}

/// Refuse a new account from an address that already made its share;
/// Some(key) to note after the account is made. This machine itself
/// (the server app on the same computer) isn't limited.
fn signup_ip_check(state: &AppState, conn: Option<&axum::extract::ConnectInfo<std::net::SocketAddr>>, headers: &axum::http::HeaderMap) -> Result<Option<String>, (StatusCode, String)> {
    let limit = signups_per_ip();
    let Some(ip) = client_ip(conn, headers) else { return Ok(None) };
    if limit == 0 || ip.is_loopback() {
        return Ok(None);
    }
    let key = ip_key(ip);
    if state.directory.signups_from(&key) >= limit {
        return Err((StatusCode::TOO_MANY_REQUESTS, "too many accounts were registered from this network today — sign in to one of them, or try tomorrow".into()));
    }
    Ok(Some(key))
}

#[derive(Deserialize)]
struct RegisterBody {
    ticket: String,
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    about: String,
    #[serde(default)]
    phone: String,
}

async fn register_user(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    conn: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: axum::http::HeaderMap,
    Json(body): Json<RegisterBody>,
) -> Result<StatusCode, (StatusCode, String)> {
    let ip = signup_ip_check(&state, conn.as_ref(), &headers)?;
    state
        .directory
        .register(&body.username, &dh_pub, &body.ticket, &body.display_name, &body.about, &body.phone)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    if !body.password.is_empty() {
        state
            .directory
            .set_password(&body.username, &dh_pub, &body.password)
            .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    }
    if let Some(ip) = ip { state.directory.note_signup(&ip); }
    tracing::info!(user = %body.username, "registered via directory");
    journal::log(&body.username, "register", "");
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct SignupBody {
    username: String,
    /// The Argon2id-derived secret, never the password itself.
    password: String,
    #[serde(default)]
    display_name: String,
    /// Invitation code of an invite-only relay.
    #[serde(default)]
    invite: String,
    /// A confirmed Telegram sign-in (`tglogin`): the account is linked to it.
    #[serde(default)]
    tg_ticket: String,
}

/// `POST /v1/users/signup` `{username, password, display_name?, invite?}` —
/// sign-up without e-mail (1.2.0-1). The account belongs to the caller's
/// identity key; see [`directory::Directory::register_plain`].
async fn signup_user(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    conn: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: axum::http::HeaderMap,
    Json(body): Json<SignupBody>,
) -> Result<axum::response::Response, (StatusCode, String)> {
    use axum::response::IntoResponse;
    let tg = if body.tg_ticket.trim().is_empty() {
        None
    } else {
        Some(tglogin::take(&body.tg_ticket).ok_or((StatusCode::BAD_REQUEST, "the Telegram confirmation has expired — confirm again".to_string()))?)
    };
    // A pass from a relay of our network: the person already has an account
    // there, so they join with it — same @name and ID, nothing to choose
    // (1.2.0-5: "register once").
    let pass = if body.invite.trim().starts_with("aqpass:") { check_pass(&state, &body.invite) } else { None };
    if body.invite.trim().starts_with("aqpass:") && pass.is_none() {
        return Err((StatusCode::FORBIDDEN, "this pass is wrong, used or expired — make a new one on your server".into()));
    }
    let asked = body.username.trim().trim_start_matches('@').to_lowercase();
    let joined = pass.as_ref().filter(|p| asked.is_empty() || asked == p.user);
    let name = joined.map(|p| p.user.clone()).unwrap_or(asked);
    let invite_only = state.admin.read().map(|c| c.invite_only).unwrap_or(false);
    let pass_ok = pass.as_ref().is_some_and(|p| !invite_only || state.admin.read().is_ok_and(|c| c.permits_pass(&p.user, &p.host)));
    if !pass_ok
        && !state.admin.read().map(|c| c.permits_name(&name)).unwrap_or(true)
        && !state.admin.write().map(|mut c| c.redeem(&body.invite, &format!("@{name}"))).unwrap_or(false)
    {
        return Err((StatusCode::FORBIDDEN, "this relay is invite-only — ask the admin for an invitation".into()));
    }
    // A new account (not one joining from another relay): one per address.
    let ip = if joined.is_some() { None } else { signup_ip_check(&state, conn.as_ref(), &headers)? };
    let telegram = tg.as_ref().map(|(id, name)| (id.as_str(), name.as_str()));
    let res = match joined {
        Some(p) => state.directory.register_joined_tg(&name, &p.uid, &dh_pub, &body.password, &body.display_name, telegram),
        None => state.directory.register_plain_tg(&name, &dh_pub, &body.password, &body.display_name, telegram),
    };
    res.map_err(|e| (match e { directory::DirError::UsernameTaken => StatusCode::CONFLICT, _ => dir_err_status(&e) }, e.to_string()))?;
    if let Some(ip) = ip { state.directory.note_signup(&ip); }
    journal::log(&name, if joined.is_some() { "join" } else { "register" }, "");
    state.fed_kick.notify_waiters();
    if joined.is_some() {
        return Ok(Json(serde_json::json!({ "username": name, "joined": true })).into_response());
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

// ---------- Passes: "I have an account on relay X" (1.2.0-4) ------------------------
//
// A relay of a network signs a short-lived pass for one of its accounts; a
// solo relay that shares the name registry with that network (same secret)
// checks it and lets the person sign up if its rules say `*@X` or
// `@name@X`. `aqpass:` + base64url(JSON {u, i, h, x, n, k, s}) + "." + hex
// HMAC. v2 (1.21.0-25): `k` the home relay's node id, `s` its node key's
// signature over `aqpass-v2\n{u}\n{i}\n{h}\n{x}\n{n}` — the secret alone
// no longer makes a pass once keys are required. Older relays read only the
// HMAC and ignore `k` and `s`.

fn pass_message(u: &str, i: &str, h: &str, x: i64, n: &str) -> String {
    format!("aqpass-v2\n{u}\n{i}\n{h}\n{x}\n{n}")
}

const PASS_SECS: i64 = 10 * 60;

/// `host[:port]` of a relay address, lowercase ("https://A.b:7777/" → "a.b:7777").
pub fn host_of(url: &str) -> String {
    let u = url.trim().to_lowercase();
    let u = u.split_once("://").map(|(_, r)| r.to_string()).unwrap_or(u);
    u.split('/').next().unwrap_or("").to_string()
}

fn pass_mac(secret: &str, payload: &str) -> String {
    hex::encode(aqua_core::crypto::hmac_sha256(secret.as_bytes(), format!("aqpass|{payload}").as_bytes()))
}

/// `POST /v1/me/pass` → `{"pass", "expires", "home"}` — a pass for this
/// account, valid 10 minutes, once.
async fn pass_create(State(state): State<AppState>, Caller(dh): Caller) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    use base64::Engine;
    let me = caller_username(&state, &dh)?;
    let fed = fed::registry(&state).ok_or((StatusCode::CONFLICT, "this server isn't part of a network — a pass works only between servers of one network".into()))?;
    let home = if fed.cfg.public_url.is_empty() { public::url() } else { fed.cfg.public_url.clone() };
    let mut n = [0u8; 9];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut n);
    let exp = directory::now_secs() as i64 + PASS_SECS;
    let uid = state.directory.uid_of(&me).unwrap_or_default();
    let (h, n) = (host_of(&home), hex::encode(n));
    let (k, sig) = fed.sign_pass(&pass_message(&me, &uid, &h, exp, &n));
    let json = serde_json::json!({ "u": me, "i": uid, "h": h, "x": exp, "n": n, "k": k, "s": sig }).to_string();
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json);
    let pass = format!("aqpass:{payload}.{}", pass_mac(&fed.cfg.secret, &payload));
    journal::log(&me, "pass", "");
    Ok(Json(serde_json::json!({ "pass": pass, "expires": exp, "home": home })))
}

/// What a checked pass says.
struct PassInfo { user: String, uid: String, host: String }

/// A pass signed by our network's secret, not expired, not used before.
/// Using it uses it up.
fn check_pass(state: &AppState, pass: &str) -> Option<PassInfo> {
    use base64::Engine;
    let fed = fed::registry(state)?;
    let (payload, mac) = pass.trim().strip_prefix("aqpass:")?.split_once('.')?;
    let want = pass_mac(&fed.cfg.secret, payload);
    if !bool::from(subtle::ConstantTimeEq::ct_eq(want.as_bytes(), mac.as_bytes())) {
        return None;
    }
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    let now = directory::now_secs() as i64;
    let exp = v["x"].as_i64()?;
    if exp < now || exp > now + PASS_SECS + 60 {
        return None;
    }
    // A deleted account (A7) gets no new home through an old pass.
    if v["i"].as_str().is_some_and(|uid| !uid.is_empty() && state.directory.uid_deleted(uid)) {
        return None;
    }
    let (user, uid, host, nonce) = (v["u"].as_str()?, v["i"].as_str().unwrap_or(""), v["h"].as_str()?, v["n"].as_str()?);
    // v2: signed by the home relay's node key. Once keys are required here,
    // a pass without that (made with the secret alone) isn't taken.
    let msg = pass_message(user, uid, host, exp, nonce);
    match fed.pass_signed_by(v["k"].as_str().unwrap_or(""), v["s"].as_str().unwrap_or(""), &msg, host) {
        Some(false) => return None,
        None if fed.enforced() => return None,
        _ => {}
    }
    // Once: on disk with the signed requests (a restart used to forget it).
    if !fed.take_once("pass", &format!("pass:{nonce}"), exp * 1000) {
        return None;
    }
    Some(PassInfo { user: user.to_string(), uid: uid.to_string(), host: host.to_string() })
}

#[derive(Deserialize)]
struct TgLinkBody {
    ticket: String,
    #[serde(default)]
    telegram_login: Option<bool>,
}

/// `POST /v1/me/tg {ticket}` — link the Telegram account a `tglogin` ticket confirmed.
async fn tg_link(State(state): State<AppState>, Caller(dh): Caller, Json(b): Json<TgLinkBody>) -> Result<Json<directory::SecurityState>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    let (id, name) = tglogin::take(&b.ticket).ok_or((StatusCode::BAD_REQUEST, "the Telegram confirmation has expired — confirm again".into()))?;
    match b.telegram_login {
        Some(enabled) => state.directory.set_telegram_login(&me, &id, enabled),
        None => state.directory.tg_link(&me, &id, &name),
    }.map_err(|e| (dir_err_status(&e), e.to_string()))?;
    journal::log(&me, "tg-link", name);
    state.fed_kick.notify_waiters();
    Ok(Json(security_view(&state, &me)))
}

/// `DELETE /v1/me/tg` — unlink Telegram.
async fn tg_unlink(State(state): State<AppState>, Caller(dh): Caller) -> Result<Json<directory::SecurityState>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    state.directory.tg_unlink(&me).map_err(|e| (dir_err_status(&e), e.to_string()))?;
    journal::log(&me, "tg-unlink", "");
    state.fed_kick.notify_waiters();
    Ok(Json(security_view(&state, &me)))
}

#[derive(Deserialize)]
struct SigninBody {
    username: String,
    password: String,
    #[serde(default)]
    device_name: String,
    #[serde(default)]
    totp: String,
    #[serde(default)]
    recovery: String,
    /// A confirmed Telegram sign-in: a second factor for an account linked to it.
    #[serde(default)]
    tg_ticket: String,
    #[serde(default)]
    telegram_only: bool,
}

/// `POST /v1/users/signin` `{username, password, device_name?, totp?, recovery?}`
/// — add the caller's device to an account with two-step verification.
async fn signin_user(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    Json(body): Json<SigninBody>,
) -> Result<Json<LoginResp>, (StatusCode, String)> {
    // Pending keys may attempt only explicit recovery of their original account.
    // The directory validates membership scope, password and recovery proof atomically.
    if state.directory.support_blocks(&dh_pub) && (body.recovery.trim().is_empty() || body.telegram_only || !body.tg_ticket.trim().is_empty()) {
        return Err((StatusCode::FORBIDDEN,"trusted device approval required".into()));
    }
    let tg = if body.tg_ticket.trim().is_empty() {
        None
    } else {
        Some(tglogin::take(&body.tg_ticket).ok_or((StatusCode::BAD_REQUEST, "the Telegram confirmation has expired — confirm again".to_string()))?)
    };
    let id = tg.as_ref().map(|(id, _)| id.as_str());
    let username = if body.telegram_only {
        let id = id.ok_or((StatusCode::BAD_REQUEST, "Telegram confirmation is required".into()))?;
        state.directory.sign_in_telegram(&body.username, id, &dh_pub, &body.device_name, &body.totp)
    } else {
        state.directory.sign_in_plain_tg(&body.username, &body.password, &dh_pub, &body.device_name, &body.totp, &body.recovery, id)
    }.map_err(|e| (dir_err_status(&e), e.to_string()))?;
    journal::log(&username, "login", body.device_name.clone());
    state.fed_kick.notify_waiters();
    Ok(Json(LoginResp { username }))
}

#[derive(Deserialize)]
struct LoginBody {
    ticket: String,
    #[serde(default)]
    password: String,
    /// "Pixel 8", "vpst (Linux)"… shown in the account's device list.
    #[serde(default)]
    device_name: String,
    /// Two-step code or a backup code, when the account has them on.
    #[serde(default)]
    totp: String,
    /// The recovery key's check: opens "no new devices" and two-step codes.
    #[serde(default)]
    recovery: String,
}

#[derive(serde::Serialize)]
struct LoginResp { username: String }

/// Sign in on another device (email ticket + password): the caller's
/// identity key is ADDED to the account as one more device.
async fn login_user(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    Json(body): Json<LoginBody>,
) -> Result<Json<LoginResp>, (StatusCode, String)> {
    let username = state
        .directory
        .login_checked(&body.ticket, &body.password, &dh_pub, &body.device_name, &body.totp, &body.recovery)
        .map_err(|e| (dir_err_status(&e), e.to_string()))?;
    tracing::info!(user = %username, device = %directory::device_id(&dh_pub), "signed in on another device");
    journal::log(&username, "login", body.device_name.clone());
    Ok(Json(LoginResp { username }))
}

// ---------- Mini apps (Telegram WebApp) ------------------------------------------

#[derive(Deserialize)]
struct WebAppInitBody {
    bot: String,
    #[serde(default)]
    start_param: String,
}

/// `POST /v1/webapp/init` `{bot}` → `{init_data, signed}` for a mini app the
/// caller opens (signed with the bot's token, as Telegram does).
async fn webapp_init(
    State(state): State<AppState>,
    Caller(dh): Caller,
    Json(body): Json<WebAppInitBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    let bot = body.bot.trim().trim_start_matches('@').to_lowercase();
    if !state.directory.is_bot(&bot) {
        // A bot of another relay of the network: that relay signs (its key,
        // its query ids for answerWebAppQuery) — for me, vouched by the network.
        return fed::remote_webapp_init(&state, &bot, &me, &body.start_param).await
            .map(Json).ok_or((StatusCode::NOT_FOUND, "not a bot".into()));
    }
    let (init_data, signed) = tgapi::init_data(&state, &bot, &me, Some(body.start_param.as_str()));
    Ok(Json(serde_json::json!({ "init_data": init_data, "signed": signed })))
}

/// `GET /v1/webapp/menu/:bot` — the bot's menu button (`{"type":"web_app",…}` or default).
async fn webapp_menu(State(state): State<AppState>, Path(bot): Path<String>) -> Json<serde_json::Value> {
    let bot = bot.trim().trim_start_matches('@').to_lowercase();
    if !state.directory.is_bot(&bot) {
        if let Some(v) = fed::remote_bot(&state, &bot).await { return Json(v["menu"].clone()); }
    }
    Json(tgapi::menu_button(&state, &bot))
}

/// A bot's commands (setMyCommands) for the "/" hints in the app — public,
/// as in Telegram: `[{command, description}]`.
async fn webapp_commands(State(state): State<AppState>, Path(bot): Path<String>) -> Json<serde_json::Value> {
    let bot = bot.trim().trim_start_matches('@').to_lowercase();
    if !state.directory.is_bot(&bot) {
        if let Some(v) = fed::remote_bot(&state, &bot).await { return Json(v["commands"].clone()); }
    }
    Json(state.tg.commands.get(&bot).map(|c| c.clone()).unwrap_or(serde_json::json!([])))
}

// ---------- Sealed messages ------------------------------------------------------

#[derive(Deserialize)]
struct CapsuleBody {
    id: String,
    recipient: String,
    /// Hex of the 32-byte message key.
    key: String,
    /// "date" | "inactive"
    kind: String,
    #[serde(default)]
    open_at: i64,
    #[serde(default)]
    days: i64,
    #[serde(default)]
    grace_h: i64,
}

/// `PUT /v1/capsules` — store a sealed message's key with its condition.
async fn capsule_put(State(state): State<AppState>, Caller(dh): Caller, Json(b): Json<CapsuleBody>) -> Result<StatusCode, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    state.directory.capsule_put(&me, &b.id, &b.recipient, &b.key, &b.kind, b.open_at, b.days, b.grace_h)
        .map_err(|e| (dir_err_status(&e), e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /v1/capsules` — mine (without keys).
async fn capsules_mine(State(state): State<AppState>, Caller(dh): Caller) -> Result<Json<Vec<serde_json::Value>>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    Ok(Json(state.directory.capsules_of(&me)))
}

/// `POST /v1/capsules/:id/open` — the recipient asks; the key once the
/// condition (and the owner's chance to deny) has passed.
async fn capsule_open(State(state): State<AppState>, Caller(dh): Caller, Path(id): Path<String>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    let owner = {
        // Who owns it (to see whether they're online right now).
        state.directory.capsule_owner(&id)
    };
    let online = match owner {
        Some(o) => {
            let mut on = false;
            for addr in state.addresses_of(&o) {
                if let Some(u) = state.users.get(&addr).map(|u| u.value().clone()) {
                    if u.lock().await.tx.iter().any(|t| !t.is_closed()) { on = true; break; }
                }
            }
            on
        }
        None => false,
    };
    match state.directory.capsule_open(&id, &me, online).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))? {
        Ok(key) => Ok(Json(serde_json::json!({ "state": "open", "key": key }))),
        Err(v) => Ok(Json(v)),
    }
}

#[derive(Deserialize)]
struct CapsuleStop { #[serde(default)] forever: bool }

/// `POST /v1/capsules/:id/stop` `{forever}` — the owner denies the pending
/// request, or cancels the sealed message for good.
async fn capsule_stop(State(state): State<AppState>, Caller(dh): Caller, Path(id): Path<String>, Json(b): Json<CapsuleStop>) -> Result<StatusCode, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    match state.directory.capsule_stop(&me, &id, b.forever) {
        Ok(true) => Ok(StatusCode::NO_CONTENT),
        Ok(false) => Err((StatusCode::NOT_FOUND, "no such sealed message (or already opened)".into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

// ---------- Account recovery ------------------------------------------------------

#[derive(Deserialize)]
struct ResetBody {
    ticket: String,
    /// Recovery check derived from the 24-word key ("" if the account has none).
    #[serde(default)]
    recovery: String,
    /// The new password (as the client's auth secret).
    password: String,
}

/// `POST /v1/users/reset` — forgotten password: e-mail ticket + recovery key.
async fn reset_password(
    State(state): State<AppState>,
    Json(body): Json<ResetBody>,
) -> Result<Json<LoginResp>, (StatusCode, String)> {
    let username = state
        .directory
        .reset_password(&body.ticket, &body.recovery, &body.password)
        .map_err(|e| (match e { directory::DirError::BadRecovery => StatusCode::FORBIDDEN, _ => dir_err_status(&e) }, e.to_string()))?;
    Ok(Json(LoginResp { username }))
}

#[derive(Deserialize)]
struct RecoveryBody { check: String }

#[derive(serde::Serialize)]
struct RecoveryState { set: bool }

// ---------- Sign-in protection (two-step codes, no new devices) --------------------

/// Two-step verification is the user's own protection: no relay requires
/// it (1.2.0 did; 1.2.0-1 dropped that).
fn security_view(state: &AppState, me: &str) -> directory::SecurityState {
    state.directory.security_state(me)
}

/// `GET /v1/me/security` → `{lock, totp, backup_left, required}`.
async fn security_get(State(state): State<AppState>, Caller(dh): Caller) -> Result<Json<directory::SecurityState>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    Ok(Json(security_view(&state, &me)))
}

#[derive(Deserialize)]
struct LockBody { lock: bool, #[serde(default)] code: String }

/// `PUT /v1/me/security` `{lock, code?}` — sign-in on new devices off / on.
async fn security_put(State(state): State<AppState>, Caller(dh): Caller, Json(b): Json<LockBody>) -> Result<Json<directory::SecurityState>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    state.directory.set_device_lock(&me, b.lock, &b.code).map_err(|e| (dir_err_status(&e), e.to_string()))?;
    journal::log(&me, if b.lock { "devices-lock" } else { "devices-unlock" }, "");
    state.fed_kick.notify_waiters();
    Ok(Json(security_view(&state, &me)))
}

#[derive(Deserialize)]
struct CodeBody { #[serde(default)] code: String }

/// `POST /v1/me/2fa/setup` `{code?}` → `{secret, uri}` for the authenticator
/// app. With two-step codes already on, a current code moves them to a new
/// app (the old one works until the new one is confirmed).
async fn totp_setup(State(state): State<AppState>, Caller(dh): Caller, body: Option<Json<CodeBody>>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    let code = body.map(|b| b.0.code).unwrap_or_default();
    let secret = state.directory.totp_setup_with(&me, &code).map_err(|e| (dir_err_status(&e), e.to_string()))?;
    Ok(Json(serde_json::json!({ "secret": secret, "uri": totp::uri(&secret, &format!("@{me}"), "Aquamarine") })))
}

/// `POST /v1/me/2fa/enable` `{code}` → `{backup: [...]}` (shown once).
async fn totp_enable(State(state): State<AppState>, Caller(dh): Caller, Json(b): Json<CodeBody>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    let backup = state.directory.totp_enable(&me, &b.code).map_err(|e| (dir_err_status(&e), e.to_string()))?;
    journal::log(&me, "2fa-on", "");
    state.fed_kick.notify_waiters();
    Ok(Json(serde_json::json!({ "backup": backup })))
}

/// `POST /v1/me/2fa/disable` `{code}`.
async fn totp_disable(State(state): State<AppState>, Caller(dh): Caller, Json(b): Json<CodeBody>) -> Result<StatusCode, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    state.directory.totp_disable(&me, &b.code).map_err(|e| (dir_err_status(&e), e.to_string()))?;
    journal::log(&me, "2fa-off", "");
    state.fed_kick.notify_waiters();
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/me/2fa/backup` `{code}` → a new set of backup codes.
async fn totp_backup(State(state): State<AppState>, Caller(dh): Caller, Json(b): Json<CodeBody>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    let backup = state.directory.totp_new_backup(&me, &b.code).map_err(|e| (dir_err_status(&e), e.to_string()))?;
    state.fed_kick.notify_waiters();
    Ok(Json(serde_json::json!({ "backup": backup })))
}

/// `GET /v1/me/recovery` — does my account have a recovery key?
async fn recovery_get(State(state): State<AppState>, Caller(dh): Caller) -> Result<Json<RecoveryState>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    Ok(Json(RecoveryState { set: state.directory.has_recovery(&me) }))
}

/// `PUT /v1/me/recovery` `{check}` — register the recovery key's check.
async fn recovery_put(
    State(state): State<AppState>,
    Caller(dh): Caller,
    Json(body): Json<RecoveryBody>,
) -> Result<StatusCode, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    state.directory.set_recovery(&me, &dh, &body.check).map_err(|e| (dir_err_status(&e), e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- Devices ------------------------------------------------------------

#[derive(serde::Serialize)]
struct DeviceView {
    /// Where to send envelopes for this device.
    addr: String,
    id: String,
    primary: bool,
    name: String,
    added: i64,
    /// Connected to this relay right now.
    online: bool,
    /// Only in /v1/me/devices: the device asking.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    current: bool,
}

async fn device_views(state: &AppState, user: &str, me: Option<&[u8; 32]>) -> Option<Vec<DeviceView>> {
    let primary = state.directory.identity_for(user)?;
    let mut list = vec![(primary.to_vec(), String::new(), 0i64, true)];
    for d in state.directory.devices(user) {
        if let Ok(b) = hex::decode(&d.dh) {
            list.push((b, d.name, d.added, false));
        }
    }
    let mut out = Vec::new();
    for (dh, name, added, primary) in list {
        let id = directory::device_id(&dh);
        let addr = if primary { user.to_string() } else { format!("{user}~{id}") };
        let online = match state.users.get(&addr).map(|u| u.value().clone()) {
            Some(u) => u.lock().await.tx.iter().any(|t| !t.is_closed()),
            None => false,
        };
        let current = me.is_some_and(|m| m.as_slice() == dh.as_slice());
        out.push(DeviceView { addr, id, primary, name, added, online, current });
    }
    Some(out)
}

/// `GET /v1/devices/:user` — the devices to encrypt for (public, like bundles).
async fn get_devices(State(state): State<AppState>, Path(user): Path<UserId>) -> Result<Json<Vec<DeviceView>>, StatusCode> {
    let user = base_user(user.trim().trim_start_matches('@')).to_lowercase();
    device_views(&state, &user, None).await.map(Json).ok_or(StatusCode::NOT_FOUND)
}

/// `GET /v1/me/devices` — my devices, with the current one marked.
async fn my_devices(State(state): State<AppState>, Caller(dh): Caller) -> Result<Json<Vec<DeviceView>>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    device_views(&state, &me, Some(&dh)).await.map(Json).ok_or((StatusCode::NOT_FOUND, "no such account".into()))
}

/// `GET /v1/me` — the caller's account: `{username, uid}`. The @name can
/// change without the app (another relay's older account took it when the
/// relays joined), the ID never does.
async fn whoami(State(state): State<AppState>, Caller(dh): Caller) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    let uid = state.directory.uid_of(&me).unwrap_or_default();
    Ok(Json(serde_json::json!({ "username": me, "uid": uid, "need_2fa": false, "has_2fa": state.directory.has_2fa(&me) })))
}


/// `GET /v1/users/by-id/:uid` — the @username an account ID has now.
async fn user_by_id(State(state): State<AppState>, Path(uid): Path<String>) -> Result<Json<serde_json::Value>, StatusCode> {
    let name = state.directory.username_by_uid(&uid).ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(serde_json::json!({ "username": name, "uid": uid })))
}

#[derive(Deserialize)]
struct UsernameBody { username: String }

/// `POST /v1/me/username` `{username}` — change the account's @username
/// (primary device). Bundles, queues and live connections move to the new
/// name; the old one forwards to it for a while (directory::RENAME_KEEP_SECS).
async fn change_username(
    State(state): State<AppState>,
    Caller(dh): Caller,
    Json(body): Json<UsernameBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let old = caller_username(&state, &dh)?;
    let new = state.directory.rename_user(&old, &dh, &body.username).map_err(|e| {
        let st = if matches!(e, directory::DirError::UsernameTaken) { StatusCode::CONFLICT } else { dir_err_status(&e) };
        (st, e.to_string())
    })?;
    if new != old {
        move_live(&state, &old, &new);
        tracing::info!(%old, %new, "@username changed");
        state.fed_kick.notify_waiters();
    }
    Ok(Json(serde_json::json!({ "ok": true, "username": new })))
}

#[derive(Deserialize)]
struct RenameBody { name: String }

/// `POST /v1/me/devices/:id` `{name}` — rename an extra device.
async fn rename_device(
    State(state): State<AppState>,
    Caller(dh): Caller,
    Path(id): Path<String>,
    Json(body): Json<RenameBody>,
) -> Result<StatusCode, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    match state.directory.rename_device(&me, &id, &body.name) {
        Ok(true) => Ok(StatusCode::NO_CONTENT),
        Ok(false) => Err((StatusCode::NOT_FOUND, "no such device".into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

/// `DELETE /v1/me/devices/:id` — sign a device out. Signing out the primary
/// device from another one makes the caller the primary device.
async fn remove_device(
    State(state): State<AppState>,
    Caller(dh): Caller,
    Path(id): Path<String>,
) -> Result<StatusCode, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    if directory::device_id(&dh) == id {
        return Err((StatusCode::BAD_REQUEST, "use another device to sign this one out".into()));
    }
    let was_primary = state.directory.identity_for(&me).is_some_and(|p| directory::device_id(&p) == id);
    match state.directory.remove_device(&me, &id, Some(&dh)) {
        Ok(true) => {
            // A device signed out isn't woken any more (push.rs).
            push::drop_stale(&state.directory, &me);
            // Drop the device's live connections and queued envelopes.
            let addr = if was_primary { me.clone() } else { format!("{me}~{id}") };
            if let Some(u) = state.users.get(&addr).map(|u| u.value().clone()) {
                let mut u = u.lock().await;
                u.tx.clear();
                u.inbox.clear();
                u.identity = None;
                u.signed_prekey = None;
                u.opks.clear();
            }
            state.directory.prekeys_delete(&addr);
            tracing::info!(user = %me, device = %id, was_primary, "device signed out");
            Ok(StatusCode::NO_CONTENT)
        }
        Ok(false) => Err((StatusCode::NOT_FOUND, "no such device".into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

// ---------- Admin: federation ----------------------------------------------

async fn admin_get_fed(State(state): State<AppState>, headers: axum::http::HeaderMap) -> Result<Json<serde_json::Value>, StatusCode> {
    admin_authed(&state, &headers)?;
    let c = fed::FedConfig::load();
    Ok(Json(serde_json::json!({
        "mode": c.effective_mode(),
        "smtp": state.directory.has_smtp(),
        "active": fed::current(&state).is_some(),
        "has_secret": !c.secret.is_empty(),
        "registry": c.registry(),
        "solo_peers": c.solo_peers.len(),
        "peers": c.peers,
        "public_url": c.public_url,
        "detected_url": crate::public::url(),
        // Node keys (AQUA-SEC-009): ours, the peers' we know, revoked ids,
        // and whether secret-only requests are refused already.
        "node_id": fed::registry(&state).map(|f| f.node_id()),
        "pins": c.pins.iter().map(|p| serde_json::json!({ "url": p.url, "id": p.id })).collect::<Vec<_>>(),
        "revoked": c.revoked,
        // REV2-004: relays that said hello without being admitted.
        "pending_nodes": c.pending_nodes.iter().map(|p| serde_json::json!({ "url": p.url, "id": p.id })).collect::<Vec<_>>(),
        "strict": fed::registry(&state).is_some_and(|f| f.enforced()),
        "auth": fed::registry(&state).map(|f| fed::auth_status(&f)),
    })))
}

/// `GET /v1/me/seal` → `{msg}`: what a device of the account signs to seal
/// its security fields (directory.rs `Seal`).
async fn seal_get(State(state): State<AppState>, Caller(dh): Caller) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    let msg = state.directory.seal_message_of(&me).ok_or((StatusCode::NOT_FOUND, "no account".into()))?;
    Ok(Json(serde_json::json!({ "msg": msg })))
}

#[derive(Deserialize)]
struct SealPut { sig: String }

/// `PUT /v1/me/seal {sig}` — this device seals the account as it is now.
async fn seal_put(State(state): State<AppState>, Caller(dh): Caller, Json(b): Json<SealPut>) -> Result<StatusCode, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    let sign = state.directory.identity_sign(&dh).ok_or((StatusCode::FORBIDDEN, "sign in again".into()))?;
    state.directory.set_seal(&me, &dh, &sign, &b.sig).map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ChangePassword { current: String, verifier: String, signature: String }

/// POST /v1/me/password changes the login verifier on a registered device.
async fn password_change(State(state): State<AppState>, Caller(dh): Caller, Json(body): Json<ChangePassword>)
    -> Result<StatusCode, (StatusCode, String)> {
    let user = caller_username(&state, &dh)?;
    let sign = state.directory.identity_sign(&dh).ok_or((StatusCode::FORBIDDEN, "sign in again".into()))?;
    let dir = state.directory.clone();
    let user_for_change = user.clone();
    tokio::task::spawn_blocking(move || dir.change_password(&user_for_change, &dh, &sign, &body.current, &body.verifier, &body.signature))
        .await.map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "password change failed".into()))?
        .map_err(|e| {
            let status = match e {
                directory::DirError::BadNameLogin => StatusCode::FORBIDDEN,
                directory::DirError::Conflict => StatusCode::CONFLICT,
                _ => dir_err_status(&e),
            };
            (status, e.to_string())
        })?;
    state.fed_kick.notify_waiters();
    journal::log(&user, "password-changed", "");
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/admin/fed/rotate` — a new node key, announced to the peers
/// signed by the old one.
async fn admin_fed_rotate(State(state): State<AppState>, headers: axum::http::HeaderMap) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|s| (s, String::new()))?;
    let id = fed::rotate_key(&state).await.ok_or((StatusCode::CONFLICT, "not in a network".to_string()))?;
    journal::log("admin", "fed-rotate", &id);
    Ok(Json(serde_json::json!({ "node_id": id })))
}

#[derive(Deserialize)]
struct FedAuth {
    action: String,
    #[serde(default)]
    days: u64,
    #[serde(default)]
    legacy_days: u64,
    #[serde(default)]
    confirm: bool,
}

/// `POST /v1/admin/fed/auth {action: enforce | postpone {days} | legacy
/// {legacy_days ≤ 7, confirm: true} | legacy_end}` — the key requirement of
/// the network (fed.rs `set_auth`). Every change goes to the journal.
async fn admin_fed_auth(State(state): State<AppState>, headers: axum::http::HeaderMap, Json(b): Json<FedAuth>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|s| (s, String::new()))?;
    let days = if b.action == "legacy" { b.legacy_days.max(b.days) } else { b.days };
    let st = fed::set_auth(&state, &b.action, days, b.confirm).map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    let note = if days > 0 { format!("{} {days}d", b.action) } else { b.action.clone() };
    journal::log("admin", "fed-auth", note.clone());
    tracing::warn!(change = %note, "federation: the admin changed the node key requirement");
    Ok(Json(st))
}

#[derive(Deserialize)]
struct PushSet { kind: String, endpoint: String }

/// `POST /v1/me/push {kind: "unifiedpush" | "gateway", endpoint}` — where
/// this device can be woken while it isn't connected (push.rs). Optional:
/// without it the device gets its messages when it connects, as always.
async fn push_set(State(state): State<AppState>, Caller(dh): Caller, Json(b): Json<PushSet>) -> Result<impl IntoResponse, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    let endpoint = b.endpoint.trim().to_string();
    match b.kind.as_str() {
        "unifiedpush" if push::endpoint_ok(&endpoint) => {}
        "unifiedpush" => return Err((StatusCode::BAD_REQUEST, "a UnifiedPush endpoint is an https address of a public host".into())),
        "gateway" if push::gateway_url().is_none() => return Err((StatusCode::CONFLICT, "this server has no push gateway".into())),
        "gateway" if endpoint.is_empty() || endpoint.len() > 4096 || !endpoint.bytes().all(|c| c.is_ascii_graphic()) => return Err((StatusCode::BAD_REQUEST, "bad token".into())),
        "gateway" => {}
        _ => return Err((StatusCode::BAD_REQUEST, "kind: unifiedpush or gateway".into())),
    }
    state.directory.push_register(&me, &hex::encode(dh), &b.kind, &endpoint).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((StatusCode::NO_CONTENT, [("x-aqua-push-preview", "1")]))
}

/// Read pending encrypted messages for this device without acknowledging them.
async fn push_inbox(
    State(state): State<AppState>,
    Caller(dh): Caller,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let user = caller_username(&state, &dh)?;
    let address = match state.directory.device_role(&user, &dh) {
        Some(true) => user,
        Some(false) => format!("{user}~{}", directory::device_id(&dh)),
        None => return Err((StatusCode::FORBIDDEN, "device is no longer registered".into())),
    };
    let queued = tokio::task::spawn_blocking(move || state.directory.inbox_recent(&address))
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or((StatusCode::INTERNAL_SERVER_ERROR, "could not read inbox".into()))?;
    let messages: Vec<RelayMessage> = queued.iter()
        .filter_map(|bytes| serde_json::from_slice(bytes).ok())
        .filter(|message: &RelayMessage| matches!(message.kind, PayloadKind::Initial | PayloadKind::Envelope))
        .collect();
    Ok(([(axum::http::header::CACHE_CONTROL, "no-store")], Json(messages)))
}

/// `DELETE /v1/me/push` — stop waking this device.
async fn push_unset(State(state): State<AppState>, Caller(dh): Caller) -> Result<StatusCode, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    state.directory.push_unregister(&me, &hex::encode(dh));
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct FedResync {
    #[serde(default)]
    peer: Option<String>,
    #[serde(default)]
    stream: Option<String>,
}

/// `POST /v1/admin/fed/resync {peer?, stream?}` — read a peer's streams (or
/// every peer's) from the start again, e.g. after restoring the database.
async fn admin_fed_resync(State(state): State<AppState>, headers: axum::http::HeaderMap, Json(b): Json<FedResync>) -> Result<StatusCode, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|s| (s, String::new()))?;
    let stream = b.stream.filter(|s| !s.is_empty());
    if stream.as_deref().is_some_and(|s| !matches!(s, "users" | "backups" | "hist" | "names" | "tombs")) {
        return Err((StatusCode::BAD_REQUEST, "stream: users, backups, hist, names or tombs".into()));
    }
    let peer = b.peer.map(|p| p.trim().trim_end_matches('/').to_string()).filter(|p| !p.is_empty());
    fed::resync(&state, peer.as_deref(), stream.as_deref());
    journal::log("admin", "fed-resync", format!("{} {}", peer.as_deref().unwrap_or("*"), stream.as_deref().unwrap_or("*")));
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct FedRevoke { id: String }

/// `POST /v1/admin/fed/admit {id}` — let a waiting relay into the network.
async fn admin_fed_admit(State(state): State<AppState>, headers: axum::http::HeaderMap, Json(b): Json<FedRevoke>) -> Result<StatusCode, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|s| (s, String::new()))?;
    let id = b.id.trim().to_lowercase();
    if !fed::admit(&state, &id) {
        return Err((StatusCode::NOT_FOUND, "no relay with this id is waiting".into()));
    }
    journal::log("admin", "fed-admit", &id);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/admin/fed/revoke {id}` — never accept this relay's node key again.
async fn admin_fed_revoke(State(state): State<AppState>, headers: axum::http::HeaderMap, Json(b): Json<FedRevoke>) -> Result<StatusCode, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|s| (s, String::new()))?;
    let id = b.id.trim().to_lowercase();
    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err((StatusCode::BAD_REQUEST, "a node id is 32 hex digits".into()));
    }
    if !fed::revoke(&state, &id) {
        return Err((StatusCode::CONFLICT, "not in a network".into()));
    }
    journal::log("admin", "fed-revoke", &id);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct FedUpdate {
    #[serde(default)]
    secret: Option<String>,
    #[serde(default)]
    peers: Vec<String>,
    #[serde(default)]
    public_url: String,
    /// "solo" / "network"; None = leave as it is.
    #[serde(default)]
    mode: Option<String>,
}

async fn admin_set_fed(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(u): Json<FedUpdate>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|c| (c, String::new()))?;
    let secret = u.secret.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if secret.as_ref().is_some_and(|s| s.len() < 16) {
        return Err((StatusCode::BAD_REQUEST, "the shared secret must be at least 16 characters".into()));
    }
    // Under the federation lock (fed::admin_update): a key pinned meanwhile
    // isn't written over by a copy read from disk before it.
    let next = fed::admin_update(&state, |c| {
        if let Some(sec) = secret { c.secret = sec; }
        c.peers = u.peers.into_iter().map(|p| p.trim().trim_end_matches('/').to_string()).filter(|p| p.starts_with("http") || p.starts_with("tunnel:")).collect();
        c.public_url = u.public_url.trim().trim_end_matches('/').to_string();
        if let Some(m) = u.mode.filter(|m| m == "solo" || m == "network") {
            // Into a network: a secret is needed to sign with — make one.
            if m == "network" && c.secret.len() < 16 {
                let mut b = [0u8; 24];
                rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
                c.secret = hex::encode(b);
            }
            c.mode = m;
        }
    }).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let active = next.is_some();
    if let Some(f) = next {
        let st = state.clone();
        tokio::spawn(async move { let new = f.hello_all().await; fed::absorb_vouches(&st); let _ = fed::add_peers(&st, &new); st.fed_kick.notify_one(); });
    }
    Ok(Json(serde_json::json!({ "active": active, "mode": fed::FedConfig::load().effective_mode() })))
}

/// The invitation into this relay's network (it holds the secret: only
/// for the admin, to hand to another relay's admin).
async fn admin_fed_invite(State(state): State<AppState>, headers: axum::http::HeaderMap) -> Result<Json<serde_json::Value>, StatusCode> {
    admin_authed(&state, &headers)?;
    // REV2-004: each invitation carries a one-time admission token, so the
    // relay that joins with it is admitted even when every peer has a key.
    let token = fed::new_admit_token(&state);
    let c = fed::FedConfig::load();
    Ok(Json(serde_json::json!({ "invite": fed::invite_with(&c, token.as_deref()) })))
}

/// `GET /v1/admin/invites` — invitation codes of this invite-only relay.
async fn admin_invites(State(state): State<AppState>, headers: axum::http::HeaderMap) -> Result<Json<Vec<Invite>>, StatusCode> {
    admin_authed(&state, &headers)?;
    Ok(Json(state.admin.read().map(|c| c.invites.clone()).unwrap_or_default()))
}

#[derive(Deserialize)]
struct NewInvite {
    #[serde(default = "one")]
    uses: u32,
    #[serde(default)]
    days: u32,
    #[serde(default)]
    note: String,
}
fn one() -> u32 { 1 }

/// `POST /v1/admin/invites` `{uses, days, note}` — a new code; the panel
/// shows it as a QR (`aqua:join?s=<this relay>&c=<code>`).
async fn admin_invite_new(State(state): State<AppState>, headers: axum::http::HeaderMap, Json(b): Json<NewInvite>) -> Result<Json<Invite>, StatusCode> {
    admin_authed(&state, &headers)?;
    let mut raw = [0u8; 9];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut raw);
    let inv = Invite {
        code: hex::encode(raw),
        uses: b.uses.clamp(1, 1000),
        expires: if b.days == 0 { 0 } else { directory::now_secs() as i64 + b.days.min(365) as i64 * 86400 },
        note: b.note.trim().chars().take(60).collect(),
    };
    let mut c = state.admin.write().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    c.invites.push(inv.clone());
    c.save();
    Ok(Json(inv))
}

async fn admin_invite_del(State(state): State<AppState>, headers: axum::http::HeaderMap, Path(code): Path<String>) -> Result<StatusCode, StatusCode> {
    admin_authed(&state, &headers)?;
    let mut c = state.admin.write().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    c.invites.retain(|i| i.code != code);
    c.save();
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct JoinBody {
    invite: String,
    /// Stay solo: share only the name registry with that network (1.2.0-4).
    #[serde(default)]
    names_only: bool,
}

/// Join the network an invitation is from: take its secret, add its relay,
/// say hello (it adds us; we learn the rest of the network).
async fn admin_fed_join(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(b): Json<JoinBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|c| (c, String::new()))?;
    let (url, secret) = fed::parse_invite(&b.invite).ok_or((StatusCode::BAD_REQUEST, "that's not an invitation (aquafed:…)".into()))?;
    let next = fed::admin_update(&state, |c| {
        c.secret = secret;
        c.join_token = fed::invite_token(&b.invite).unwrap_or_default();
        c.mode = if b.names_only { "solo".into() } else { "network".into() };
        if !c.peers.contains(&url) { c.peers.push(url.clone()); }
    }).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let Some(f) = next else { return Err((StatusCode::BAD_REQUEST, "could not start federation".into())) };
    if !f.same_network(&url).await {
        return Err((StatusCode::BAD_GATEWAY, format!("{url} doesn't answer or doesn't accept this secret")));
    }
    let new = if b.names_only { fed::names_hello(&f).await } else { f.hello_all().await };
    fed::absorb_vouches(&state);
    fed::add_peers(&state, &new);
    state.fed_kick.notify_one();
    Ok(Json(serde_json::json!({ "ok": true, "peers": fed::FedConfig::load().peers })))
}

/// Every relay this one can see: its peers (with how they're doing), relays
/// on the local network, the public list, and whom the peers know.
async fn admin_servers(State(state): State<AppState>, headers: axum::http::HeaderMap) -> Result<Json<serde_json::Value>, StatusCode> {
    admin_authed(&state, &headers)?;
    let cfg = fed::FedConfig::load();
    let me = if cfg.public_url.is_empty() { crate::public::url() } else { cfg.public_url.clone() };
    let port: u16 = std::env::var("AQUA_LISTEN").ok().and_then(|l| l.rsplit(':').next().and_then(|p| p.parse().ok())).unwrap_or(7777);
    let mut urls: Vec<(String, &'static str)> = cfg.peers.iter().map(|p| (p.clone(), "peer")).collect();
    for u in discovery::lan_relays(port).await { urls.push((u, "lan")); }
    for u in discovery::public_list().await { urls.push((u, "public")); }
    let mut seen = std::collections::HashSet::new();
    let lan_self = lan_ip().map(|ip| format!("http://{ip}:{port}"));
    urls.retain(|(u, _)| {
        let u = u.trim_end_matches('/').to_string();
        u != me && Some(&u) != lan_self.as_ref() && !u.contains("127.0.0.1") && seen.insert(u)
    });
    let fed_now = fed::current(&state);
    let checks = urls.into_iter().take(40).map(|(u, from)| {
        let f = fed_now.clone();
        let is_peer = cfg.peers.iter().any(|p| p == u.trim_end_matches('/'));
        async move {
            // A peer behind a router, linked back to us (fedtunnel.rs): it
            // can't be probed directly, but it's here.
            if u.starts_with("tunnel:") || (fed::tunnel_preferred(&u) && fedtunnel::active(&u)) {
                let label = fedtunnel::list().into_iter().find(|(id, _)| id == &u).map(|(_, l)| l).unwrap_or_default();
                let up = fedtunnel::active(&u);
                return serde_json::json!({ "url": u, "label": label, "found": from, "peer": is_peer, "ok": up, "ms": serde_json::Value::Null,
                    "via": "tunnel", "users": serde_json::Value::Null, "online": serde_json::Value::Null, "same_network": up });
            }
            let (ok, ms, users, online) = discovery::probe(&u).await;
            let same = match (&f, ok) { (Some(f), true) => f.same_network(&u).await, _ => false };
            serde_json::json!({ "url": u, "found": from, "peer": is_peer, "ok": ok, "ms": ms, "users": users, "online": online, "same_network": same })
        }
    });
    let list = futures_util::future::join_all(checks).await;
    Ok(Json(serde_json::json!({ "self": me, "mode": cfg.effective_mode(), "servers": list })))
}

// ---------- Encrypted account backups --------------------------------------
//
// The blob is sealed on the device (aqua-client-core::backup); the server
// stores bytes it can't read. Upload / meta / delete need the account's
// identity token; a NEW device fetches with an e-mail ticket + password
// before it has the identity (which is inside the backup).

pub const BACKUP_LIMIT: usize = 64 * 1024 * 1024;

fn caller_username(state: &AppState, dh: &[u8; 32]) -> Result<String, (StatusCode, String)> {
    state.directory.username_for_identity(dh).ok_or((StatusCode::FORBIDDEN, "register a username first".into()))
}

async fn rtc2_ice(State(state): State<AppState>, Caller(dh): Caller) -> Result<([(axum::http::HeaderName, &'static str); 1], Json<serde_json::Value>), (StatusCode, String)> {
    let _member = caller_username(&state, &dh)?;
    Ok(([(axum::http::header::CACHE_CONTROL, "no-store")], turnsrv::rtc2_credentials()))
}

async fn backup_put(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    body: Bytes,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let user = caller_username(&state, &dh_pub)?;
    if body.len() > BACKUP_LIMIT {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "backup is too large".into()));
    }

    if !body.starts_with(b"AQBK1") {
        return Err((StatusCode::BAD_REQUEST, "not an encrypted backup".into()));
    }
    // Without two-step verification an account can't be moved or
    // recovered, so a copy on the relay would be of no use to anyone.
    if !state.directory.has_2fa(&user) {
        return Err((StatusCode::FORBIDDEN, "turn on two-step verification to keep a copy on the server".into()));
    }
    // The level's share (quota.rs); 0 — no copy on this server at this level.
    let lim = quota::quotas(&state).of(quota::tier_of_user(&state, &user).await);
    if body.len() as u64 > lim.backup {
        return Err((StatusCode::INSUFFICIENT_STORAGE, format!("quota: backup {}", lim.backup)));
    }
    state.directory.put_backup(&user, &body).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let (size, at) = state.directory.backup_meta(&user).unwrap_or((0, 0));
    Ok(Json(serde_json::json!({ "size": size, "updated_at": at })))
}

// ---------- Encrypted history shared by an account's devices ----------------
//
// The client (history_sync.rs) keeps its chats here, encrypted with a key
// only the account's devices have; keys are opaque hashes. A new device
// downloads everything at once, the others ask "what changed since N".

/// One record (a page of a chat, a chat's card, the groups) at most.
pub const HIST_RECORD_LIMIT: usize = 8 * 1024 * 1024;

fn hist_key_ok(k: &str) -> bool {
    (1..=64).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

#[derive(Deserialize)]
struct HistSince { #[serde(default)] since: i64 }

/// `GET /v1/me/quota` — this account's level, its limits and what it uses.
async fn me_quota(State(state): State<AppState>, Caller(dh): Caller) -> Json<serde_json::Value> {
    let (key, tier) = quota::caller(&state, &dh).await;
    let q = quota::quotas(&state);
    let lim = q.of(tier);
    let guest = key == quota::GUESTS;
    let over = quota::over_since(&key);
    Json(serde_json::json!({
        "resumable_uploads": true,
        "tier": tier,
        "limits": lim,
        "files_limit": quota::files_limit(&q, &key, tier),
        "shared": guest,
        "used": {
            "files": quota::used(&state, &key),
            "hist": if guest { 0 } else { state.directory.hist_total(&key) },
            "backup": if guest { 0 } else { state.directory.backup_meta(&key).map(|b| b.0).unwrap_or(0) },
            "bots": state.directory.list_bots_for_owner(&state.directory.bot_account_identity(&dh)).len(),
        },
        "over_since": over,
        "free_at": over.map(|s| s + quota::GRACE),
    }))
}

/// `GET /v1/admin/quotas` — the limits in force (defaults if never set).
async fn admin_get_quotas(State(state): State<AppState>, headers: axum::http::HeaderMap) -> Result<Json<quota::Quotas>, StatusCode> {
    admin_authed(&state, &headers)?;
    Ok(Json(quota::quotas(&state)))
}

/// `POST /v1/admin/quotas` — new limits; everyone is checked against them at once.
async fn admin_set_quotas(State(state): State<AppState>, headers: axum::http::HeaderMap, Json(q): Json<quota::Quotas>) -> Result<Json<quota::Quotas>, StatusCode> {
    admin_authed(&state, &headers)?;
    let q = q.clean();
    if let Ok(mut c) = state.admin.write() {
        c.quotas = Some(q.clone());
        c.save();
    }
    let st = state.clone();
    tokio::spawn(async move { quota::reconcile(&st).await; });
    Ok(Json(q))
}

/// `GET /v1/me/hist?since=N` — `[{"k", "seq", "size"}]`, oldest first, ≤ 2000.
async fn hist_list(State(state): State<AppState>, Caller(dh): Caller, Query(q): Query<HistSince>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let user = caller_username(&state, &dh)?;
    let rows = state.directory.hist_list(&user, q.since, 2000);
    Ok(Json(serde_json::json!(rows.into_iter().map(|(k, seq, size)| serde_json::json!({ "k": k, "seq": seq, "size": size })).collect::<Vec<_>>())))
}

/// `GET /v1/me/hist/:k` — the encrypted record.
async fn hist_get(State(state): State<AppState>, Caller(dh): Caller, Path(k): Path<String>) -> Result<Vec<u8>, (StatusCode, String)> {
    let user = caller_username(&state, &dh)?;
    if !hist_key_ok(&k) { return Err((StatusCode::BAD_REQUEST, "bad key".into())); }
    state.directory.hist_get(&user, &k).ok_or((StatusCode::NOT_FOUND, String::new()))
}

/// `PUT /v1/me/hist/:k` — store a record → `{"seq"}`. The key `kid` (the id
/// of the account's history key) is written once: another value → 409.
async fn hist_put(State(state): State<AppState>, Caller(dh): Caller, Path(k): Path<String>, body: Bytes) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let user = caller_username(&state, &dh)?;
    if !hist_key_ok(&k) { return Err((StatusCode::BAD_REQUEST, "bad key".into())); }
    if body.is_empty() || body.len() > HIST_RECORD_LIMIT { return Err((StatusCode::PAYLOAD_TOO_LARGE, "record too large".into())); }
    let limit = quota::quotas(&state).of(quota::tier_of_user(&state, &user).await).hist;
    let seq = state.directory.hist_put(&user, &k, &body, k == "kid", limit as i64).map_err(|e| match e {
        directory::DirError::Conflict => (StatusCode::CONFLICT, e.to_string()),
        directory::DirError::TooLarge => (StatusCode::INSUFFICIENT_STORAGE, format!("quota: hist {limit}")),
        _ => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    })?;
    state.fed_kick.notify_waiters();
    Ok(Json(serde_json::json!({ "seq": seq })))
}

/// `PUT /v1/me/devlist` — publish the account's signed device list.
async fn devlist_put(State(state): State<AppState>, Caller(dh): Caller, body: String) -> Result<StatusCode, (StatusCode, String)> {
    let me = caller_username(&state, &dh)?;
    if body.len() > 32 * 1024 {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "device list too large".into()));
    }
    state.directory.put_devlist(&me, &body).map_err(|e| (match e {
        directory::DirError::Conflict => StatusCode::CONFLICT,
        directory::DirError::NotOwner => StatusCode::FORBIDDEN,
        _ => StatusCode::BAD_REQUEST,
    }, e.to_string()))?;
    state.fed_kick.notify_waiters();
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /v1/devlist/:user` — the signed device list (JSON) or 404.
async fn devlist_get(State(state): State<AppState>, Path(user): Path<String>) -> Result<axum::response::Response, StatusCode> {
    use axum::response::IntoResponse;
    let user = user.trim().trim_start_matches('@').to_lowercase();
    let user = if state.directory.user_exists(&user) { user } else { state.directory.renamed_to(&user).unwrap_or(user) };
    let json = state.directory.devlist(&user).ok_or(StatusCode::NOT_FOUND)?;
    Ok(([(header::CONTENT_TYPE, "application/json")], json).into_response())
}

/// `GET /v1/me/backup` — the account's backup, for a device of the account
/// (one just signed in with `/v1/users/signin`).
async fn backup_mine(State(state): State<AppState>, Caller(dh_pub): Caller) -> Result<axum::response::Response, (StatusCode, String)> {
    use axum::response::IntoResponse;
    let user = caller_username(&state, &dh_pub)?;
    match state.directory.get_backup(&user) {
        Some(data) => Ok(([(axum::http::header::CONTENT_TYPE, "application/octet-stream")], data).into_response()),
        None => Err((StatusCode::NOT_FOUND, "no backup for this account".into())),
    }
}

async fn backup_meta(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let user = caller_username(&state, &dh_pub)?;
    Ok(Json(match state.directory.backup_meta(&user) {
        Some((size, at)) => serde_json::json!({ "exists": true, "size": size, "updated_at": at }),
        None => serde_json::json!({ "exists": false }),
    }))
}

async fn backup_delete(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
) -> Result<StatusCode, (StatusCode, String)> {
    let user = caller_username(&state, &dh_pub)?;
    state.directory.delete_backup(&user).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct BackupFetchBody {
    ticket: String,
    password: String,
    #[serde(default)]
    totp: String,
    #[serde(default)]
    recovery: String,
}

/// New device: e-mail ticket + password → the encrypted backup (the ticket
/// stays valid for the sign-in that follows).
async fn backup_fetch(
    State(state): State<AppState>,
    Json(b): Json<BackupFetchBody>,
) -> Result<axum::response::Response, (StatusCode, String)> {
    use axum::response::IntoResponse;
    let (user, _) = state.directory.check_login(&b.ticket, &b.password).map_err(|e| (dir_err_status(&e), e.to_string()))?;
    if state.directory.support_protected_user(&user).map_err(|e| (dir_err_status(&e), e.to_string()))? { return Err((StatusCode::FORBIDDEN,"Use the authenticated device backup route after approval".into())); }
    // The backup holds the account's keys: the same protection as signing in.
    state.directory.sign_in_gate(&b.ticket, &user, None, &b.totp, &b.recovery).map_err(|e| (dir_err_status(&e), e.to_string()))?;
    match state.directory.get_backup(&user) {
        Some(data) => Ok(([(axum::http::header::CONTENT_TYPE, "application/octet-stream")], data).into_response()),
        None => Err((StatusCode::NOT_FOUND, "no backup for this account".into())),
    }
}

#[derive(Deserialize)]
struct PasswordBody { password: String }

async fn set_password(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    Path(user): Path<UserId>,
    Json(body): Json<PasswordBody>,
) -> Result<StatusCode, (StatusCode, String)> {
    state
        .directory
        .set_password(&user, &dh_pub, &body.password)
        .map_err(|e| (dir_err_status(&e), e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct SearchQuery { q: String }

async fn search_users(
    State(state): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> Json<Vec<directory::Profile>> {
    Json(state.directory.search(&q.q, 20))
}

/// `GET /v1/groups/search?q=` — public groups and channels by @name or title.
async fn search_groups(State(state): State<AppState>, Query(q): Query<SearchQuery>) -> Json<Vec<serde_json::Value>> {
    let mut out = state.directory.search_groups(&q.q, 20);
    // The network's too: @names are one namespace across it.
    if let Some(f) = fed::registry(&state) {
        let path = format!("/v1/fed/groups/search?q={}", q.q.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>());
        for v in f.ask_all(&path).await {
            for g in v.as_array().cloned().unwrap_or_default() {
                if !out.iter().any(|o| o["username"] == g["username"]) { out.push(g); }
            }
        }
    }
    out.truncate(30);
    Json(out)
}

/// A public group / channel by @name: this relay's, else one of the network's.
async fn find_group_name(state: &AppState, name: &str) -> Option<serde_json::Value> {
    if let Some(g) = state.directory.group_by_name(name) { return Some(g); }
    let n: String = name.trim().trim_start_matches('@').to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.').collect();
    if n.is_empty() { return None; }
    let f = fed::registry(state)?;
    f.ask_all(&format!("/v1/fed/groups/by-name/{n}")).await.into_iter().next()
}

/// `GET /v1/groups/by-name/:name` — a public group / channel by its @name:
/// its id, title, kind and whom to ask to join.
async fn group_by_name(State(state): State<AppState>, Path(name): Path<String>) -> Result<Json<serde_json::Value>, StatusCode> {
    find_group_name(&state, &name).await.map(Json).ok_or(StatusCode::NOT_FOUND)
}

#[derive(Deserialize)]
struct GroupNameBody {
    #[serde(default)]
    name: String,
    gid: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    kind: String,
}

/// `POST /v1/groups/name {name, gid, title, kind}` — the owner gives their
/// public group / channel an @name (the same namespace as people and bots);
/// an empty name gives it up.
async fn set_group_name(State(state): State<AppState>, Caller(dh): Caller, Json(b): Json<GroupNameBody>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let owner = state.directory.username_for_identity(&dh).ok_or((StatusCode::FORBIDDEN, "no account".into()))?;
    if b.name.trim().is_empty() {
        return Ok(Json(serde_json::json!({ "ok": state.directory.release_group_name(b.gid.trim(), &owner) })));
    }
    // Taken by another group somewhere in the network: not here either.
    if let Some(other) = find_group_name(&state, &b.name).await {
        if other["gid"].as_str() != Some(b.gid.trim()) {
            return Err((StatusCode::CONFLICT, directory::DirError::UsernameTaken.to_string()));
        }
    }
    let name = state.directory.claim_group_name(&b.name, b.gid.trim(), &b.title, &b.kind, &owner).map_err(|e| {
        let code = match e { directory::DirError::UsernameTaken => StatusCode::CONFLICT, directory::DirError::NotOwner => StatusCode::FORBIDDEN, _ => StatusCode::BAD_REQUEST };
        (code, e.to_string())
    })?;
    Ok(Json(serde_json::json!({ "ok": true, "name": name })))
}

async fn get_profile(
    State(state): State<AppState>,
    Path(user): Path<UserId>,
) -> Result<Json<directory::Profile>, StatusCode> {
    if let Some(p) = state.directory.get_profile(&user) {
        return Ok(Json(p));
    }
    // Not here: a bot of another relay of the network (people are synced,
    // bots stay where they run) — the app then talks to it as a bot.
    let v = fed::remote_bot(&state, user.as_str()).await.ok_or(StatusCode::NOT_FOUND)?;
    serde_json::from_value(v["profile"].clone()).map(Json).map_err(|_| StatusCode::NOT_FOUND)
}

#[derive(Deserialize)]
struct UpdateProfileBody {
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    about: String,
    #[serde(default)]
    phone: String,
    /// Optional public extras (banner colours, status, pronouns…). Omitted
    /// = keep what is stored.
    #[serde(default)]
    extra: Option<serde_json::Value>,
}

fn dir_err_status(e: &directory::DirError) -> StatusCode {
    match e {
        directory::DirError::PendingDevice(_) => StatusCode::PRECONDITION_REQUIRED,
        directory::DirError::NotOwner => StatusCode::FORBIDDEN,
        directory::DirError::DevicesLocked | directory::DirError::DeviceBound => StatusCode::FORBIDDEN,
        directory::DirError::TooManyTries => StatusCode::TOO_MANY_REQUESTS,
        directory::DirError::NeedRecovery | directory::DirError::NeedTotp | directory::DirError::BadTotp | directory::DirError::NeedTelegram | directory::DirError::WrongTelegram => StatusCode::UNAUTHORIZED,
        directory::DirError::Db(_) => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::BAD_REQUEST,
    }
}

async fn update_profile(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    Path(user): Path<UserId>,
    Json(mut body): Json<UpdateProfileBody>,
) -> Result<StatusCode, (StatusCode, String)> {
    // The emoji next to the name ("es"): one custom emoji token or a plain
    // emoji; "-" / "" / null = none. Changing it is limited per hour.
    if let Some(serde_json::Value::Object(map)) = body.extra.as_mut() {
        let es = match map.get("es") {
            Some(serde_json::Value::String(v)) => {
                let v = v.trim();
                if v.is_empty() || v == "-" { None } else if v.len() > 160 || v.contains(['\n', '<', '>']) {
                    return Err((StatusCode::BAD_REQUEST, "bad emoji status".into()));
                } else { Some(v.to_string()) }
            }
            _ => None,
        };
        map.insert("es".into(), es.clone().map(serde_json::Value::String).unwrap_or(serde_json::Value::Null));
        if !emoji_status_change_ok(&user, es.as_deref()) {
            return Err((StatusCode::TOO_MANY_REQUESTS, "the emoji status was changed too often — try again in a while".into()));
        }
    }
    state
        .directory
        .update_profile_full(&user, &dh_pub, &body.display_name, &body.about, &body.phone, body.extra.as_ref())
        .map_err(|e| (dir_err_status(&e), e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

/// At most `ES_PER_HOUR` changes of the emoji status per account per hour
/// (re-sending the same one doesn't count).
const ES_PER_HOUR: usize = 30;
static ES_LOG: std::sync::Mutex<Option<std::collections::HashMap<String, (Option<String>, Vec<u64>)>>> = std::sync::Mutex::new(None);
fn emoji_status_change_ok(user: &str, es: Option<&str>) -> bool {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let Ok(mut g) = ES_LOG.lock() else { return true };
    let m = g.get_or_insert_with(std::collections::HashMap::new);
    let e = m.entry(user.to_lowercase()).or_insert((None, Vec::new()));
    if e.0.as_deref() == es { return true; }
    e.1.retain(|t| now.saturating_sub(*t) < 3600);
    if e.1.len() >= ES_PER_HOUR { return false; }
    e.1.push(now);
    e.0 = es.map(str::to_string);
    true
}

// ---------- Public profile images (avatar / banner) -------------------------

#[derive(serde::Serialize)]
struct MediaVerResp { ok: bool, ver: i64 }

async fn put_profile_media(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    Path((user, kind)): Path<(UserId, String)>,
    headers: axum::http::HeaderMap,
    body: Bytes,
) -> Result<Json<MediaVerResp>, (StatusCode, String)> {
    let kind = directory::MediaKind::parse(&kind).ok_or((StatusCode::NOT_FOUND, "unknown media kind".into()))?;
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .to_string();
    if kind.is_avatar() && aqua_core::avatar::is_animated_avatar(&mime, &body) {
        if body.len() > 3 * 1024 * 1024 {
            return Err((StatusCode::PAYLOAD_TOO_LARGE, "Animated avatars are limited to 3 MB".into()));
        }
        let uid = state.directory.authenticated_uid(&user, &dh_pub)
            .map_err(|e| (dir_err_status(&e), e.to_string()))?
            .ok_or((StatusCode::FORBIDDEN, "Animated avatars require Premium level 4 or higher".into()))?;
        let star = stars::star_of(&uid).await
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "Couldn't verify your Premium level. Try again shortly.".into()))?;
        if !star.is_some_and(|star| aqua_core::avatar::may_set_animated_avatar(star.kind)) {
            return Err((StatusCode::FORBIDDEN, "Animated avatars require Premium level 4 or higher".into()));
        }
    }
    let ver = state
        .directory
        .set_media(&user, &dh_pub, kind, &mime, &body)
        .map_err(|e| (dir_err_status(&e), e.to_string()))?;
    tracing::info!(%user, ?kind, bytes = body.len(), "profile media updated");
    Ok(Json(MediaVerResp { ok: true, ver }))
}

async fn delete_profile_media(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    Path((user, kind)): Path<(UserId, String)>,
) -> Result<StatusCode, (StatusCode, String)> {
    let kind = directory::MediaKind::parse(&kind).ok_or((StatusCode::NOT_FOUND, "unknown media kind".into()))?;
    state
        .directory
        .clear_media(&user, &dh_pub, kind)
        .map_err(|e| (dir_err_status(&e), e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_profile_media(
    State(state): State<AppState>,
    caller: Option<Caller>,
    Path((user, kind)): Path<(UserId, String)>,
) -> Result<impl IntoResponse, StatusCode> {
    let kind = directory::MediaKind::parse(&kind).ok_or(StatusCode::NOT_FOUND)?;
    // Profile-photo privacy: the owner may limit who can download it.
    let viewer = caller.and_then(|Caller(dh)| state.directory.username_for_identity(&dh));
    if !state.directory.may_see_media(&user, viewer.as_deref()) {
        return Err(StatusCode::NOT_FOUND);
    }
    let (mime, data) = match state.directory.get_media(&user, kind) {
        Some(m) => m,
        None => {
            let f = fed::current(&state).ok_or(StatusCode::NOT_FOUND)?;
            let (mime, data) = f.fetch_bytes(&format!("/v1/fed/media/{user}/{}", kind.as_str())).await.ok_or(StatusCode::NOT_FOUND)?;
            state.directory.fed_store_media(&user, kind, &mime, &data);
            (mime, data)
        }
    };
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            // Private: an ACL may apply, so shared caches must not keep it.
            (header::CACHE_CONTROL, "private, max-age=31536000, immutable".to_string()),
        ],
        data,
    ))
}

async fn put_media_acl(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    Path(user): Path<UserId>,
    Json(acl): Json<directory::MediaAcl>,
) -> Result<StatusCode, (StatusCode, String)> {
    state
        .directory
        .set_media_acl(&user, &dh_pub, &acl)
        .map_err(|e| (dir_err_status(&e), e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- Bot API --------------------------------------------------------

#[derive(Deserialize)]
struct BotRegisterBody {
    username: String,
    #[serde(default)]
    display_name: String,
}

#[derive(serde::Serialize)]
struct BotRegisterResp { ok: bool, username: String, token: String, telegram_token: String }

/// Owner (authenticated user) mints a bot account + token.
async fn bot_register(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    Json(body): Json<BotRegisterBody>,
) -> Result<Json<BotRegisterResp>, (StatusCode, String)> {
    let username = body.username.trim().to_lowercase();
    // Bots by level (quota.rs); the ones already there stay.
    let q = quota::quotas(&state);
    let max = match state.directory.username_for_identity(&dh_pub) {
        Some(u) => q.of(quota::tier_of_user(&state, &u).await).bots,
        // An open relay (no sign-up at all): everyone is like an account here.
        None if !state.require_registration => q.account.bots,
        None => q.guest.bots,
    };
    let _guard=botmaker::lifecycle(&username).await;
    let before=state.directory.bot_incarnation(&username);
    let token = state
        .directory
        .register_bot_with_limit(&username, &state.directory.bot_account_identity(&dh_pub), &body.display_name, i64::from(max))
        .map_err(|error| match error {
            directory::DirError::TooManyBots => (StatusCode::FORBIDDEN, format!("quota: bots {max}")),
            other => (StatusCode::BAD_REQUEST, other.to_string()),
        })?;
    if before!=state.directory.bot_incarnation(&username){
        state.bot_queues.remove(&username);tgapi::retire_bot(&state,&username);
    }
    let telegram_token = tgapi::telegram_token(&username, &token);
    Ok(Json(BotRegisterResp { ok: true, username, token, telegram_token }))
}

#[derive(Deserialize)]
struct StrictBotRegisterBody {
    username: String,
    #[serde(default)]
    display_name: String,
    operation: StrictBotOperation,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum StrictBotOperation { Create, Rotate }

/// Versioned, atomic create-only or rotate-only operation. No ambiguous
/// fall back to legacy register and no token in a conflict response.
async fn bot_register_strict(
    State(state): State<AppState>, Caller(dh_pub): Caller,
    Json(body): Json<StrictBotRegisterBody>,
) -> Result<Json<BotRegisterResp>, (StatusCode, String)> {
    let username = body.username.trim().to_lowercase();
    let rotate = matches!(body.operation, StrictBotOperation::Rotate);
    let account = state.directory.username_for_identity(&dh_pub)
        .ok_or((StatusCode::FORBIDDEN, "registered account required".into()))?;
    let max = quota::quotas(&state).of(quota::tier_of_user(&state, &account).await).bots;
    let _guard=botmaker::lifecycle(&username).await;
    let before=state.directory.bot_incarnation(&username);
    let token = state.directory.register_bot_mode(&username, &state.directory.bot_account_identity(&dh_pub), &body.display_name, i64::from(max), Some(rotate), Some(&dh_pub))
        .map_err(|error| match error {
            directory::DirError::TooManyBots => (StatusCode::FORBIDDEN, format!("quota: bots {max}")),
            directory::DirError::UsernameTaken => (StatusCode::CONFLICT, "username unavailable".into()),
            directory::DirError::NotOwner => (StatusCode::NOT_FOUND, "bot not found".into()),
            other => (dir_err_status(&other), other.to_string()),
        })?;
    if before!=state.directory.bot_incarnation(&username){
        state.bot_queues.remove(&username);tgapi::retire_bot(&state,&username);
    }
    let telegram_token = tgapi::telegram_token(&username, &token);
    Ok(Json(BotRegisterResp { ok: true, username, token, telegram_token }))
}

/// The bot token from `Authorization: Bot <token>` (or `Bearer`), else the
/// `token` query / body field (kept for old scripts; it ends up in logs).
fn bot_token_of(headers: &axum::http::HeaderMap, fallback: &str) -> String {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bot ").or_else(|| v.strip_prefix("Bearer ")))
        .map(|t| t.trim().to_string())
        .filter(|t| t.starts_with("aqbot_"))
        .unwrap_or_else(|| fallback.trim().to_string())
}

/// Resolve the calling bot; a wrong token costs a short delay.
pub(crate) async fn bot_auth(state: &AppState, headers: &axum::http::HeaderMap, fallback: &str) -> Result<String, (StatusCode, String)> {
    let token = bot_token_of(headers, fallback);
    match state.directory.bot_by_token(&token) {
        Some(b) => Ok(b),
        None => {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            Err((StatusCode::UNAUTHORIZED, "bad bot token".into()))
        }
    }
}

#[derive(serde::Serialize)]
struct BotInfo { username: String, token: String, display_name: String, hint: String }

/// List the bots owned by the calling identity (with their tokens, so
/// the owner can copy them).
async fn bot_list(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
) -> Json<Vec<BotInfo>> {
    let bots = state.directory.list_bots_for_owner(&state.directory.bot_account_identity(&dh_pub))
        .into_iter()
        .map(|(username, hint)| {
            let display_name = state.directory.display_name_of(&username);
            // The relay keeps only a hash: the token is shown once, at creation.
            BotInfo { username, token: String::new(), display_name, hint }
        })
        .collect();
    Json(bots)
}

#[derive(Deserialize)]
struct BotUpdatesQuery {
    #[serde(default)]
    token: String,
    #[serde(default)]
    after: u64,
    /// Long poll: wait up to this many seconds (max 30) for a new update.
    #[serde(default)]
    timeout: u64,
}

/// A bot program polls for messages addressed to it. Returns updates
/// with id >= `after`; with `timeout` it waits (long poll) until there is
/// one or the time is up.
async fn bot_updates(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Query(q): Query<BotUpdatesQuery>,
) -> Result<Json<Vec<BotUpdate>>, (StatusCode, String)> {
    let bot = bot_auth(&state, &headers, &q.token).await?;
    if !state.bot_limits.take(&format!("poll:{bot}"), 20.0, 5.0) {
        return Err((StatusCode::TOO_MANY_REQUESTS, "polling too fast".into()));
    }
    let queue = state.bot_queue(&bot);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(q.timeout.min(30));
    loop {
        let notified = {
            let mut qd = queue.lock().await;
            // Asking for `after` acknowledges everything before it.
            while qd.updates.front().is_some_and(|u| u.id < q.after) {
                qd.updates.pop_front();
            }
            if !qd.updates.is_empty() || tokio::time::Instant::now() >= deadline {
                return Ok(Json(qd.updates.iter().cloned().collect()));
            }
            qd.notify.clone()
        };
        let wait = notified.notified();
        let _ = tokio::time::timeout_at(deadline, wait).await;
    }
}

#[derive(Deserialize)]
struct BotTokenQuery {
    #[serde(default)]
    token: String,
}

/// Who am I (for bot programs): `{ username, display_name }`.
async fn bot_me(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Query(q): Query<BotTokenQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let bot = bot_auth(&state, &headers, &q.token).await?;
    let name = state.directory.display_name_of(&bot);
    Ok(Json(serde_json::json!({ "username": bot, "display_name": name, "id": tgapi::tg_id(&bot) })))
}

/// Owner deletes one of their bots.
async fn bot_delete(
    State(state): State<AppState>,
    Caller(dh_pub): Caller,
    Path(name): Path<String>,
) -> Result<StatusCode, (StatusCode, String)> {
    let name=name.trim().to_lowercase();
    let _guard=botmaker::lifecycle(&name).await;
    state.directory.delete_bot(&name, &state.directory.bot_account_identity(&dh_pub)).map_err(|e| (dir_err_status(&e), e.to_string()))?;
    state.bot_queues.remove(&name);
    tgapi::retire_bot(&state,&name);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct BotSendBody {
    #[serde(default)]
    token: String,
    to: String,
    /// text + optional parse_mode / buttons / keyboard (botx.rs)
    #[serde(flatten)]
    rich: botx::Rich,
}

/// A bot program sends a plaintext message to a user. Bots answer people
/// who wrote to them (and their owner) — they can't cold-message anyone —
/// at most 30 messages a second overall and one a second per chat
/// (bursts of 5).
async fn bot_send(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(body): Json<BotSendBody>,
) -> Result<axum::response::Response, (StatusCode, String)> {
    let bot = bot_auth(&state, &headers, &body.token).await?;
    let to = body.to.trim().trim_start_matches('@').to_lowercase();
    if body.rich.text.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "empty text".into()));
    }
    if body.rich.text.chars().count() > BOT_TEXT_LIMIT {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, format!("text is longer than {BOT_TEXT_LIMIT} characters")));
    }
    // The owner may also be connected under a name only the relay's
    // session table knows (open-signup relays).
    let owner_online = state.directory.bot_owner(&bot)
        .is_some_and(|o| state.bindings.get(&to).is_some_and(|b| b.as_slice() == o.as_slice()));
    // Bot-to-bot (1.2.0-4): a bot may write to another bot first, like in
    // Telegram's agent workflows — slowly, so two bots can't spin forever.
    let to_bot = to != bot && state.directory.is_bot(&to);
    if to_bot && !state.bot_limits.take(&format!("b2b:{bot}>{to}"), 20.0, 0.2) {
        return Err((StatusCode::TOO_MANY_REQUESTS, "slow down: bots talk to each other at most once every 5 seconds".into()));
    }
    if !owner_online && !to_bot && !state.directory.bot_may_message(&bot, &to) {
        return Err((StatusCode::FORBIDDEN, format!("@{to} hasn't written to this bot (or sent /stop)")));
    }
    if !state.bot_limits.take(&format!("send:{bot}"), 30.0, 30.0)
        || !state.bot_limits.take(&format!("send:{bot}>{to}"), 5.0, 1.0)
    {
        return Err((StatusCode::TOO_MANY_REQUESTS, "slow down: 30 msg/s per bot, 1 msg/s per chat".into()));
    }
    // Formatting or buttons: through the Telegram layer, which draws them.
    if body.rich.is_rich() {
        return botx::send_rich(&state, &bot, &to, &body.rich).await.map(|v| Json(v).into_response());
    }
    bot_deliver_text(&state, &bot, &to, &body.rich.text).await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// A bot's text to a user: every device of the account gets it.
pub(crate) async fn bot_deliver_text(state: &AppState, bot: &str, to: &str, text: &str) {
    for addr in state.addresses_of(to) {
        let msg = RelayMessage {
            from: bot.to_string(),
            to: addr,
            payload: text.as_bytes().to_vec(),
            kind: PayloadKind::Plaintext,
            ts: Some(now_ms()),
            id: Some(new_msg_id()),
        };
        deliver(state, msg).await;
    }
}

// ---------- Game catalogue ---------------------------------------------------

#[derive(Deserialize)]
struct GameQuery { #[serde(default)] q: String }

async fn games_search(State(state): State<AppState>, Query(q): Query<GameQuery>) -> Json<Vec<games::Hit>> {
    let q = q.q.chars().take(64).collect::<String>();
    let list = state.games.get().await;
    Json(games::search(&list, &q, 20))
}

async fn games_cover(State(state): State<AppState>, Path(id): Path<String>) -> Result<impl IntoResponse, StatusCode> {
    let (mime, bytes) = state.games.cover(&id).await.ok_or(StatusCode::NOT_FOUND)?;
    Ok(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "public, max-age=604800".to_string())], bytes))
}

async fn games_icon(State(state): State<AppState>, Path(id): Path<String>) -> Result<impl IntoResponse, StatusCode> {
    let b = state.games.icon(&id).await.ok_or(StatusCode::NOT_FOUND)?;
    Ok(([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "public, max-age=604800")], b))
}

// ---------- Server stats (for the control-panel GUI) -----------------------

#[derive(serde::Serialize)]
struct StatsResp {
    ok: bool,
    users: i64,
    bots: i64,
    online: usize,
    require_registration: bool,
    /// This relay process's random id: lets a relay (or a client) tell
    /// whether an address leads to this very relay.
    instance: &'static str,
    /// This relay's version, and the oldest app it still serves.
    version: &'static str,
    min_client: &'static str,
    /// Sign-in with Telegram works here (the relay has a bot).
    telegram: bool,
}

/// Lightweight, unauthenticated server stats for the admin GUI: how many
/// accounts are registered and how many clients are connected right now.
/// No identities, emails or message content — just counts.
/// People (not devices) with at least one live connection; bots excluded.
/// Has this person (any of their devices) a live connection?
async fn person_live(state: &AppState, person: &str) -> bool {
    let keys: Vec<_> = state.users.iter().filter(|e| base_user(e.key()) == person).map(|e| e.value().clone()).collect();
    for u in keys {
        if u.lock().await.tx.iter().any(|t| !t.is_closed()) { return true; }
    }
    false
}

/// @names of the people online now (bots aside), sorted.
async fn online_names(state: &AppState) -> Vec<String> {
    let mut who = std::collections::BTreeSet::new();
    let all: Vec<_> = state.users.iter().map(|e| (e.key().clone(), e.value().clone())).collect();
    for (k, u) in all {
        if u.lock().await.tx.iter().any(|t| !t.is_closed()) {
            let base = base_user(&k);
            if !state.directory.is_bot(base) { who.insert(base.to_string()); }
        }
    }
    who.into_iter().collect()
}

async fn online_people(state: &AppState) -> usize {
    let mut who = std::collections::HashSet::new();
    for entry in state.users.iter() {
        let live = entry.value().lock().await.tx.iter().any(|t| !t.is_closed());
        if live {
            let base = base_user(entry.key());
            if !state.directory.is_bot(base) {
                who.insert(base.to_string());
            }
        }
    }
    who.len()
}

async fn server_stats(State(state): State<AppState>) -> Json<StatsResp> {
    let (users, bots) = state.directory.counts();
    // Count users with at least one live WS sender.
    let online = online_people(&state).await;
    Json(StatsResp { ok: true, users, bots, online, require_registration: state.require_registration, instance: crate::public::instance(),
        version: env!("CARGO_PKG_VERSION"), min_client: MIN_VERSION, telegram: tglogin::available() })
}

// ---------- Admin panel ------------------------------------------------------
//
// A small web panel (in the client's neon style) for the relay operator.
// Gated by a bearer token from `AQUA_ADMIN_TOKEN`; when that env var is unset
// the panel and its API are disabled. The panel shows live stats and edits
// the access policy (open vs invite-only + a registration allowlist).

pub(crate) fn admin_authed(state: &AppState, headers: &axum::http::HeaderMap) -> Result<(), StatusCode> {
    let want = std::env::var("AQUA_ADMIN_TOKEN").unwrap_or_default();
    let _ = state;
    if want.is_empty() {
        return Err(StatusCode::NOT_FOUND); // panel disabled
    }
    let got = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    // Constant-time-ish compare.
    if got.len() == want.len()
        && got.bytes().zip(want.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
    {
        Ok(())
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

#[derive(serde::Serialize)]
struct AdminStats {
    /// Address the relay listens on (AQUA_LISTEN).
    listen: String,
    /// This machine's LAN address, for phones on the same Wi-Fi.
    lan_ip: Option<String>,
    /// `http://<white ip>:<port>` once known (see public.rs).
    public_url: String,
    /// A looked-up address that doesn't lead back here (VPN / no forwarding).
    public_unverified: String,
    /// Codes are shown here instead of e-mailed.
    dev_codes: bool,
    /// Recent dev-mode verification codes, newest first.
    codes: Vec<RecentCode>,
    users: usize,
    bots: usize,
    online: usize,
    blobs: usize,
    blob_bytes: u64,
    uptime_secs: u64,
    require_registration: bool,
    invite_only: bool,
    allow: Vec<String>,
}

#[derive(serde::Serialize)]
struct RecentCode {
    email: String,
    code: String,
    at: u64,
}

/// Primary LAN IPv4 of this machine (no packets are sent: connecting a UDP
/// socket only asks the OS which interface would be used).
pub fn lan_ip() -> Option<String> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    if ip.is_loopback() || ip.is_unspecified() { None } else { Some(ip.to_string()) }
}

async fn admin_stats(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Result<Json<AdminStats>, StatusCode> {
    admin_authed(&state, &headers)?;
    let (users, bots) = state.directory.counts();
    let online = online_people(&state).await;
    let (blobs, blob_bytes) = state.blobs.stats();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let cfg = state.admin.read().map(|c| c.clone()).unwrap_or_default();
    Ok(Json(AdminStats {
        listen: std::env::var("AQUA_LISTEN").unwrap_or_else(|_| "127.0.0.1:7777".into()),
        lan_ip: lan_ip(),
        public_url: crate::public::url(),
        public_unverified: crate::public::unverified(),
        dev_codes: state.directory.dev_codes(),
        codes: state
            .directory
            .recent_codes()
            .into_iter()
            .map(|(email, code, at)| RecentCode { email, code, at })
            .collect(),
        users: users as usize,
        bots: bots as usize,
        online,
        blobs,
        blob_bytes,
        uptime_secs: now.saturating_sub(state.started_unix),
        require_registration: state.require_registration,
        invite_only: cfg.invite_only,
        allow: cfg.allow,
    }))
}

/// The data folder: where it is, how big, the default for a new one.
/// `GET /v1/admin/host` — the machine the relay runs on (host.rs).
async fn admin_host(State(state): State<AppState>, headers: axum::http::HeaderMap) -> Result<Json<serde_json::Value>, StatusCode> {
    admin_authed(&state, &headers)?;
    let dir = datadir::current();
    Ok(Json(tokio::task::spawn_blocking(move || host::snapshot(&dir)).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?))
}

#[derive(Deserialize)]
struct PowerReq { action: String }

/// `POST /v1/admin/power` `{action: "stop" | "restart"}` — only the console
/// server (inside the server app, its own Start / Stop do this).
async fn admin_power(State(state): State<AppState>, headers: axum::http::HeaderMap, Json(b): Json<PowerReq>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|c| (c, String::new()))?;
    if !host::STANDALONE.load(std::sync::atomic::Ordering::Relaxed) {
        return Err((StatusCode::CONFLICT, "this server runs inside Aquamarine Server — use its Start / Stop".into()));
    }
    let restart = match b.action.as_str() { "restart" => true, "stop" => false, _ => return Err((StatusCode::BAD_REQUEST, "action: stop | restart".into())) };
    // Files stay across a restart (blobstore.rs: they go only when room runs short).
    host::power(restart, || {});
    Ok(Json(serde_json::json!({ "ok": true, "systemd": host::systemd_unit() })))
}

/// `GET /v1/admin/updates` — this server's own updates (selfupdate.rs):
/// state, version, tester. Inside Aquamarine Server `managed` is false (the
/// app updates itself and shows its own).
async fn admin_get_updates(State(state): State<AppState>, headers: axum::http::HeaderMap) -> Result<Json<selfupdate::UpdState>, StatusCode> {
    admin_authed(&state, &headers)?;
    Ok(Json(selfupdate::snapshot()))
}

#[derive(Deserialize)]
struct UpdReq {
    #[serde(default)]
    tester: Option<bool>,
    /// Check now (and restart into a new version).
    #[serde(default)]
    check: bool,
}

/// `POST /v1/admin/updates` `{tester?, check?}`.
async fn admin_set_updates(State(state): State<AppState>, headers: axum::http::HeaderMap, Json(b): Json<UpdReq>) -> Result<Json<selfupdate::UpdState>, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|c| (c, String::new()))?;
    if let Some(on) = b.tester {
        selfupdate::set_tester(on).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    if (b.check || b.tester == Some(true)) && selfupdate::snapshot().managed {
        tokio::spawn(selfupdate::run_once(|| {}));
    }
    Ok(Json(selfupdate::snapshot()))
}

async fn admin_get_datadir(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Result<Json<serde_json::Value>, StatusCode> {
    admin_authed(&state, &headers)?;
    let dir = datadir::current();
    let d2 = dir.clone();
    let size = tokio::task::spawn_blocking(move || datadir::size_of(&d2)).await.unwrap_or(0);
    Ok(Json(serde_json::json!({ "path": dir.display().to_string(), "bytes": size, "suggest": datadir::default_dir().display().to_string() })))
}

#[derive(Deserialize)]
struct MoveDir { path: String }

/// Copy the data to another folder; the server uses it from the next start.
async fn admin_move_datadir(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(body): Json<MoveDir>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|c| (c, "unauthorized".into()))?;
    let to = std::path::PathBuf::from(body.path.trim().trim_matches('"'));
    // Everything into the main database file first (WAL, see Directory::open).
    state.directory.checkpoint();
    let r = tokio::task::spawn_blocking(move || datadir::move_to(&to)).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    match r {
        Ok(n) => { journal::log("admin", "datadir", format!("copied {n} files")); Ok(Json(serde_json::json!({ "copied": n }))) }
        Err(e) => Err((StatusCode::BAD_REQUEST, e)),
    }
}

/// What a stat tile of the panel opens: `online`, `files`, `bots`,
/// `visitors` (relays and people of the federation since the start),
/// `journal` (online / offline / sign-ins).
async fn admin_detail(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Path(what): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    admin_authed(&state, &headers)?;
    Ok(Json(match what.as_str() {
        "online" => serde_json::json!(online_names(&state).await),
        "files" => {
            let store = state.blobs.clone();
            let v = tokio::task::spawn_blocking(move || store.stats_by_kind()).await.unwrap_or_default();
            serde_json::json!(v.into_iter().map(|(kind, n, bytes)| serde_json::json!({ "kind": kind, "count": n, "bytes": bytes })).collect::<Vec<_>>())
        }
        "bots" => {
            let sys = state.directory.system_bots(&music::relay_bot_owner());
            serde_json::json!(state.directory.all_bots().into_iter().map(|(u, n)| serde_json::json!({ "username": u, "name": n, "system": sys.contains(&u) })).collect::<Vec<_>>())
        }
        "accounts" => {
            let dir = state.directory.clone();
            serde_json::json!(tokio::task::spawn_blocking(move || dir.accounts_list()).await.unwrap_or_default())
        }
        "bans" => serde_json::json!(state.directory.bans_list()),
        "visitors" => serde_json::json!(journal::visitors()),
        "journal" => serde_json::json!(journal::recent(500)),
        _ => return Err(StatusCode::NOT_FOUND),
    }))
}

/// [`drop_connections`] for other modules (fed.rs: a deletion from the network).
pub(crate) async fn drop_connections_pub(state: &AppState, name: &str) {
    drop_connections(state, name).await
}

/// Delete a person's account here (the admin). In a network, a tombstone
/// signed by this relay goes with it (A7), made before the account goes, so
/// the other relays delete their copies and no copy brings it back.
pub async fn delete_account(state: &AppState, name: &str) -> bool {
    let dir = state.directory.clone();
    let fed = fed::registry(state);
    let n = name.to_string();
    let ok = tokio::task::spawn_blocking(move || {
        if let Some((uid, created_at)) = dir.account_generation(&n) {
            let now = directory::now_secs() as i64;
            let t = match &fed {
                Some(f) => f.sign_tomb(&uid, &n, created_at, now),
                None => directory::Tomb { uid, created_at, username: n.clone(), deleted_at: now, ..Default::default() },
            };
            if dir.add_tomb(&t).is_err() {
                tracing::error!(user = %n, "the deletion can't be recorded for the network — not deleted");
                return false;
            }
        }
        dir.delete_person(&n)
    }).await.unwrap_or(false);
    if ok {
        drop_connections(state, name).await;
        state.fed_kick.notify_one();
    }
    ok
}

/// Drop `name`'s connections (the account and its devices, `name~dev`):
/// their senders go, so each socket's loop ends (`rx` closes).
async fn drop_connections(state: &AppState, name: &str) {
    let dev = format!("{name}~");
    let mine = |k: &str| k == name || k.starts_with(&dev);
    let live: Vec<Arc<Mutex<UserState>>> = state.users.iter().filter(|e| mine(e.key())).map(|e| e.value().clone()).collect();
    for u in live {
        u.lock().await.tx.clear();
    }
    state.users.retain(|k, _| !mine(k));
    state.bindings.retain(|k, _| !mine(k));
}

#[derive(serde::Deserialize)]
struct BanReq {
    on: bool,
}

/// `POST /v1/admin/users/:name/ban {on}` — ban a person here (no sign-in,
/// no connection, a peer can't bring them back) or lift it. `:name` may be
/// an account ID when lifting the ban of a deleted account.
async fn admin_ban_user(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Path(name): Path<String>,
    Json(b): Json<BanReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|c| (c, String::new()))?;
    let name = name.trim().trim_start_matches('@').to_lowercase();
    if !b.on {
        return Ok(Json(serde_json::json!({ "ok": state.directory.unban(&name) })));
    }
    if state.directory.is_bot(&name) {
        return Err((StatusCode::BAD_REQUEST, "a bot — delete it instead".into()));
    }
    let uid = state.directory.ban(&name).ok_or((StatusCode::NOT_FOUND, "no such account".into()))?;
    drop_connections(&state, &name).await;
    tracing::warn!(user = %name, %uid, "admin: banned");
    journal::log(&name, "banned", "");
    Ok(Json(serde_json::json!({ "ok": true, "uid": uid })))
}

#[derive(serde::Deserialize)]
struct DeleteUserQ {
    #[serde(default)]
    ban: bool,
}

/// `DELETE /v1/admin/users/:name?ban=1` — delete a person and their data here
/// (and ban them first with `ban`, so they can't come back). Without a ban
/// the app can sign up again, and in a server network a peer brings the
/// account back.
async fn admin_delete_user(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Path(name): Path<String>,
    Query(q): Query<DeleteUserQ>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|c| (c, String::new()))?;
    let name = name.trim().trim_start_matches('@').to_lowercase();
    if state.directory.is_bot(&name) {
        return Err((StatusCode::BAD_REQUEST, "a bot — delete it in Bots".into()));
    }
    if q.ban && state.directory.ban(&name).is_none() {
        return Err((StatusCode::NOT_FOUND, "no such account".into()));
    }
    if !delete_account(&state, &name).await {
        return Err((StatusCode::NOT_FOUND, "no such account".into()));
    }
    tracing::warn!(user = %name, ban = q.ban, "admin: account deleted");
    journal::log(&name, "deleted", if q.ban { "banned" } else { "" });
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// `DELETE /v1/admin/bots/:name` — the admin deletes a bot (any owner's);
/// the relay's own bots can't be.
async fn admin_delete_bot(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Path(name): Path<String>,
) -> Result<StatusCode, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|c| (c, String::new()))?;
    let name=name.trim().to_lowercase();
    let _guard=botmaker::lifecycle(&name).await;
    match state.directory.admin_delete_bot(&name, &music::relay_bot_owner()) {
        Ok(true) => {
            state.bot_queues.remove(&name);
            tgapi::retire_bot(&state,&name);
            Ok(StatusCode::NO_CONTENT)
        }
        Ok(false) => Err((StatusCode::NOT_FOUND, "no such bot".into())),
        Err(directory::DirError::NotOwner) => Err((StatusCode::FORBIDDEN, "the relay's own bot".into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn admin_set_config(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(body): Json<AdminConfig>,
) -> Result<Json<AdminConfig>, StatusCode> {
    admin_authed(&state, &headers)?;
    let (invites, quotas) = state.admin.read().map(|c| (c.invites.clone(), c.quotas.clone())).unwrap_or_default();
    let clean = AdminConfig {
        invites,
        // Set by its own page (`/v1/admin/quotas`); the access form doesn't send it.
        quotas,
        optional_2fa: false,
        invite_only: body.invite_only,
        allow: body
            .allow
            .into_iter()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect(),
    };
    if let Ok(mut c) = state.admin.write() {
        *c = clean.clone();
        c.save();
    }
    Ok(Json(clean))
}

// ---- E-mail delivery (SMTP) settings from the admin panel ----

#[derive(serde::Serialize)]
struct SmtpView {
    /// "env" | "file" | "none"
    source: &'static str,
    host: String,
    port: u16,
    user: String,
    from: String,
    /// Never send the password back — only whether one is stored.
    has_password: bool,
    dev_codes: bool,
}

#[derive(Deserialize)]
struct SmtpUpdate {
    /// false = turn real e-mail off (back to dev codes).
    enabled: bool,
    #[serde(default)] host: String,
    #[serde(default)] port: u16,
    #[serde(default)] user: String,
    #[serde(default)] from: String,
    /// Empty = keep the stored password.
    #[serde(default)] pass: String,
}

#[derive(Deserialize)]
struct SmtpTest { to: String }

fn smtp_view(state: &AppState) -> SmtpView {
    let (cfg, source) = state.directory.smtp();
    let dev = state.directory.dev_codes();
    match cfg {
        Some(c) => SmtpView { source, host: c.host, port: c.port, user: c.user, from: c.from, has_password: !c.pass.is_empty(), dev_codes: dev },
        None => SmtpView { source, host: String::new(), port: 587, user: String::new(), from: String::new(), has_password: false, dev_codes: dev },
    }
}

async fn admin_get_smtp(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Result<Json<SmtpView>, StatusCode> {
    admin_authed(&state, &headers)?;
    Ok(Json(smtp_view(&state)))
}

async fn admin_set_smtp(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(u): Json<SmtpUpdate>,
) -> Result<Json<SmtpView>, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|c| (c, String::new()))?;
    let (current, source) = state.directory.smtp();
    if source == "env" {
        return Err((StatusCode::CONFLICT, "SMTP is set by AQUA_SMTP_* environment variables; change them there".into()));
    }
    let next = if !u.enabled {
        None
    } else {
        let pass = if u.pass.is_empty() { current.map(|c| c.pass).unwrap_or_default() } else { u.pass };
        let user = u.user.trim().to_string();
        if u.host.trim().is_empty() || user.is_empty() || pass.is_empty() {
            return Err((StatusCode::BAD_REQUEST, "server, login and password are required".into()));
        }
        let from = if u.from.trim().is_empty() { user.clone() } else { u.from.trim().to_string() };
        Some(directory::SmtpConfig {
            host: u.host.trim().to_string(),
            port: if u.port == 0 { 587 } else { u.port },
            user,
            pass,
            from,
        })
    };
    state.directory.set_smtp(next).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(smtp_view(&state)))
}

async fn admin_test_smtp(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(t): Json<SmtpTest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    admin_authed(&state, &headers).map_err(|c| (c, String::new()))?;
    match state.directory.send_test_email(&t.to).await {
        Ok(()) => Ok(Json(serde_json::json!({ "ok": true }))),
        Err(e) => Err((StatusCode::BAD_GATEWAY, format!("{e:#}"))),
    }
}

/// `POST /v1/admin/wipe` — "Clear the server" (the panel, Settings): empties
/// what's ticked; `confirm` must be "WIPE". Accounts ticked = everyone is
/// logged out at once (their connections dropped) and has to sign up anew.
/// The built-in bots come back right away.
#[derive(serde::Deserialize)]
struct WipeReq {
    #[serde(flatten)]
    what: directory::Wipe,
    #[serde(default)]
    confirm: String,
}

async fn admin_wipe(State(state): State<AppState>, headers: axum::http::HeaderMap, Json(b): Json<WipeReq>) -> Result<Json<serde_json::Value>, StatusCode> {
    admin_authed(&state, &headers)?;
    if b.confirm != "WIPE" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let w = b.what;
    let _bot_guards=if w.accounts||w.bots{Some(botmaker::lifecycle_all().await)}else{None};
    let mut removed = {
        let dir = state.directory.clone();
        let w = w.clone();
        tokio::task::spawn_blocking(move || dir.wipe(&w)).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    };
    if w.files {
        let blobs = state.blobs.clone();
        removed.push(("files", tokio::task::spawn_blocking(move || blobs.clear_all()).await.unwrap_or(0)));
    }
    if w.packs {
        removed.push(("sticker and emoji packs", tokio::task::spawn_blocking(packs::clear_all).await.unwrap_or(0)));
    }
    if w.logs {
        journal::clear();
        removed.push(("error reports", report::clear()));
    }
    if w.accounts {
        // Drop every connection: their sockets end, and nobody is known any more.
        removed.push(("connections", state.users.len()));
        state.users.clear();
        state.bindings.clear();
        state.bot_queues.clear();
    }
    else if w.people {
        // Everyone but the bots is gone: their connections too.
        let dir = state.directory.clone();
        let before = state.users.len();
        state.users.retain(|name, _| dir.is_bot(name));
        state.bindings.retain(|name, _| dir.is_bot(name));
        removed.push(("connections", before.saturating_sub(state.users.len())));
    }
    if w.accounts || w.bots {
        state.bot_queues.clear();
        tgapi::retire_all_bots(&state);
        verify::ensure_bot(&state);
        if stars::has_key() {
            stars::ensure_bot(&state);
        }
        if music::enabled() {
            music::ensure_bot(&state);
        }
    }
    tracing::warn!(?removed, "the server was cleared from the admin panel");
    let list: Vec<serde_json::Value> = removed.into_iter().map(|(what, n)| serde_json::json!({ "what": what, "n": n })).collect();
    Ok(Json(serde_json::json!({ "removed": list })))
}

async fn admin_page(State(state): State<AppState>) -> impl IntoResponse {
    if std::env::var("AQUA_ADMIN_TOKEN").unwrap_or_default().is_empty() {
        let _ = state;
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "Admin panel disabled. Set AQUA_ADMIN_TOKEN and restart.".to_string(),
        );
    }
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        // The app icon, inlined so the panel needs nothing but this response.
        include_str!("admin.html")
            .replace("__LOGO__", concat!("data:image/webp;base64,", include_str!("admin-logo.b64")))
            // QR codes for invitations (qrcode-generator, MIT, Kazuhiko Arase).
            .replace("__QRLIB__", include_str!("qrcode-generator.js")),
    )
}

// ---------- Versions this relay still serves -------------------------------

/// Apps older than this are no longer served at the app doors (`app_door`).
/// 1.2.0: two-step codes are required. 1.21.0-23 (owner's decision,
/// AQUA-SEC-001): sign-in needs the proof of the X25519 key, which older
/// apps don't send. Relays talk through `/v1/fed/*`, which isn't gated.
pub const MIN_VERSION: &str = "1.21.0-23";

/// `1.1.0-7` → (1, 1, 0, 7). Our pre-releases come AFTER their release
/// (1.1.0-1 > 1.1.0), so the number after "-" just counts up.
fn version_key(v: &str) -> Option<(u32, u32, u32, u32)> {
    let v = v.trim().trim_start_matches('v');
    let v = v.split(|c: char| c == '+' || c.is_whitespace()).next()?;
    let (main, pre) = v.split_once('-').unwrap_or((v, "0"));
    let mut it = main.split('.').map(|x| x.parse::<u32>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0), pre.parse().unwrap_or(0)))
}

/// Is version `v` of an app still served?
pub fn version_ok(v: &str) -> bool {
    match (version_key(v), version_key(MIN_VERSION)) {
        (Some(have), Some(min)) => have >= min,
        _ => false,
    }
}

/// Relays older than this aren't talked to (federation, tunnels). Kept
/// apart from [`MIN_VERSION`]: raising the app minimum for AQUA-SEC-001
/// (1.21.0-23) must not cut the network off from relays that haven't
/// updated yet — the relay protocol didn't change.
pub const MIN_RELAY: &str = "1.2.0";

/// Is version `v` of a relay still talked to?
pub fn relay_version_ok(v: &str) -> bool {
    match (version_key(v), version_key(MIN_RELAY)) {
        (Some(have), Some(min)) => have >= min,
        _ => false,
    }
}

/// The version an app or relay says it is: the `x-aqua-version` header, the
/// user agent (`aqua-client-core/1.2.0`, `aqua-server/1.2.0`) or `?v=` (the
/// WebSocket).
pub(crate) fn caller_version(headers: &axum::http::HeaderMap, query: Option<&str>) -> Option<String> {
    if let Some(v) = headers.get("x-aqua-version").and_then(|v| v.to_str().ok()) {
        return Some(v.to_string());
    }
    if let Some(ua) = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()) {
        for p in ["aqua-client-core/", "aqua-server/"] {
            if let Some(rest) = ua.split(p).nth(1) {
                return Some(rest.split_whitespace().next().unwrap_or("").to_string());
            }
        }
    }
    query?.split('&').find_map(|kv| kv.strip_prefix("v=")).map(str::to_string)
}

/// The doors an app comes in through: sign-in, e-mail codes, the backup,
/// the WebSocket. An app older than [`MIN_VERSION`] (or one that doesn't
/// say) gets 426 there. Profiles, files, bots, the site and the admin panel
/// stay as they are.
fn app_door(path: &str) -> bool {
    matches!(path, "/v1/auth/challenge" | "/v1/auth/verify" | "/v1/auth/email/request" | "/v1/auth/email/verify"
        | "/v1/auth/email/poll" | "/v1/users/register" | "/v1/users/signup" | "/v1/users/signin" | "/v1/auth/tg/start" | "/v1/auth/tg/poll" | "/v1/users/login" | "/v1/users/reset" | "/v1/backup/fetch" | "/v1/ws")
}

pub const TOO_OLD: &str = "this version of Aquamarine is no longer supported — update the app to 1.21.0-23 or newer";

async fn version_gate(req: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    if app_door(req.uri().path()) {
        let v = caller_version(req.headers(), req.uri().query());
        if !v.as_deref().is_some_and(version_ok) {
            tracing::info!(path = %req.uri().path(), version = ?v, "an app that's too old — refused");
            return (StatusCode::UPGRADE_REQUIRED, TOO_OLD).into_response();
        }
    }
    next.run(req).await
}

// ---------- Public router constructor ----------------------------------------

pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/v1/stats", get(server_stats))
        .route("/v1/me/support", get(directory::support::feed).put(directory::support::policy))
        .route("/v1/me/support/decide", post(directory::support::decide))
        .route("/v1/me/support/finish", post(directory::support::finish))
        .route("/admin", get(admin_page))
        .route("/v1/admin/stats", get(admin_stats))
        .route("/v1/admin/reports", get(report::admin_list))
        .route("/v1/report", post(report::receive))
        .route("/v1/admin/detail/:what", get(admin_detail))
        .route("/v1/admin/datadir", get(admin_get_datadir).post(admin_move_datadir))
        .route("/v1/admin/config", post(admin_set_config))
        .route("/v1/admin/quotas", get(admin_get_quotas).post(admin_set_quotas))
        .route("/v1/admin/wipe", post(admin_wipe))
        .route("/v1/admin/bots/:name", axum::routing::delete(admin_delete_bot))
        .route("/v1/admin/users/:name", axum::routing::delete(admin_delete_user))
        .route("/v1/admin/users/:name/ban", post(admin_ban_user))
        .route("/v1/admin/host", get(admin_host))
        .route("/v1/admin/power", post(admin_power))
        .route("/v1/admin/updates", get(admin_get_updates).post(admin_set_updates))
        .route("/v1/stars/:uid", get(stars::get_star))
        .route("/v1/marks/:uid", get(stars::get_marks))
        .route("/v1/stars-app", get(stars::app::page))
        .route("/v1/stars-app/me", post(stars::app::me))
        .route("/v1/stars-app/link", post(stars::app::link))
        .route("/v1/stars-app/unlink", post(stars::app::unlink_me))
        .route("/v1/stars-app/admin", post(stars::app::admin))
        .route("/v1/stars-app/set", post(stars::app::set))
        .route("/v1/stars-app/decide", post(stars::app::decide_app))
        .route("/v1/fed/stars-app/:op", post(stars::app::fed))
        .route("/v1/fed/bot/:name", get(fed::h_bot))
        .route("/v1/music-app", get(music::app::page))
        .route("/v1/music-app/search", post(music::app::search))
        .route("/v1/music-app/send", post(music::app::send))
        .route("/v1/fed/webapp/init", post(fed::h_webapp_init))
        .route("/v1/ice", get(turnsrv::ice))
        .route("/v1/rtc2/ice", get(rtc2_ice))
        .route("/v1/admin/stars", get(stars::admin_get).post(stars::admin_make))
        .route("/v1/admin/stars/boosty", get(stars::admin_boosty_get).post(stars::admin_boosty_set))
        .route("/v1/admin/smtp", get(admin_get_smtp).post(admin_set_smtp))
        .route("/v1/admin/smtp/test", post(admin_test_smtp))
        .route("/v1/admin/telegram", get(packs::admin_get).post(packs::admin_set))
        .route("/v1/admin/telegram/net", get(tgnet::admin_get).post(tgnet::admin_set))
        .route("/v1/admin/telegram/net/test", post(tgnet::admin_test))
        .route("/v1/admin/packs/import", post(packs::admin_import))
        .route("/v1/admin/packs/upload", post(packs::admin_upload).layer(DefaultBodyLimit::max(packs::UPLOAD_LIMIT)))
        .route("/v1/admin/packs/:name", get(packs::admin_manifest).delete(packs::admin_delete))
        .route("/v1/admin/packs/:name/rules", post(packs::admin_rules))
        .route("/v1/admin/packs/:name/file/:file", axum::routing::delete(packs::admin_remove_file))
        .route("/v1/admin/music", get(music::admin_get).post(music::admin_set))
        .route("/v1/admin/music/test", post(music::admin_test))
        .route("/v1/music", get(music::info))
        .route("/v1/music/rest/:method", get(music::rest))
        .route("/v1/music/stream/:id", get(music::stream))
        .route("/v1/music/download/:id", get(music::download))
        .route("/v1/music/cover/:id", get(music::cover))
        .route("/v1/packs", get(packs::list))
        .route("/v1/me/sticker-packs", get(packs::owned::list_owned).post(packs::owned::publish).layer(DefaultBodyLimit::max(packs::owned::BODY_LIMIT)))
        .route("/v1/me/sticker-packs/:name", axum::routing::put(packs::owned::replace).delete(packs::owned::unpublish).layer(DefaultBodyLimit::max(packs::owned::BODY_LIMIT)))
        .route("/v1/packs/import", post(packs::import_http))
        .route("/v1/packs/:name", get(packs::manifest))
        .route("/v1/packs/:name/refresh", post(packs::refresh_http))
        .route("/v1/packs/:name/:file", get(packs::file))
        .route("/v1/auth/challenge", post(auth::challenge))
        .route("/v1/auth/verify",    post(auth::verify))
        .route("/v1/auth/email/request", post(email_request))
        .route("/v1/auth/email/verify",  post(email_verify))
        .route("/v1/auth/email/poll",    post(email_poll))
        .route("/v1/auth/email/link/:token", get(email_link_page).post(email_link_confirm))
        .route("/v1/users/register",     post(register_user))
        .route("/v1/users/signup",       post(signup_user))
        .route("/v1/users/signin",       post(signin_user))
        .route("/v1/me/cezeos-proof", post(cezeos::proof))
        .route("/v1/me/cezeos-cosmetics", get(cezeos::cosmetics))
        .route("/v1/me/cezeos-crosspost", post(cezeos::crosspost))
        .route("/v1/me/cezeos-share", post(cezeos::share))
        .route("/v1/cezeos/telegram-lookup", post(cezeos::telegram_lookup))
        .route("/v1/me/backup",          get(backup_mine))
        .route("/v1/me/pass",            post(pass_create))
        .route("/v1/me/devlist",         axum::routing::put(devlist_put))
        .route("/v1/devlist/:user",      get(devlist_get))
        .route("/v1/me/tg",              post(tg_link).delete(tg_unlink))
        .route("/v1/auth/tg/start",      post(tglogin::start))
        .route("/v1/auth/tg/poll",       post(tglogin::poll))
        .route("/v1/users/search",       get(search_users))
        .route("/v1/groups/search", get(search_groups))
        .route("/v1/groups/by-name/:name", get(group_by_name))
        .route("/v1/groups/name", post(set_group_name))
        .route("/v1/users/login",        post(login_user))
        .route("/v1/users/reset",        post(reset_password))
        .route("/v1/webapp/init",        post(webapp_init))
        .route("/v1/capsules",           get(capsules_mine).put(capsule_put))
        .route("/v1/capsules/:id/open",  post(capsule_open))
        .route("/v1/capsules/:id/stop",  post(capsule_stop))
        .route("/v1/webapp/menu/:bot",   get(webapp_menu))
        .route("/v1/webapp/commands/:bot", get(webapp_commands))
        .route("/v1/me/recovery",        get(recovery_get).put(recovery_put))
        .route("/v1/me/security",        get(security_get).put(security_put))
        .route("/v1/me/2fa/setup",       post(totp_setup))
        .route("/v1/me/2fa/enable",      post(totp_enable))
        .route("/v1/me/2fa/disable",     post(totp_disable))
        .route("/v1/me/2fa/backup",      post(totp_backup))
        .route("/v1/devices/:user",      get(get_devices))
        .route("/v1/me/devices",         get(my_devices))
        .route("/v1/me/push",            post(push_set).delete(push_unset))
        .route("/v1/me/push/inbox",      get(push_inbox))
        .route("/v1/me/username",        post(change_username))
        .route("/v1/me",                 get(whoami))
        .route("/v1/users/by-id/:uid",   get(user_by_id))
        .route("/v1/me/devices/:id",     post(rename_device).delete(remove_device))
        .route("/v1/users/:user/password", post(set_password))
        .route("/v1/users/:user/profile", get(get_profile).post(update_profile))
        .route(
            "/v1/users/:user/media/:kind",
            get(get_profile_media).post(put_profile_media).delete(delete_profile_media)
                .layer(DefaultBodyLimit::max(directory::PROFILE_MEDIA_LIMIT + 1024)),
        )
        .route("/v1/users/:user/media_acl", post(put_media_acl))
        .route("/v1/games/search",       get(games_search))
        .route("/v1/games/icon/:id",     get(games_icon))
        .route("/v1/games/cover/:id",    get(games_cover))
        .route("/v1/bot/register",       post(bot_register))
        .route("/v1/bot/register-strict-v1", post(bot_register_strict))
        .route("/v1/bot/list",           get(bot_list))
        .route("/v1/bot/updates",        get(bot_updates))
        .route("/v1/bot/send",           post(bot_send))
        .route("/v1/bot/me",             get(bot_me))
        .route("/v1/bot/call/:method",   post(botx::call))
        .route("/v1/bot/edit",           post(botx::edit))
        .route("/v1/bot/broadcast",      post(botx::broadcast))
        .route("/v1/bot/contacts",       get(botx::contacts))
        .route("/v1/bot/user/:name",     get(botx::user))
        .route("/v1/bot/commands",       get(botx::commands_get).post(botx::commands_set).delete(botx::commands_delete))
        .route("/v1/bot/webhook",        get(botx::webhook_get).post(botx::webhook_set).delete(botx::webhook_delete))
        .route("/v1/bot/profile",        get(botx::profile_get).post(botx::profile_set))
        .route("/v1/bot/stats",          get(botx::stats))
        .route("/v1/bot/:name",          axum::routing::delete(bot_delete))
        .route("/v1/botmaker/owned/:name", get(botmaker::owner_get).put(botmaker::owner_put).delete(botmaker::owner_delete))
        .route("/v1/botmaker/spec",      get(botmaker::spec_get).put(botmaker::spec_put).delete(botmaker::spec_delete))
        .route("/v1/backup", axum::routing::put(backup_put).get(backup_meta).delete(backup_delete)
            .layer(DefaultBodyLimit::max(BACKUP_LIMIT + 1024)))
        .route("/v1/backup/fetch", post(backup_fetch))
        .route("/v1/me/hist",            get(hist_list))
        .route("/v1/me/processing", get(paid::capabilities))
        .route("/v1/me/translate", post(paid::translate))
        .route("/v1/me/speech", post(paid::speech).layer(DefaultBodyLimit::max(paid::AUDIO_LIMIT)))
        .route("/v1/me/quota",           get(me_quota))
        .route("/v1/me/hist/:k",         get(hist_get).put(hist_put).layer(DefaultBodyLimit::max(HIST_RECORD_LIMIT + 1024)))
        .route("/v1/admin/fed/invite", get(admin_fed_invite))
        .route("/v1/admin/invites",    get(admin_invites).post(admin_invite_new))
        .route("/v1/admin/invites/:code", axum::routing::delete(admin_invite_del))
        .route("/v1/admin/fed/join", post(admin_fed_join))
        .route("/v1/admin/servers", get(admin_servers))
        .route("/v1/admin/federation", get(admin_get_fed).post(admin_set_fed))
        .route("/v1/admin/fed/rotate", post(admin_fed_rotate))
        .route("/v1/admin/fed/revoke", post(admin_fed_revoke))
        .route("/v1/admin/fed/admit", post(admin_fed_admit))
        .route("/v1/admin/fed/auth", post(admin_fed_auth))
        .route("/v1/admin/fed/resync", post(admin_fed_resync))
        .route("/v1/me/seal", get(seal_get).put(seal_put))
        .route("/v1/me/password",      post(password_change))
        .route("/v1/bundle/:user",   post(upload_bundle).get(fetch_bundle))
        .route("/v1/ws",             get(ws_upgrade))
        // Telegram Bot API: /bot<token>/<method> (see tgapi.rs).
        .route("/:bot/:method",      get(tgapi::handle).post(tgapi::handle)
            .layer(DefaultBodyLimit::max(20 * 1024 * 1024)))
        .route(
            "/v1/blob/:cid",
            post(upload_blob).get(fetch_blob).head(has_blob)
                .layer(DefaultBodyLimit::max(BLOB_LIMIT)),
        )
        .route("/v1/blob-upload/:cid", axum::routing::put(blob_upload::put)
            .layer(DefaultBodyLimit::max(aqua_core::file_transfer::UPLOAD_PART_SIZE)))
        // Everything else: the optional website (AQUA_SITE_DIR, see site.rs).
        // Answers to v2-signed federation requests are signed back (fed.rs).
        .merge(fed::routes().layer(axum::middleware::from_fn_with_state(state.clone(), fed::sign_answers)))
        .fallback(site::fallback)
        .layer(axum::middleware::from_fn(version_gate))
        .with_state(state)
}

/// First 8 bytes of an identity DH pubkey, hex-encoded. Handy for logs.
fn short_hex(bytes: &[u8]) -> String {
    hex::encode(&bytes[..bytes.len().min(8)])
}

/// Run the relay inside another program — the app's "Server on this device"
/// (a phone or PC hosting its own relay). The caller sets the working
/// directory first: the relay keeps its files (database, blobs, settings)
/// relative to it, exactly like the standalone binary.
pub async fn serve_embedded(
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(7777);
    let everywhere = listener.local_addr().map(|a| a.ip().is_unspecified()).unwrap_or(false);
    ONCE.call_once(|| {
        packs::spawn_default_imports();
        packs::spawn_scan_all();
        public::spawn(port, everywhere, false);
        turnsrv::spawn();
    });
    let state = AppState::new();
    state.blobs.spawn_sweeper();
    fed::spawn_sync(state.clone());
    tgapi::resume_webhooks(state.clone());
    music::spawn_bot(state.clone());
    verify::spawn_bot(state.clone());
    stars::spawn(state.clone());
    botmaker::spawn(state.clone());
    quota::spawn(state.clone());
    // Stopped: the files stay (blobstore.rs).
    let r = axum::serve(listener, app(state).into_make_service_with_connect_info::<std::net::SocketAddr>()).with_graceful_shutdown(shutdown).await;
    // Used signatures on disk, marked clean (replay.rs).
    replay::Replay::shutdown_all();
    r
}

#[cfg(test)]
mod version_tests {
    use super::*;

    #[test]
    fn versions_before_the_minimum_are_refused() {
        for v in ["1.21.0-23", "1.21.0-24", "1.21.1", "1.21.11", "1.22.0", "2.0.0", "v1.21.0-23"] {
            assert!(version_ok(v), "{v}");
        }
        for v in ["1.21.0-22", "1.21.0", "1.2.0", "1.1.0-7", "1.1.9", "1.0.62", "0.9.0", "", "garbage"] {
            assert!(!version_ok(v), "{v}");
        }
        // Relays: the federation minimum stays 1.2.0.
        for v in ["1.2.0", "1.21.0-22", "1.21.0-23"] {
            assert!(relay_version_ok(v), "{v}");
        }
        for v in ["1.1.9", "", "garbage"] {
            assert!(!relay_version_ok(v), "{v}");
        }
        let mut h = axum::http::HeaderMap::new();
        h.insert(header::USER_AGENT, "aqua-client-core/1.2.0".parse().unwrap());
        assert_eq!(caller_version(&h, None).as_deref(), Some("1.2.0"));
        assert_eq!(caller_version(&axum::http::HeaderMap::new(), Some("user=a&token=b&v=1.1.0-7")).as_deref(), Some("1.1.0-7"));
        assert!(caller_version(&axum::http::HeaderMap::new(), Some("user=a")).is_none());
    }
}

#[cfg(test)]
mod invite_tests {
    use super::{AdminConfig, Invite};

    #[test]
    fn an_invitation_lets_its_number_of_people_in() {
        let mut c = AdminConfig { invite_only: true, allow: vec![], optional_2fa: false, quotas: None, invites: vec![Invite { code: "abc123def456".into(), uses: 1, expires: 0, note: String::new() }] };
        assert!(!c.permits("a@x.com"));
        assert!(!c.redeem("wrong", "a@x.com"));
        assert!(c.redeem("abc123def456", "A@x.com"));
        assert!(c.permits("a@x.com"), "the email is on the list now");
        assert!(!c.redeem("abc123def456", "b@x.com"), "used up");
        c.invites.push(Invite { code: "old0000000000".into(), uses: 5, expires: 1, note: String::new() });
        assert!(!c.redeem("old0000000000", "b@x.com"), "expired");
    }
}
