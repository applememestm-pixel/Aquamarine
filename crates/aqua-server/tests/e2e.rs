//! End-to-end integration test.
//!
//! Boots the real server on an ephemeral port, then drives two clients
//! (Alice and Bob) through the full flow:
//!
//! * `POST /v1/auth/challenge` → receive nonce
//! * sign the nonce with the identity Ed25519 key
//! * `POST /v1/auth/verify`    → receive bearer token
//! * `POST /v1/bundle/:user`   (authenticated) → publish prekey bundle
//! * open WebSocket with `?token=...`
//! * fetch peer's bundle over HTTP
//! * exchange the X3DH initial message
//! * decrypt on the responder
//! * swap several subsequent Double-Ratchet-encrypted messages
//!
//! This is the acceptance test for "the crypto layer plus the auth
//! layer plus the wire format plus the server all work together."

use std::{collections::HashMap, net::SocketAddr, time::Duration};

use aqua_core::{
    keys::{
        IdentityKeyPair, OneTimePreKey, OneTimePreKeyPublic, PreKeyBundle, PreKeyId,
        SignedPreKey,
    },
    session::Session,
};
use aqua_server::{
    app,
    auth::{ChallengeRequest, ChallengeResponse, VerifyRequest, VerifyResponse},
    AppState, BundleUpload, PayloadKind, RelayMessage,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

/// HTTP as the app does it: it says its version (the relay refuses apps
/// older than 1.2.0).
fn test_http() -> reqwest::Client {
    reqwest::Client::builder().user_agent(concat!("aqua-client-core/", env!("CARGO_PKG_VERSION"))).build().unwrap()
}

async fn spawn_server() -> SocketAddr {
    // A fresh directory DB per test run (not the repo's aqua-directory.sqlite,
    // which kept "owner" from the last run and failed the register step).
    static DB: std::sync::Once = std::sync::Once::new();
    DB.call_once(|| {
        let p = std::env::temp_dir().join(format!("aqua-e2e-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&p);
        std::env::set_var("AQUA_DIR_DB", p);
        // Codes in API answers: tests have no mail server (explicit since 1.21.0-21).
        std::env::set_var("AQUA_DEV_CODES", "1");
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    // Open signup: the e2e test exercises the raw relay with ad-hoc
    // usernames that are never email-registered.
    let state = AppState::new_open();
    tokio::spawn(async move {
        axum::serve(listener, app(state)).await.unwrap();
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    addr
}

async fn delay_blob_upload(req: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    if req.uri().path().starts_with("/v1/blob-upload/") {
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
    next.run(req).await
}

async fn spawn_slow_upload_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let state = AppState::new_open();
    tokio::spawn(async move {
        axum::serve(listener, app(state).layer(axum::middleware::from_fn(delay_blob_upload))).await.unwrap();
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    addr
}

struct Client {
    _id: String,
    identity: IdentityKeyPair,
    spks: HashMap<PreKeyId, SignedPreKey>,
    opks: HashMap<PreKeyId, OneTimePreKey>,
    token: String,
}

impl Client {
    fn new(id: &str) -> Self {
        Self {
            _id: id.into(),
            identity: IdentityKeyPair::generate(),
            spks: HashMap::new(),
            opks: HashMap::new(),
            token: String::new(),
        }
    }

    fn fresh_bundle(&mut self, n_opks: u32) -> BundleUpload {
        let spk = SignedPreKey::generate(1, &self.identity);
        let spk_pub = spk.public();
        self.spks.insert(spk.id, spk);
        let mut opk_pubs: Vec<OneTimePreKeyPublic> = Vec::with_capacity(n_opks as usize);
        for i in 0..n_opks {
            let opk = OneTimePreKey::generate(i + 1);
            opk_pubs.push(opk.public());
            self.opks.insert(opk.id, opk);
        }
        BundleUpload {
            identity: self.identity.public(),
            signed_prekey: spk_pub,
            one_time_prekeys: opk_pubs,
        }
    }

    /// Run the challenge/verify flow and stash the resulting token.
    async fn login(&mut self, http: &reqwest::Client, base: &str) {
        // 1. Challenge.
        let chal_req = ChallengeRequest {
            identity_dh_pub: URL_SAFE_NO_PAD.encode(self.identity.public().dh_pub.as_bytes()),
        };
        let chal: ChallengeResponse = http
            .post(format!("{base}/v1/auth/challenge"))
            .json(&chal_req)
            .send().await.unwrap()
            .json().await.unwrap();

        // 2. Sign the raw nonce bytes.
        let nonce_bytes = URL_SAFE_NO_PAD.decode(&chal.nonce).unwrap();
        let sig = self.identity.sign.sign(&nonce_bytes);

        // 3. Verify.
        let verify_req = VerifyRequest {
            identity: self.identity.public(),
            nonce: chal.nonce.clone(),
            signature: URL_SAFE_NO_PAD.encode(sig),
            dh_proof: aqua_client_core::transport::sign_in_proof(&self.identity, &nonce_bytes, chal.server_eph.as_deref()).unwrap(),
        };
        let resp = http
            .post(format!("{base}/v1/auth/verify"))
            .json(&verify_req)
            .send().await.unwrap();
        assert!(resp.status().is_success(), "verify failed: {}", resp.status());
        let vr: VerifyResponse = resp.json().await.unwrap();
        assert!(!vr.token.is_empty());
        self.token = vr.token;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn full_authenticated_e2e_conversation() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();

    // ------- 1. Both parties log in and get tokens -------
    let mut alice = Client::new("alice");
    let mut bob = Client::new("bob");
    alice.login(&http, &base).await;
    bob.login(&http, &base).await;
    assert_ne!(alice.token, bob.token);

    // ------- 2. Publish bundles (authenticated) -------
    let a_bundle = alice.fresh_bundle(3);
    let b_bundle = bob.fresh_bundle(3);
    let r = http
        .post(format!("{base}/v1/bundle/alice"))
        .bearer_auth(&alice.token)
        .json(&a_bundle)
        .send().await.unwrap();
    assert!(r.status().is_success(), "alice bundle upload: {}", r.status());
    let r = http
        .post(format!("{base}/v1/bundle/bob"))
        .bearer_auth(&bob.token)
        .json(&b_bundle)
        .send().await.unwrap();
    assert!(r.status().is_success(), "bob bundle upload: {}", r.status());

    // ------- 2b. Username squat: an attacker with their own token tries
    // ------- to claim "alice" — must be refused. Use a throwaway
    // ------- identity so Bob's real prekey secrets are left alone.
    {
        let mut squatter = Client::new("mallory");
        squatter.login(&http, &base).await;
        let bundle = squatter.fresh_bundle(0);
        let r = http
            .post(format!("{base}/v1/bundle/alice"))
            .bearer_auth(&squatter.token)
            .json(&bundle)
            .send().await.unwrap();
        assert_eq!(r.status(), reqwest::StatusCode::FORBIDDEN);
    }

    // ------- 3. Open WebSockets with tokens -------
    let (mut a_ws, _) = tokio_tungstenite::connect_async(format!(
        "ws://{addr}/v1/ws?user=alice&token={}&v=1.21.0-23",
        alice.token
    )).await.unwrap();
    let (mut b_ws, _) = tokio_tungstenite::connect_async(format!(
        "ws://{addr}/v1/ws?user=bob&token={}&v=1.21.0-23",
        bob.token
    )).await.unwrap();

    // WS with no token → refused.
    let bad = tokio_tungstenite::connect_async(format!("ws://{addr}/v1/ws?user=alice&token=&v=1.21.0-23")).await;
    assert!(bad.is_err(), "empty token must be rejected");

    // ------- 4. Alice fetches Bob's bundle (public; a one-time prekey only
    // for a signed-in caller, AQUA-SEC-007) -------
    let anon: PreKeyBundle = http.get(format!("{base}/v1/bundle/bob")).send().await.unwrap().json().await.unwrap();
    assert!(anon.one_time_prekey.is_none());
    let bob_bundle: PreKeyBundle = http
        .get(format!("{base}/v1/bundle/bob"))
        .bearer_auth(&alice.token)
        .send().await.unwrap()
        .json().await.unwrap();
    assert!(bob_bundle.verify().is_ok());
    let bob_used_opk_id = bob_bundle.one_time_prekey.as_ref().map(|o| o.id).unwrap();

    // ------- 5. Alice starts the session and sends the initial message -------
    let first_send = std::time::Instant::now();
    let (mut alice_sess, initial) =
        Session::start_as_initiator(&alice.identity, &bob_bundle, b"hi bob, this is alice").unwrap();
    let payload = bincode::serialize(&initial).unwrap();
    let relay = RelayMessage {
        from: String::new(),
        to: "bob".into(),
        payload,
        kind: PayloadKind::Initial,
        ts: None,
        id: None,
    };
    a_ws.send(Message::Binary(serde_json::to_vec(&relay).unwrap().into())).await.unwrap();

    // ------- 6. Bob decrypts -------
    let incoming = recv_relay(&mut b_ws).await;
    assert_eq!(incoming.from, "alice");
    assert_eq!(incoming.kind, PayloadKind::Initial);
    // The relay stamps when it got it (the client sent none).
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    assert!(incoming.ts.is_some_and(|t| (now_ms - t).abs() < 60_000), "ts: {:?}", incoming.ts);
    let incoming_initial: aqua_core::wire::InitialMessage =
        bincode::deserialize(&incoming.payload).unwrap();
    let spk = bob.spks.remove(&1).unwrap();
    let opk = incoming_initial.used_opk_id.and_then(|id| bob.opks.remove(&id));
    assert_eq!(incoming_initial.used_opk_id, Some(bob_used_opk_id));
    let (mut bob_sess, first_plain) =
        Session::accept_initial(&bob.identity, spk, opk, &incoming_initial).unwrap();
    assert_eq!(first_plain, b"hi bob, this is alice");

    // ------- 7. Ping-pong -------
    let first_ms = first_send.elapsed().as_secs_f64() * 1_000.0;
    let mut a_to_b = Vec::new();
    let mut b_to_a = Vec::new();
    for i in 0..40 {
        let sent = std::time::Instant::now();
        let m = format!("bob->alice #{i}");
        let env = bob_sess.encrypt(m.as_bytes()).unwrap();
        b_ws.send(Message::Binary(serde_json::to_vec(&RelayMessage {
            from: String::new(),
            to: "alice".into(),
            payload: bincode::serialize(&env).unwrap(),
            kind: PayloadKind::Envelope,
            ts: None,
            id: None,
        }).unwrap().into())).await.unwrap();
        let got = recv_relay(&mut a_ws).await;
        assert_eq!(got.from, "bob");
        let env: aqua_core::wire::Envelope = bincode::deserialize(&got.payload).unwrap();
        assert_eq!(alice_sess.decrypt(&env).unwrap(), m.as_bytes());
        b_to_a.push(sent.elapsed());

        let sent = std::time::Instant::now();
        let m = format!("alice->bob #{i}");
        let env = alice_sess.encrypt(m.as_bytes()).unwrap();
        a_ws.send(Message::Binary(serde_json::to_vec(&RelayMessage {
            from: String::new(),
            to: "bob".into(),
            payload: bincode::serialize(&env).unwrap(),
            kind: PayloadKind::Envelope,
            ts: None,
            id: None,
        }).unwrap().into())).await.unwrap();
        let got = recv_relay(&mut b_ws).await;
        assert_eq!(got.from, "alice");
        let env: aqua_core::wire::Envelope = bincode::deserialize(&got.payload).unwrap();
        assert_eq!(bob_sess.decrypt(&env).unwrap(), m.as_bytes());
        a_to_b.push(sent.elapsed());
    }
    eprintln!("first encrypted delivery with session setup: {first_ms:.2} ms");
    for (name, samples) in [("alice->bob", &mut a_to_b), ("bob->alice", &mut b_to_a)] {
        samples.sort_unstable();
        let percentile = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1].as_secs_f64() * 1_000.0;
        eprintln!("{name}: {} verified messages, p50 {:.2} ms, p95 {:.2} ms", samples.len(), percentile(50), percentile(95));
    }

    use aqua_core::file_transfer::{decrypt_file, encrypt_file};
    for size in [256 * 1024, 1024 * 1024, 4 * 1024 * 1024] {
        let input = vec![0x53; size];
        let sent = std::time::Instant::now();
        let (envelope, ciphertext) = encrypt_file(&input, "fixture.bin", None).unwrap();
        let url = format!("{base}/v1/blob/{}", envelope.cid);
        http.post(&url).query(&[("plain_size", size)]).bearer_auth(&alice.token)
            .body(ciphertext).send().await.unwrap().error_for_status().unwrap();
        let upload_ms = sent.elapsed().as_secs_f64() * 1_000.0;

        let received = std::time::Instant::now();
        let ciphertext = http.get(&url).bearer_auth(&bob.token).send().await.unwrap()
            .error_for_status().unwrap().bytes().await.unwrap();
        let plaintext = decrypt_file(&envelope, &ciphertext).unwrap();
        let download_ms = received.elapsed().as_secs_f64() * 1_000.0;
        assert_eq!(plaintext, input);
        eprintln!("attachment {size} bytes: encrypt + upload {upload_ms:.2} ms, download + decrypt {download_ms:.2} ms");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resumable_circle_upload_reports_relay_confirmed_progress_and_roundtrips() {
    let addr = spawn_slow_upload_server().await;
    let base = format!("http://{addr}");
    let identity = IdentityKeyPair::generate();
    let (transport, _incoming) = aqua_client_core::Transport::connect(&base, "circleprogress", &identity)
        .await.expect("connect test account to local relay");

    let dir = tempfile::tempdir().unwrap();
    use std::io::Write as _;
    let fixtures: Vec<std::path::PathBuf> = std::env::var_os("AQUA_CIRCLE_VIDEO_FIXTURES")
        .map(|value| std::env::split_paths(&value).collect()).unwrap_or_default();
    let inputs = if fixtures.is_empty() {
        // Portable fallback keeps CI independent from ffmpeg. Large enough
        // to exercise multiple relay parts and monotonic confirmed offsets.
        let p = dir.path().join("circle-test.webm");
        let mut f = std::fs::File::create(&p).unwrap();
        f.write_all(&(0..10 * 1024 * 1024).map(|i| (i % 251) as u8).collect::<Vec<_>>()).unwrap();
        vec![p]
    } else { fixtures };

    for input in inputs {
        let size = std::fs::metadata(&input).unwrap().len();
        let filename = input.file_name().unwrap().to_string_lossy().into_owned();
        let sealed_path = dir.path().join(format!("{filename}.sealed"));
        let mut sealed = std::fs::File::create(&sealed_path).unwrap();
        let envelope = aqua_core::file_transfer::encrypt_file_to(
            std::fs::File::open(&input).unwrap(), &mut sealed, size,
            &filename, Some("video/mp4".into()), Some("circle".into()),
        ).unwrap();
        sealed.flush().unwrap();
        drop(sealed);

        // Exercise cancel/resume only with the 30-second fixture, which is
        // larger than one relay part. A short upload may be fully committed
        // by the time its first acknowledgement reaches the client.
        if size < 2 * 1024 * 1024 {
            let mut stop_after_ack = false;
            let completed = transport.upload_blob_resumable(&envelope, &sealed_path, "video", |sent, _| {
                if sent > 0 { stop_after_ack = true; }
                !stop_after_ack
            }).await;
            assert!(completed.is_ok(), "cancel after final relay acknowledgement is too late to reverse completion");
        } else if size > 5 * 1024 * 1024 {
            let mut stop_after_ack = false;
            let stopped = transport.upload_blob_resumable(&envelope, &sealed_path, "video", |sent, _| {
                if sent > 0 { stop_after_ack = true; }
                !stop_after_ack
            }).await;
            assert!(stopped.is_err(), "cancellation should stop after an incomplete relay-confirmed part");
        }

        let progress = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = progress.clone();
        let upload_started = std::time::Instant::now();
        transport.upload_blob_resumable(&envelope, &sealed_path, "video", move |sent, total| {
            observed.lock().unwrap().push((sent, total));
            true
        }).await.expect("resumable upload");
        let upload_ms = upload_started.elapsed().as_secs_f64() * 1_000.0;
        let progress = progress.lock().unwrap().clone();
        assert!(progress.len() >= 2, "expected relay-confirmed progress, got {progress:?}");
        assert!(progress.iter().all(|(sent, total)| *sent <= *total && *total == std::fs::metadata(&sealed_path).unwrap().len()));
        assert!(progress.windows(2).all(|w| w[0].0 <= w[1].0), "progress went backwards: {progress:?}");
        assert_eq!(progress.last().unwrap().0, progress.last().unwrap().1);
        eprintln!("{}: {size} bytes, relay-confirmed offsets {} times, upload {:.1} ms", filename, progress.len(), upload_ms);

        let downloaded = transport.download_blob(&envelope.cid).await.expect("download from test relay");
        let mut plain = Vec::new();
        aqua_core::file_transfer::decrypt_file_to(&envelope, std::io::Cursor::new(downloaded), &mut plain).unwrap();
        assert_eq!(plain, std::fs::read(input).unwrap());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bundle_upload_without_token_is_refused() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let mut alice = Client::new("alice");
    let bundle = alice.fresh_bundle(1);
    let r = http
        .post(format!("{base}/v1/bundle/alice"))
        .json(&bundle)
        .send().await.unwrap();
    assert_eq!(r.status(), reqwest::StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn verify_rejects_wrong_signature() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let alice = IdentityKeyPair::generate();
    let attacker = IdentityKeyPair::generate();

    // Get a nonce as Alice.
    let chal: ChallengeResponse = http
        .post(format!("{base}/v1/auth/challenge"))
        .json(&ChallengeRequest {
            identity_dh_pub: URL_SAFE_NO_PAD.encode(alice.public().dh_pub.as_bytes()),
        })
        .send().await.unwrap()
        .json().await.unwrap();

    // Attacker signs with a different key but claims Alice's identity.
    let nonce_bytes = URL_SAFE_NO_PAD.decode(&chal.nonce).unwrap();
    let sig = attacker.sign.sign(&nonce_bytes);
    let r = http
        .post(format!("{base}/v1/auth/verify"))
        .json(&VerifyRequest {
            identity: alice.public(),
            nonce: chal.nonce,
            signature: URL_SAFE_NO_PAD.encode(sig),
            dh_proof: None,
        })
        .send().await.unwrap();
    assert!(r.status().is_client_error(), "must reject wrong signature");
}

/// Fresh challenge for `dh`: (nonce string, nonce bytes, server one-off key).
async fn challenge_for(http: &reqwest::Client, base: &str, id: &IdentityKeyPair) -> (String, Vec<u8>, Option<String>) {
    let chal: ChallengeResponse = http
        .post(format!("{base}/v1/auth/challenge"))
        .json(&ChallengeRequest { identity_dh_pub: URL_SAFE_NO_PAD.encode(id.public().dh_pub.as_bytes()) })
        .send().await.unwrap()
        .json().await.unwrap();
    let bytes = URL_SAFE_NO_PAD.decode(&chal.nonce).unwrap();
    (chal.nonce, bytes, chal.server_eph)
}

/// AQUA-SEC-001 regression: knowing a victim's public X25519 key (anyone can
/// read it from /v1/bundle) must not be enough for a token. Before the fix
/// the attacker's own Ed25519 key passed, with `identity = {attacker sign,
/// victim dh}`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn token_forgery_with_foreign_signing_key_is_refused() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let victim = IdentityKeyPair::generate();
    let attacker = IdentityKeyPair::generate();
    let forged = aqua_core::IdentityPublic { sign_pub: attacker.public().sign_pub, dh_pub: victim.public().dh_pub };

    // 1) The old attack: a valid signature by the attacker's key, no proof.
    let (nonce, bytes, eph) = challenge_for(&http, &base, &victim).await;
    assert!(eph.is_some(), "relay must hand out a one-off key");
    let r = http.post(format!("{base}/v1/auth/verify"))
        .json(&VerifyRequest { identity: forged.clone(), nonce, signature: URL_SAFE_NO_PAD.encode(attacker.sign.sign(&bytes)), dh_proof: None })
        .send().await.unwrap();
    assert_eq!(r.status(), reqwest::StatusCode::UNAUTHORIZED, "no proof → no token");

    // 2) A proof made with the attacker's X25519 secret doesn't fit the victim's key.
    let (nonce, bytes, eph) = challenge_for(&http, &base, &victim).await;
    let proof = aqua_client_core::transport::sign_in_proof(&attacker, &bytes, eph.as_deref()).unwrap();
    let r = http.post(format!("{base}/v1/auth/verify"))
        .json(&VerifyRequest { identity: forged.clone(), nonce, signature: URL_SAFE_NO_PAD.encode(attacker.sign.sign(&bytes)), dh_proof: proof })
        .send().await.unwrap();
    assert_eq!(r.status(), reqwest::StatusCode::UNAUTHORIZED, "proof of another key → no token");

    // 3) A random proof.
    let (nonce, bytes, _) = challenge_for(&http, &base, &victim).await;
    let r = http.post(format!("{base}/v1/auth/verify"))
        .json(&VerifyRequest { identity: forged.clone(), nonce, signature: URL_SAFE_NO_PAD.encode(attacker.sign.sign(&bytes)), dh_proof: Some(URL_SAFE_NO_PAD.encode([7u8; 32])) })
        .send().await.unwrap();
    assert_eq!(r.status(), reqwest::StatusCode::UNAUTHORIZED);

    // 4) The real owner still signs in, and the proven pair is then kept.
    let mut owner = Client::new("victim");
    owner.identity = victim;
    owner.login(&http, &base).await;
    assert!(!owner.token.is_empty());

    // 5) A nonce answered once can't be answered again.
    let (nonce, bytes, eph) = challenge_for(&http, &base, &owner.identity).await;
    let proof = aqua_client_core::transport::sign_in_proof(&owner.identity, &bytes, eph.as_deref()).unwrap();
    let req = VerifyRequest { identity: owner.identity.public(), nonce, signature: URL_SAFE_NO_PAD.encode(owner.identity.sign.sign(&bytes)), dh_proof: proof };
    let r1 = http.post(format!("{base}/v1/auth/verify")).json(&req).send().await.unwrap();
    assert!(r1.status().is_success());
    let r2 = http.post(format!("{base}/v1/auth/verify")).json(&req).send().await.unwrap();
    assert!(r2.status().is_client_error(), "replayed verify must fail");
}

/// AQUA-SEC-001: a token holder can't put a bundle whose Ed25519 key isn't
/// the one proven at sign-in (peers would trust a prekey signed by it).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bundle_with_unproven_signing_key_is_refused() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let mut alice = Client::new("alice");
    alice.login(&http, &base).await;
    // Same X25519 key, someone else's Ed25519 key (and an SPK it signed).
    let mixed = IdentityKeyPair {
        sign: IdentityKeyPair::generate().sign,
        dh: aqua_core::crypto::DhSecret::from_bytes(alice.identity.dh.to_bytes()),
    };
    let bundle = BundleUpload {
        identity: mixed.public(),
        signed_prekey: SignedPreKey::generate(9, &mixed).public(),
        one_time_prekeys: Vec::new(),
    };
    let r = http.post(format!("{base}/v1/bundle/alice"))
        .bearer_auth(&alice.token)
        .json(&bundle)
        .send().await.unwrap();
    assert_eq!(r.status(), reqwest::StatusCode::FORBIDDEN);
}

async fn recv_relay(
    ws: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
) -> RelayMessage {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("timed out waiting for relay message")
            .expect("stream ended")
            .expect("ws error");
        match msg {
            Message::Binary(bytes) => return serde_json::from_slice(&bytes).unwrap(),
            Message::Text(text) => return serde_json::from_str(&text).unwrap(),
            Message::Ping(_) | Message::Pong(_) => continue,
            other => panic!("unexpected ws frame: {other:?}"),
        }
    }
}

/// Public avatar / banner: owner uploads over HTTP, anyone fetches by
/// username, the version shows up on the profile card, strangers are
/// refused, extras round-trip.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn profile_media_is_public_and_owner_only() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();

    let mut owner = Client::new("owner");
    let mut other = Client::new("other");
    owner.login(&http, &base).await;
    other.login(&http, &base).await;

    // Register "owner" via the email ticket flow (dev codes are on in tests).
    let code: serde_json::Value = http.post(format!("{base}/v1/auth/email/request"))
        .json(&serde_json::json!({ "email": "o@x.com" })).send().await.unwrap().json().await.unwrap();
    let code = code["dev_code"].as_str().unwrap().to_string();
    let t: serde_json::Value = http.post(format!("{base}/v1/auth/email/verify"))
        .json(&serde_json::json!({ "email": "o@x.com", "code": code })).send().await.unwrap().json().await.unwrap();
    let r = http.post(format!("{base}/v1/users/register")).bearer_auth(&owner.token)
        .json(&serde_json::json!({ "ticket": t["ticket"], "username": "owner", "display_name": "Owner", "password": "correct horse battery" }))
        .send().await.unwrap();
    let st = r.status();
    assert!(st.is_success(), "register: {} {}", st, r.text().await.unwrap_or_default());

    // Upload an avatar.
    let png = b"\x89PNG fake".to_vec();
    let r = http.post(format!("{base}/v1/users/owner/media/avatar")).bearer_auth(&owner.token)
        .header("content-type", "image/png").body(png.clone()).send().await.unwrap();
    assert!(r.status().is_success(), "upload: {}", r.status());
    let ver = r.json::<serde_json::Value>().await.unwrap()["ver"].as_i64().unwrap();
    assert!(ver > 0);

    // Anyone (no token) can fetch it; the card carries the version.
    let r = http.get(format!("{base}/v1/users/owner/media/avatar?v={ver}")).send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["content-type"], "image/png");
    assert_eq!(r.bytes().await.unwrap().to_vec(), png);
    let card: serde_json::Value = http.get(format!("{base}/v1/users/owner/profile")).send().await.unwrap().json().await.unwrap();
    assert_eq!(card["avatar_ver"].as_i64().unwrap(), ver);
    assert_eq!(card["banner_ver"].as_i64().unwrap(), 0);

    // A stranger can't overwrite it, and bad kinds / types are refused.
    let r = http.post(format!("{base}/v1/users/owner/media/avatar")).bearer_auth(&other.token)
        .header("content-type", "image/png").body("x").send().await.unwrap();
    assert_eq!(r.status(), 403);
    let r = http.post(format!("{base}/v1/users/owner/media/banner")).bearer_auth(&owner.token)
        .header("content-type", "text/html").body("<b>").send().await.unwrap();
    assert_eq!(r.status(), 400);
    let r = http.get(format!("{base}/v1/users/owner/media/bogus")).send().await.unwrap();
    assert_eq!(r.status(), 404);

    // Favourite track (audio) shows up on the card; audio isn't an avatar.
    let r = http.post(format!("{base}/v1/users/owner/media/music")).bearer_auth(&owner.token)
        .header("content-type", "audio/mpeg").body(vec![0xFFu8; 4096]).send().await.unwrap();
    assert!(r.status().is_success(), "music: {}", r.status());
    let card: serde_json::Value = http.get(format!("{base}/v1/users/owner/profile")).send().await.unwrap().json().await.unwrap();
    assert!(card["music_ver"].as_i64().unwrap() > 0);
    let r = http.post(format!("{base}/v1/users/owner/media/avatar")).bearer_auth(&owner.token)
        .header("content-type", "audio/mpeg").body(vec![0u8; 10]).send().await.unwrap();
    assert_eq!(r.status(), 400);
    // Animated banners must be light: a 4 MB GIF is refused, a small video is fine.
    let r = http.post(format!("{base}/v1/users/owner/media/banner")).bearer_auth(&owner.token)
        .header("content-type", "image/gif").body(vec![0u8; 4 * 1024 * 1024]).send().await.unwrap();
    assert_eq!(r.status(), 400);
    let r = http.post(format!("{base}/v1/users/owner/media/banner")).bearer_auth(&owner.token)
        .header("content-type", "video/webm").body(vec![0u8; 200 * 1024]).send().await.unwrap();
    assert!(r.status().is_success(), "video banner: {}", r.status());

    // Extras round-trip through the profile endpoint.
    let r = http.post(format!("{base}/v1/users/owner/profile")).bearer_auth(&owner.token)
        .json(&serde_json::json!({ "display_name": "Owner", "about": "hi", "extra": { "status": "online", "banner_a": "#123456" } }))
        .send().await.unwrap();
    assert!(r.status().is_success());
    let card: serde_json::Value = http.get(format!("{base}/v1/users/owner/profile")).send().await.unwrap().json().await.unwrap();
    assert_eq!(card["extra"]["banner_a"], "#123456");

    // Delete.
    let r = http.delete(format!("{base}/v1/users/owner/media/avatar")).bearer_auth(&owner.token).send().await.unwrap();
    assert_eq!(r.status(), 204);
    let r = http.get(format!("{base}/v1/users/owner/media/avatar")).send().await.unwrap();
    assert_eq!(r.status(), 404);
}

/// Bots: register → /me → long poll → reset token → delete. Also drives
/// the stdlib console bot (tools/aqua-console.py) when python3 exists.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bot_lifecycle_and_console_script() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let mut owner = Client::new("botowner");
    let mut other = Client::new("botother");
    owner.login(&http, &base).await;
    other.login(&http, &base).await;

    let reg = |name: &'static str| {
        let http = http.clone();
        let base = base.clone();
        let tok = owner.token.clone();
        async move {
            let v: serde_json::Value = http.post(format!("{base}/v1/bot/register")).bearer_auth(tok)
                .json(&serde_json::json!({ "username": name, "display_name": "Console Bot" }))
                .send().await.unwrap().json().await.unwrap();
            v["token"].as_str().unwrap().to_string()
        }
    };
    let token = reg("e2econsole").await;

    let me: serde_json::Value = http.get(format!("{base}/v1/bot/me?token={token}")).send().await.unwrap().json().await.unwrap();
    assert_eq!(me["username"], "e2econsole");
    assert_eq!(me["display_name"], "Console Bot");
    let list: serde_json::Value = http.get(format!("{base}/v1/bot/list")).bearer_auth(&owner.token).send().await.unwrap().json().await.unwrap();
    assert_eq!(list[0]["display_name"], "Console Bot");
    // The relay keeps only a hash: the list shows the last 4 characters.
    assert_eq!(list[0]["token"], "");
    assert_eq!(list[0]["hint"].as_str().unwrap(), &token[token.len() - 4..]);
    // The header form works too.
    let me2: serde_json::Value = http.get(format!("{base}/v1/bot/me")).header("Authorization", format!("Bot {token}"))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(me2["username"], "e2econsole");
    // Bots can't cold-message people who never wrote to them.
    let r = http.post(format!("{base}/v1/bot/send")).header("Authorization", format!("Bot {token}"))
        .json(&serde_json::json!({ "to": "botother", "text": "spam" })).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 403);
    let r = http.post(format!("{base}/v1/bot/send")).header("Authorization", format!("Bot {token}"))
        .json(&serde_json::json!({ "to": "e2econsole", "text": "x".repeat(5000) })).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 413);
    // Per-chat rate limit: a burst of 5, then 429.
    let mut codes = Vec::new();
    for i in 0..8 {
        let r = http.post(format!("{base}/v1/bot/send")).header("Authorization", format!("Bot {token}"))
            .json(&serde_json::json!({ "to": "e2econsole", "text": format!("n{i}") })).send().await.unwrap();
        codes.push(r.status().as_u16());
    }
    assert!(codes.contains(&429), "{codes:?}");
    // Drain those, and let the per-chat bucket refill for the checks below.
    let ups: serde_json::Value = http.get(format!("{base}/v1/bot/updates?token={token}&after=0")).send().await.unwrap().json().await.unwrap();
    let next = ups.as_array().unwrap().last().map(|u| u["id"].as_u64().unwrap() + 1).unwrap_or(0);
    let _ = http.get(format!("{base}/v1/bot/updates?token={token}&after={next}")).send().await.unwrap();
    tokio::time::sleep(Duration::from_secs(5)).await;

    // Long poll: empty after the timeout…
    let t0 = std::time::Instant::now();
    let ups: serde_json::Value = http.get(format!("{base}/v1/bot/updates?token={token}&after={next}&timeout=1")).send().await.unwrap().json().await.unwrap();
    assert_eq!(ups.as_array().unwrap().len(), 0);
    assert!(t0.elapsed() >= Duration::from_millis(900));
    // …and wakes up early when a message arrives (the bot writes to itself).
    let poll = {
        let http = http.clone();
        let url = format!("{base}/v1/bot/updates?token={token}&after={next}&timeout=20");
        tokio::spawn(async move { http.get(url).send().await.unwrap().json::<serde_json::Value>().await.unwrap() })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    let t1 = std::time::Instant::now();
    let r = http.post(format!("{base}/v1/bot/send"))
        .json(&serde_json::json!({ "token": token, "to": "e2econsole", "text": "hello" })).send().await.unwrap();
    assert!(r.status().is_success());
    let got = poll.await.unwrap();
    assert!(t1.elapsed() < Duration::from_secs(3));
    assert_eq!(got[0]["text"], "hello");

    // The console script, if python3 is around.
    if std::process::Command::new("python3").arg("--version").output().is_ok() {
        use std::io::Write;
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/aqua-console.py");
        let mut child = std::process::Command::new("python3")
            .args([script, "--server", &base, "--chat", "e2econsole"])
            .env("AQUA_BOT_TOKEN", &token)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        writeln!(stdin, "from the console").unwrap();
        tokio::time::sleep(Duration::from_millis(2000)).await;
        writeln!(stdin, "/quit").unwrap();
        drop(stdin);
        let out = tokio::task::spawn_blocking(move || child.wait_with_output().unwrap()).await.unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("Connected as @e2econsole"), "{text}");
        assert!(text.contains("hello"), "backlog not shown: {text}");
        assert!(text.contains("@e2econsole\u{1b}[0m: from the console"), "own message not echoed back: {text}");
    }

    // Reset: the old token dies.
    let token2 = reg("e2econsole").await;
    assert_ne!(token, token2);
    let r = http.get(format!("{base}/v1/bot/me?token={token}")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 401);

    // Only the owner can delete it.
    let r = http.delete(format!("{base}/v1/bot/e2econsole")).bearer_auth(&other.token).send().await.unwrap();
    assert!(!r.status().is_success());
    let r = http.delete(format!("{base}/v1/bot/e2econsole")).bearer_auth(&owner.token).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 204);
    let r = http.get(format!("{base}/v1/bot/me?token={token2}")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 401);
}

/// Backups: sign up with a hashed password, upload a sealed backup, then a
/// "new device" fetches it with an e-mail ticket + the same password,
/// opens it, and signs in with the restored identity.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn encrypted_backup_moves_an_account_to_a_new_device() {
    use aqua_client_core::backup;
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let email = "move@x.com";
    let password = "correct horse battery";
    let secret = backup::auth_secret(password, email);

    // Old device: register.
    let mut old = Client::new("mover");
    old.login(&http, &base).await;
    let code: serde_json::Value = http.post(format!("{base}/v1/auth/email/request")).json(&serde_json::json!({ "email": email })).send().await.unwrap().json().await.unwrap();
    let t: serde_json::Value = http.post(format!("{base}/v1/auth/email/verify")).json(&serde_json::json!({ "email": email, "code": code["dev_code"] })).send().await.unwrap().json().await.unwrap();
    let r = http.post(format!("{base}/v1/users/register")).bearer_auth(&old.token)
        .json(&serde_json::json!({ "ticket": t["ticket"], "username": "mover", "display_name": "M", "password": secret }))
        .send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.text().await.unwrap());

    // Upload a sealed backup.
    let (keys, phrase) = backup::new_keys(password);
    let blob = backup::seal(&keys, b"vault dump + chats");
    let r = http.put(format!("{base}/v1/backup")).bearer_auth(&old.token).body(b"plain text".to_vec()).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 400, "only sealed backups are accepted");
    // 1.2.0-1: a copy on the relay only for an account with two-step
    // verification (without it the account never leaves its device).
    let r = http.put(format!("{base}/v1/backup")).bearer_auth(&old.token).body(blob.clone()).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 403);
    let setup = aqua_client_core::Transport::me_call_at(&base, &old.identity, "POST", "2fa/setup", Some(serde_json::json!({}))).await.unwrap();
    let totp = aqua_server::totp::unbase32(setup["secret"].as_str().unwrap()).unwrap();
    let code = format!("{:06}", aqua_server::totp::code_at(&totp, aqua_server::totp::now_step()));
    let on = aqua_client_core::Transport::me_call_at(&base, &old.identity, "POST", "2fa/enable", Some(serde_json::json!({ "code": code }))).await.unwrap();
    let backup_codes: Vec<String> = serde_json::from_value(on["backup"].clone()).unwrap();
    let r = http.put(format!("{base}/v1/backup")).bearer_auth(&old.token).body(blob.clone()).send().await.unwrap();
    assert!(r.status().is_success());
    let meta: serde_json::Value = http.get(format!("{base}/v1/backup")).bearer_auth(&old.token).send().await.unwrap().json().await.unwrap();
    assert_eq!(meta["exists"], true);

    // New device: ticket + password → backup.
    let code: serde_json::Value = http.post(format!("{base}/v1/auth/email/request")).json(&serde_json::json!({ "email": email })).send().await.unwrap().json().await.unwrap();
    let t: serde_json::Value = http.post(format!("{base}/v1/auth/email/verify")).json(&serde_json::json!({ "email": email, "code": code["dev_code"] })).send().await.unwrap().json().await.unwrap();
    let ticket = t["ticket"].as_str().unwrap();
    assert!(aqua_client_core::Transport::fetch_backup(&base, ticket, "wrong").await.is_err());
    // The backup holds the keys: the same two-step code as signing in.
    assert!(aqua_client_core::Transport::fetch_backup(&base, ticket, &secret).await.is_err());
    let got = aqua_client_core::Transport::fetch_backup_checked(&base, ticket, &secret, &backup_codes[0], "").await.unwrap().unwrap();
    assert_eq!(got, blob);
    assert_eq!(backup::open_with_password(&got, password).unwrap().0, b"vault dump + chats");
    assert_eq!(backup::open_with_recovery(&got, &phrase).unwrap().0, b"vault dump + chats");
    // The relay only ever had the hash: it can't open the backup with it.
    assert!(backup::open_with_password(&got, &secret).is_err());

    // The ticket still works for the sign-in, with the restored identity.
    let u = aqua_client_core::Transport::login_account(&base, &old.identity, ticket, &secret).await.unwrap();
    assert_eq!(u, "mover");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recovery_sign_in_adds_a_second_device() {
    use aqua_client_core::Transport;
    let base = format!("http://{}", spawn_server().await);
    let username = "phrase_signin";
    let password = "test-password-proof";
    let recovery = "a".repeat(64);
    let mut owner = Client::new(username);
    let second = IdentityKeyPair::generate();
    let http = test_http();
    owner.login(&http, &base).await;
    assert_eq!(Transport::signup_account(&base, &owner.identity, username, password, "Owner", "").await.unwrap(), username);
    http.put(format!("{base}/v1/me/recovery")).bearer_auth(&owner.token)
        .json(&serde_json::json!({ "check": recovery })).send().await.unwrap().error_for_status().unwrap();

    let denied = Transport::signin_account(&base, &second, username, password, "Laptop", "", "").await.unwrap_err();
    assert!(denied.to_string().contains("recovery key is required"));
    assert_eq!(Transport::signin_account(&base, &second, username, password, "Laptop", "", &recovery).await.unwrap(), username);

    let devices: serde_json::Value = http.get(format!("{base}/v1/devices/{username}")).send().await.unwrap().json().await.unwrap();
    let devices = devices.as_array().unwrap();
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0]["primary"], true);
    assert_eq!(devices[1]["name"], "Laptop");
}

/// Multi-device: one account signed in on two devices. Each device has its
/// own identity and bundle, gets its own copy of every message, and the
/// sender of a reply is visible per device.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_account_on_two_devices() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let email = "multi@x.com";
    let secret = "multi-secret-hash";

    async fn ticket(http: &reqwest::Client, base: &str, email: &str) -> String {
        let code: serde_json::Value = http.post(format!("{base}/v1/auth/email/request")).json(&serde_json::json!({ "email": email })).send().await.unwrap().json().await.unwrap();
        let t: serde_json::Value = http.post(format!("{base}/v1/auth/email/verify")).json(&serde_json::json!({ "email": email, "code": code["dev_code"] })).send().await.unwrap().json().await.unwrap();
        t["ticket"].as_str().unwrap().to_string()
    }
    async fn recv(ws: &mut tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>) -> RelayMessage {
        loop {
            let m = tokio::time::timeout(Duration::from_secs(5), ws.next()).await.expect("timed out").unwrap().unwrap();
            if let Message::Binary(b) = m {
                return serde_json::from_slice(&b).unwrap();
            }
        }
    }

    // Device A registers the account.
    let mut a = Client::new("multi-a");
    a.login(&http, &base).await;
    let t = ticket(&http, &base, email).await;
    let r = http.post(format!("{base}/v1/users/register")).bearer_auth(&a.token)
        .json(&serde_json::json!({ "ticket": t, "username": "multi", "display_name": "M", "password": secret }))
        .send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.text().await.unwrap());

    // Device B signs in: it is added, A stays.
    let mut b = Client::new("multi-b");
    b.login(&http, &base).await;
    let t = ticket(&http, &base, email).await;
    let r = http.post(format!("{base}/v1/users/login")).bearer_auth(&b.token)
        .json(&serde_json::json!({ "ticket": t, "password": secret, "device_name": "Phone" }))
        .send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.text().await.unwrap());

    let devs: serde_json::Value = http.get(format!("{base}/v1/devices/multi")).send().await.unwrap().json().await.unwrap();
    let devs = devs.as_array().unwrap();
    assert_eq!(devs.len(), 2);
    assert_eq!(devs[0]["addr"], "multi");
    assert_eq!(devs[0]["primary"], true);
    let b_addr = devs[1]["addr"].as_str().unwrap().to_string();
    assert!(b_addr.starts_with("multi~"));
    assert_eq!(devs[1]["name"], "Phone");

    // Both publish bundles under the same username; the relay files them per device.
    for c in [&mut a, &mut b] {
        let bundle = c.fresh_bundle(2);
        let r = http.post(format!("{base}/v1/bundle/multi")).bearer_auth(&c.token).json(&bundle).send().await.unwrap();
        assert!(r.status().is_success(), "{}", r.status());
    }
    let ba: PreKeyBundle = http.get(format!("{base}/v1/bundle/multi")).send().await.unwrap().json().await.unwrap();
    let bb: PreKeyBundle = http.get(format!("{base}/v1/bundle/{b_addr}")).send().await.unwrap().json().await.unwrap();
    assert_eq!(ba.identity.dh_pub.as_bytes(), a.identity.public().dh_pub.as_bytes());
    assert_eq!(bb.identity.dh_pub.as_bytes(), b.identity.public().dh_pub.as_bytes());

    // A stranger's key can't use the account.
    let mut eve = Client::new("eve");
    eve.login(&http, &base).await;
    assert!(tokio_tungstenite::connect_async(format!("ws://{addr}/v1/ws?user=multi&token={}&v=1.21.0-23", eve.token)).await.is_err());

    let (mut a_ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/v1/ws?user=multi&token={}&v=1.21.0-23", a.token)).await.unwrap();
    let (mut b_ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/v1/ws?user=multi&token={}&v=1.21.0-23", b.token)).await.unwrap();
    let mut peer = Client::new("mpeer");
    peer.login(&http, &base).await;
    let (mut p_ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/v1/ws?user=mpeer&token={}&v=1.21.0-23", peer.token)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;

    // The peer encrypts once per device.
    for (to, body) in [("multi".to_string(), b"for A".to_vec()), (b_addr.clone(), b"for B".to_vec())] {
        let m = RelayMessage { from: String::new(), to, payload: body, kind: PayloadKind::Envelope, ts: None, id: None };
        p_ws.send(Message::Binary(serde_json::to_vec(&m).unwrap().into())).await.unwrap();
    }
    let ga = recv(&mut a_ws).await;
    let gb = recv(&mut b_ws).await;
    assert_eq!((ga.from.as_str(), ga.payload.as_slice()), ("mpeer", &b"for A"[..]));
    assert_eq!((gb.from.as_str(), gb.payload.as_slice()), ("mpeer", &b"for B"[..]));

    // B answers: the peer sees which device wrote.
    let m = RelayMessage { from: String::new(), to: "mpeer".into(), payload: b"hi from B".to_vec(), kind: PayloadKind::Envelope, ts: None, id: None };
    b_ws.send(Message::Binary(serde_json::to_vec(&m).unwrap().into())).await.unwrap();
    let gp = recv(&mut p_ws).await;
    assert_eq!(gp.from, b_addr);

    // The account's encrypted history: A stores, B (same account) reads it
    // right away; the key id is written once; a stranger sees nothing.
    let put = |c: &Client, k: &str, body: &'static [u8]| http.put(format!("{base}/v1/me/hist/{k}")).bearer_auth(c.token.clone()).body(body).send();
    assert!(put(&a, "kid", b"k-a").await.unwrap().status().is_success());
    assert_eq!(put(&b, "kid", b"k-b").await.unwrap().status().as_u16(), 409, "the first device's key stays");
    let r: serde_json::Value = put(&a, "abc123", b"sealed page").await.unwrap().json().await.unwrap();
    let seq = r["seq"].as_i64().unwrap();
    let list: serde_json::Value = http.get(format!("{base}/v1/me/hist?since=0")).bearer_auth(&b.token).send().await.unwrap().json().await.unwrap();
    assert_eq!(list.as_array().unwrap().iter().map(|x| x["k"].as_str().unwrap()).collect::<Vec<_>>(), ["kid", "abc123"]);
    let got = http.get(format!("{base}/v1/me/hist/abc123")).bearer_auth(&b.token).send().await.unwrap().bytes().await.unwrap();
    assert_eq!(&got[..], b"sealed page");
    let none: serde_json::Value = http.get(format!("{base}/v1/me/hist?since={seq}")).bearer_auth(&b.token).send().await.unwrap().json().await.unwrap();
    assert!(none.as_array().unwrap().is_empty());
    assert_eq!(http.get(format!("{base}/v1/me/hist/abc123")).bearer_auth(&eve.token).send().await.unwrap().status().as_u16(), 403);
    assert_eq!(http.put(format!("{base}/v1/me/hist/BAD!")).bearer_auth(&a.token).body("x").send().await.unwrap().status().as_u16(), 400);

    // B's view of the account; B signs A (the primary) out and takes over.
    let mine: serde_json::Value = http.get(format!("{base}/v1/me/devices")).bearer_auth(&b.token).send().await.unwrap().json().await.unwrap();
    assert_eq!(mine.as_array().unwrap().iter().filter(|d| d["current"] == true).count(), 1);
    let a_id = mine[0]["id"].as_str().unwrap();
    let r = http.delete(format!("{base}/v1/me/devices/{a_id}")).bearer_auth(&b.token).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 204);
    let devs: serde_json::Value = http.get(format!("{base}/v1/devices/multi")).send().await.unwrap().json().await.unwrap();
    let devs = devs.as_array().unwrap();
    assert_eq!(devs.len(), 1);
    assert_eq!(devs[0]["addr"], "multi");
    assert_eq!(devs[0]["id"].as_str().unwrap(), &b_addr["multi~".len()..]);
    // A's key is out.
    let r = http.post(format!("{base}/v1/bundle/multi")).bearer_auth(&a.token).json(&a.fresh_bundle(0)).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 403);

    // Two-step codes, set up from B.
    let setup: serde_json::Value = http.post(format!("{base}/v1/me/2fa/setup")).bearer_auth(&b.token).send().await.unwrap().json().await.unwrap();
    let secret_b32 = setup["secret"].as_str().unwrap().to_string();
    assert!(setup["uri"].as_str().unwrap().starts_with("otpauth://totp/Aquamarine:%40multi?"));
    let code = format!("{:06}", aqua_server::totp::code_at(&aqua_server::totp::unbase32(&secret_b32).unwrap(), aqua_server::totp::now_step()));
    let on: serde_json::Value = http.post(format!("{base}/v1/me/2fa/enable")).bearer_auth(&b.token).json(&serde_json::json!({ "code": code })).send().await.unwrap().json().await.unwrap();
    let backup: Vec<String> = serde_json::from_value(on["backup"].clone()).unwrap();
    assert_eq!(backup.len(), 10);
    // A new device: no code → 401, asked for one; the backup copy too.
    let c = Client::new("multi-c");
    let t = ticket(&http, &base, email).await;
    let e = aqua_client_core::Transport::login_account_checked(&base, &c.identity, &t, secret, "Laptop", "", "").await.unwrap_err();
    assert!(e.to_string().contains("two-step verification code required"), "{e}");
    let e = aqua_client_core::Transport::fetch_backup_checked(&base, &t, secret, "", "").await.unwrap_err();
    assert!(e.to_string().contains("two-step verification code required"), "{e}");
    // With a backup code: the backup fetch passes it, the sign-in follows.
    assert!(aqua_client_core::Transport::fetch_backup_checked(&base, &t, secret, &backup[0], "").await.unwrap().is_none());
    assert_eq!(aqua_client_core::Transport::login_account_checked(&base, &c.identity, &t, secret, "Laptop", "", "").await.unwrap(), "multi");
    // No new devices: refused even with a code; B sees the state.
    let st: serde_json::Value = http.put(format!("{base}/v1/me/security")).bearer_auth(&b.token).json(&serde_json::json!({ "lock": true })).send().await.unwrap().json().await.unwrap();
    assert_eq!((st["lock"].as_bool(), st["totp"].as_bool(), st["backup_left"].as_u64()), (Some(true), Some(true), Some(9)));
    let d = Client::new("multi-d");
    let t = ticket(&http, &base, email).await;
    let e = aqua_client_core::Transport::login_account_checked(&base, &d.identity, &t, secret, "", &backup[1], "").await.unwrap_err();
    assert!(e.to_string().contains("turned off"), "{e}");
    // Back on only with a code.
    let r = http.put(format!("{base}/v1/me/security")).bearer_auth(&b.token).json(&serde_json::json!({ "lock": false })).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 401);
    let r = http.put(format!("{base}/v1/me/security")).bearer_auth(&b.token).json(&serde_json::json!({ "lock": false, "code": backup[2] })).send().await.unwrap();
    assert!(r.status().is_success());
    // Moved to another app, with a code.
    let r = http.post(format!("{base}/v1/me/2fa/setup")).bearer_auth(&b.token).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 401);
    let moved: serde_json::Value = http.post(format!("{base}/v1/me/2fa/setup")).bearer_auth(&b.token).json(&serde_json::json!({ "code": backup[4] })).send().await.unwrap().json().await.unwrap();
    let new_secret = moved["secret"].as_str().unwrap();
    assert_ne!(new_secret, secret_b32);
    let code = format!("{:06}", aqua_server::totp::code_at(&aqua_server::totp::unbase32(new_secret).unwrap(), aqua_server::totp::now_step()));
    let r = http.post(format!("{base}/v1/me/2fa/enable")).bearer_auth(&b.token).json(&serde_json::json!({ "code": code })).send().await.unwrap();
    assert!(r.status().is_success());
    // A stranger can't touch it.
    assert_eq!(http.get(format!("{base}/v1/me/security")).bearer_auth(&eve.token).send().await.unwrap().status().as_u16(), 403);
}

/// A bot written for Telegram, talking to this relay through the Telegram
/// Bot API layer: getMe, long polling, commands, an inline keyboard answered
/// by number → callback_query, and a webhook with a secret token.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn telegram_bot_api_compat() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let mut owner = Client::new("tgowner");
    owner.login(&http, &base).await;
    let response = http.post(format!("{base}/v1/bot/register")).bearer_auth(&owner.token)
        .json(&serde_json::json!({ "username": "tgcompat_bot", "display_name": "Compat" }))
        .send().await.unwrap();
    let status = response.status();
    let body = response.text().await.unwrap();
    assert!(status.is_success(), "bot registration returned {status}: {body}");
    let reg: serde_json::Value = serde_json::from_str(&body).unwrap();
    // The Telegram-shaped token ("<digits>:<secret>") works, like a real one.
    let tg_token = reg["telegram_token"].as_str().unwrap().to_string();
    let (digits, _) = tg_token.split_once(':').unwrap();
    assert!(digits.chars().all(|c| c.is_ascii_digit()));
    let api = format!("{base}/bot{tg_token}");

    let me: serde_json::Value = http.get(format!("{api}/getMe")).send().await.unwrap().json().await.unwrap();
    assert_eq!(me["ok"], true);
    assert_eq!(me["result"]["username"], "tgcompat_bot");
    assert_eq!(me["result"]["is_bot"], true);
    let bad: serde_json::Value = http.get(format!("{base}/bot123:nope/getMe")).send().await.unwrap().json().await.unwrap();
    assert_eq!((bad["ok"].clone(), bad["error_code"].clone()), (serde_json::json!(false), serde_json::json!(401)));

    // A user writes /start.
    let mut user = Client::new("tguser");
    user.login(&http, &base).await;
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/v1/ws?user=tguser&token={}&v=1.21.0-23", user.token)).await.unwrap();
    let say = |text: &str| RelayMessage { from: String::new(), to: "tgcompat_bot".into(), payload: text.as_bytes().to_vec(), kind: PayloadKind::Plaintext, ts: None, id: None };
    ws.send(Message::Binary(serde_json::to_vec(&say("/start hello")).unwrap().into())).await.unwrap();

    let ups: serde_json::Value = http.post(format!("{api}/getUpdates")).json(&serde_json::json!({ "timeout": 5 }))
        .send().await.unwrap().json().await.unwrap();
    let u = &ups["result"][0];
    assert_eq!(u["message"]["text"], "/start hello");
    assert_eq!(u["message"]["entities"][0]["type"], "bot_command");
    assert_eq!(u["message"]["chat"]["type"], "private");
    assert_eq!(u["message"]["from"]["username"], "tguser");
    let chat_id = u["message"]["chat"]["id"].as_i64().unwrap();
    let offset = u["update_id"].as_i64().unwrap() + 1;

    // The bot answers with HTML and an inline keyboard (form-encoded, like most libraries).
    let markup = serde_json::json!({ "inline_keyboard": [[
        { "text": "Red", "callback_data": "c:red" }, { "text": "Blue", "callback_data": "c:blue" }
    ]]}).to_string();
    let sent: serde_json::Value = http.post(format!("{api}/sendMessage"))
        .form(&[("chat_id", chat_id.to_string()), ("text", "<b>Pick</b> a colour".into()), ("parse_mode", "HTML".into()), ("reply_markup", markup)])
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(sent["ok"], true, "{sent}");
    let kb_msg = sent["result"]["message_id"].as_i64().unwrap();

    let got = loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next()).await.unwrap().unwrap().unwrap();
        if let Message::Binary(b) = m { break serde_json::from_slice::<RelayMessage>(&b).unwrap(); }
    };
    let text = String::from_utf8(got.payload).unwrap();
    // First line: the keyboard for the app to draw; then the text; the
    // numbered list (for older apps) after an invisible separator.
    let (head, rest) = text.split_once('\n').unwrap();
    let kb: serde_json::Value = serde_json::from_str(head.strip_prefix("[kb:v1]").unwrap()).unwrap();
    assert_eq!(kb["kind"], "inline");
    assert_eq!(kb["m"], kb_msg);
    assert_eq!(kb["rows"][0][1]["cb"], "c:blue");
    assert!(rest.starts_with("**Pick** a colour\u{2063}"), "{rest}");
    assert!(rest.contains("1️⃣ Red") && rest.contains("2️⃣ Blue"), "{rest}");

    // The user answers "2" → the bot gets a callback_query for "Blue".
    ws.send(Message::Binary(serde_json::to_vec(&say("2")).unwrap().into())).await.unwrap();
    let ups: serde_json::Value = http.get(format!("{api}/getUpdates?offset={offset}&timeout=5")).send().await.unwrap().json().await.unwrap();
    let cq = &ups["result"][0]["callback_query"];
    assert_eq!(cq["data"], "c:blue", "{ups}");
    assert_eq!(cq["message"]["message_id"], kb_msg);
    assert_eq!(cq["from"]["id"], chat_id);
    let offset = ups["result"][0]["update_id"].as_i64().unwrap() + 1;

    // A button pressed in the app.
    ws.send(Message::Binary(serde_json::to_vec(&say(&format!("[cb:v1]{{\"m\":{kb_msg},\"d\":\"c:red\"}}"))).unwrap().into())).await.unwrap();
    let ups2: serde_json::Value = http.get(format!("{api}/getUpdates?offset={offset}&timeout=5")).send().await.unwrap().json().await.unwrap();
    assert_eq!(ups2["result"][0]["callback_query"]["data"], "c:red", "{ups2}");
    assert_eq!(ups2["result"][0]["callback_query"]["message"]["message_id"], kb_msg);
    let offset = ups2["result"][0]["update_id"].as_i64().unwrap() + 1;

    // answerCallbackQuery with text reaches the user.
    let r: serde_json::Value = http.post(format!("{api}/answerCallbackQuery"))
        .json(&serde_json::json!({ "callback_query_id": cq["id"], "text": "Blue it is" }))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(r["ok"], true);
    let got = loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next()).await.unwrap().unwrap().unwrap();
        if let Message::Binary(b) = m { break serde_json::from_slice::<RelayMessage>(&b).unwrap(); }
    };
    assert_eq!(String::from_utf8(got.payload).unwrap(), "ℹ️ Blue it is");

    // Unknown methods answer like Telegram does; strangers can't be cold-messaged.
    let r: serde_json::Value = http.get(format!("{api}/sendInvoice")).send().await.unwrap().json().await.unwrap();
    assert_eq!(r["error_code"], 404);
    let r: serde_json::Value = http.post(format!("{api}/sendMessage")).json(&serde_json::json!({ "chat_id": "@tgowner", "text": "hi" }))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(r["error_code"], 403);

    // Webhook: updates are POSTed with the secret header; getUpdates is refused meanwhile.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(Option<String>, serde_json::Value)>();
    let hook = axum::Router::new().route("/hook", axum::routing::post(move |h: axum::http::HeaderMap, axum::Json(v): axum::Json<serde_json::Value>| {
        let tx = tx.clone();
        async move {
            let secret = h.get("x-telegram-bot-api-secret-token").and_then(|v| v.to_str().ok()).map(str::to_string);
            let _ = tx.send((secret, v));
            "ok"
        }
    }));
    let hl = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hook_addr = hl.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(hl, hook).await.unwrap() });
    let _ = http.get(format!("{api}/getUpdates?offset={offset}")).send().await.unwrap();
    let r: serde_json::Value = http.post(format!("{api}/setWebhook"))
        .json(&serde_json::json!({ "url": format!("http://{hook_addr}/hook"), "secret_token": "s3cret" }))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let r: serde_json::Value = http.get(format!("{api}/getUpdates")).send().await.unwrap().json().await.unwrap();
    assert_eq!(r["error_code"], 409);
    ws.send(Message::Binary(serde_json::to_vec(&say("via webhook")).unwrap().into())).await.unwrap();
    let (secret, upd) = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap();
    assert_eq!(secret.as_deref(), Some("s3cret"));
    assert_eq!(upd["message"]["text"], "via webhook");
    let info: serde_json::Value = http.get(format!("{api}/getWebhookInfo")).send().await.unwrap().json().await.unwrap();
    assert!(info["result"]["url"].as_str().unwrap().ends_with("/hook"));
    let r: serde_json::Value = http.post(format!("{api}/deleteWebhook")).send().await.unwrap().json().await.unwrap();
    assert_eq!(r["ok"], true);
    let _ = std::fs::remove_file("aqua-tg-webhooks.json");
}

/// The convenient native bot API: rich send, contacts, commands, profile,
/// stats, broadcast and any Telegram method through /v1/bot/call.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_bot_api_extras() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let mut owner = Client::new("xowner");
    owner.login(&http, &base).await;
    let response = http.post(format!("{base}/v1/bot/register")).bearer_auth(&owner.token)
        .json(&serde_json::json!({ "username": "extras_bot", "display_name": "Extras" }))
        .send().await.unwrap();
    let status = response.status();
    let body = response.text().await.unwrap();
    assert!(status.is_success(), "bot registration returned {status}: {body}");
    let reg: serde_json::Value = serde_json::from_str(&body).unwrap();
    let tok = reg["token"].as_str().unwrap().to_string();
    let auth = format!("Bot {tok}");
    let get = |path: &str| http.get(format!("{base}{path}")).header("Authorization", &auth);
    let post = |path: &str| http.post(format!("{base}{path}")).header("Authorization", &auth);

    // Nobody wrote yet.
    let c: serde_json::Value = get("/v1/bot/contacts").send().await.unwrap().json().await.unwrap();
    assert_eq!(c, serde_json::json!([]));

    let mut user = Client::new("xuser");
    user.login(&http, &base).await;
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/v1/ws?user=xuser&token={}&v=1.21.0-23", user.token)).await.unwrap();
    let say = |text: &str| RelayMessage { from: String::new(), to: "extras_bot".into(), payload: text.as_bytes().to_vec(), kind: PayloadKind::Plaintext, ts: None, id: None };
    ws.send(Message::Binary(serde_json::to_vec(&say("/start")).unwrap().into())).await.unwrap();
    let _ = get("/v1/bot/updates?timeout=5").send().await.unwrap();

    let c: serde_json::Value = get("/v1/bot/contacts").send().await.unwrap().json().await.unwrap();
    assert_eq!(c[0]["username"], "xuser");
    let u: serde_json::Value = get("/v1/bot/user/@XUser").send().await.unwrap().json().await.unwrap();
    assert_eq!((u["is_contact"].clone(), u["is_bot"].clone()), (serde_json::json!(true), serde_json::json!(false)));
    assert_eq!(get("/v1/bot/user/nobody_here").send().await.unwrap().status(), 404);

    // Rich send: Markdown + buttons → drawn keyboard, a message id back.
    let r = post("/v1/bot/send").json(&serde_json::json!({
        "to": "xuser", "text": "*Pick*", "parse_mode": "Markdown", "buttons": [["Yes", {"text": "No", "data": "n"}]]
    })).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let r: serde_json::Value = r.json().await.unwrap();
    assert!(r["message_id"].as_i64().unwrap() > 0);
    let got = loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next()).await.unwrap().unwrap().unwrap();
        if let Message::Binary(b) = m { break serde_json::from_slice::<RelayMessage>(&b).unwrap(); }
    };
    let text = String::from_utf8(got.payload).unwrap();
    assert!(text.starts_with("[kb:v1]") && text.contains("**Pick**"), "{text}");
    // A plain send is still 204.
    let r = post("/v1/bot/send").json(&serde_json::json!({ "to": "xuser", "text": "plain" })).send().await.unwrap();
    assert_eq!(r.status(), 204);

    // Commands, profile, stats.
    assert_eq!(post("/v1/bot/commands").json(&serde_json::json!({ "help": "what I can do", "/Start": "begin", "bad cmd": "x" })).send().await.unwrap().status(), 204);
    let cmds: serde_json::Value = get("/v1/bot/commands").send().await.unwrap().json().await.unwrap();
    assert_eq!(cmds.as_array().unwrap().len(), 2, "{cmds}");
    assert_eq!(post("/v1/bot/profile").json(&serde_json::json!({ "description": "I help" })).send().await.unwrap().status(), 204);
    let pr: serde_json::Value = get("/v1/bot/profile").send().await.unwrap().json().await.unwrap();
    assert_eq!(pr["description"], "I help");
    let st: serde_json::Value = get("/v1/bot/stats").send().await.unwrap().json().await.unwrap();
    assert_eq!((st["contacts"].clone(), st["commands"].clone()), (serde_json::json!(1), serde_json::json!(2)));

    // Any Telegram method through the native auth header.
    let me: serde_json::Value = post("/v1/bot/call/getMe").send().await.unwrap().json().await.unwrap();
    assert_eq!(me["result"]["username"], "extras_bot");
    let d: serde_json::Value = post("/v1/bot/call/getMyDescription").json(&serde_json::json!({})).send().await.unwrap().json().await.unwrap();
    assert_eq!(d["result"]["description"], "I help");

    // Broadcast reaches the contact.
    let r = post("/v1/bot/broadcast").json(&serde_json::json!({ "text": "news!" })).send().await.unwrap();
    assert_eq!(r.status(), 202);
    assert_eq!(r.json::<serde_json::Value>().await.unwrap()["queued"], 1);
    let mut seen = false;
    for _ in 0..4 {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next()).await.unwrap().unwrap().unwrap();
        if let Message::Binary(b) = m {
            let msg = serde_json::from_slice::<RelayMessage>(&b).unwrap();
            if String::from_utf8(msg.payload).unwrap() == "news!" { seen = true; break; }
        }
    }
    assert!(seen);
    // Wrong token.
    let r = http.get(format!("{base}/v1/bot/stats")).header("Authorization", "Bot aqbot_nope").send().await.unwrap();
    assert_eq!(r.status(), 401);
}

/// Sign-up with a taken e-mail fails at once; a forgotten password is reset
/// with the e-mail plus the 24-word recovery key (when the account has one).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signup_conflict_and_password_reset() {
    use aqua_client_core::backup;
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let email = "reset@x.com";
    let req = |purpose: &'static str, email: &'static str| {
        let http = http.clone();
        let base = base.clone();
        async move { http.post(format!("{base}/v1/auth/email/request")).json(&serde_json::json!({ "email": email, "purpose": purpose })).send().await.unwrap() }
    };
    async fn ticket_of(http: &reqwest::Client, base: &str, r: reqwest::Response, email: &str) -> String {
        let code: serde_json::Value = r.json().await.unwrap();
        let t: serde_json::Value = http.post(format!("{base}/v1/auth/email/verify")).json(&serde_json::json!({ "email": email, "code": code["dev_code"] })).send().await.unwrap().json().await.unwrap();
        t["ticket"].as_str().unwrap().to_string()
    }

    // No account yet: sign-in / reset are refused, sign-up goes on.
    assert_eq!(req("signin", email).await.status().as_u16(), 404);
    assert_eq!(req("reset", email).await.status().as_u16(), 404);
    let mut a = Client::new("resetter");
    a.login(&http, &base).await;
    let t = ticket_of(&http, &base, req("signup", email).await, email).await;
    let r = http.post(format!("{base}/v1/users/register")).bearer_auth(&a.token)
        .json(&serde_json::json!({ "ticket": t, "username": "resetter", "password": backup::auth_secret("old password", email) }))
        .send().await.unwrap();
    assert!(r.status().is_success());

    // Now the e-mail is taken.
    let r = req("signup", "Reset@X.com ").await;
    assert_eq!(r.status().as_u16(), 409);
    assert!(r.text().await.unwrap().contains("already exists"));
    assert!(req("signin", email).await.status().is_success());

    // Without a recovery key the e-mail alone resets the password.
    let t = ticket_of(&http, &base, req("reset", email).await, email).await;
    let s2 = backup::auth_secret("second password", email);
    assert_eq!(aqua_client_core::Transport::reset_password(&base, &t, "", &s2).await.unwrap(), "resetter");
    let b = IdentityKeyPair::generate();
    assert_eq!(aqua_client_core::Transport::login_account(&base, &b, &t, &s2).await.unwrap(), "resetter");

    // Register a recovery key: from now on it is required.
    let phrase = backup::new_phrase();
    let check = backup::recovery_check(&phrase).unwrap();
    let r = http.put(format!("{base}/v1/me/recovery")).bearer_auth(&a.token).json(&serde_json::json!({ "check": check })).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 204);
    let st: serde_json::Value = http.get(format!("{base}/v1/me/recovery")).bearer_auth(&a.token).send().await.unwrap().json().await.unwrap();
    assert_eq!(st["set"], true);

    let t = ticket_of(&http, &base, req("reset", email).await, email).await;
    let s3 = backup::auth_secret("third password", email);
    let e = aqua_client_core::Transport::reset_password(&base, &t, "", &s3).await.unwrap_err();
    assert!(e.to_string().contains("recovery key"), "{e}");
    let wrong = backup::recovery_check(&backup::new_phrase()).unwrap();
    assert!(aqua_client_core::Transport::reset_password(&base, &t, &wrong, &s3).await.is_err());
    assert_eq!(aqua_client_core::Transport::reset_password(&base, &t, &check, &s3).await.unwrap(), "resetter");
    // The old password no longer works; the new one does.
    let c = IdentityKeyPair::generate();
    let t = ticket_of(&http, &base, req("signin", email).await, email).await;
    assert!(aqua_client_core::Transport::login_account(&base, &c, &t, &s2).await.is_err());
    assert_eq!(aqua_client_core::Transport::login_account(&base, &c, &t, &s3).await.unwrap(), "resetter");
}


/// Mini apps: initData is signed with the bot token exactly like Telegram's
/// (a bot can check it with the usual library code), sendData reaches the
/// bot as web_app_data, answerWebAppQuery writes to the user, and the menu
/// button is published.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn telegram_mini_apps() {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    // A registered user.
    let mut user = Client::new("maker");
    user.login(&http, &base).await;
    let code: serde_json::Value = http.post(format!("{base}/v1/auth/email/request")).json(&serde_json::json!({ "email": "mk@x.com" })).send().await.unwrap().json().await.unwrap();
    let t: serde_json::Value = http.post(format!("{base}/v1/auth/email/verify")).json(&serde_json::json!({ "email": "mk@x.com", "code": code["dev_code"] })).send().await.unwrap().json().await.unwrap();
    let r = http.post(format!("{base}/v1/users/register")).bearer_auth(&user.token)
        .json(&serde_json::json!({ "ticket": t["ticket"], "username": "maker", "password": "pw-secret-hash" })).send().await.unwrap();
    assert!(r.status().is_success());
    let reg: serde_json::Value = http.post(format!("{base}/v1/bot/register")).bearer_auth(&user.token)
        .json(&serde_json::json!({ "username": "shop_bot", "display_name": "Shop" }))
        .send().await.unwrap().json().await.unwrap();
    let tg_token = reg["telegram_token"].as_str().unwrap().to_string();
    let api = format!("{base}/bot{tg_token}");
    // The bot sets a menu button (and so the relay learns how it signs).
    let r: serde_json::Value = http.post(format!("{api}/setChatMenuButton"))
        .json(&serde_json::json!({ "menu_button": { "type": "web_app", "text": "Shop", "web_app": { "url": "https://shop.example/app" } } }))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(r["ok"], true);
    let menu: serde_json::Value = http.get(format!("{base}/v1/webapp/menu/shop_bot")).send().await.unwrap().json().await.unwrap();
    assert_eq!(menu["web_app"]["url"], "https://shop.example/app");

    // The user opens the app.
    let init: serde_json::Value = http.post(format!("{base}/v1/webapp/init")).bearer_auth(&user.token)
        .json(&serde_json::json!({ "bot": "shop_bot", "start_param": "promo" })).send().await.unwrap().json().await.unwrap();
    assert_eq!(init["signed"], true, "{init}");
    let data = init["init_data"].as_str().unwrap();
    // Validate it the way Telegram's docs (and every bot library) do.
    let mut pairs: Vec<(String, String)> = form_urlencoded::parse(data.as_bytes()).into_owned().collect();
    let hash = pairs.iter().find(|(k, _)| k == "hash").unwrap().1.clone();
    pairs.retain(|(k, _)| k != "hash");
    pairs.sort();
    let check = pairs.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("\n");
    let mut sk = <Hmac<Sha256> as Mac>::new_from_slice(b"WebAppData").unwrap();
    sk.update(tg_token.as_bytes());
    let secret = sk.finalize().into_bytes();
    let mut h = <Hmac<Sha256> as Mac>::new_from_slice(&secret).unwrap();
    h.update(check.as_bytes());
    assert_eq!(hex::encode(h.finalize().into_bytes()), hash);
    let user_json: serde_json::Value = serde_json::from_str(&pairs.iter().find(|(k, _)| k == "user").unwrap().1).unwrap();
    assert_eq!(user_json["username"], "maker");
    assert_eq!(pairs.iter().find(|(k, _)| k == "start_param").unwrap().1, "promo");
    let query_id = pairs.iter().find(|(k, _)| k == "query_id").unwrap().1.clone();

    // sendData → web_app_data.
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/v1/ws?user=maker&token={}&v=1.21.0-23", user.token)).await.unwrap();
    let say = |text: &str| RelayMessage { from: String::new(), to: "shop_bot".into(), payload: text.as_bytes().to_vec(), kind: PayloadKind::Plaintext, ts: None, id: None };
    ws.send(Message::Binary(serde_json::to_vec(&say(r#"[wad:v1]{"t":"Order","d":"{\"item\":3}"}"#)).unwrap().into())).await.unwrap();
    let ups: serde_json::Value = http.post(format!("{api}/getUpdates")).json(&serde_json::json!({ "timeout": 5 })).send().await.unwrap().json().await.unwrap();
    let wad = &ups["result"][0]["message"]["web_app_data"];
    assert_eq!(wad["data"], r#"{"item":3}"#, "{ups}");
    assert_eq!(wad["button_text"], "Order");

    // answerWebAppQuery writes to the user.
    let r: serde_json::Value = http.post(format!("{api}/answerWebAppQuery"))
        .json(&serde_json::json!({ "web_app_query_id": query_id, "result": { "type": "article", "id": "1", "title": "x",
            "input_message_content": { "message_text": "Order <b>#3</b> placed", "parse_mode": "HTML" } } }))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let got = loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next()).await.unwrap().unwrap().unwrap();
        if let Message::Binary(b) = m { break serde_json::from_slice::<RelayMessage>(&b).unwrap(); }
    };
    assert_eq!(String::from_utf8(got.payload).unwrap(), "Order **#3** placed");
}

/// Sealed messages: the relay holds only the key and hands it to the
/// recipient once the date has come (after the owner's chance to deny).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sealed_messages_open_on_their_condition() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    async fn register(http: &reqwest::Client, base: &str, name: &str) -> Client {
        let mut c = Client::new(name);
        c.login(http, base).await;
        let email = format!("{name}@x.com");
        let code: serde_json::Value = http.post(format!("{base}/v1/auth/email/request")).json(&serde_json::json!({ "email": email })).send().await.unwrap().json().await.unwrap();
        let t: serde_json::Value = http.post(format!("{base}/v1/auth/email/verify")).json(&serde_json::json!({ "email": email, "code": code["dev_code"] })).send().await.unwrap().json().await.unwrap();
        let r = http.post(format!("{base}/v1/users/register")).bearer_auth(&c.token)
            .json(&serde_json::json!({ "ticket": t["ticket"], "username": name, "password": "pw-secret-hash" })).send().await.unwrap();
        assert!(r.status().is_success());
        c
    }
    let owner = register(&http, &base, "capowner").await;
    let rcpt = register(&http, &base, "caprcpt").await;
    let stranger = register(&http, &base, "capother").await;
    let key = "ab".repeat(32);
    let put = |id: &str, open_at: i64, grace_h: i64| {
        http.put(format!("{base}/v1/capsules")).bearer_auth(&owner.token)
            .json(&serde_json::json!({ "id": id, "recipient": "caprcpt", "key": key, "kind": "date", "open_at": open_at, "grace_h": grace_h }))
            .send()
    };
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    assert_eq!(put("cap-past-0", now_ms - 1000, 0).await.unwrap().status().as_u16(), 204);
    assert_eq!(put("cap-future", now_ms + 3_600_000, 0).await.unwrap().status().as_u16(), 204);
    assert_eq!(put("cap-grace1", now_ms - 1000, 1).await.unwrap().status().as_u16(), 204);
    assert!(!put("bad id!", now_ms, 0).await.unwrap().status().is_success());

    let open = |c: &Client, id: &str| http.post(format!("{base}/v1/capsules/{id}/open")).bearer_auth(&c.token).send();
    let v: serde_json::Value = open(&rcpt, "cap-past-0").await.unwrap().json().await.unwrap();
    assert_eq!((v["state"].as_str(), v["key"].as_str()), (Some("open"), Some(key.as_str())));
    let v: serde_json::Value = open(&rcpt, "cap-future").await.unwrap().json().await.unwrap();
    assert_eq!(v["state"], "sealed");
    assert!(v.get("key").is_none());
    assert_eq!(open(&stranger, "cap-past-0").await.unwrap().status().as_u16(), 404);

    // With a confirmation window: the first request only starts the clock…
    let v: serde_json::Value = open(&rcpt, "cap-grace1").await.unwrap().json().await.unwrap();
    assert_eq!(v["state"], "waiting");
    let mine: serde_json::Value = http.get(format!("{base}/v1/capsules")).bearer_auth(&owner.token).send().await.unwrap().json().await.unwrap();
    let g = mine.as_array().unwrap().iter().find(|c| c["id"] == "cap-grace1").unwrap().clone();
    assert!(g["requested"].as_i64().unwrap() > 0);
    assert!(g.get("key").is_none());
    // …and the owner can say no, or cancel it for good.
    let stop = |forever: bool| http.post(format!("{base}/v1/capsules/cap-grace1/stop")).bearer_auth(&owner.token).json(&serde_json::json!({ "forever": forever })).send();
    assert_eq!(stop(false).await.unwrap().status().as_u16(), 204);
    assert_eq!(stop(true).await.unwrap().status().as_u16(), 204);
    let v: serde_json::Value = open(&rcpt, "cap-grace1").await.unwrap().json().await.unwrap();
    assert_eq!(v["state"], "cancelled");
}

#[tokio::test]
async fn changing_the_username_moves_the_account() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let mut me = Client::new("before");
    let mut other = Client::new("someone");
    me.login(&http, &base).await;
    other.login(&http, &base).await;
    let code: serde_json::Value = http.post(format!("{base}/v1/auth/email/request"))
        .json(&serde_json::json!({ "email": "ren@x.com" })).send().await.unwrap().json().await.unwrap();
    let t: serde_json::Value = http.post(format!("{base}/v1/auth/email/verify"))
        .json(&serde_json::json!({ "email": "ren@x.com", "code": code["dev_code"] })).send().await.unwrap().json().await.unwrap();
    let r = http.post(format!("{base}/v1/users/register")).bearer_auth(&me.token)
        .json(&serde_json::json!({ "ticket": t["ticket"], "username": "before", "display_name": "Ren" })).send().await.unwrap();
    assert!(r.status().is_success());

    // Somebody else can't rename my account.
    let r = http.post(format!("{base}/v1/me/username")).bearer_auth(&other.token)
        .json(&serde_json::json!({ "username": "stolen" })).send().await.unwrap();
    assert!(!r.status().is_success());

    let r = http.post(format!("{base}/v1/me/username")).bearer_auth(&me.token)
        .json(&serde_json::json!({ "username": "@After" })).send().await.unwrap();
    assert!(r.status().is_success(), "rename: {}", r.status());
    assert_eq!(r.json::<serde_json::Value>().await.unwrap()["username"], "after");

    // Found under the new name only; the old one is no longer a profile.
    let found: serde_json::Value = http.get(format!("{base}/v1/users/search?q=after")).send().await.unwrap().json().await.unwrap();
    assert!(found.to_string().contains("\"after\""), "search: {found}");
    let found: serde_json::Value = http.get(format!("{base}/v1/users/search?q=before")).send().await.unwrap().json().await.unwrap();
    assert!(!found.to_string().contains("\"before\""), "old name still listed: {found}");
}

/// Delivery with acks (`&ack=1`): the relay confirms what it took from the
/// sender, and keeps what it handed to the recipient until the recipient
/// confirms it — a connection that died unnoticed loses nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn acks_redeliver_until_confirmed() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let mut a = Client::new("acka");
    a.login(&http, &base).await;
    let mut b = Client::new("ackb");
    b.login(&http, &base).await;
    let url = |user: &str, token: &str| format!("ws://{addr}/v1/ws?user={user}&token={token}&ack=1&v=1.21.0-23");
    let ack = |id: &str| Message::Binary(serde_json::to_vec(&RelayMessage::ack(Some(id.into()))).unwrap().into());

    // Both get the greeting that says the relay speaks acks.
    let (mut a_ws, _) = tokio_tungstenite::connect_async(url("acka", &a.token)).await.unwrap();
    let hello = recv_relay(&mut a_ws).await;
    assert_eq!((hello.kind, hello.id), (PayloadKind::Ack, None));
    let (mut b_ws, _) = tokio_tungstenite::connect_async(url("ackb", &b.token)).await.unwrap();
    assert_eq!(recv_relay(&mut b_ws).await.kind, PayloadKind::Ack);

    // A sends with an id: the relay confirms it.
    let m = RelayMessage { from: String::new(), to: "ackb".into(), payload: b"one".to_vec(), kind: PayloadKind::Envelope, ts: None, id: Some("m1".into()) };
    a_ws.send(Message::Binary(serde_json::to_vec(&m).unwrap().into())).await.unwrap();
    let got_ack = recv_relay(&mut a_ws).await;
    assert_eq!((got_ack.kind, got_ack.id.as_deref()), (PayloadKind::Ack, Some("m1")));

    // B gets it but never confirms; its connection goes away.
    let got = recv_relay(&mut b_ws).await;
    assert_eq!((got.from.as_str(), got.id.as_deref(), got.payload.as_slice()), ("acka", Some("m1"), &b"one"[..]));
    drop(b_ws);
    tokio::time::sleep(Duration::from_millis(200)).await;

    // The next connection gets it again; confirmed, it's gone for good.
    let (mut b_ws, _) = tokio_tungstenite::connect_async(url("ackb", &b.token)).await.unwrap();
    assert_eq!(recv_relay(&mut b_ws).await.kind, PayloadKind::Ack);
    let again = recv_relay(&mut b_ws).await;
    assert_eq!((again.id.as_deref(), again.payload.as_slice()), (Some("m1"), &b"one"[..]));
    b_ws.send(ack("m1")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(b_ws);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (mut b_ws, _) = tokio_tungstenite::connect_async(url("ackb", &b.token)).await.unwrap();
    assert_eq!(recv_relay(&mut b_ws).await.kind, PayloadKind::Ack);
    let nothing = tokio::time::timeout(Duration::from_millis(600), recv_relay(&mut b_ws)).await;
    assert!(nothing.is_err(), "confirmed message came again: {nothing:?}");

    // Without acks (an older client) nothing changes: no greeting, no ack.
    let mut c = Client::new("ackc");
    c.login(&http, &base).await;
    let (mut c_ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/v1/ws?user=ackc&token={}&v=1.21.0-23", c.token)).await.unwrap();
    let m = RelayMessage { from: String::new(), to: "acka".into(), payload: b"old".to_vec(), kind: PayloadKind::Envelope, ts: None, id: None };
    c_ws.send(Message::Binary(serde_json::to_vec(&m).unwrap().into())).await.unwrap();
    let got = recv_relay(&mut a_ws).await;
    assert_eq!(got.payload, b"old");
    assert!(got.id.is_some(), "the relay gives it an id for the ack-speaking recipient");
    let quiet = tokio::time::timeout(Duration::from_millis(400), recv_relay(&mut c_ws)).await;
    assert!(quiet.is_err(), "an older client gets no acks: {quiet:?}");
}

/// 1.2.0-1: sign-up with @username + password; two-step verification is
/// the user's choice, and only with it does an account move to other devices.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plain_accounts_and_optional_two_step() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();

    // Sign-up: @username + password, no e-mail. 2FA isn't asked for.
    let mut a = Client::new("plainone");
    a.login(&http, &base).await;
    let r = http.post(format!("{base}/v1/users/signup")).bearer_auth(&a.token)
        .json(&serde_json::json!({ "username": "PlainOne", "password": "plain-secret", "display_name": "P" }))
        .send().await.unwrap();
    assert_eq!(r.status().as_u16(), 204, "{}", r.text().await.unwrap());
    let me: serde_json::Value = http.get(format!("{base}/v1/me")).bearer_auth(&a.token).send().await.unwrap().json().await.unwrap();
    assert_eq!((me["username"].as_str(), me["need_2fa"].as_bool(), me["has_2fa"].as_bool()), (Some("plainone"), Some(false), Some(false)));
    let ws = format!("ws://{addr}/v1/ws?user=plainone&token={}&v={}", a.token, env!("CARGO_PKG_VERSION"));
    assert!(tokio_tungstenite::connect_async(&ws).await.is_ok());
    let st: serde_json::Value = http.get(format!("{base}/v1/me/security")).bearer_auth(&a.token).send().await.unwrap().json().await.unwrap();
    assert_eq!((st["required"].as_bool(), st["totp"].as_bool()), (Some(false), Some(false)));

    // The name is taken now; a short password is refused.
    let mut c = Client::new("other");
    c.login(&http, &base).await;
    let r = http.post(format!("{base}/v1/users/signup")).bearer_auth(&c.token)
        .json(&serde_json::json!({ "username": "plainone", "password": "plain-secret" })).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 409);
    let r = http.post(format!("{base}/v1/users/signup")).bearer_auth(&c.token)
        .json(&serde_json::json!({ "username": "plaintwo", "password": "short" })).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 400);

    // Without 2FA: no copy on the server, and the account stays on its device.
    let r = http.put(format!("{base}/v1/backup")).bearer_auth(&a.token).body(b"AQBK1-test".to_vec()).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 403);
    let mut b = Client::new("plainone-2");
    b.login(&http, &base).await;
    let signin = |pw: &str, code: &str| serde_json::json!({ "username": "@plainone", "password": pw, "device_name": "Phone", "totp": code });
    let r = http.post(format!("{base}/v1/users/signin")).bearer_auth(&b.token).json(&signin("plain-secret", "")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 403);
    assert!(r.text().await.unwrap().contains("lives on one device"));
    let r = http.post(format!("{base}/v1/users/signin")).bearer_auth(&b.token).json(&signin("wrong-secret", "")).send().await.unwrap();
    assert!(r.text().await.unwrap().contains("wrong @username or password"));

    // The user turns 2FA on in the settings.
    let setup = aqua_client_core::Transport::me_call_at(&base, &a.identity, "POST", "2fa/setup", Some(serde_json::json!({}))).await.unwrap();
    let secret = aqua_server::totp::unbase32(setup["secret"].as_str().unwrap()).unwrap();
    let now = || format!("{:06}", aqua_server::totp::code_at(&secret, aqua_server::totp::now_step()));
    let on = aqua_client_core::Transport::me_call_at(&base, &a.identity, "POST", "2fa/enable", Some(serde_json::json!({ "code": now() }))).await.unwrap();
    let backup: Vec<String> = serde_json::from_value(on["backup"].clone()).unwrap();

    // Now another device can join: password, then a backup code (the app
    // code of this time step is already used up by `enable`).
    let r = http.post(format!("{base}/v1/users/signin")).bearer_auth(&b.token).json(&signin("plain-secret", "")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 401);
    let r = http.post(format!("{base}/v1/users/signin")).bearer_auth(&b.token).json(&signin("plain-secret", &backup[0])).send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["username"], "plainone");
    let r = http.get(format!("{base}/v1/me/backup")).bearer_auth(&b.token).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 404);

    // ...and the user may turn it off again.
    let r = http.post(format!("{base}/v1/me/2fa/disable")).bearer_auth(&a.token).json(&serde_json::json!({ "code": backup[1] })).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 204, "{}", r.text().await.unwrap());

    // An app older than the minimum (1.21.0-23) (or one that doesn't say) isn't served.
    let old = reqwest::Client::builder().user_agent("aqua-client-core/1.21.0-22").build().unwrap();
    let r = old.post(format!("{base}/v1/auth/challenge")).json(&serde_json::json!({ "identity_dh_pub": "x" })).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 426);
    let r = reqwest::Client::new().post(format!("{base}/v1/users/signup")).json(&serde_json::json!({})).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 426);
    let st: serde_json::Value = reqwest::get(format!("{base}/v1/stats")).await.unwrap().json().await.unwrap();
    assert_eq!(st["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(st["min_client"], "1.21.0-23");
}

/// 1.2.0-4: Telegram as the second factor. An account signed up with a
/// confirmed Telegram sign-in can move to another device: password +
/// confirming in that same Telegram account.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn telegram_is_a_second_factor() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let mut a = Client::new("tgone");
    a.login(&http, &base).await;
    // An expired proof leaves the name free for a fresh confirmation.
    let r = http.post(format!("{base}/v1/users/signup")).bearer_auth(&a.token)
        .json(&serde_json::json!({ "username": "tgone", "password": "tg-secret-1", "tg_ticket": "expired" }))
        .send().await.unwrap();
    assert_eq!(r.status().as_u16(), 400);
    assert!(r.text().await.unwrap().contains("Telegram confirmation has expired"));
    let t = aqua_server::tglogin::test_ticket("424242", "@tgperson");
    let r = http.post(format!("{base}/v1/users/signup")).bearer_auth(&a.token)
        .json(&serde_json::json!({ "username": "tgone", "password": "tg-secret-1", "tg_ticket": t })).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 204, "{}", r.text().await.unwrap());
    let st: serde_json::Value = http.get(format!("{base}/v1/me/security")).bearer_auth(&a.token).send().await.unwrap().json().await.unwrap();
    assert_eq!((st["tg"].as_str(), st["totp"].as_bool()), (Some("@tgperson"), Some(false)));
    // Portable: a copy on the relay is kept.
    let r = http.put(format!("{base}/v1/backup")).bearer_auth(&a.token).body(b"AQBK1-tg".to_vec()).send().await.unwrap();
    assert!(r.status().is_success());

    let mut b = Client::new("tgone-2");
    b.login(&http, &base).await;
    let signin = |tg: &str| serde_json::json!({ "username": "tgone", "password": "tg-secret-1", "tg_ticket": tg });
    let r = http.post(format!("{base}/v1/users/signin")).bearer_auth(&b.token).json(&signin("")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 401);
    assert!(r.text().await.unwrap().contains("confirm the sign-in in Telegram"));
    let other = aqua_server::tglogin::test_ticket("999", "@someone");
    let r = http.post(format!("{base}/v1/users/signin")).bearer_auth(&b.token).json(&signin(&other)).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 401);
    let used = aqua_server::tglogin::test_ticket("424242", "@tgperson");
    let r = http.post(format!("{base}/v1/users/signin")).bearer_auth(&b.token).json(&signin(&used)).send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    // A ticket works once.
    let r = http.post(format!("{base}/v1/users/signin")).bearer_auth(&b.token).json(&signin(&used)).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 400);
    let got = http.get(format!("{base}/v1/me/backup")).bearer_auth(&b.token).send().await.unwrap().bytes().await.unwrap();
    assert_eq!(&got[..], b"AQBK1-tg");

    let mut passwordless = Client::new("tgone-no-password");
    passwordless.login(&http, &base).await;
    let t = aqua_server::tglogin::test_ticket("424242", "@tgperson");
    let r = http.post(format!("{base}/v1/me/tg")).bearer_auth(&a.token)
        .json(&serde_json::json!({ "ticket": t, "telegram_login": true }))
        .send().await.unwrap();
    assert!(r.status().is_success());
    assert_eq!(r.json::<serde_json::Value>().await.unwrap()["telegram_login"].as_bool(), Some(true));
    let t = aqua_server::tglogin::test_ticket("424242", "@tgperson");
    let r = http.post(format!("{base}/v1/users/signin")).bearer_auth(&passwordless.token)
        .json(&serde_json::json!({ "username": "tgone", "password": "", "tg_ticket": t, "telegram_only": true }))
        .send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200, "{}", r.text().await.unwrap());

    // Unlinked: bound to its devices again.
    let r = http.delete(format!("{base}/v1/me/tg")).bearer_auth(&a.token).send().await.unwrap();
    assert!(r.status().is_success());
    let mut c = Client::new("tgone-3");
    c.login(&http, &base).await;
    let r = http.post(format!("{base}/v1/users/signin")).bearer_auth(&c.token).json(&signin("")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 403);
    // No bot on this relay: the start says so.
    if std::env::var("AQUA_TG_BOT_TOKEN").is_err() && !std::path::Path::new("aqua-telegram.json").exists() {
        let r = http.post(format!("{base}/v1/auth/tg/start")).json(&serde_json::json!({})).send().await.unwrap();
        assert_eq!(r.status().as_u16(), 404);
    }
}

/// 1.2.0-4: bots may write to other bots (agent workflows), slowly; the
/// other bot sees the message is from a bot.
#[tokio::test]
async fn bots_talk_to_bots() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let mut owner = Client::new("b2bowner");
    owner.login(&http, &base).await;
    let mut toks = Vec::new();
    for name in ["b2b_devbot", "b2b_gitbot"] {
        let v: serde_json::Value = http.post(format!("{base}/v1/bot/register")).bearer_auth(&owner.token)
            .json(&serde_json::json!({ "username": name, "display_name": name })).send().await.unwrap().json().await.unwrap();
        toks.push(v["token"].as_str().unwrap().to_string());
    }
    let r = http.post(format!("{base}/v1/bot/send")).header("Authorization", format!("Bot {}", toks[0]))
        .json(&serde_json::json!({ "to": "b2b_gitbot", "text": "@b2b_gitbot can you test my latest commit?" })).send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.status());
    let ups: serde_json::Value = http.get(format!("{base}/v1/bot/updates?token={}&after=0&timeout=2", toks[1])).send().await.unwrap().json().await.unwrap();
    let u = ups.as_array().unwrap().iter().find(|u| u["from"] == "b2b_devbot").expect("the other bot got it");
    assert_eq!(u["from_bot"], true);
    // And it may answer.
    let r = http.post(format!("{base}/v1/bot/send")).header("Authorization", format!("Bot {}", toks[1]))
        .json(&serde_json::json!({ "to": "b2b_devbot", "text": "Tests passed!" })).send().await.unwrap();
    assert!(r.status().is_success());
}

/// AQUA-SEC-011: one device address holds at most `WS_PER_ADDRESS` live
/// connections; a new one closes the oldest instead of piling up.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn connections_per_address_are_capped() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let mut c = Client::new("wscap");
    c.login(&http, &base).await;
    let url = format!("ws://{addr}/v1/ws?user=wscap&token={}&v=1.21.0-23", c.token);
    let (mut first, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    let mut rest = Vec::new();
    for _ in 0..aqua_server::WS_PER_ADDRESS {
        rest.push(tokio_tungstenite::connect_async(&url).await.unwrap().0);
    }
    // The first connection's loop ends: the socket closes or the stream ends.
    let ended = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            match first.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break true,
                Some(Ok(_)) => continue,
            }
        }
    }).await;
    assert_eq!(ended, Ok(true), "the oldest connection must be closed");
    // The newest is alive and served.
    let last = rest.last_mut().unwrap();
    last.send(Message::Ping(Vec::new().into())).await.unwrap();
}

/// REV-002: one address can't fill the relay's pending challenges for
/// everyone — past its burst it gets 429, while other addresses still sign in.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn challenges_are_limited_per_address() {
    spawn_server().await; // the shared test database
    let state = aqua_server::AppState::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, aqua_server::app(state).into_make_service_with_connect_info::<std::net::SocketAddr>()).await.unwrap();
    });
    let base = format!("http://{addr}");
    let http = test_http();
    let ask = |ip: &'static str| {
        let http = http.clone();
        let base = base.clone();
        async move {
            let id = IdentityKeyPair::generate();
            http.post(format!("{base}/v1/auth/challenge"))
                .header("x-real-ip", ip)
                .json(&ChallengeRequest { identity_dh_pub: URL_SAFE_NO_PAD.encode(id.public().dh_pub.as_bytes()) })
                .send().await.unwrap().status().as_u16()
        }
    };
    let mut codes = Vec::new();
    for _ in 0..(aqua_server::auth::CHALLENGE_PER_IP.0 as usize + 5) {
        codes.push(ask("203.0.113.7").await);
    }
    assert!(codes[..aqua_server::auth::CHALLENGE_PER_IP.0 as usize].iter().all(|c| *c == 200), "{codes:?}");
    assert_eq!(*codes.last().unwrap(), 429, "the flooding address is slowed down");
    assert_eq!(ask("198.51.100.9").await, 200, "another address still gets a challenge");
}

/// REV-003: a banned account's still-valid token gets no one-time prekeys.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn banned_token_gets_no_one_time_prekeys() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let mut owner = Client::new("opkowner");
    owner.login(&http, &base).await;
    let b = owner.fresh_bundle(5);
    assert!(http.post(format!("{base}/v1/bundle/opkowner")).bearer_auth(&owner.token).json(&b).send().await.unwrap().status().is_success());
    let mut bad = Client::new("opkbad");
    bad.login(&http, &base).await;
    let got: PreKeyBundle = http.get(format!("{base}/v1/bundle/opkowner")).bearer_auth(&bad.token).send().await.unwrap().json().await.unwrap();
    assert!(got.one_time_prekey.is_some(), "before the ban");
    let r = http.post(format!("{base}/v1/users/signup")).bearer_auth(&bad.token)
        .json(&serde_json::json!({ "username": "opkbad", "password": "a long password 1" })).send().await.unwrap();
    assert!(r.status().is_success(), "signup: {}", r.status());
    assert!(aqua_server::directory::Directory::open().unwrap().ban("opkbad").is_some());
    let got: PreKeyBundle = http.get(format!("{base}/v1/bundle/opkowner")).bearer_auth(&bad.token).send().await.unwrap().json().await.unwrap();
    assert!(got.one_time_prekey.is_none(), "a banned token takes no one-time prekey");
}

/// AQUA-SEC-011: a WebSocket message over WS_MAX_MESSAGE closes the
/// connection instead of being buffered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn oversized_websocket_message_closes_the_connection() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let mut c = Client::new("wsbig");
    c.login(&http, &base).await;
    let url = format!("ws://{addr}/v1/ws?user=wsbig&token={}&v=1.21.0-23", c.token);
    let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    let big = vec![b'x'; aqua_server::WS_MAX_MESSAGE + 1024];
    let _ = ws.send(Message::Binary(big.into())).await;
    let ended = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break true,
                Some(Ok(_)) => continue,
            }
        }
    }).await;
    assert_eq!(ended, Ok(true));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rtc2_ice_requires_registered_identity() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    let url = format!("{base}/v1/rtc2/ice");
    assert_eq!(http.get(&url).send().await.unwrap().status().as_u16(), 401);
    let mut a = Client::new("rtc2iceqa");
    a.login(&http, &base).await;
    assert_eq!(http.get(&url).bearer_auth(&a.token).send().await.unwrap().status().as_u16(), 403);
    let r = http.post(format!("{base}/v1/users/signup")).bearer_auth(&a.token)
        .json(&serde_json::json!({"username":"rtc2iceqa","password":"qa-only-secret","display_name":"Synthetic QA"})).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 204);
    let r = http.get(&url).bearer_auth(&a.token).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(r.headers().get("cache-control").unwrap(), "no-store");
    assert!(r.json::<serde_json::Value>().await.unwrap().is_object());
    // Existing legacy route keeps its existing response shape.
    assert_eq!(http.get(format!("{base}/v1/ice")).send().await.unwrap().status().as_u16(), 200);
}

/// Real loopback server: strictly separate create and rotate, concurrent
/// same-owner creates, owner ACL, old token revocation and constructor ACL.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn strict_bot_manager_owner_lifecycle() {
    let addr = spawn_server().await;
    let base = format!("http://{addr}");
    let http = test_http();
    async fn registered(http:&reqwest::Client,base:&str,name:&str)->Client {
        let mut c=Client::new(name); c.login(http,base).await;
        let email=format!("{name}@x.com");
        let code:serde_json::Value=http.post(format!("{base}/v1/auth/email/request")).json(&serde_json::json!({"email":email})).send().await.unwrap().json().await.unwrap();
        let t:serde_json::Value=http.post(format!("{base}/v1/auth/email/verify")).json(&serde_json::json!({"email":email,"code":code["dev_code"]})).send().await.unwrap().json().await.unwrap();
        let r=http.post(format!("{base}/v1/users/register")).bearer_auth(&c.token).json(&serde_json::json!({"ticket":t["ticket"],"username":name,"password":"correct horse battery"})).send().await.unwrap();
        assert!(r.status().is_success()); c
    }
    let a=registered(&http,&base,"qabotalice").await;
    let b=registered(&http,&base,"qabotbob").await;
    let url=format!("{base}/v1/bot/register-strict-v1");
    let request=|owner:&Client, name:&str, op:&str, display:&str| http.post(&url).bearer_auth(&owner.token).json(&serde_json::json!({"username":name,"display_name":display,"operation":op}));
    let unauth=http.post(&url).json(&serde_json::json!({"username":"qabottest","operation":"create"})).send().await.unwrap(); assert_eq!(unauth.status().as_u16(),401);
    let missing=request(&a,"qabottest","rotate","").send().await.unwrap();assert_eq!(missing.status().as_u16(),404);
    let (one,two)=tokio::join!(request(&a,"qabot.test","create","Actual name").send(),request(&a,"qabot.test","create","Actual name").send());
    let one=one.unwrap();let two=two.unwrap();
    assert!((one.status().is_success() && two.status().as_u16()==409)||(two.status().is_success() && one.status().as_u16()==409));
    let (good,bad)=if one.status().is_success(){(one,two)}else{(two,one)};
    assert!(!bad.text().await.unwrap().contains("aqbot_"));
    let first:serde_json::Value=good.json().await.unwrap();
    let old=first["token"].as_str().unwrap();
    let me=|token:&str|http.get(format!("{base}/v1/bot/me")).header("Authorization",format!("Bot {token}"));
    assert!(me(old).send().await.unwrap().status().is_success());
    assert_eq!(request(&b,"qabot.test","create","Hijacked").send().await.unwrap().status().as_u16(),409);
    assert_eq!(request(&b,"qabot.test","rotate","Hijacked").send().await.unwrap().status().as_u16(),404);
    assert!(me(old).send().await.unwrap().status().is_success());
    let list=|owner:&Client|http.get(format!("{base}/v1/bot/list")).bearer_auth(&owner.token);
    let owned:serde_json::Value=list(&a).send().await.unwrap().json().await.unwrap();assert_eq!(owned[0]["username"],"qabot.test");assert_eq!(owned[0]["token"],"");
    let other:serde_json::Value=list(&b).send().await.unwrap().json().await.unwrap();assert_eq!(other.as_array().unwrap().len(),0);
    let spec_url=format!("{base}/v1/botmaker/owned/qabot.test");
    let spec=serde_json::json!({"about":"synthetic bot","start":{"text":"hello"},"commands":[{"command":"help","description":"Help","reply":{"text":"help reply"}}]});
    assert_eq!(http.put(&spec_url).bearer_auth(&b.token).json(&spec).send().await.unwrap().status().as_u16(),404);
    assert!(http.put(&spec_url).bearer_auth(&a.token).json(&spec).send().await.unwrap().status().is_success());
    let actual:serde_json::Value=http.get(&spec_url).bearer_auth(&a.token).send().await.unwrap().json().await.unwrap();
    assert_eq!(actual["about"],"synthetic bot");assert_eq!(actual["commands"][0]["command"],"help");
    assert_eq!(http.get(&spec_url).bearer_auth(&b.token).send().await.unwrap().status().as_u16(),404);
    let next:serde_json::Value=request(&a,"qabot.test","rotate","Stale name").send().await.unwrap().json().await.unwrap();
    let replacement=next["token"].as_str().unwrap();assert_ne!(replacement,old);
    assert!(!me(old).send().await.unwrap().status().is_success());
    let bot:serde_json::Value=me(replacement).send().await.unwrap().json().await.unwrap();assert_eq!(bot["display_name"],"Actual name");
    assert_eq!(request(&a,"qabot.test","create","Stale").send().await.unwrap().status().as_u16(),409);
    assert!(me(replacement).send().await.unwrap().status().is_success());
    let del=format!("{base}/v1/bot/qabot.test");
    assert_eq!(http.delete(&del).bearer_auth(&b.token).send().await.unwrap().status().as_u16(),403);
    assert!(http.delete(&del).bearer_auth(&a.token).send().await.unwrap().status().is_success());
    assert!(!me(replacement).send().await.unwrap().status().is_success());
    assert_eq!(request(&a,"qabot.test","rotate","").send().await.unwrap().status().as_u16(),404);
    let bob:serde_json::Value=request(&b,"qabot.test","create","Bob replacement").send().await.unwrap().json().await.unwrap();
    let bob_token=bob["token"].as_str().unwrap();
    let fresh:serde_json::Value=http.get(&spec_url).bearer_auth(&b.token).send().await.unwrap().json().await.unwrap();
    assert!(fresh.is_null(),"replacement must not inherit previous constructor");
    assert_eq!(http.put(&spec_url).bearer_auth(&a.token).json(&spec).send().await.unwrap().status().as_u16(),404);
    let token_spec=format!("{base}/v1/botmaker/spec");
    assert_eq!(http.put(&token_spec).header("Authorization",format!("Bot {replacement}")).json(&spec).send().await.unwrap().status().as_u16(),401);
    assert_eq!(http.delete(&token_spec).header("Authorization",format!("Bot {replacement}")).send().await.unwrap().status().as_u16(),401);
    assert!(http.put(&spec_url).bearer_auth(&b.token).json(&spec).send().await.unwrap().status().is_success());
    let own:serde_json::Value=http.get(&token_spec).header("Authorization",format!("Bot {bob_token}")).send().await.unwrap().json().await.unwrap();
    assert_eq!(own["about"],"synthetic bot");
    assert!(http.delete(&del).bearer_auth(&b.token).send().await.unwrap().status().is_success());
}
