//! WebSocket + HTTP transport to `aqua-server`.
//!
//! Responsibilities:
//!
//! * Sign in with the server via the challenge → verify flow and cache
//!   the resulting bearer token.
//! * Publish and fetch prekey bundles over HTTP.
//! * Hold a live WebSocket to relay [`InitialMessage`]s and
//!   [`Envelope`]s to peers and hand incoming ones back to the caller
//!   as [`Incoming`] events on an mpsc channel.
//!
//! The transport does not run any crypto. Encryption / decryption
//! happens in the caller against the vault-backed `Session` for each
//! peer.

use aqua_core::{
    keys::{IdentityKeyPair, PreKeyBundle},
    wire::{
        auth::{ChallengeRequest, ChallengeResponse, VerifyRequest, VerifyResponse},
        BundleUpload, Envelope, InitialMessage, PayloadKind, RelayMessage,
    },
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use futures_util::{SinkExt, StreamExt};
use std::sync::RwLock;
use thiserror::Error;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

// ---------- Optional outbound proxy --------------------------------------
//
// "Connect through a server": when set, every HTTP request and the relay
// WebSocket are routed through a local SOCKS5 proxy (e.g. one exposed by an
// OpenFlux tunnel). This is a plain client-side proxy setting — Aquamarine
// does not run or know anything about the tunnel itself.

static PROXY: RwLock<Option<String>> = RwLock::new(None);

/// Set (or clear) the SOCKS5 proxy URL, e.g. `socks5://127.0.0.1:1080`.
/// `socks5h://` resolves DNS at the proxy. Pass `None`/empty to go direct.
pub fn set_proxy(url: Option<String>) {
    let v = url.and_then(|u| {
        let u = u.trim().to_string();
        if u.is_empty() { None } else { Some(u) }
    });
    if let Ok(mut g) = PROXY.write() {
        *g = v;
    }
}

/// The currently configured proxy URL, if any.
pub fn proxy() -> Option<String> {
    PROXY.read().ok().and_then(|g| g.clone())
}

/// Delivery ids seen lately, process-wide so a reconnect (a new
/// [`Transport`]) still drops what the relay sends again.
static SEEN: std::sync::Mutex<Option<(std::collections::HashSet<String>, std::collections::VecDeque<String>)>> =
    std::sync::Mutex::new(None);

/// First time we see `id`? Remembers the last 4096.
fn first_sighting(id: &str) -> bool {
    let Ok(mut g) = SEEN.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) else { return true };
    let (set, order) = g.get_or_insert_with(Default::default);
    if !set.insert(id.to_string()) {
        return false;
    }
    order.push_back(id.to_string());
    while order.len() > 4096 {
        if let Some(old) = order.pop_front() {
            set.remove(&old);
        }
    }
    true
}

/// A relay that confirms deliveries but hasn't confirmed one for this long
/// is unreachable, whatever the socket says: reconnect.
const ACK_DEADLINE: std::time::Duration = std::time::Duration::from_secs(15);

/// What the relay hasn't confirmed yet (only when it confirms at all).
#[derive(Default)]
struct Acks {
    /// The relay greeted us with "I confirm" (1.0.6+).
    on: std::sync::atomic::AtomicBool,
    unconfirmed: std::sync::Mutex<std::collections::VecDeque<(RelayMessage, std::time::Instant)>>,
}

impl Acks {
    fn on(&self) -> bool {
        self.on.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn confirmed(&self, id: &str) {
        if let Ok(mut q) = self.unconfirmed.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) {
            q.retain(|(m, _)| m.id.as_deref() != Some(id));
        }
    }
    fn overdue(&self) -> bool {
        self.on() && self.unconfirmed.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).ok().and_then(|q| q.front().map(|(_, at)| at.elapsed() > ACK_DEADLINE)).unwrap_or(false)
    }
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn new_delivery_id() -> String {
    let mut b = [0u8; 16];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    hex::encode(b)
}

/// Ping the relay this often…
const KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(20);
/// …and call the connection dead after this long without any frame.
const SILENCE_LIMIT: std::time::Duration = std::time::Duration::from_secs(50);

/// A reqwest client that honours the configured proxy.
pub fn http_client() -> Result<reqwest::Client, TransportError> {
    let mut b = reqwest::Client::builder()
        // A home relay's LAN address from outside the home network never
        // answers: give up soon so the next known address gets its turn.
        .connect_timeout(std::time::Duration::from_secs(8))
        // No request ever had a time limit: a reply that stalled (a pooled
        // connection the phone's network had silently dropped) hung for
        // good — and with it the message being sent (device lists are looked
        // up first) or the whole connect. A stall between two reads ends the
        // request instead; big files still stream as long as bytes move.
        .read_timeout(std::time::Duration::from_secs(25))
        // Mobile networks and home routers forget idle connections within a
        // minute; reusing one of those is what stalled. Keep them shorter
        // and probe the ones in use.
        .pool_idle_timeout(std::time::Duration::from_secs(20))
        .tcp_keepalive(std::time::Duration::from_secs(15))
        .user_agent(concat!("aqua-client-core/", env!("CARGO_PKG_VERSION")))
        // The relay serves only apps from 1.2.0 on (see aqua-server `MIN_VERSION`).
        .default_headers({
            let mut h = reqwest::header::HeaderMap::new();
            h.insert("x-aqua-version", reqwest::header::HeaderValue::from_static(env!("CARGO_PKG_VERSION")));
            h
        });
    Ok(app_proxy(b)?.build()?)
}

/// The app's one rule for reaching relays, for every client that talks to
/// one (sign-in server list, LAN scan, federation): the proxy from Settings,
/// else direct. Never the system's or the environment's proxy — a VPN app in
/// "system proxy" mode (v2rayN, Happ, Hiddify…) would otherwise carry the
/// server list's checks into a VPN that may not reach the relay, while the
/// chat itself goes direct: the list said "no answer" for a working server.
pub fn app_proxy(b: reqwest::ClientBuilder) -> Result<reqwest::ClientBuilder, TransportError> {
    Ok(match proxy() {
        Some(p) => b.proxy(reqwest::Proxy::all(&p).map_err(TransportError::Http)?),
        None => b.no_proxy(),
    })
}

/// "error sending request" alone says nothing; append the causes
/// (connection refused / timed out / permission denied …).
fn error_chain(e: &reqwest::Error) -> String {
    let mut out = e.to_string();
    let mut src = std::error::Error::source(e);
    while let Some(s) = src {
        let msg = s.to_string();
        if !out.contains(&msg) {
            out.push_str(": ");
            out.push_str(&msg);
        }
        src = s.source();
    }
    out
}

// ---------- Errors --------------------------------------------------------

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("file I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("HTTP: {}", error_chain(.0))]
    Http(#[from] reqwest::Error),
    #[error("WebSocket: {0}")]
    Ws(#[from] tokio_tungstenite::tungstenite::Error),
    #[error("server responded {status}: {body}")]
    Server { status: u16, body: String },
    #[error("bad server payload: {0}")]
    BadPayload(String),
    #[error("crypto: {0}")]
    Crypto(#[from] aqua_core::CryptoError),
    #[error("codec: {0}")]
    Codec(#[from] bincode::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

// ---------- Directory types ------------------------------------------------

/// A public profile card from the server's user directory.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProfileCard {
    pub username: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub is_bot: bool,
    #[serde(default)]
    pub created_at: i64,
    /// Public extras (banner colours, status, pronouns, …). `{}` on old servers.
    #[serde(default)]
    pub extra: serde_json::Value,
    /// Avatar image version on the server (0 = none).
    #[serde(default)]
    pub avatar_ver: i64,
    /// Banner image version on the server (0 = none).
    #[serde(default)]
    pub banner_ver: i64,
    /// "Favourite track" audio version (0 = none; older servers omit it).
    #[serde(default)]
    pub music_ver: i64,
    /// The account's ID, like Telegram's (older relays: "").
    #[serde(default)]
    pub uid: String,
    /// Check mark from this relay's @verify bot.
    #[serde(default)]
    pub verified: bool,
}

/// Request an email verification code (no auth required). Returns the
/// code itself only when the server is in dev mode.
pub async fn request_email_code(server_url: &str, email: &str) -> Result<Option<String>, TransportError> {
    Ok(request_email_code_ex(server_url, email, "").await?.dev_code)
}

/// What the relay said about a code request.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CodeRequest {
    /// Dev-mode relays (no mail server) hand the code back.
    #[serde(default)]
    pub dev_code: Option<String>,
    /// The relay has a mail server but couldn't send: the code is in the
    /// relay's console / admin panel.
    #[serde(default)]
    pub delivery_failed: bool,
    #[serde(default)]
    pub error: Option<String>,
}

/// `purpose` = "signup" | "signin" | "reset" | "": the relay refuses a sign-up
/// for an e-mail that already has an account (409) and a sign-in / reset for
/// one that has none (404).
pub async fn request_email_code_ex(server_url: &str, email: &str, purpose: &str) -> Result<CodeRequest, TransportError> {
    request_email_code_nonce(server_url, email, purpose, "").await
}

/// With `nonce` (random, from this app): the e-mail also carries an "It's
/// me" link, and `poll_email_code` gets the code once it's tapped.
pub async fn request_email_code_nonce(server_url: &str, email: &str, purpose: &str, nonce: &str) -> Result<CodeRequest, TransportError> {
    request_email_code_invite(server_url, email, purpose, nonce, "").await
}

/// The same, with an invitation code of an invite-only relay (QR `aqua:join`).
pub async fn request_email_code_invite(server_url: &str, email: &str, purpose: &str, nonce: &str, invite: &str) -> Result<CodeRequest, TransportError> {
    let http = http_client()?;
    check_server(&http, server_url).await?;
    let url = format!("{}/v1/auth/email/request", server_url.trim_end_matches('/'));
    let r = http.post(&url).json(&serde_json::json!({ "email": email, "purpose": purpose, "nonce": nonce, "invite": invite })).send().await?;
    if !r.status().is_success() {
        return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
    }
    Ok(r.json::<CodeRequest>().await?)
}

/// The code, once the "It's me" link in the e-mail was tapped (else None).
/// Relays without the link answer 404: also None.
pub async fn poll_email_code(server_url: &str, email: &str, nonce: &str) -> Result<Option<String>, TransportError> {
    let http = http_client()?;
    let url = format!("{}/v1/auth/email/poll", server_url.trim_end_matches('/'));
    let r = http.post(&url).json(&serde_json::json!({ "email": email, "nonce": nonce })).send().await?;
    if !r.status().is_success() {
        return Ok(None);
    }
    let v: serde_json::Value = r.json().await?;
    Ok(v["code"].as_str().map(str::to_string))
}

/// Verify an email code (no auth required). Returns a registration
/// ticket on success.
pub async fn verify_email_code(server_url: &str, email: &str, code: &str) -> Result<String, TransportError> {
    #[derive(serde::Deserialize)]
    struct Resp { ticket: String }
    let http = http_client()?;
    let url = format!("{}/v1/auth/email/verify", server_url.trim_end_matches('/'));
    let r = http.post(&url).json(&serde_json::json!({ "email": email, "code": code })).send().await?;
    if !r.status().is_success() {
        return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
    }
    Ok(r.json::<Resp>().await?.ticket)
}

/// One device of an account (`GET /v1/devices/:user`).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeviceInfo {
    /// Where envelopes for this device go: `user` (primary) or `user~id`.
    pub addr: String,
    pub id: String,
    #[serde(default)]
    pub primary: bool,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub added: i64,
    #[serde(default)]
    pub online: bool,
    #[serde(default)]
    pub current: bool,
}

// ---------- Incoming events ----------------------------------------------

#[derive(Debug)]
pub enum Incoming {
    /// A first message from a new peer. Caller must run
    /// `Session::accept_initial` to produce a live session and the
    /// first plaintext.
    /// `ts`: when the relay got it from the sender (unix ms), if it says.
    Initial { from: String, message: InitialMessage, ts: Option<i64> },
    /// A subsequent message on an existing session.
    Envelope { from: String, envelope: Envelope, ts: Option<i64> },
    /// An un-encrypted message from a bot.
    Plaintext { from: String, text: String, ts: Option<i64> },
    /// The socket closed cleanly.
    Closed,
    /// A transport-level error the caller may want to surface.
    Error(String),
}

// ---------- Transport -----------------------------------------------------

/// Handle to a live transport session. Drop it to disconnect.
// A narrow no-resend queue for opt-in realtime controls. A permit is bound
// to this transport generation and cancelled by the native call owner.
#[derive(Clone)]
pub struct EphemeralPermit {
    epoch: std::sync::Arc<std::sync::atomic::AtomicU64>,
    captured: u64,
    live: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl EphemeralPermit {
    pub fn valid(&self)->bool {
        use std::sync::atomic::Ordering::SeqCst;
        self.live.load(SeqCst) && self.epoch.load(SeqCst)==self.captured
    }
    pub fn cancel(&self){self.live.store(false,std::sync::atomic::Ordering::SeqCst);}
}
struct EphemeralPacket { msg:RelayMessage, permit:EphemeralPermit, deadline:std::time::Instant }
impl EphemeralPacket {
    fn valid(&self)->bool{self.permit.valid() && std::time::Instant::now()<=self.deadline}
}

pub struct Transport {
    server_url: String,
    username: String,
    /// The account's ID (empty with relays from before IDs).
    uid: String,
    /// The @name the app asked for, when the relay knows the account under
    /// another one now (an older account took it when relays joined).
    renamed_from: Option<String>,
    /// Bearer token + when it was issued. The server's tokens live one
    /// hour; [`Transport::bearer`] signs in again before that.
    token: std::sync::Mutex<(String, std::time::Instant, std::time::SystemTime)>,
    /// Kept to re-sign the auth challenge when the token gets old.
    identity: IdentityKeyPair,
    http: reqwest::Client,
    ws_out: mpsc::UnboundedSender<RelayMessage>,
    ephemeral_out: mpsc::Sender<EphemeralPacket>,
    ephemeral_epoch: std::sync::Arc<std::sync::atomic::AtomicU64>,
    acks: std::sync::Arc<Acks>,
    /// When the relay last sent anything (wall clock, unix ms — a phone's
    /// monotonic clock stands still in deep sleep).
    heard: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Kept alive so the WS read/write tasks stay running.
    _write_task: tokio::task::JoinHandle<()>,
    _read_task: tokio::task::JoinHandle<()>,
}

/// A replaced or abandoned connection stops at once. Its tasks used to run
/// on: the old reader reported "closed" up to a minute later and the app
/// dropped the new, working connection for it (and again, and again); a
/// connection whose setup failed went on reading — confirming messages to
/// the relay that nobody was there to take, so they were lost.
impl Drop for Transport {
    fn drop(&mut self) {
        self._write_task.abort();
        self._read_task.abort();
    }
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transport")
            .field("server_url", &self.server_url)
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

impl Transport {
    /// Runs the full sign-in flow, then opens the relay WebSocket.
    /// Returns the transport handle plus an mpsc receiver for
    /// [`Incoming`] events.
    pub async fn connect(
        server_url: &str,
        username: &str,
        identity: &IdentityKeyPair,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Incoming>), TransportError> {
        let http = http_client()?;

        // ---- 1. Sign in ----
        let token = sign_in(&http, server_url, identity).await?;
        // The relay's name for this account: it can differ from ours when
        // relays joined and an older account had the same @name.
        let me = whoami(&http, server_url, &token).await;
        // Two-step codes are required here and this account has none yet:
        // the app sets them up (signed in over HTTP), then connects again.
        if me.as_ref().is_some_and(|m| m.2) {
            return Err(TransportError::Server { status: 403, body: NEED_2FA.into() });
        }
        let (uid, renamed_from, username) = match me {
            Some((name, uid, _)) if !name.is_empty() && name != username => (uid, Some(username.to_string()), name),
            Some((_, uid, _)) => (uid, None, username.to_string()),
            None => (String::new(), None, username.to_string()),
        };
        let username = username.as_str();

        // ---- 2. Open the WS (direct, or through the SOCKS5 proxy) ----
        let ws_url = build_ws_url(server_url, username, &token)?;
        let ws = open_ws(&ws_url).await?;
        let (mut ws_write, mut ws_read) = ws.split();

        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<RelayMessage>();
        let (ephemeral_out,mut ephemeral_rx)=mpsc::channel::<EphemeralPacket>(128);
        let ephemeral_epoch=std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (in_tx, in_rx) = mpsc::unbounded_channel::<Incoming>();
        let acks = std::sync::Arc::new(Acks::default());
        let heard = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(unix_ms()));
        let heard_r = heard.clone();
        let (acks_w, acks_r, in_tx_w, out_tx_r) = (acks.clone(), acks.clone(), in_tx.clone(), out_tx.clone());

        // Writer task: forwards outgoing RelayMessages onto the socket
        // as binary JSON. Ends when the sender is dropped.
        // Also pings every 20 s: phones drop off Wi-Fi / mobile data without
        // the socket noticing, and a ping is what finds that out.
        let write_task = tokio::spawn(async move {
            let mut ping = tokio::time::interval(KEEPALIVE);
            ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            ping.tick().await;
            let mut watch = tokio::time::interval(std::time::Duration::from_secs(3));
            watch.tick().await;
            loop {
                tokio::select! {
                    _ = watch.tick() => {
                        // Sent, but the relay never said "got it": the link
                        // is dead even if the socket hasn't noticed.
                        if acks_w.overdue() {
                            tracing::warn!("relay didn't confirm a message in {ACK_DEADLINE:?}; reconnecting");
                            let _ = in_tx_w.send(Incoming::Closed);
                            break;
                        }
                    }
                    e = ephemeral_rx.recv() => {
                        let Some(packet)=e else {break};
                        if !packet.valid(){continue;}
                        if let Ok(bytes)=serde_json::to_vec(&packet.msg){
                            // Recheck immediately before socket write. Once
                            // bytes enter the wire, receiver challenge/expiry
                            // is the security boundary; never truncate a frame.
                            if !packet.valid(){continue;}
                            if ws_write.send(Message::Binary(bytes.into())).await.is_err(){
                                let _=in_tx_w.send(Incoming::Closed);break;
                            }
                        }
                    }
                    m = out_rx.recv() => {
                        let Some(msg) = m else { break };
                        match serde_json::to_vec(&msg) {
                            Ok(bytes) => {
                                if let Err(e) = ws_write.send(Message::Binary(bytes.into())).await {
                                    tracing::warn!(?e, "ws write failed; giving up on this connection");
                                    // Say so now: the reader may wait out the
                                    // whole silence limit before noticing.
                                    let _ = in_tx_w.send(Incoming::Closed);
                                    break;
                                }
                            }
                            Err(e) => tracing::warn!(?e, "encode outgoing"),
                        }
                    }
                    _ = ping.tick() => {
                        if ws_write.send(Message::Ping(Vec::new().into())).await.is_err() {
                            let _ = in_tx_w.send(Incoming::Closed);
                            break;
                        }
                    }
                }
            }
            let _ = ws_write.close().await;
        });

        // Reader task: parses incoming frames, dispatches decoded
        // Initial/Envelope events. Emits Incoming::Closed / Error too.
        let in_tx_r = in_tx.clone();
        let read_task = tokio::spawn(async move {
            loop {
                // Nothing at all (not even the pong to our ping) for this
                // long: the link is dead even if the OS hasn't said so.
                let frame = match tokio::time::timeout(SILENCE_LIMIT, ws_read.next()).await {
                    Ok(Some(f)) => f,
                    Ok(None) => {
                        let _ = in_tx_r.send(Incoming::Closed);
                        break;
                    }
                    Err(_) => {
                        tracing::warn!("relay silent for {SILENCE_LIMIT:?}; reconnecting");
                        let _ = in_tx_r.send(Incoming::Closed);
                        break;
                    }
                };
                heard_r.store(unix_ms(), std::sync::atomic::Ordering::Relaxed);
                match frame {
                    Ok(Message::Binary(bytes)) => {
                        dispatch_frame(&in_tx_r, &acks_r, &out_tx_r, &bytes);
                    }
                    Ok(Message::Text(text)) => {
                        dispatch_frame(&in_tx_r, &acks_r, &out_tx_r, text.as_bytes());
                    }
                    Ok(Message::Ping(_)) | Ok(Message::Pong(_)) => {}
                    Ok(Message::Close(_)) => {
                        let _ = in_tx_r.send(Incoming::Closed);
                        break;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        let _ = in_tx_r.send(Incoming::Error(format!("ws: {e}")));
                        break;
                    }
                }
            }
        });

        Ok((
            Self {
                server_url: server_url.to_string(),
                username: username.to_string(),
                uid,
                renamed_from,
                token: std::sync::Mutex::new((token, std::time::Instant::now(), std::time::SystemTime::now())),
                identity: identity.clone(),
                http,
                ws_out: out_tx,
                ephemeral_out,
                ephemeral_epoch,
                acks,
                heard,
                _write_task: write_task,
                _read_task: read_task,
            },
            in_rx,
        ))
    }

    /// Is this connection still working? Its tasks end when it closes, and a
    /// relay that said nothing for longer than its pings allow is gone too
    /// (the phone slept; the socket hasn't noticed yet). The app used to go
    /// by "there is a transport": a dead one stayed "connected", the
    /// reconnect loop stopped, and what was sent piled up unsent.
    pub fn is_alive(&self) -> bool {
        let quiet = unix_ms().saturating_sub(self.heard.load(std::sync::atomic::Ordering::Relaxed));
        !self._write_task.is_finished() && !self._read_task.is_finished() && quiet < SILENCE_LIMIT.as_millis() as u64
    }

    /// Messages a confirming relay never confirmed (the connection died
    /// under them). Empty with an older relay: nothing to tell apart there.
    pub fn take_unconfirmed(&self) -> Vec<RelayMessage> {
        if !self.acks.on() {
            return Vec::new();
        }
        self.acks.unconfirmed.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).map(|mut q| q.drain(..).map(|(m, _)| m).collect()).unwrap_or_default()
    }

    /// Send again what an earlier connection lost; same ids, so the
    /// recipient drops any copy that did get through.
    pub fn resend(&self, msgs: Vec<RelayMessage>) {
        for m in msgs {
            let _ = self.push(m);
        }
    }

    pub fn username(&self) -> &str { &self.username }
    /// The account's ID ("" with an older relay).
    pub fn uid(&self) -> &str { &self.uid }
    /// The @name asked for, if the relay knows this account under another.
    pub fn renamed_from(&self) -> Option<&str> { self.renamed_from.as_deref() }

    /// The @username an account ID has now.
    pub async fn username_by_uid(&self, uid: &str) -> Result<Option<String>, TransportError> {
        if uid.is_empty() || !uid.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(None);
        }
        let url = format!("{}/v1/users/by-id/{}", self.server_url.trim_end_matches('/'), uid);
        let r = self.http.get(&url).send().await?;
        if r.status().as_u16() == 404 {
            return Ok(None);
        }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        let v: serde_json::Value = r.json().await?;
        Ok(v["username"].as_str().map(str::to_string))
    }
    /// The current bearer token (may be close to expiry — prefer [`Self::bearer`]).
    pub fn token(&self) -> String { self.token.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).map(|t| t.0.clone()).unwrap_or_default() }

    /// A bearer token that is valid for a while yet: tokens older than
    /// 45 minutes (they expire after 60) are renewed by signing a fresh
    /// challenge. Without this every request failed with "token has
    /// expired" once the app had been open for an hour.
    ///
    /// The age is taken from both clocks: `Instant` stands still while the
    /// computer or phone sleeps (Linux/Android), so after a night's sleep an
    /// hour-old token looked a minute old and every request got "401 token
    /// has expired"; the wall clock counts the sleep (a clock set back makes
    /// the token "old" too — one extra sign-in, nothing worse).
    pub async fn bearer(&self) -> Result<String, TransportError> {
        const RENEW_AFTER: std::time::Duration = std::time::Duration::from_secs(45 * 60);
        if let Ok(t) = self.token.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) {
            let wall = std::time::SystemTime::now().duration_since(t.2).unwrap_or(RENEW_AFTER);
            if t.1.elapsed() < RENEW_AFTER && wall < RENEW_AFTER {
                return Ok(t.0.clone());
            }
        }
        self.renew_token().await
    }

    /// Sign a fresh challenge now (also after a "token has expired" answer).
    pub async fn renew_token(&self) -> Result<String, TransportError> {
        let fresh = sign_in(&self.http, &self.server_url, &self.identity).await?;
        if let Ok(mut t) = self.token.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) {
            *t = (fresh.clone(), std::time::Instant::now(), std::time::SystemTime::now());
        }
        Ok(fresh)
    }

    /// Authenticated RTC2 ICE discovery. Never use the public legacy endpoint.
    /// No renderer-provided URL, no credential in argv/logs, no cross-origin redirect.
    pub async fn rtc2_ice(&self, permit: &EphemeralPermit) -> Result<serde_json::Value, String> {
        use std::time::Duration;
        if !permit.valid() || !self.is_alive() { return Err("stale call scope".into()); }
        let url = reqwest::Url::parse(&format!("{}/v1/rtc2/ice", self.server_url.trim_end_matches('/'))).map_err(|_|"invalid relay URL")?;
        if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() { return Err("invalid relay URL".into()); }
        let bearer = self.bearer().await.map_err(|_|"ICE authentication failed")?;
        if !permit.valid() || !self.is_alive() { return Err("stale call scope".into()); }
        let client = app_proxy(reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(5))).map_err(|_|"ICE client unavailable")?.build().map_err(|_|"ICE client unavailable")?;
        let mut r = client.get(url.clone()).header("x-aqua-version", env!("CARGO_PKG_VERSION")).bearer_auth(bearer).timeout(Duration::from_secs(8)).send().await.map_err(|_|"ICE discovery failed")?;
        if r.url() != &url || !r.status().is_success() { return Err("authenticated ICE endpoint unavailable".into()); }
        if r.content_length().is_some_and(|n| n > 16384) { return Err("ICE response too large".into()); }
        let mut bytes = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(|_|"ICE response failed")? {
            if !permit.valid() || bytes.len().saturating_add(chunk.len()) > 16384 { return Err("stale or oversized ICE response".into()); }
            bytes.extend_from_slice(&chunk);
        }
        if !permit.valid() || !self.is_alive() { return Err("stale call scope".into()); }
        serde_json::from_slice(&bytes).map_err(|_|"invalid ICE response".into())
    }

    pub async fn upload_bundle(&self, bundle: &BundleUpload) -> Result<(), TransportError> {
        let url = format!("{}/v1/bundle/{}", self.server_url.trim_end_matches('/'), self.username);
        let r = self
            .http
            .post(&url)
            .bearer_auth(self.bearer().await?)
            .json(bundle)
            .send()
            .await?;
        if !r.status().is_success() {
            return Err(TransportError::Server {
                status: r.status().as_u16(),
                body: r.text().await.unwrap_or_default(),
            });
        }
        Ok(())
    }

    pub async fn fetch_bundle(&self, peer: &str) -> Result<PreKeyBundle, TransportError> {
        let url = format!("{}/v1/bundle/{}", self.server_url.trim_end_matches('/'), peer);
        // Signed in: relays from 1.21.0-23 hand out a one-time prekey (and
        // look in the rest of the network) only then (AQUA-SEC-007).
        let mut req = self.http.get(&url);
        if let Ok(t) = self.bearer().await {
            req = req.bearer_auth(t);
        }
        let r = req.send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server {
                status: r.status().as_u16(),
                body: r.text().await.unwrap_or_default(),
            });
        }
        Ok(r.json::<PreKeyBundle>().await?)
    }

    /// Upload an encrypted blob to the content-addressed store. Server
    /// checks that the SHA-256 of the body matches `cid`.
    pub async fn upload_blob(&self, cid: &str, bytes: Vec<u8>) -> Result<(), TransportError> {
        self.upload_blob_ext(cid, bytes, false).await
    }

    /// `keep`: ask the relay to hold it long-term (group photos, ≤ 4 MiB)
    /// instead of in the hours-long delivery cache.
    pub async fn upload_blob_ext(&self, cid: &str, bytes: Vec<u8>, keep: bool) -> Result<(), TransportError> {
        self.upload_blob_kind(cid, bytes, keep, None).await
    }

    /// `kind`: a coarse label for the relay's admin panel ("photo", "video",
    /// "sticker", "gif", "emoji", "voice", "audio", "file") — the content
    /// itself stays encrypted. Older relays ignore it.
    pub async fn upload_blob_kind(&self, cid: &str, bytes: Vec<u8>, keep: bool, kind: Option<&str>) -> Result<(), TransportError> {
        self.upload_blob_full(cid, bytes, keep, false, kind).await
    }

    /// `story`: a story's file — the relay keeps it across restarts for
    /// the story's life (older relays ignore it; `keep` still applies there).
    pub async fn upload_blob_full(&self, cid: &str, bytes: Vec<u8>, keep: bool, story: bool, kind: Option<&str>) -> Result<(), TransportError> {
        self.upload_blob_request(cid, bytes, keep, story, kind, None).await
    }

    pub async fn upload_attachment(&self, envelope: &aqua_core::FileEnvelope, bytes: Vec<u8>, kind: &str) -> Result<(), TransportError> {
        self.upload_blob_request(&envelope.cid, bytes, false, false, Some(kind), Some(envelope.size)).await
    }

    async fn upload_blob_request(
        &self, cid: &str, bytes: Vec<u8>, keep: bool, story: bool, kind: Option<&str>, plain_size: Option<u64>,
    ) -> Result<(), TransportError> {
        let mut q = Vec::new();
        if keep { q.push("keep=1".to_string()); }
        if story { q.push("story=1".to_string()); }
        if let Some(k) = kind.filter(|k| k.bytes().all(|b| b.is_ascii_lowercase())) { q.push(format!("kind={k}")); }
        if let Some(size) = plain_size { q.push(format!("plain_size={size}")); }
        let url = format!("{}/v1/blob/{}{}{}", self.server_url.trim_end_matches('/'), cid, if q.is_empty() { "" } else { "?" }, q.join("&"));
        let r = self.http.post(&url).bearer_auth(self.bearer().await?).body(bytes).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server {
                status: r.status().as_u16(),
                body: r.text().await.unwrap_or_default(),
            });
        }
        Ok(())
    }

    /// Resume a disk-backed encrypted upload from the relay's committed offset.
    pub async fn upload_blob_resumable(
        &self, envelope: &aqua_core::FileEnvelope, path: &std::path::Path, kind: &str,
        mut on_progress: impl FnMut(u64, u64) -> bool + Send,
    ) -> Result<(), TransportError> {
        use tokio::io::{AsyncReadExt, AsyncSeekExt};
        #[derive(serde::Deserialize)]
        struct Progress { offset: u64, complete: bool }
        let url = format!("{}/v1/blob-upload/{}", self.server_url.trim_end_matches('/'), envelope.cid);
        let mut file = tokio::fs::File::open(path).await?;
        let len = file.metadata().await?.len();
        let mut offset = 0;
        let mut begin = true;
        let mut attempts = 0;
        if !on_progress(0, len) { return Err(TransportError::BadPayload("upload cancelled".into())); }
        loop {
            let send_offset = offset;
            let mut body = Vec::new();
            if !begin && offset < len {
                body.resize((len - offset).min(aqua_core::file_transfer::UPLOAD_PART_SIZE as u64) as usize, 0);
                file.seek(std::io::SeekFrom::Start(offset)).await?;
                file.read_exact(&mut body).await?;
            }
            let mut req = self.http.put(&url).bearer_auth(self.bearer().await?)
                .query(&[("size", envelope.size.to_string()), ("offset", offset.to_string()), ("kind", kind.to_owned())]);
            if !body.is_empty() {
                req = req.query(&[("hash", aqua_core::hex_sha256(&body))]);
            }
            let r = match req.body(body).send().await {
                Ok(r) if r.status().is_success() => r,
                Ok(r) if !r.status().is_server_error() => return Err(TransportError::Server {
                    status: r.status().as_u16(), body: r.text().await.unwrap_or_default(),
                }),
                failed => {
                    attempts += 1;
                    if attempts == 3 {
                        return match failed {
                            Err(e) => Err(e.into()),
                            Ok(r) => Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() }),
                        };
                    }
                    begin = true;
                    tokio::time::sleep(std::time::Duration::from_secs(attempts)).await;
                    continue;
                }
            };
            let progress: Progress = r.json().await?;
            if progress.offset > len || (progress.complete && progress.offset != len)
                || (!begin && !progress.complete && progress.offset == send_offset) {
                return Err(TransportError::BadPayload("invalid upload progress".into()));
            }
            if progress.complete {
                // Once the relay has committed the entire blob, cancellation
                // is too late to roll it back. Report completion so the caller
                // can finish attaching the message instead of orphaning it.
                let _ = on_progress(progress.offset, len);
                return Ok(());
            }
            if progress.offset > offset { attempts = 0; }
            offset = progress.offset;
            if !on_progress(offset, len) { return Err(TransportError::BadPayload("upload cancelled".into())); }
            begin = false;
        }
    }

    pub async fn download_blob_to(
        &self, cid: &str, out: &mut tokio::fs::File, expected: u64,
    ) -> Result<(), TransportError> {
        use tokio::io::AsyncWriteExt;
        let url = format!("{}/v1/blob/{}", self.server_url.trim_end_matches('/'), cid);
        let mut r = self.http.get(url).timeout(std::time::Duration::from_secs(1200)).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        let mut len = 0;
        while let Some(piece) = r.chunk().await? {
            len += piece.len() as u64;
            if len > expected { return Err(TransportError::BadPayload("oversized encrypted file".into())); }
            out.write_all(&piece).await?;
        }
        if len != expected { return Err(TransportError::BadPayload("incomplete encrypted file".into())); }
        out.flush().await?;
        Ok(())
    }

    // ---- Waking this device while it isn't connected (/v1/me/push) ----

    /// Read the device's encrypted notification candidates without opening a
    /// WebSocket or acknowledging any delivery. Old relays have no snapshot.
    pub async fn push_inbox(
        server_url: &str,
        identity: &IdentityKeyPair,
    ) -> Result<Vec<RelayMessage>, TransportError> {
        let http = http_client()?;
        let token = sign_in(&http, server_url, identity).await?;
        let url = format!("{}/v1/me/push/inbox", server_url.trim_end_matches('/'));
        let response = http.get(url).bearer_auth(token).send().await?;
        if response.status().as_u16() == 404 {
            return Ok(Vec::new());
        }
        if !response.status().is_success() {
            return Err(TransportError::Server {
                status: response.status().as_u16(),
                body: response.text().await.unwrap_or_default(),
            });
        }
        Ok(response.json().await?)
    }

    /// Where the relay wakes this device: `kind` "unifiedpush" (an endpoint
    /// of the person's own distributor) or "gateway" (a push-gateway token).
    /// `Ok(false)`: the relay is older and has no push.
    pub async fn push_set(&self, kind: &str, endpoint: &str) -> Result<bool, TransportError> {
        let url = format!("{}/v1/me/push", self.server_url.trim_end_matches('/'));
        let r = self.http.post(&url).bearer_auth(self.bearer().await?)
            .json(&serde_json::json!({ "kind": kind, "endpoint": endpoint })).send().await?;
        match r.status().as_u16() {
            200..=299 => Ok(kind != "gateway"
                || r.headers().get("x-aqua-push-preview").is_some_and(|value| value == "1")),
            404 | 405 => Ok(false),
            status => Err(TransportError::Server { status, body: r.text().await.unwrap_or_default() }),
        }
    }

    /// Stop waking this device.
    pub async fn push_unset(&self) -> Result<(), TransportError> {
        let url = format!("{}/v1/me/push", self.server_url.trim_end_matches('/'));
        let r = self.http.delete(&url).bearer_auth(self.bearer().await?).send().await?;
        match r.status().as_u16() {
            200..=299 | 404 | 405 => Ok(()),
            status => Err(TransportError::Server { status, body: r.text().await.unwrap_or_default() }),
        }
    }

    // ---- Encrypted history shared by my devices (/v1/me/hist) ----

    /// Records changed after `since`: (key, seq).
    pub async fn hist_list(&self, since: i64) -> Result<Vec<(String, i64)>, TransportError> {
        let url = format!("{}/v1/me/hist?since={since}", self.server_url.trim_end_matches('/'));
        let r = self.http.get(&url).bearer_auth(self.bearer().await?).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        let rows: Vec<serde_json::Value> = r.json().await?;
        Ok(rows.into_iter().filter_map(|v| Some((v["k"].as_str()?.to_string(), v["seq"].as_i64()?))).collect())
    }

    /// One record; None if there's none.
    pub async fn hist_get(&self, k: &str) -> Result<Option<Vec<u8>>, TransportError> {
        let url = format!("{}/v1/me/hist/{k}", self.server_url.trim_end_matches('/'));
        let r = self.http.get(&url).bearer_auth(self.bearer().await?).send().await?;
        if r.status().as_u16() == 404 {
            return Ok(None);
        }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(Some(r.bytes().await?.to_vec()))
    }

    /// Store a record → its seq. 409 (`Server{status: 409}`) for a `kid`
    /// that's already there with another value.
    pub async fn hist_put(&self, k: &str, data: Vec<u8>) -> Result<i64, TransportError> {
        let url = format!("{}/v1/me/hist/{k}", self.server_url.trim_end_matches('/'));
        let r = self.http.put(&url).bearer_auth(self.bearer().await?).body(data).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        let v: serde_json::Value = r.json().await?;
        Ok(v["seq"].as_i64().unwrap_or(0))
    }

    pub fn server_url(&self) -> &str { &self.server_url }
    /// The HTTP client (proxy settings applied) — for relay endpoints the
    /// app calls itself, like `/v1/music/*`.
    pub fn http(&self) -> &reqwest::Client { &self.http }

    /// Download an encrypted blob by CID. The caller is expected to
    /// re-verify the SHA-256 before trusting the bytes.
    /// Is the blob on this relay (`HEAD`)? Relays before 1.20.1-9 answer it
    /// with their GET handler minus the body (the federation asked too).
    pub async fn has_blob(&self, cid: &str) -> Result<bool, TransportError> {
        let url = format!("{}/v1/blob/{}", self.server_url.trim_end_matches('/'), cid);
        let st = self.http.head(&url).send().await?.status();
        if st.is_success() { Ok(true) }
        else if st.as_u16() == 404 { Ok(false) }
        else { Err(TransportError::Server { status: st.as_u16(), body: String::new() }) }
    }

    pub async fn download_blob(&self, cid: &str) -> Result<Vec<u8>, TransportError> {
        let url = format!("{}/v1/blob/{}", self.server_url.trim_end_matches('/'), cid);
        let r = self.http.get(&url).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server {
                status: r.status().as_u16(),
                body: r.text().await.unwrap_or_default(),
            });
        }
        Ok(r.bytes().await?.to_vec())
    }

    /// The blob as it arrives: `on` gets each piece of the body (return
    /// false to stop). For playing a streamed video while it downloads.
    pub async fn download_blob_with<F: FnMut(&[u8]) -> bool>(&self, cid: &str, mut on: F) -> Result<(), TransportError> {
        let url = format!("{}/v1/blob/{}", self.server_url.trim_end_matches('/'), cid);
        let mut r = self.http.get(&url).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server {
                status: r.status().as_u16(),
                body: r.text().await.unwrap_or_default(),
            });
        }
        while let Some(piece) = r.chunk().await? {
            if !on(&piece) {
                break;
            }
        }
        Ok(())
    }

    // ---- User directory (public profile cards + search) ----

    /// Search the server's user directory by username / display name.
    pub async fn search_users(&self, query: &str) -> Result<Vec<ProfileCard>, TransportError> {
        let url = format!("{}/v1/users/search", self.server_url.trim_end_matches('/'));
        let r = self.http.get(&url).query(&[("q", query)]).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json::<Vec<ProfileCard>>().await?)
    }

    /// Fetch a single user's public profile card.
    pub async fn get_profile(&self, username: &str) -> Result<Option<ProfileCard>, TransportError> {
        let url = format!("{}/v1/users/{}/profile", self.server_url.trim_end_matches('/'), username);
        let r = self.http.get(&url).send().await?;
        if r.status().as_u16() == 404 { return Ok(None); }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(Some(r.json::<ProfileCard>().await?))
    }

    /// Register an account over HTTP WITHOUT opening a relay socket.
    ///
    /// Signs in (challenge → verify) to obtain a bearer token, then calls
    /// `/v1/users/register`. This is the first step of onboarding: with
    /// mandatory registration the server refuses a bundle upload or WS until
    /// the username exists in the directory, so the client must register
    /// before it can `connect`.
    #[allow(clippy::too_many_arguments)]
    pub async fn register_account(
        server_url: &str,
        identity: &IdentityKeyPair,
        ticket: &str,
        username: &str,
        display_name: &str,
        about: &str,
        phone: &str,
        password: &str,
    ) -> Result<(), TransportError> {
        let http = http_client()?;
        let token = sign_in(&http, server_url, identity).await?;
        let url = format!("{}/v1/users/register", server_url.trim_end_matches('/'));
        let body = serde_json::json!({
            "ticket": ticket, "username": username,
            "display_name": display_name, "about": about, "phone": phone,
            "password": password,
        });
        let r = http.post(&url).bearer_auth(&token).json(&body).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server {
                status: r.status().as_u16(),
                body: r.text().await.unwrap_or_default(),
            });
        }
        Ok(())
    }

    /// Sign-up without e-mail (relays 1.2.0-1+): `@username` + the password
    /// secret ([`crate::backup::auth_secret`] salted with `@username`).
    pub async fn signup_account(server_url: &str, identity: &IdentityKeyPair, username: &str, secret: &str, display_name: &str, invite: &str) -> Result<String, TransportError> {
        Self::signup_account_tg(server_url, identity, username, secret, display_name, invite, "").await
    }

    /// [`Self::signup_account`] linked to a confirmed Telegram sign-in.
    #[allow(clippy::too_many_arguments)]
    /// Returns the @username the account got: the one asked for, or — joining
    /// with a pass from a relay of the network — the account's name there.
    pub async fn signup_account_tg(server_url: &str, identity: &IdentityKeyPair, username: &str, secret: &str, display_name: &str, invite: &str, tg_ticket: &str) -> Result<String, TransportError> {
        let http = http_client()?;
        check_server(&http, server_url).await?;
        let token = sign_in(&http, server_url, identity).await?;
        let url = format!("{}/v1/users/signup", server_url.trim_end_matches('/'));
        let body = serde_json::json!({ "username": username, "password": secret, "display_name": display_name, "invite": invite, "tg_ticket": tg_ticket });
        let r = http.post(&url).bearer_auth(&token).json(&body).send().await?;
        if r.status().as_u16() == 404 || r.status().as_u16() == 405 {
            return Err(TransportError::Server { status: 426, body: NO_PLAIN_SIGNUP.into() });
        }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        let v: serde_json::Value = r.json().await.unwrap_or_default();
        Ok(v["username"].as_str().map(str::to_string).unwrap_or_else(|| username.to_string()))
    }

    /// Add this device to an account with two-step verification
    /// (`@username` or, for old accounts, the e-mail + password secret +
    /// code / recovery check). Returns the username.
    pub async fn signin_account(server_url: &str, identity: &IdentityKeyPair, login: &str, secret: &str, device_name: &str, totp: &str, recovery: &str) -> Result<String, TransportError> {
        Self::signin_account_tg(server_url, identity, login, secret, device_name, totp, recovery, "").await
    }

    /// [`Self::signin_account`] with a confirmed Telegram sign-in as the second factor.
    #[allow(clippy::too_many_arguments)]
    pub async fn signin_account_tg(server_url: &str, identity: &IdentityKeyPair, login: &str, secret: &str, device_name: &str, totp: &str, recovery: &str, tg_ticket: &str) -> Result<String, TransportError> {
        #[derive(serde::Deserialize)]
        struct Resp { username: String }
        let http = http_client()?;
        check_server(&http, server_url).await?;
        let token = sign_in(&http, server_url, identity).await?;
        let url = format!("{}/v1/users/signin", server_url.trim_end_matches('/'));
        let body = serde_json::json!({ "username": login, "password": secret, "device_name": device_name, "totp": totp, "recovery": recovery, "tg_ticket": tg_ticket });
        let r = http.post(&url).bearer_auth(&token).json(&body).send().await?;
        if r.status().as_u16() == 404 || r.status().as_u16() == 405 {
            return Err(TransportError::Server { status: 426, body: NO_PLAIN_SIGNUP.into() });
        }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json::<Resp>().await?.username)
    }

    /// Sign in to an account opted in to passwordless Telegram authentication.
    pub async fn signin_telegram_only(
        server_url: &str, identity: &IdentityKeyPair, login: &str, device_name: &str, totp: &str, tg_ticket: &str,
    ) -> Result<String, TransportError> {
        #[derive(serde::Deserialize)]
        struct Response { username: String }

        let http = http_client()?;
        check_server(&http, server_url).await?;
        let token = sign_in(&http, server_url, identity).await?;
        let url = format!("{}/v1/users/signin", server_url.trim_end_matches('/'));
        let response = http.post(url).bearer_auth(token).json(&serde_json::json!({
            "username": login, "password": "", "device_name": device_name,
            "totp": totp, "tg_ticket": tg_ticket, "telegram_only": true,
        })).send().await?;
        if !response.status().is_success() {
            return Err(TransportError::Server { status: response.status().as_u16(), body: response.text().await.unwrap_or_default() });
        }
        Ok(response.json::<Response>().await?.username)
    }

    /// Start a sign-in with Telegram: `{code, link, bot}` (`link` opens the relay's bot).
    pub async fn tg_start(server_url: &str) -> Result<serde_json::Value, TransportError> {
        let http = http_client()?;
        let r = http.post(format!("{}/v1/auth/tg/start", server_url.trim_end_matches('/'))).json(&serde_json::json!({})).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json().await?)
    }

    /// `{done: false}` until the person taps Start, then `{done: true, ticket, name}`.
    pub async fn tg_poll(server_url: &str, code: &str) -> Result<serde_json::Value, TransportError> {
        let http = http_client()?;
        let r = http.post(format!("{}/v1/auth/tg/poll", server_url.trim_end_matches('/'))).json(&serde_json::json!({ "code": code })).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json().await?)
    }

    /// The account's backup, for a device already on the account.
    /// `Ok(None)` = there is none.
    pub async fn fetch_my_backup(server_url: &str, identity: &IdentityKeyPair) -> Result<Option<Vec<u8>>, TransportError> {
        let http = http_client()?;
        let token = sign_in(&http, server_url, identity).await?;
        let url = format!("{}/v1/me/backup", server_url.trim_end_matches('/'));
        let r = http.get(&url).bearer_auth(&token).send().await?;
        if r.status().as_u16() == 404 {
            return Ok(None);
        }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(Some(r.bytes().await?.to_vec()))
    }

    /// Sign in on this device with an email ticket + password; the server
    /// adds this identity to the account as one more device. Returns the username.
    pub async fn login_account(
        server_url: &str,
        identity: &IdentityKeyPair,
        ticket: &str,
        password: &str,
    ) -> Result<String, TransportError> {
        Self::login_account_named(server_url, identity, ticket, password, "").await
    }

    /// [`Self::login_account`] with a name for the device list ("Pixel 8").
    pub async fn login_account_named(
        server_url: &str,
        identity: &IdentityKeyPair,
        ticket: &str,
        password: &str,
        device_name: &str,
    ) -> Result<String, TransportError> {
        Self::login_account_checked(server_url, identity, ticket, password, device_name, "", "").await
    }

    /// [`Self::login_account_named`] with the two-step code (or a backup
    /// code) and/or the recovery key's check ([`crate::backup::recovery_check`]),
    /// for accounts that have sign-in protection on.
    pub async fn login_account_checked(
        server_url: &str,
        identity: &IdentityKeyPair,
        ticket: &str,
        password: &str,
        device_name: &str,
        totp: &str,
        recovery: &str,
    ) -> Result<String, TransportError> {
        #[derive(serde::Deserialize)]
        struct Resp { username: String }
        let http = http_client()?;
        let token = sign_in(&http, server_url, identity).await?;
        let url = format!("{}/v1/users/login", server_url.trim_end_matches('/'));
        let body = serde_json::json!({ "ticket": ticket, "password": password, "device_name": device_name, "totp": totp, "recovery": recovery });
        let r = http.post(&url).bearer_auth(&token).json(&body).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json::<Resp>().await?.username)
    }

    /// Set the account password (already turned into [`crate::backup::auth_secret`]).
    pub async fn set_password_with(
        server_url: &str,
        identity: &IdentityKeyPair,
        username: &str,
        secret: &str,
    ) -> Result<(), TransportError> {
        let http = http_client()?;
        let token = sign_in(&http, server_url, identity).await?;
        let url = format!("{}/v1/users/{}/password", server_url.trim_end_matches('/'), username);
        let r = http.post(&url).bearer_auth(&token).json(&serde_json::json!({ "password": secret })).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    /// New device: download the encrypted backup with an e-mail ticket +
    /// password secret. `Ok(None)` = the account has no backup.
    /// Forgotten password: e-mail ticket + recovery check (`""` when the
    /// account has no recovery key) → new password. Returns the username.
    /// The ticket stays valid for the sign-in that follows.
    pub async fn reset_password(server_url: &str, ticket: &str, recovery: &str, secret: &str) -> Result<String, TransportError> {
        #[derive(serde::Deserialize)]
        struct Resp { username: String }
        let http = http_client()?;
        let url = format!("{}/v1/users/reset", server_url.trim_end_matches('/'));
        let r = http.post(&url).json(&serde_json::json!({ "ticket": ticket, "recovery": recovery, "password": secret })).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json::<Resp>().await?.username)
    }

    pub async fn fetch_backup(server_url: &str, ticket: &str, secret: &str) -> Result<Option<Vec<u8>>, TransportError> {
        Self::fetch_backup_checked(server_url, ticket, secret, "", "").await
    }

    /// [`Self::fetch_backup`] with the two-step code / recovery check.
    pub async fn fetch_backup_checked(server_url: &str, ticket: &str, secret: &str, totp: &str, recovery: &str) -> Result<Option<Vec<u8>>, TransportError> {
        let http = http_client()?;
        let url = format!("{}/v1/backup/fetch", server_url.trim_end_matches('/'));
        let r = http.post(&url).json(&serde_json::json!({ "ticket": ticket, "password": secret, "totp": totp, "recovery": recovery })).send().await?;
        if r.status().as_u16() == 404 {
            return Ok(None);
        }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(Some(r.bytes().await?.to_vec()))
    }

    /// Upload this account's encrypted backup (replaces the previous one).
    pub async fn put_backup(&self, blob: Vec<u8>) -> Result<serde_json::Value, TransportError> {
        let url = format!("{}/v1/backup", self.server_url.trim_end_matches('/'));
        let r = self.http.put(&url).bearer_auth(self.bearer().await?).body(blob).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json().await?)
    }

    /// `{ exists, size, updated_at }` of the stored backup.
    pub async fn backup_meta(&self) -> Result<serde_json::Value, TransportError> {
        let url = format!("{}/v1/backup", self.server_url.trim_end_matches('/'));
        let r = self.http.get(&url).bearer_auth(self.bearer().await?).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json().await?)
    }

    pub async fn delete_backup(&self) -> Result<(), TransportError> {
        let url = format!("{}/v1/backup", self.server_url.trim_end_matches('/'));
        let r = self.http.delete(&url).bearer_auth(self.bearer().await?).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    /// Register `@username` to this identity, gated by an email ticket.
    pub async fn register_user(
        &self,
        ticket: &str,
        username: &str,
        display_name: &str,
        about: &str,
        phone: &str,
    ) -> Result<(), TransportError> {
        let url = format!("{}/v1/users/register", self.server_url.trim_end_matches('/'));
        let body = serde_json::json!({
            "ticket": ticket, "username": username,
            "display_name": display_name, "about": about, "phone": phone,
        });
        let r = self.http.post(&url).bearer_auth(self.bearer().await?).json(&body).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    /// Update the profile card for the username this transport is signed
    /// in as.
    pub async fn update_profile(&self, display_name: &str, about: &str, phone: &str) -> Result<(), TransportError> {
        let url = format!("{}/v1/users/{}/profile", self.server_url.trim_end_matches('/'), self.username);
        let body = serde_json::json!({ "display_name": display_name, "about": about, "phone": phone });
        let r = self.http.post(&url).bearer_auth(self.bearer().await?).json(&body).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    /// Update the profile card including the public `extra` object.
    pub async fn update_profile_full(
        &self,
        display_name: &str,
        about: &str,
        phone: &str,
        extra: &serde_json::Value,
    ) -> Result<(), TransportError> {
        let url = format!("{}/v1/users/{}/profile", self.server_url.trim_end_matches('/'), self.username);
        let body = serde_json::json!({ "display_name": display_name, "about": about, "phone": phone, "extra": extra });
        let r = self.http.post(&url).bearer_auth(self.bearer().await?).json(&body).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    /// Upload our avatar / banner (`kind` = "avatar" | "banner"). Returns the
    /// new server-side version.
    pub async fn upload_profile_media(&self, kind: &str, mime: &str, bytes: Vec<u8>) -> Result<i64, TransportError> {
        #[derive(serde::Deserialize)]
        struct Resp { ver: i64 }
        let url = format!("{}/v1/users/{}/media/{}", self.server_url.trim_end_matches('/'), self.username, kind);
        let r = self.http.post(&url).bearer_auth(self.bearer().await?)
            .header(reqwest::header::CONTENT_TYPE, mime)
            .body(bytes).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json::<Resp>().await?.ver)
    }

    /// Remove our avatar / banner.
    pub async fn clear_profile_media(&self, kind: &str) -> Result<(), TransportError> {
        let url = format!("{}/v1/users/{}/media/{}", self.server_url.trim_end_matches('/'), self.username, kind);
        let r = self.http.delete(&url).bearer_auth(self.bearer().await?).send().await?;
        if !r.status().is_success() && r.status().as_u16() != 404 {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    /// Who may download our avatar / banner (profile-photo privacy).
    pub async fn set_media_acl(&self, everybody: bool, allow: &[String], deny: &[String]) -> Result<(), TransportError> {
        let url = format!("{}/v1/users/{}/media_acl", self.server_url.trim_end_matches('/'), self.username);
        let body = serde_json::json!({ "everybody": everybody, "allow": allow, "deny": deny });
        let r = self.http.post(&url).bearer_auth(self.bearer().await?).json(&body).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    /// Download anyone's avatar / banner: `(mime, bytes)`, or None if unset.
    pub async fn fetch_profile_media(&self, username: &str, kind: &str, ver: i64) -> Result<Option<(String, Vec<u8>)>, TransportError> {
        let url = format!("{}/v1/users/{}/media/{}?v={}", self.server_url.trim_end_matches('/'), username, kind, ver);
        // Authenticated so a profile-photo privacy list can include us.
        let r = self.http.get(&url).bearer_auth(self.bearer().await?).send().await?;
        if r.status().as_u16() == 404 || r.status().as_u16() == 403 { return Ok(None); }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        let mime = r.headers().get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()).unwrap_or("application/octet-stream").to_string();
        Ok(Some((mime, r.bytes().await?.to_vec())))
    }

    // ---- Bots ----

    /// Register a bot owned by this identity. Returns (username, token).
    pub async fn register_bot(&self, username: &str, display_name: &str) -> Result<(String, String), TransportError> {
        #[derive(serde::Deserialize)]
        struct Resp { username: String, token: String }
        let url = format!("{}/v1/bot/register", self.server_url.trim_end_matches('/'));
        let body = serde_json::json!({ "username": username, "display_name": display_name });
        let r = self.http.post(&url).bearer_auth(self.bearer().await?).json(&body).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        let resp: Resp = r.json().await?;
        Ok((resp.username, resp.token))
    }

    /// Strict creation/rotation v1. Old relays must fail closed instead of
    /// silently using register_bot, which can rotate during creation.
    pub async fn register_bot_strict(&self, username: &str, display_name: &str, operation: &str) -> Result<(String, String), TransportError> {
        #[derive(serde::Deserialize)]
        struct Resp { username: String, token: String }
        let url = format!("{}/v1/bot/register-strict-v1", self.server_url.trim_end_matches('/'));
        let body = serde_json::json!({ "username": username, "display_name": display_name, "operation": operation });
        let r = self.http.post(&url).bearer_auth(self.bearer().await?).json(&body).send().await?;
        if !r.status().is_success() {
            let status = r.status().as_u16();
            return Err(TransportError::Server { status, body: r.text().await.unwrap_or_default() });
        }
        let resp: Resp = r.json().await?;
        Ok((resp.username, resp.token))
    }

    /// `GET /v1/me/quota` — my level on this relay, its limits and what I use
    /// (raw JSON; `Ok(None)` from a relay that has no quotas yet).
    pub async fn me_quota(&self) -> Result<Option<serde_json::Value>, TransportError> {
        let url = format!("{}/v1/me/quota", self.server_url.trim_end_matches('/'));
        let r = self.http.get(&url).bearer_auth(self.bearer().await?).send().await?;
        if r.status().as_u16() == 404 {
            return Ok(None);
        }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(Some(r.json().await?))
    }

    // ---- Sticker / emoji packs hosted by the relay ----

    /// `GET /v1/packs` — `{ telegram: bool, packs: [...] }` (raw JSON).
    pub async fn packs_index(&self) -> Result<serde_json::Value, TransportError> {
        let url = format!("{}/v1/packs", self.server_url.trim_end_matches('/'));
        let r = self.http.get(&url).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json().await?)
    }

    /// Public pack identifiers are generated by the owner publication API, not user paths.
    pub fn valid_owned_pack_name(name: &str) -> bool {
        name.len() == 34 && name.starts_with("u_") && name[2..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
    fn publication_base(&self)->Result<String,TransportError>{
        let root = reqwest::Url::parse(&self.server_url).map_err(|_| TransportError::BadPayload("invalid relay URL".into()))?;
        if !matches!(root.scheme(), "http" | "https") || !root.username().is_empty() || root.password().is_some() || root.query().is_some() || root.fragment().is_some() { return Err(TransportError::BadPayload("relay URL cannot be shared safely".into())); }
        Ok(root.as_str().trim_end_matches('/').to_owned())
    }
    pub fn owned_pack_link(&self,name:&str)->Result<String,TransportError>{if !Self::valid_owned_pack_name(name){return Err(TransportError::BadPayload("invalid public pack ID".into()));}Ok(format!("{}/v1/packs/{name}",self.publication_base()?))}
    /// Never request an arbitrary pasted URL; import by exact ID on the already connected relay.
    pub fn parse_owned_pack_link(&self, link: &str) -> Result<String, TransportError> {
        let name = link.trim().rsplit('/').next().unwrap_or("");
        if self.owned_pack_link(name)? != link.trim() { return Err(TransportError::BadPayload("pack link must point to the current relay".into())); }
        Ok(name.to_string())
    }
    fn publication_http() -> Result<reqwest::Client,TransportError> { Ok(app_proxy(reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).connect_timeout(std::time::Duration::from_secs(10)).timeout(std::time::Duration::from_secs(90)))?.build()?) }
    async fn bounded_public_bytes(mut r:reqwest::Response,max:usize)->Result<Vec<u8>,TransportError>{if !r.status().is_success(){return Err(TransportError::Server{status:r.status().as_u16(),body:"public pack resource unavailable".into()});}if r.content_length().is_some_and(|n|n>max as u64){return Err(TransportError::BadPayload("public pack resource too large".into()));}let mut b=Vec::new();while let Some(chunk)=r.chunk().await?{if b.len().saturating_add(chunk.len())>max{return Err(TransportError::BadPayload("public pack resource too large".into()));}b.extend_from_slice(&chunk);}if b.is_empty(){return Err(TransportError::BadPayload("empty public pack resource".into()));}Ok(b)}
    async fn publication_error_body(mut r:reqwest::Response)->String{let mut b=Vec::new();while let Ok(Some(chunk))=r.chunk().await{let rem=4096usize.saturating_sub(b.len());if rem==0{break;}b.extend_from_slice(&chunk[..chunk.len().min(rem)]);if b.len()==4096{break;}}String::from_utf8_lossy(&b).into_owned()}
    pub async fn owned_public_manifest(&self,name:&str)->Result<serde_json::Value,TransportError>{let url=self.owned_pack_link(name)?;let r=Self::publication_http()?.get(url).send().await?;Ok(serde_json::from_slice(&Self::bounded_public_bytes(r,512*1024).await?)?)}
    pub async fn owned_packs(&self) -> Result<Vec<serde_json::Value>, TransportError> {
        let url = format!("{}/v1/me/sticker-packs", self.publication_base()?);
        let r = Self::publication_http()?.get(&url).bearer_auth(self.bearer().await?).send().await?;
        if !r.status().is_success() { return Err(TransportError::Server { status: r.status().as_u16(), body: Self::publication_error_body(r).await }); }
        Ok(serde_json::from_slice(&Self::bounded_public_bytes(r,4*1024*1024).await?)?)
    }
    pub async fn publish_owned_pack(&self, target: Option<&str>, body: &serde_json::Value) -> Result<serde_json::Value, TransportError> {
        let base = format!("{}/v1/me/sticker-packs", self.publication_base()?);
        let client=Self::publication_http()?;let req = match target { Some(name) if Self::valid_owned_pack_name(name) => client.put(format!("{base}/{name}")), Some(_) => return Err(TransportError::BadPayload("invalid public pack ID".into())), None => client.post(base) };
        let r = req.bearer_auth(self.bearer().await?).json(body).send().await?;
        if !r.status().is_success() { return Err(TransportError::Server { status: r.status().as_u16(), body: Self::publication_error_body(r).await }); }
        Ok(serde_json::from_slice(&Self::bounded_public_bytes(r,512*1024).await?)?)
    }
    pub async fn unpublish_owned_pack(&self, name: &str, rev: u64) -> Result<(), TransportError> {
        if !Self::valid_owned_pack_name(name) { return Err(TransportError::BadPayload("invalid public pack ID".into())); }
        let url = format!("{}/v1/me/sticker-packs/{name}", self.publication_base()?);
        let r = Self::publication_http()?.delete(url).bearer_auth(self.bearer().await?).json(&serde_json::json!({"expected_rev":rev})).send().await?;
        if !r.status().is_success() { return Err(TransportError::Server { status: r.status().as_u16(), body: Self::publication_error_body(r).await }); }
        Ok(())
    }

    /// Ask the relay to import a Telegram pack by link; returns its manifest.
    pub async fn import_pack(&self, link: &str) -> Result<serde_json::Value, TransportError> {
        let url = format!("{}/v1/packs/import", self.server_url.trim_end_matches('/'));
        let r = self.http.post(&url).bearer_auth(self.bearer().await?).json(&serde_json::json!({ "link": link })).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json().await?)
    }

    /// Ask the relay to check a pack against Telegram now; its new manifest.
    pub async fn refresh_pack(&self, name: &str) -> Result<serde_json::Value, TransportError> {
        let url = format!("{}/v1/packs/{}/refresh", self.server_url.trim_end_matches('/'), name);
        let r = self.http.post(&url).bearer_auth(self.bearer().await?).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json().await?)
    }

    /// Manifest of a pack stored on the relay (None if it has no such pack).
    pub async fn pack_manifest(&self, name: &str) -> Result<Option<serde_json::Value>, TransportError> {
        let url = format!("{}/v1/packs/{}", self.server_url.trim_end_matches('/'), name);
        let r = self.http.get(&url).send().await?;
        if r.status().as_u16() == 404 {
            return Ok(None);
        }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(Some(r.json().await?))
    }

    /// One file of a relay-hosted pack.
    /// Download one public sticker with a hard streaming cap; no arbitrary URL.
    pub async fn owned_pack_file_bounded(&self, name:&str, file:&str) -> Result<Vec<u8>,TransportError> {
        if !Self::valid_owned_pack_name(name)||file.len()>64||file.is_empty()||!file.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'.')||file.starts_with('.')||file.contains("..") {return Err(TransportError::BadPayload("invalid public pack file".into()));}
        let url=format!("{}/{file}",self.owned_pack_link(name)?);let r=Self::publication_http()?.get(url).send().await?;
        Self::bounded_public_bytes(r,2*1024*1024).await
    }

    pub async fn pack_file(&self, name: &str, file: &str) -> Result<Vec<u8>, TransportError> {
        let enc: String = file
            .bytes()
            .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect();
        let url = format!("{}/v1/packs/{}/{}", self.server_url.trim_end_matches('/'), name, enc);
        let r = self.http.get(&url).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.bytes().await?.to_vec())
    }

    /// Search the relay's game catalogue: [(id, name, has_icon)].
    pub async fn games_search(&self, q: &str) -> Result<Vec<(String, String, bool)>, TransportError> {
        #[derive(serde::Deserialize)]
        struct Hit { id: String, name: String, #[serde(default)] has_icon: bool }
        let url = format!("{}/v1/games/search", self.server_url.trim_end_matches('/'));
        let r = self.http.get(&url).query(&[("q", q)]).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        let v: Vec<Hit> = r.json().await?;
        Ok(v.into_iter().map(|h| (h.id, h.name, h.has_icon)).collect())
    }

    /// PNG icon of a game from the relay (None when it has none).
    pub async fn game_icon(&self, id: &str) -> Result<Option<Vec<u8>>, TransportError> {
        let url = format!("{}/v1/games/icon/{}", self.server_url.trim_end_matches('/'), id);
        let r = self.http.get(&url).send().await?;
        if r.status().as_u16() == 404 {
            return Ok(None);
        }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(Some(r.bytes().await?.to_vec()))
    }

    /// Portrait cover art of a game (`/v1/games/cover/:id`), if the relay has one.
    pub async fn game_cover(&self, id: &str) -> Result<Option<Vec<u8>>, TransportError> {
        let url = format!("{}/v1/games/cover/{}", self.server_url.trim_end_matches('/'), id);
        let r = self.http.get(&url).send().await?;
        if matches!(r.status().as_u16(), 404 | 405) {
            return Ok(None);
        }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(Some(r.bytes().await?.to_vec()))
    }

    /// List bots owned by this identity. Returns (username, token, display
    /// name, token hint). Current relays keep only a hash, so `token` is
    /// empty and `hint` holds its last 4 characters.
    pub async fn list_bots(&self) -> Result<Vec<(String, String, String, String)>, TransportError> {
        #[derive(serde::Deserialize)]
        struct Row { username: String, #[serde(default)] token: String, #[serde(default)] display_name: String, #[serde(default)] hint: String }
        let url = format!("{}/v1/bot/list", self.server_url.trim_end_matches('/'));
        let r = self.http.get(&url).bearer_auth(self.bearer().await?).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        let rows: Vec<Row> = r.json().await?;
        Ok(rows.into_iter().map(|b| (b.username, b.token, b.display_name, b.hint)).collect())
    }

    /// Delete one of this identity's bots (its token stops working).
    pub async fn delete_bot(&self, username: &str) -> Result<(), TransportError> {
        let url = format!("{}/v1/bot/{}", self.server_url.trim_end_matches('/'), username.trim().to_lowercase());
        let r = self.http.delete(&url).bearer_auth(self.bearer().await?).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    // ---- devices ------------------------------------------------------------

    /// The devices of `user` to encrypt for. `Ok(None)`: the relay predates
    /// multi-device (send to the plain username only).
    pub async fn devices(&self, user: &str) -> Result<Option<Vec<DeviceInfo>>, TransportError> {
        let url = format!("{}/v1/devices/{}", self.server_url.trim_end_matches('/'), user);
        let r = self.http.get(&url).send().await?;
        match r.status().as_u16() {
            200 => Ok(Some(r.json().await?)),
            404 | 405 => Ok(None),
            s => Err(TransportError::Server { status: s, body: r.text().await.unwrap_or_default() }),
        }
    }

    /// The signed device list of `user` (JSON), `None` if there is none or
    /// the relay predates 1.2.0-5.
    pub async fn get_devlist(&self, user: &str) -> Result<Option<String>, TransportError> {
        let url = format!("{}/v1/devlist/{}", self.server_url.trim_end_matches('/'), user);
        let r = self.http.get(&url).send().await?;
        match r.status().as_u16() {
            200 => Ok(Some(r.text().await?)),
            404 | 405 => Ok(None),
            s => Err(TransportError::Server { status: s, body: r.text().await.unwrap_or_default() }),
        }
    }

    /// Publish this account's signed device list.
    pub async fn put_devlist(&self, json: String) -> Result<(), TransportError> {
        let url = format!("{}/v1/me/devlist", self.server_url.trim_end_matches('/'));
        let r = self.http.put(&url).bearer_auth(self.bearer().await?).header("content-type", "application/json").body(json).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    /// This account's devices (the asking one has `current = true`).
    pub async fn my_devices(&self) -> Result<Vec<DeviceInfo>, TransportError> {
        let url = format!("{}/v1/me/devices", self.server_url.trim_end_matches('/'));
        let r = self.http.get(&url).bearer_auth(self.bearer().await?).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json().await?)
    }

    /// Signed Telegram-style initData for a bot's mini app → (init_data, signed).
    pub async fn webapp_init(&self, bot: &str, start_param: &str) -> Result<(String, bool), TransportError> {
        #[derive(serde::Deserialize)]
        struct R { init_data: String, signed: bool }
        let url = format!("{}/v1/webapp/init", self.server_url.trim_end_matches('/'));
        let r = self.http.post(&url).bearer_auth(self.bearer().await?)
            .json(&serde_json::json!({ "bot": bot, "start_param": start_param })).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        let r: R = r.json().await?;
        Ok((r.init_data, r.signed))
    }

    /// A bot's menu button (`{"type":"web_app","text":…,"web_app":{"url":…}}` or default).
    pub async fn webapp_menu(&self, bot: &str) -> Result<serde_json::Value, TransportError> {
        let url = format!("{}/v1/webapp/menu/{}", self.server_url.trim_end_matches('/'), bot);
        let r = self.http.get(&url).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json().await?)
    }

    /// A bot's commands for the "/" hints (public on the relay).
    pub async fn bot_commands(&self, bot: &str) -> Result<serde_json::Value, TransportError> {
        let url = format!("{}/v1/webapp/commands/{}", self.server_url.trim_end_matches('/'), bot);
        let r = self.http.get(&url).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json().await?)
    }

    /// Sealed messages: store the key with its condition on my relay.
    pub async fn capsule_put(&self, body: &serde_json::Value) -> Result<(), TransportError> {
        let url = format!("{}/v1/capsules", self.server_url.trim_end_matches('/'));
        let r = self.http.put(&url).bearer_auth(self.bearer().await?).json(body).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    /// My sealed messages (no keys).
    pub async fn capsules_mine(&self) -> Result<serde_json::Value, TransportError> {
        let url = format!("{}/v1/capsules", self.server_url.trim_end_matches('/'));
        let r = self.http.get(&url).bearer_auth(self.bearer().await?).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json().await?)
    }

    /// Deny the pending request (`forever` = cancel the sealed message).
    pub async fn capsule_stop(&self, id: &str, forever: bool) -> Result<(), TransportError> {
        let url = format!("{}/v1/capsules/{}/stop", self.server_url.trim_end_matches('/'), id);
        let r = self.http.post(&url).bearer_auth(self.bearer().await?).json(&serde_json::json!({ "forever": forever })).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    /// Ask the sender's relay (`server_url`, from the message) to open a
    /// sealed message for me.
    pub async fn capsule_open_at(server_url: &str, identity: &IdentityKeyPair, id: &str) -> Result<serde_json::Value, TransportError> {
        let http = http_client()?;
        let token = sign_in(&http, server_url, identity).await?;
        let url = format!("{}/v1/capsules/{}/open", server_url.trim_end_matches('/'), id);
        let r = http.post(&url).bearer_auth(&token).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json().await?)
    }

    /// Does the account have a recovery key registered?
    pub async fn recovery_set(&self) -> Result<bool, TransportError> {
        #[derive(serde::Deserialize)]
        struct R { set: bool }
        let url = format!("{}/v1/me/recovery", self.server_url.trim_end_matches('/'));
        let r = self.http.get(&url).bearer_auth(self.bearer().await?).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(r.json::<R>().await?.set)
    }

    /// Register the recovery key's check (see [`crate::backup::recovery_check`]).
    pub async fn put_recovery(&self, check: &str) -> Result<(), TransportError> {
        let url = format!("{}/v1/me/recovery", self.server_url.trim_end_matches('/'));
        let r = self.http.put(&url).bearer_auth(self.bearer().await?).json(&serde_json::json!({ "check": check })).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    /// [`Self::me_call`] without a connection (signs in over HTTP): for
    /// setting up two-step codes before the relay lets the app connect.
    pub async fn me_call_at(server_url: &str, identity: &IdentityKeyPair, method: &str, path: &str, body: Option<serde_json::Value>) -> Result<serde_json::Value, TransportError> {
        let http = http_client()?;
        let token = sign_in(&http, server_url, identity).await?;
        let url = format!("{}/v1/me/{}", server_url.trim_end_matches('/'), path.trim_start_matches('/'));
        let req = match method {
            "PUT" => http.put(&url),
            "POST" => http.post(&url),
            "DELETE" => http.delete(&url),
            _ => http.get(&url),
        }
        .bearer_auth(&token);
        let req = match body { Some(b) => req.json(&b), None => req };
        let r = req.send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        if r.status().as_u16() == 204 {
            return Ok(serde_json::Value::Null);
        }
        Ok(r.json().await.unwrap_or(serde_json::Value::Null))
    }

    /// Sign-in protection of my account: `GET` (body `None`) or `PUT`/`POST`
    /// `/v1/me/<path>` with a JSON body → the JSON answer (`null` for 204).
    /// Seal my account as the relay has it now (1.21.0-23): this device signs
    /// its security fields (key, password hash, two-step settings, devices,
    /// recovery check, device list), so other relays of the network accept a
    /// change of them only when one of the account's devices signed it.
    /// `Ok(false)`: a relay without seals, or the account doesn't list this
    /// device (then it isn't signed).
    pub async fn reseal(&self) -> Result<bool, TransportError> {
        let v = match self.me_call("GET", "seal", None).await {
            Ok(v) => v,
            Err(TransportError::Server { status: 404, .. }) => return Ok(false),
            Err(e) => return Err(e),
        };
        let Some(msg) = v["msg"].as_str() else { return Ok(false) };
        // Only what concerns me: the message must name this device's key
        // (as the account's key or one of its devices).
        let mine = hex::encode(self.identity.public().dh_pub.as_bytes());
        if !msg.starts_with("aqua-account-seal-v1\n") || !msg.contains(&mine) {
            return Ok(false);
        }
        let sig = hex::encode(self.identity.sign.sign(msg.as_bytes()));
        self.me_call("PUT", "seal", Some(serde_json::json!({ "sig": sig }))).await?;
        Ok(true)
    }

    /// Sign the new verifier with this account's current security fields.
    pub async fn change_password(&self, current: &str, next: String) -> Result<(), TransportError> {
        let seal = self.me_call("GET", "seal", None).await?;
        let msg = seal["msg"].as_str().unwrap_or_default();
        let mut fields: Vec<_> = msg.split('\n').collect();
        let mine = hex::encode(self.identity.public().dh_pub.as_bytes());
        if fields.len() != 8 || fields[0] != "aqua-account-seal-v1" || fields[1] != self.uid
            || !(fields[2] == mine || serde_json::from_str::<Vec<serde_json::Value>>(fields[5])
                .is_ok_and(|devices| devices.iter().any(|device| device["dh"].as_str() == Some(mine.as_str())))) {
            return Err(TransportError::Server { status: 409, body: "invalid account seal".into() });
        }
        let verifier = tokio::task::spawn_blocking(move || aqua_core::crypto::hash_password(&next)).await
            .map_err(|_| TransportError::Server { status: 500, body: "password change failed".into() })?;
        fields[3] = &verifier;
        let signature = hex::encode(self.identity.sign.sign(fields.join("\n").as_bytes()));
        self.me_call("POST", "password", Some(serde_json::json!({
            "current": current, "verifier": verifier, "signature": signature,
        }))).await?;
        Ok(())
    }

    pub async fn me_call(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Result<serde_json::Value, TransportError> {
        let url = format!("{}/v1/me/{}", self.server_url.trim_end_matches('/'), path.trim_start_matches('/'));
        let send = |token: String| {
            let req = match method {
                "PUT" => self.http.put(&url),
                "POST" => self.http.post(&url),
                "DELETE" => self.http.delete(&url),
                _ => self.http.get(&url),
            }
            .bearer_auth(token);
            match &body { Some(b) => req.json(b), None => req }.send()
        };
        let mut r = send(self.bearer().await?).await?;
        // The relay says the token is no good (expired, or the relay
        // restarted with a new key): sign in afresh and try once more.
        if r.status() == reqwest::StatusCode::UNAUTHORIZED {
            r = send(self.renew_token().await?).await?;
        }
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        if r.status().as_u16() == 204 {
            return Ok(serde_json::Value::Null);
        }
        Ok(r.json().await.unwrap_or(serde_json::Value::Null))
    }

    /// Sign another device of this account out.
    pub async fn remove_device(&self, id: &str) -> Result<(), TransportError> {
        let url = format!("{}/v1/me/devices/{}", self.server_url.trim_end_matches('/'), id);
        let r = self.http.delete(&url).bearer_auth(self.bearer().await?).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    /// Change this account's @username on the relay; returns the name as
    /// the relay stored it (lower-case, no "@").
    pub async fn change_username(&self, username: &str) -> Result<String, TransportError> {
        let url = format!("{}/v1/me/username", self.server_url.trim_end_matches('/'));
        let r = self.http.post(&url).bearer_auth(self.bearer().await?).json(&serde_json::json!({ "username": username })).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        let v: serde_json::Value = r.json().await?;
        Ok(v["username"].as_str().unwrap_or(username).to_string())
    }

    pub async fn rename_device(&self, id: &str, name: &str) -> Result<(), TransportError> {
        let url = format!("{}/v1/me/devices/{}", self.server_url.trim_end_matches('/'), id);
        let r = self.http.post(&url).bearer_auth(self.bearer().await?).json(&serde_json::json!({ "name": name })).send().await?;
        if !r.status().is_success() {
            return Err(TransportError::Server { status: r.status().as_u16(), body: r.text().await.unwrap_or_default() });
        }
        Ok(())
    }

    pub fn send_initial(&self, to: &str, initial: &InitialMessage) -> Result<(), TransportError> {
        let payload = bincode::serialize(initial)?;
        self.enqueue(to, PayloadKind::Initial, payload)
    }

    pub fn send_envelope(&self, to: &str, envelope: &Envelope) -> Result<(), TransportError> {
        let payload = bincode::serialize(envelope)?;
        self.enqueue(to, PayloadKind::Envelope, payload)
    }

    /// Experimental live signal only. Never add it to the reconnect resend queue.
    /// A relay may still have an offline inbox: the caller MUST negotiate
    /// an authenticated expiry-aware recipient before production use.
    pub fn ephemeral_permit(&self)->EphemeralPermit{
        EphemeralPermit{epoch:self.ephemeral_epoch.clone(),captured:self.ephemeral_epoch.load(std::sync::atomic::Ordering::SeqCst),
            live:std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true))}
    }
    pub fn revoke_ephemeral(&self){self.ephemeral_epoch.fetch_add(1,std::sync::atomic::Ordering::SeqCst);}
    pub fn send_envelope_ephemeral(&self, to: &str, envelope: &Envelope,permit:&EphemeralPermit) -> Result<(), TransportError> {
        if !self.is_alive() || !permit.valid() || !std::sync::Arc::ptr_eq(&self.ephemeral_epoch,&permit.epoch) {
            return Err(TransportError::BadPayload("transport disconnected or permit revoked".into()));
        }
        let msg = RelayMessage { from: String::new(), to: to.into(),
            payload: bincode::serialize(envelope)?, kind: PayloadKind::Envelope,
            ts: None, id: Some(new_delivery_id()) };
        self.ephemeral_out.try_send(EphemeralPacket{msg,permit:permit.clone(),deadline:std::time::Instant::now()+std::time::Duration::from_secs(5)})
            .map_err(|_| TransportError::BadPayload("ephemeral queue unavailable".into()))
    }

    /// Send an un-encrypted text message. Only used to talk to bots,
    /// which can't do X3DH. The UI marks such chats as not E2EE.
    pub fn send_plaintext(&self, to: &str, text: &str) -> Result<(), TransportError> {
        self.enqueue(to, PayloadKind::Plaintext, text.as_bytes().to_vec())
    }

    fn enqueue(&self, to: &str, kind: PayloadKind, payload: Vec<u8>) -> Result<(), TransportError> {
        let msg = RelayMessage {
            from: String::new(), // server stamps this
            to: to.to_string(),
            payload,
            kind,
            ts: None, // and this
            id: Some(new_delivery_id()),
        };
        self.push(msg)
    }

    /// Queue a message; it's kept until the relay confirms it (an older
    /// relay never does: then only the last 500 are kept, and never resent
    /// by the deadline — see [`Acks::overdue`]).
    fn push(&self, msg: RelayMessage) -> Result<(), TransportError> {
        if let Ok(mut q) = self.acks.unconfirmed.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) {
            q.push_back((msg.clone(), std::time::Instant::now()));
            while q.len() > 500 {
                q.pop_front();
            }
        }
        if self.ws_out.send(msg).is_ok() {
            return Ok(());
        }
        // This connection is gone and the next one isn't up yet (a VPN or a
        // phone switching networks drops it often). A confirming relay gets
        // it from the queue above as soon as the app reconnects
        // ([`Self::take_unconfirmed`]) — not an error to show.
        if self.acks.on() {
            return Ok(());
        }
        Err(TransportError::BadPayload("transport disconnected".into()))
    }
}

// ---------- Helpers -------------------------------------------------------

/// `GET /v1/me`: (username, uid) of the signed-in account; None with an
/// older relay or an account it doesn't know.
async fn whoami(http: &reqwest::Client, server_url: &str, token: &str) -> Option<(String, String, bool)> {
    let url = format!("{}/v1/me", server_url.trim_end_matches('/'));
    let r = http.get(&url).bearer_auth(token).timeout(AUTH_TIMEOUT).send().await.ok()?;
    if !r.status().is_success() {
        return None;
    }
    let v: serde_json::Value = r.json().await.ok()?;
    Some((v["username"].as_str()?.to_string(), v["uid"].as_str().unwrap_or("").to_string(), v["need_2fa"].as_bool().unwrap_or(false)))
}

/// The oldest relay this app talks to: 1.2.0 made two-step codes required,
/// and older relays don't know them.
pub const MIN_SERVER: &str = "1.2.0";

/// What the app says when the relay asks for two-step codes first.
/// A relay older than 1.2.0-1: it still signs up with an e-mail only.
pub const NO_PLAIN_SIGNUP: &str = "this server still needs an e-mail to sign up — it has to be updated to Aquamarine 1.2.0-1 or newer";

pub const NEED_2FA: &str = "two-step verification required";

/// `1.1.0-7` → (1, 1, 0, 7): our pre-releases come after their release.
fn version_key(v: &str) -> Option<(u32, u32, u32, u32)> {
    let v = v.trim().trim_start_matches('v');
    let (main, pre) = v.split_once('-').unwrap_or((v, "0"));
    let mut it = main.split('.').map(|x| x.parse::<u32>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0), pre.parse().unwrap_or(0)))
}

/// Is a relay of version `v` new enough?
pub fn server_version_ok(v: &str) -> bool {
    matches!((version_key(v), version_key(MIN_SERVER)), (Some(a), Some(b)) if a >= b)
}

/// Refuse a relay older than [`MIN_SERVER`] (its `/v1/stats` says its
/// version; older ones don't). Remembered for a while per address.
async fn check_server(http: &reqwest::Client, server_url: &str) -> Result<(), TransportError> {
    static OK: std::sync::Mutex<Option<std::collections::HashMap<String, std::time::Instant>>> = std::sync::Mutex::new(None);
    let base = server_url.trim_end_matches('/').to_string();
    if OK.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).ok().and_then(|m| m.as_ref().and_then(|m| m.get(&base).copied())).is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(600)) {
        return Ok(());
    }
    let r = http.get(format!("{base}/v1/stats")).timeout(std::time::Duration::from_secs(8)).send().await?;
    let ok = r.status().is_success();
    let v: serde_json::Value = r.json().await.unwrap_or_default();
    // Only an Aquamarine relay's own answer can say it's old (theirs has
    // `ok`/`users`, no `version`). An error page, a 5xx / 429, a VPN or Wi-Fi
    // login page used to read as "older than 1.2.0" for a new server: then
    // we can't tell — let the connection itself say what's wrong.
    if !ok || !(v.get("ok").is_some() || v.get("users").is_some() || v.get("version").is_some()) {
        return Ok(());
    }
    let ver = v["version"].as_str().unwrap_or("").to_string();
    if !server_version_ok(&ver) {
        let was = if ver.is_empty() { "older than 1.2.0".to_string() } else { ver };
        return Err(TransportError::Server {
            status: 426,
            body: format!("the server is too old ({was}) — it needs to be updated to Aquamarine {MIN_SERVER} or newer"),
        });
    }
    if let Ok(mut m) = OK.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) {
        m.get_or_insert_with(std::collections::HashMap::new).insert(base, std::time::Instant::now());
    }
    Ok(())
}

/// Signing in is a few small requests: a relay that takes longer than this
/// for one is better tried again (the app reconnects) than waited for.
const AUTH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

async fn sign_in(
    http: &reqwest::Client,
    server_url: &str,
    identity: &IdentityKeyPair,
) -> Result<String, TransportError> {
    check_server(http, server_url).await?;
    let base = server_url.trim_end_matches('/');
    let pub_id = identity.public();
    let dh_pub_b64 = URL_SAFE_NO_PAD.encode(pub_id.dh_pub.as_bytes());

    // 1) Challenge.
    let chal: ChallengeResponse = json_of(http
        .post(format!("{base}/v1/auth/challenge"))
        .timeout(AUTH_TIMEOUT)
        .json(&ChallengeRequest { identity_dh_pub: dh_pub_b64 })
        .send()
        .await?
        .error_for_status()?)
        .await?;

    // 2) Sign the nonce bytes with the identity's Ed25519 key.
    let nonce_bytes = URL_SAFE_NO_PAD
        .decode(&chal.nonce)
        .map_err(|e| TransportError::BadPayload(format!("bad nonce base64: {e}")))?;
    let sig = identity.sign.sign(&nonce_bytes);
    let dh_proof = sign_in_proof(identity, &nonce_bytes, chal.server_eph.as_deref())?;

    // 3) Verify.
    let verify: VerifyResponse = json_of(http
        .post(format!("{base}/v1/auth/verify"))
        .timeout(AUTH_TIMEOUT)
        .json(&VerifyRequest {
            identity: pub_id,
            nonce: chal.nonce,
            signature: URL_SAFE_NO_PAD.encode(sig),
            dh_proof,
        })
        .send()
        .await?
        .error_for_status()?)
        .await?;
    Ok(verify.token)
}

/// Proof that we hold the identity's X25519 secret (relays from 1.21.0-21
/// require it, AQUA-SEC-001). `None` only for an older relay that sends no
/// one-off key; a key that gives an all-zero secret is refused.
pub fn sign_in_proof(
    identity: &IdentityKeyPair,
    nonce: &[u8],
    server_eph: Option<&str>,
) -> Result<Option<String>, TransportError> {
    let Some(eph) = server_eph else { return Ok(None) };
    let eph: [u8; 32] = URL_SAFE_NO_PAD
        .decode(eph)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| TransportError::BadPayload("bad server key in the challenge".into()))?;
    let shared = identity.dh.dh(&aqua_core::crypto::DhPublic::from_bytes(eph));
    let pub_id = identity.public();
    let proof = aqua_core::wire::auth::dh_proof(shared.as_bytes(), nonce, pub_id.dh_pub.as_bytes(), pub_id.sign_pub.as_bytes())
        .ok_or_else(|| TransportError::BadPayload("the server's challenge key is invalid".into()))?;
    Ok(Some(URL_SAFE_NO_PAD.encode(proof)))
}

/// A relay's JSON answer — or, when something else answered in its place
/// (a provider's block page, mobile-internet whitelists, a VPN, a Wi-Fi login
/// page: all "200 OK" with HTML), a message that says so instead of
/// "error decoding response body: expected value at line 1 column 1".
async fn json_of<T: serde::de::DeserializeOwned>(r: reqwest::Response) -> Result<T, TransportError> {
    let text = r.text().await?;
    serde_json::from_str(&text).map_err(|_| TransportError::Server {
        status: 502,
        body: "the answer didn't come from an Aquamarine server: something on the way (the provider, mobile-internet limits, a VPN or a Wi-Fi login page) answers instead of it. Try another network (Wi-Fi ↔ mobile), turn the VPN off or on, or use the server's https:// address".into(),
    })
}

/// Any byte stream we can run a WebSocket over (a plain TCP socket, or a
/// TCP socket tunnelled through the SOCKS5 proxy). Boxed so both paths share
/// one concrete `WebSocketStream` type.
trait Rw: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> Rw for T {}

type WsStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<Box<dyn Rw>>>;

/// (host, port) to dial for a ws:// or wss:// URL.
fn ws_target(ws_url: &str) -> Result<(String, u16), TransportError> {
    let (scheme_default, rest) = if let Some(r) = ws_url.strip_prefix("wss://") {
        (443u16, r)
    } else if let Some(r) = ws_url.strip_prefix("ws://") {
        (80u16, r)
    } else {
        return Err(TransportError::BadPayload(format!("bad ws url {ws_url}")));
    };
    let authority = rest.split(['/', '?']).next().unwrap_or(rest);
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse().unwrap_or(scheme_default)),
        None => (authority.to_string(), scheme_default),
    };
    if host.is_empty() {
        return Err(TransportError::BadPayload(format!("no host in {ws_url}")));
    }
    Ok((host, port))
}

/// Open the relay WebSocket, directly or through the configured SOCKS5 proxy.
/// TLS (for wss://) is applied by `client_async_tls` either way.
async fn open_ws(ws_url: &str) -> Result<WsStream, TransportError> {
    let (host, port) = ws_target(ws_url)?;
    // A network that's gone (Wi-Fi ↔ mobile data) used to hold the connect
    // for the OS's TCP timeout — up to two minutes of "connecting".
    let dial = std::time::Duration::from_secs(10);
    let late = |what: &str| TransportError::BadPayload(format!("{what}: timed out"));
    let stream: Box<dyn Rw> = match proxy() {
        Some(p) => {
            let proxy_addr = p
                .trim_start_matches("socks5h://")
                .trim_start_matches("socks5://");
            let s = tokio::time::timeout(dial, tokio_socks::tcp::Socks5Stream::connect(proxy_addr, (host.as_str(), port)))
                .await
                .map_err(|_| late("proxy connect"))?
                .map_err(|e| TransportError::BadPayload(format!("proxy connect: {e}")))?;
            Box::new(s)
        }
        None => {
            let s = tokio::time::timeout(dial, tokio::net::TcpStream::connect((host.as_str(), port)))
                .await
                .map_err(|_| late("connect"))?
                .map_err(|e| TransportError::BadPayload(format!("connect: {e}")))?;
            Box::new(s)
        }
    };
    let (ws, _resp) = tokio::time::timeout(std::time::Duration::from_secs(15), tokio_tungstenite::client_async_tls(ws_url, stream))
        .await
        .map_err(|_| late("websocket handshake"))??;
    Ok(ws)
}

fn build_ws_url(server_url: &str, username: &str, token: &str) -> Result<String, TransportError> {
    let base = server_url.trim_end_matches('/');
    // Flip http://... → ws://... / https://... → wss://...
    let ws_base = if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else {
        return Err(TransportError::BadPayload(format!(
            "server URL must start with http:// or https://, got {base}"
        )));
    };
    // Percent-encode the token (base64url is URL-safe already, but be defensive).
    Ok(format!("{ws_base}/v1/ws?user={username}&token={token}&ack=1&v={}", env!("CARGO_PKG_VERSION")))
}

/// One frame from the relay. A frame this app can't read (a kind a newer
/// relay or app sends, a broken payload) is logged, confirmed and skipped —
/// it used to be reported as `Incoming::Error`, which the app takes for a
/// lost connection: it dropped the relay, showed "LAN nearby" and
/// reconnected, and since the frame was never confirmed the relay sent it
/// again on every reconnect — the connection flapped every few seconds and
/// messages in flight got lost.
fn dispatch_frame(tx: &mpsc::UnboundedSender<Incoming>, acks: &Acks, out: &mpsc::UnboundedSender<RelayMessage>, bytes: &[u8]) {
    let msg: RelayMessage = match serde_json::from_slice(bytes) {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!("skipping a relay frame this app can't read: {e}");
            // Confirm it anyway (if it has an id) so it isn't sent again.
            if acks.on() {
                if let Some(id) = serde_json::from_slice::<serde_json::Value>(bytes).ok().and_then(|v| v["id"].as_str().map(str::to_string)) {
                    let _ = out.send(RelayMessage::ack(Some(id)));
                }
            }
            return;
        }
    };
    if msg.kind == PayloadKind::Ack {
        match &msg.id {
            Some(id) => acks.confirmed(id),
            None => acks.on.store(true, std::sync::atomic::Ordering::Relaxed),
        }
        return;
    }
    let id = msg.id.clone();
    // The relay sends again what we may not have got; once is enough.
    if let Some(id) = &id {
        if !first_sighting(id) {
            if acks.on() {
                let _ = out.send(RelayMessage::ack(Some(id.clone())));
            }
            return;
        }
    }
    let handed = match msg.kind {
        PayloadKind::Ack => true,
        PayloadKind::Initial => match bincode::deserialize::<InitialMessage>(&msg.payload) {
            Ok(initial) => tx.send(Incoming::Initial { from: msg.from, message: initial, ts: msg.ts }).is_ok(),
            Err(e) => { tracing::warn!(from = %msg.from, "skipping an unreadable first message: {e}"); true }
        },
        PayloadKind::Envelope => match bincode::deserialize::<Envelope>(&msg.payload) {
            Ok(envelope) => tx.send(Incoming::Envelope { from: msg.from, envelope, ts: msg.ts }).is_ok(),
            Err(e) => { tracing::warn!(from = %msg.from, "skipping an unreadable message: {e}"); true }
        },
        PayloadKind::Plaintext => {
            let text = String::from_utf8_lossy(&msg.payload).to_string();
            tx.send(Incoming::Plaintext { from: msg.from, text, ts: msg.ts }).is_ok()
        }
    };
    // "Got it" only once the app has it: nobody listening (the app let go
    // of this connection) — the relay keeps it for the next one.
    if let (Some(id), true) = (id, acks.on()) {
        if handed {
            let _ = out.send(RelayMessage::ack(Some(id)));
        } else {
            forget_sighting(&id);
        }
    }
}

/// Undo [`first_sighting`]: this one wasn't taken after all.
fn forget_sighting(id: &str) {
    if let Ok(mut g) = SEEN.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) {
        if let Some((set, order)) = g.as_mut() {
            set.remove(id);
            order.retain(|x| x != id);
        }
    }
}


#[cfg(test)]
mod ephemeral_permit_tests{
    use super::*;
    #[test]fn queued_packet_expires_and_revokes_before_writer(){
        use std::sync::{Arc,atomic::{AtomicU64,AtomicBool,Ordering}};
        let epoch=Arc::new(AtomicU64::new(0));
        let permit=EphemeralPermit{epoch:epoch.clone(),captured:0,live:Arc::new(AtomicBool::new(true))};
        let msg=RelayMessage::ack(None);
        let p=EphemeralPacket{msg:msg.clone(),permit:permit.clone(),deadline:std::time::Instant::now()+std::time::Duration::from_secs(5)};
        assert!(p.valid());permit.cancel();assert!(!p.valid());
        let permit=EphemeralPermit{epoch:epoch.clone(),captured:0,live:Arc::new(AtomicBool::new(true))};
        let p=EphemeralPacket{msg:msg.clone(),permit:permit.clone(),deadline:std::time::Instant::now()+std::time::Duration::from_secs(5)};
        epoch.fetch_add(1,Ordering::SeqCst);assert!(!p.valid());
        let permit=EphemeralPermit{epoch:epoch.clone(),captured:1,live:Arc::new(AtomicBool::new(true))};
        let p=EphemeralPacket{msg,permit,deadline:std::time::Instant::now()-std::time::Duration::from_secs(1)};
        assert!(!p.valid());
    }
}
