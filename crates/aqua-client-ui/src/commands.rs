//! Tauri commands exposed to the frontend.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex as StdMutex},
    time::SystemTime,
};

use aqua_client_core::{PrekeyManager, Transport};
use aqua_core::{
    file_transfer::{decrypt_file, encrypt_file_with_category, FileEnvelope},
    wire::BundleUpload,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::state::{
    gradient_for, group_summary, hex_fingerprint_from, hhmm_now, preview_for,
    save_groups, summary_for, text_msg_from_me, word_fingerprint_from, AppState, ChatBook,
    ChatMessage, ChatSummary, Group, GroupMember, GroupSettings, IncomingEventPayload, InitInfo,
    MessageKind,
};
use crate::media;

fn circle_upload_cancellations() -> &'static StdMutex<std::collections::HashMap<String, Arc<std::sync::atomic::AtomicBool>>> {
    static CANCELS: std::sync::OnceLock<StdMutex<std::collections::HashMap<String, Arc<std::sync::atomic::AtomicBool>>>> = std::sync::OnceLock::new();
    CANCELS.get_or_init(|| StdMutex::new(std::collections::HashMap::new()))
}

// ---------- Startup -------------------------------------------------------

#[tauri::command]
pub fn init_app(state: State<'_, StdMutex<AppState>>) -> Result<InitInfo, String> {
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    Ok(s.init_info())
}

/// Mark the device as registered after the email-registration wizard
/// finishes. Returns the refreshed init info so the UI can drop the gate.
#[tauri::command]
pub fn complete_registration(
    state: State<'_, StdMutex<AppState>>,
    username: String,
    email: Option<String>,
) -> Result<InitInfo, String> {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    s.mark_registered(username.trim().to_lowercase(), email);
    Ok(s.init_info())
}

/// Log out: forget the account + auto-reconnect hints and drop the live
/// transport. The identity/vault is preserved. Returns refreshed init info
/// (registered=false) so the UI reopens the login window.
#[tauri::command]
pub fn log_out(app: AppHandle, state: State<'_, StdMutex<AppState>>) -> Result<InitInfo, String> {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // This account isn't woken here any more (push.rs).
    crate::push::on_log_out(&app, s.transport.clone());
    crate::storage::on_log_out(&mut s);
    s.log_out();
    cancel_media_streams();
    Ok(s.init_info())
}

// ---------- Chats & messages ----------------------------------------------

#[tauri::command]
pub fn list_chats(state: State<'_, StdMutex<AppState>>) -> Result<Vec<ChatSummary>, String> {
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    Ok(chat_summaries(&s))
}

fn chat_summaries(s: &AppState) -> Vec<ChatSummary> {
    let me = s.username.clone().unwrap_or_default();
    let mut summaries: Vec<ChatSummary> = s.chat_order
        .iter()
        // "user~device" rows came from an older build: a device isn't a chat.
        // (A channel's direct messages, "dm~…", are.)
        .filter(|id| id.starts_with("dm~") || !id.contains('~'))
        // Never a chat with myself: that's Saved Messages. One showed up on a
        // second device as "vpst" (a copy from my other device addressed to me).
        .filter(|id| me.is_empty() || **id != me)
        .filter_map(|id| s.chats.get(id).map(|c| {
            let mut sum = c.summary.clone();
            let is_group = id.starts_with("grp_");
            let mut last: Option<&ChatMessage> = None;
            sum.unread_mentions = 0;
            for msg in c.messages.iter().rev() {
                if let Some(meta) = &msg.meta {
                    if meta.deleted { continue; }
                    if meta.unread_ping.is_some() {
                        sum.unread_mentions = sum.unread_mentions.saturating_add(1);
                    }
                }
                // Old summaries can have out-of-order timestamps, but a row
                // that cannot win needn't run the control-message checks.
                if last.is_some_and(|newer| msg.at <= newer.at) { continue; }
                if crate::state::stray_control(msg)
                    || (is_group && matches!(&msg.kind, MessageKind::Text { text } if text.starts_with(crate::state::COMMENT_PREFIX)))
                {
                    continue;
                }
                last = Some(msg);
            }
            sum.last_at = last.and_then(|m| m.at);
            if !sum.preview_is_typing {
                if let Some(last) = last {
                    sum.preview = preview_for(&last.kind);
                    sum.preview_by_me = last.from == "me" || last.from == me;
                    sum.time.clone_from(&last.time);
                    sum.preview_from = (is_group && !sum.preview_by_me
                        && !last.from.is_empty() && last.from != "system").then(|| last.from.clone());
                }
            }
            sum
        }))
        .collect();
    // Known times descend; an empty chat or legacy message with no timestamp
    // must not outrank a real new message. Keep chat_order on ties, including
    // undated legacy rows (we cannot reconstruct their exact day).
    summaries.sort_by_key(|c| std::cmp::Reverse(c.last_at));
    summaries
}

/// A chat's history, or only its last `limit` messages.
#[tauri::command]
pub fn get_messages(
    state: State<'_, StdMutex<AppState>>,
    peer_id: String,
    limit: Option<usize>,
) -> Result<Vec<ChatMessage>, String> {
    Ok(shown_history(&state, &peer_id, limit))
}

/// The open chat's refresh: what changed since the answer named `since`.
#[tauri::command(async)]
pub fn get_messages_delta(
    state: State<'_, StdMutex<AppState>>,
    peer_id: String,
    since: Option<u64>,
) -> Result<crate::history_delta::MessagesDelta, String> {
    let msgs = shown_history(&state, &peer_id, None);
    Ok(crate::history_delta::delta(&peer_id, since, msgs))
}

fn shown_history(
    state: &StdMutex<AppState>,
    peer_id: &str,
    limit: Option<usize>,
) -> Vec<ChatMessage> {
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut msgs = s.chats.get(peer_id).map(|c| {
        let from = limit.map_or(0, |n| c.messages.len().saturating_sub(n));
        c.messages[from..].to_vec()
    }).unwrap_or_default();
    if let Some(group) = s.groups.get(peer_id).filter(|g| g.kind == "channel") {
        let privileged = s.username.as_deref().is_some_and(|u| group.is_admin(u));
        let now = crate::state::msg_secs();
        for msg in &mut msgs {
            if let Some(meta) = &mut msg.meta {
                meta.edits.clear();
                meta.edit_audit.retain(|e| privileged && now.saturating_sub(e.at) < 86_400);
                if !privileged && !group.settings.sign_messages {
                    meta.edited_at = None;
                    meta.editor_signatures.clear();
                }
            }
        }
    }
    for msg in &mut msgs {
        if let MessageKind::File { cid, category, saved_at, .. } = &mut msg.kind {
            if category.as_deref() == Some("once") && once_consumed(&s, cid).unwrap_or(false) {
                *category = Some("once-seen".into());
                *saved_at = None;
            }
        }
    }
    drop(s);
    forget_missing_files(&mut msgs);
    msgs
}

/// A file's local copy that isn't on this device — history restored from a
/// backup made on the PC, or a file deleted since — is fetched from the
/// relay again instead of failing with "No such file or directory".
fn forget_missing_files(msgs: &mut [ChatMessage]) {
    // The chat is read again on every new message: a disk look-up for each
    // of its files every time (thousands in a long chat, slow on a phone).
    // What was there a moment ago still is.
    static SEEN: StdMutex<Option<(std::time::Instant, std::collections::HashSet<String>)>> = StdMutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if seen.as_ref().is_none_or(|(at, _)| at.elapsed() > std::time::Duration::from_secs(30)) {
        *seen = Some((std::time::Instant::now(), Default::default()));
    }
    let Some((_, there)) = seen.as_mut() else { return };
    for m in msgs {
        if let MessageKind::File { saved_at, .. } = &mut m.kind {
            let gone = saved_at.as_deref().is_some_and(|p| {
                let fs_path = p.starts_with('/') || p.as_bytes().get(1) == Some(&b':');
                if !fs_path || there.contains(p) { return false; }
                let ok = std::path::Path::new(p).exists();
                if ok { there.insert(p.to_string()); }
                !ok
            });
            if gone {
                *saved_at = None;
            }
        }
    }
}

#[derive(Debug, serde::Serialize)]
pub struct SendResult {
    pub id: String,
    pub time: String,
}

#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    peer_id: String,
    text: String,
) -> Result<SendResult, String> {
    // Saved Messages — local-only self-chat, no server round-trip.
    if peer_id == crate::state::SAVED_MESSAGES_ID {
        let (msg_id, msg_time) = {
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let msg = text_msg_from_me(&text);
            let out = (msg.id.clone(), msg.time.clone());
            push_own_message(&mut s, &peer_id, msg, &text);
            out
        };
        // The list shows the last message: tell it (it kept the old one).
        let _ = app.emit("aqua://chats_updated", ());
        // My other devices get it now (a note from the phone was on the PC
        // only after the history sync, a minute or two later — or not at all).
        let (a, t) = (app.clone(), text.clone());
        tauri::async_runtime::spawn(async move {
            crate::multidev::sync_raw(&a, &crate::multidev::wrap_sync(crate::state::SAVED_MESSAGES_ID, &t)).await;
        });
        return Ok(SendResult { id: msg_id, time: msg_time });
    }

    // A channel's direct messages: to its admins and the subscriber.
    if peer_id.starts_with("dm~") {
        return channel_dm_send(&app, &peer_id, &text).await;
    }

    // Bot chat (plaintext, no E2EE): live && !has_lock. Send the text
    // un-encrypted through the relay; no session / ratchet.
    {
        let is_bot_chat = {
            let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.chats.get(&peer_id).map(|c| c.summary.live && !c.summary.has_lock).unwrap_or(false)
        };
        if is_bot_chat {
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let transport = s.transport.as_ref().ok_or("not connected to a server")?;
            transport.send_plaintext(&peer_id, &text).map_err(|e| format!("send: {e}"))?;
            let out_msg = text_msg_from_me(&text);
            push_own_message(&mut s, &peer_id, out_msg.clone(), &text);
            return Ok(SendResult { id: out_msg.id, time: out_msg.time });
        }
    }

    // Under the lock: validate the chat is live, append local echo,
    // encrypt, persist state. Take transport handle out to send outside
    // the lock.
    let out_msg = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let is_live = s.chats.get(&peer_id).map(|c| c.summary.live).unwrap_or(false);
        if !is_live {
            // Welcome / stub chats aren't attached to any real peer.
            // Refuse here so the user doesn't end up chatting with
            // themselves and thinking it's working — surface a clear
            // instruction instead.
            return Err(
                "This chat has no live session. Click the plug icon \
                 bottom-left to connect, then use + to start a real chat."
                    .into(),
            );
        }
        let msg = text_msg_from_me(&text);
        push_own_message(&mut s, &peer_id, msg.clone(), &text);
        msg
    };
    // Show it right away; the sending below can take a moment (a new device
    // of theirs needs a session first).
    let _ = app.emit("aqua://own_sent", serde_json::json!({ "peer_id": peer_id }));
    // Encrypted once per device of the peer, plus a copy for my other devices.
    if let Err(e) = crate::multidev::fanout(&app, &peer_id, &text, true).await {
        // No keys at all (404): a bot whose chat was made as an encrypted
        // one (opened from search, or my other device wrote first). The
        // directory says so → it's a bot chat from now on, and this goes as
        // a bot message (a person's chat never turns unencrypted this way).
        if e.contains("404") {
            let t = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transport.clone();
            if let Some(t) = t {
                if t.get_profile(&peer_id).await.ok().flatten().is_some_and(|p| p.is_bot) {
                    if let Some(c) = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.get_mut(&peer_id) {
                        c.summary.has_lock = false;
                    }
                    if let Err(e) = t.send_plaintext(&peer_id, &text) {
                        drop_own_echo(&state, &peer_id, &out_msg.id);
                        let _ = app.emit("aqua://chats_updated", ());
                        return Err(format!("send: {e}"));
                    }
                    let _ = app.emit("aqua://chats_updated", ());
                    return Ok(SendResult { id: out_msg.id, time: out_msg.time });
                }
            }
        }
        // Nothing went out: the UI puts the text back into the field, so the
        // echo goes too — else a retry left two copies, and the one that
        // never left looked sent.
        drop_own_echo(&state, &peer_id, &out_msg.id);
        let _ = app.emit("aqua://chats_updated", ());
        return Err(e);
    }
    Ok(SendResult { id: out_msg.id, time: out_msg.time })
}

/// Undo [`push_own_message`] for a message that couldn't be sent.
fn drop_own_echo(state: &State<'_, StdMutex<AppState>>, peer_id: &str, id: &str) {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(book) = s.chats.get_mut(peer_id) {
        book.messages.retain(|m| m.id != id);
        if let Some(last) = book.messages.last() {
            book.summary.preview = preview_for(&last.kind);
            book.summary.preview_by_me = last.from == "me";
        }
    }
}

// ---------- Verification --------------------------------------------------

#[derive(Debug, serde::Serialize)]
pub struct FingerprintView {
    /// The safety code: the same 8 words on both ends of the chat.
    pub words: Vec<String>,
    pub hex: String,
    pub peer_name: String,
    /// The peer's key (hex): the UI remembers it once verified and warns
    /// when it changes.
    pub peer_key: String,
}

/// The chat's safety code: SHA-256 over both identity keys, the smaller
/// first — so both ends compute the same one, and it changes if either key
/// is swapped (a relay putting itself in the middle can't keep it).
fn safety_code(mine: &[u8; 32], theirs: &[u8; 32]) -> [u8; 32] {
    use sha2::Digest;
    let (a, b) = if mine <= theirs { (mine, theirs) } else { (theirs, mine) };
    let mut h = sha2::Sha256::new();
    h.update(b"aquamarine-safety-code-v1");
    h.update(a);
    h.update(b);
    h.finalize().into()
}

#[tauri::command]
pub fn verify_fingerprint(
    state: State<'_, StdMutex<AppState>>,
    peer_id: String,
) -> Result<FingerprintView, String> {
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let sess = s.sessions.get(&peer_id).ok_or("no encrypted session with this chat yet — send a message first")?;
    let theirs = *sess.peer.dh_pub.as_bytes();
    let mine = *s.identity.public().dh_pub.as_bytes();
    let code = safety_code(&mine, &theirs);
    let name = s.chats.get(&peer_id).map(|c| c.summary.name.clone()).unwrap_or(peer_id);
    Ok(FingerprintView {
        words: word_fingerprint_from(&code),
        hex:   hex_fingerprint_from(&code)[..39].to_string(),
        peer_name: name,
        peer_key: hex::encode(theirs),
    })
}

#[tauri::command]
pub fn session_fingerprint(state: State<'_, StdMutex<AppState>>) -> Result<String, String> {
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    Ok(s.init_info().session_fingerprint)
}

// ---------- Live transport ------------------------------------------------

/// Route all outbound traffic (HTTP + the relay WebSocket) through a SOCKS5
/// proxy — the "connect through a server" option. Pass an empty string to go
/// direct. Takes effect on the next connect; persisted for future launches.
#[tauri::command]
pub fn set_network_proxy(
    state: State<'_, StdMutex<AppState>>,
    url: String,
) -> Result<InitInfo, String> {
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let trimmed = url.trim();
    let val = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
    aqua_client_core::transport::set_proxy(val.clone());
    crate::state::save_proxy(&s.data_dir, val.as_deref());
    Ok(s.init_info())
}

#[tauri::command]
pub async fn connect_to_server(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    server_url: String,
    username: String,
) -> Result<InitInfo, String> {
    // Build the bundle to upload + clone the identity out of the state.
    let (identity_clone, bundle) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let pm = PrekeyManager::new(&s.vault, &s.identity);
        pm.check_and_refresh(SystemTime::now())
            .map_err(|e| format!("prekeys: {e}"))?;
        let (spk_secret, _generated_at) = s.vault.latest_signed_prekey()
            .map_err(|e| format!("vault: {e}"))?
            .ok_or("no SPK — vault broken?")?;
        let opk_pubs = s.vault.list_one_time_prekey_publics()
            .map_err(|e| format!("vault: {e}"))?;
        (
            s.identity.clone(),
            BundleUpload {
                identity: s.identity.public(),
                signed_prekey: spk_secret.public(),
                one_time_prekeys: opk_pubs,
            },
        )
    };

    // Sign in + open WS (no state lock across await).
    let (transport, mut incoming) =
        Transport::connect(&server_url, &username, &identity_clone).await
            .map_err(|e| format!("connect: {e}"))?;
    transport.upload_bundle(&bundle).await
        .map_err(|e| format!("upload_bundle: {e}"))?;
    let transport = Arc::new(transport);
    // Seal the account as it is now (key, password, devices…), in the
    // background: relays of the network then accept a change of those only
    // with a device's seal (1.21.0-23). An older relay just says 404.
    {
        let t = transport.clone();
        tokio::spawn(async move {
            if let Err(e) = t.reseal().await { tracing::debug!(%e, "account seal"); }
        });
    }
    let mine = Arc::downgrade(&transport);

    // Publish state and persist the hints so a later launch auto-reconnects.
    {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // What the old connection sent but the relay never confirmed goes
        // out again (the recipient drops copies by id).
        // The relay knows this account under another @name now: an older
        // account had the same one when relays joined. Ours follows it.
        let username = match transport.renamed_from() {
            Some(old) if old == username => {
                let new = transport.username().to_string();
                tracing::warn!(%old, %new, "the relay renamed this account");
                rename_member_everywhere(&mut s, old, &new);
                let email = s.email.clone();
                if s.registered { s.mark_registered(new.clone(), email); }
                let _ = app.emit("aqua://displaced", serde_json::json!({ "old": old, "new": new }));
                new
            }
            _ => username,
        };
        if let Some(t)=&s.transport{t.revoke_ephemeral();}
        if let Some(old) = s.transport.take().filter(|t| t.username() == username) {
            let lost = old.take_unconfirmed();
            if !lost.is_empty() {
                tracing::info!(n = lost.len(), "resending unconfirmed messages");
                transport.resend(lost);
            }
        }
        s.transport = Some(transport);
        s.username = Some(username);
        s.server_url = Some(server_url);
        s.save_connection_hints();
    }

    // Spawn incoming task — first: what waited on the relay comes in now.
    let app_bg = app.clone();
    tokio::spawn(async move {
        while let Some(inc) = incoming.recv().await {
            // "Closed" from a connection that was replaced already: the
            // current one is fine — dropping it for this made the link flap.
            if matches!(inc, aqua_client_core::Incoming::Closed | aqua_client_core::Incoming::Error(_))
                && !transport_of(&app_bg).is_some_and(|t| std::ptr::eq(Arc::as_ptr(&t), mine.as_ptr()))
            {
                tracing::info!("an earlier connection closed — the current one stays");
                continue;
            }
            handle_incoming(&app_bg, inc).await;
        }
        tracing::info!("incoming stream ended");
    });
    // Which of my devices get my chats — in the background. It used to be
    // awaited right here, before the incoming task above: a slow device
    // list held every waiting message (and "connecting…") until it came.
    {
        let app_dt = app.clone();
        tokio::spawn(async move { crate::devtrust::start(&app_dt).await });
    }
    // Where this phone is woken while the app is closed (push.rs).
    {
        let app_p = app.clone();
        tokio::spawn(crate::push::watch(app_p));
    }
    // My other devices get what they lack of my chats, and I get theirs.
    crate::history_sync::start(&app);
    // Messages written while offline go out now (mesh.rs).
    crate::mesh::relay_back();
    {
        let app_fl = app.clone();
        tokio::spawn(async move { crate::mesh::flush_to_relay(&app_fl).await });
    }

    let info = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).init_info();
    Ok(info)
}

/// The live connection, if any.
fn transport_of(app: &AppHandle) -> Option<Arc<Transport>> {
    let state: State<'_, StdMutex<AppState>> = app.state();
    state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).ok().and_then(|s| s.transport.clone())
}

// ---------- User directory: email registration + search --------------------

#[tauri::command]
pub async fn request_email_code(server_url: String, email: String, purpose: Option<String>, nonce: Option<String>, invite: Option<String>) -> Result<aqua_client_core::CodeRequest, String> {
    aqua_client_core::transport::request_email_code_invite(&server_url, &email, purpose.as_deref().unwrap_or(""), nonce.as_deref().unwrap_or(""), invite.as_deref().unwrap_or(""))
        .await
        .map_err(|e| e.to_string())
}

/// The code from the e-mail, once its "It's me" link was tapped.
#[tauri::command]
pub async fn poll_email_code(server_url: String, email: String, nonce: String) -> Result<Option<String>, String> {
    aqua_client_core::poll_email_code(&server_url, &email, &nonce).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn verify_email_code(server_url: String, email: String, code: String) -> Result<String, String> {
    aqua_client_core::verify_email_code(&server_url, &email, &code)
        .await
        .map_err(|e| e.to_string())
}

/// Register an account on the server over HTTP, BEFORE connecting the relay.
/// With mandatory registration the server refuses a bundle/WS for an
/// unregistered username, so this must run first; `connect_to_server` comes
/// after. Gated by the email `ticket`.
#[tauri::command]
pub async fn register_account(
    state: State<'_, StdMutex<AppState>>,
    server_url: String,
    username: String,
    ticket: String,
    display_name: String,
    about: String,
    phone: String,
    password: Option<String>,
    email: Option<String>,
) -> Result<(), String> {
    let identity = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.identity.clone()
    };
    // The relay never sees the password itself, only an Argon2id hash of it
    // (aqua_client_core::backup::auth_secret) — the backup key stays ours.
    let secret = match (password.as_deref(), email.as_deref()) {
        (Some(p), Some(e)) if !p.is_empty() && !e.trim().is_empty() => {
            if p.chars().count() < 8 { return Err("password must be at least 8 characters".into()); }
            let (p, e) = (p.to_string(), e.to_string());
            tokio::task::spawn_blocking(move || aqua_client_core::backup::auth_secret(&p, &e)).await.map_err(|e| e.to_string())?
        }
        (Some(p), _) => p.to_string(),
        _ => String::new(),
    };
    Transport::register_account(
        &server_url, &identity, &ticket, &username, &display_name, &about, &phone, &secret,
    )
    .await
    .map_err(|e| e.to_string())
}

/// What the password is salted with: `@username` for accounts made since
/// 1.2.0-1, the e-mail for older ones (the login typed is an e-mail).
pub fn login_salt(login: &str) -> String {
    let l = login.trim().to_lowercase();
    if !l.starts_with('@') && l.contains('@') { l } else { format!("@{}", l.trim_start_matches('@')) }
}

async fn secret_for(password: &str, login: &str) -> Result<String, String> {
    let (p, salt) = (password.to_string(), login_salt(login));
    tokio::task::spawn_blocking(move || aqua_client_core::backup::auth_secret(&p, &salt)).await.map_err(|e| e.to_string())
}

/// Rotate the account password, keeping the separately encrypted backup intact.
#[tauri::command]
pub async fn change_login_password(
    state: State<'_, StdMutex<AppState>>, login: String, current: String, next: String,
) -> Result<(), String> {
    if login.trim().is_empty() || current.is_empty() || next.chars().count() < 8 || current == next {
        return Err("enter a different password of at least 8 characters".into());
    }
    let transport = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
        .transport.clone().ok_or("not connected")?;
    let current = secret_for(&current, &login).await?;
    let next = secret_for(&next, transport.username()).await?;
    transport.change_password(&current, next).await.map_err(|e| e.to_string())
}

/// Sign-up without e-mail: @username + password (1.2.0-1). The account
/// lives on this device until two-step verification is turned on.
#[tauri::command]
pub async fn signup_plain(
    state: State<'_, StdMutex<AppState>>,
    server_url: String,
    username: String,
    password: String,
    display_name: Option<String>,
    invite: Option<String>,
    tg_ticket: Option<String>,
) -> Result<String, String> {
    // Joining with a pass from my server: my @name from there, and the
    // password may be left empty (the server keeps none then).
    let joining = invite.as_deref().is_some_and(|i| i.trim().starts_with("aqpass:"));
    if !(joining && password.is_empty()) && password.chars().count() < 8 { return Err("password must be at least 8 characters".into()); }
    let identity = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).identity.clone();
    let name = username.trim().trim_start_matches('@').to_lowercase();
    let secret = if password.is_empty() { String::new() } else { secret_for(&password, &name).await? };
    Transport::signup_account_tg(&server_url, &identity, &name, &secret, display_name.as_deref().unwrap_or(""), invite.as_deref().unwrap_or(""), tg_ticket.as_deref().unwrap_or(""))
        .await
        .map_err(|e| e.to_string())
}

/// Sign in on this device: @username (or an old account's e-mail) +
/// password + two-step code / recovery key. Returns the username.
#[tauri::command]
pub async fn signin_plain(
    state: State<'_, StdMutex<AppState>>,
    server_url: String,
    login: String,
    password: String,
    totp: Option<String>,
    recovery: Option<String>,
    tg_ticket: Option<String>,
) -> Result<String, String> {
    let identity = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).identity.clone();
    let check = crate::backups::recovery_check_of(recovery).await?;
    let secret = secret_for(&password, &login).await?;
    let name = crate::multidev::this_device_name();
    Transport::signin_account_tg(&server_url, &identity, login.trim(), &secret, &name, &totp.unwrap_or_default(), &check, tg_ticket.as_deref().unwrap_or(""))
        .await
        .map_err(|e| e.to_string())
}

/// Authenticate through a linked Telegram account. Backup decryption is separate.
#[tauri::command]
pub async fn signin_telegram_only(
    state: State<'_, StdMutex<AppState>>,
    server_url: String,
    login: String,
    tg_ticket: String,
    totp: Option<String>,
) -> Result<String, String> {
    let identity = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).identity.clone();
    let name = crate::multidev::this_device_name();
    Transport::signin_telegram_only(&server_url, &identity, login.trim(), &name, &totp.unwrap_or_default(), &tg_ticket)
        .await
        .map_err(|e| e.to_string())
}

/// Start a sign-in with Telegram on `server_url`: `{code, link, bot}`.
#[tauri::command]
pub async fn tg_login_start(server_url: String) -> Result<serde_json::Value, String> {
    Transport::tg_start(&server_url).await.map_err(|e| e.to_string())
}

/// `{done, ticket?, name?}` of a Telegram sign-in.
#[tauri::command]
pub async fn tg_login_poll(server_url: String, code: String) -> Result<serde_json::Value, String> {
    Transport::tg_poll(&server_url, &code).await.map_err(|e| e.to_string())
}

/// Federated relays: `{ federated, self, servers }` from GET /v1/fed/peers.
#[tauri::command]
pub async fn fed_peers(server_url: String) -> Result<serde_json::Value, String> {
    let url = format!("{}/v1/fed/peers", server_url.trim_end_matches('/'));
    let b = reqwest::Client::builder().timeout(std::time::Duration::from_secs(6));
    let http = aqua_client_core::transport::app_proxy(b).map_err(|e| e.to_string())?.build().map_err(|e| e.to_string())?;
    let r = http.get(url).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Ok(serde_json::json!({ "federated": false, "servers": [] }));
    }
    r.json().await.map_err(|e| e.to_string())
}

/// Sign in to an existing account on this device (email ticket + password).
/// Returns the username; the UI then connects and completes registration
/// locally, exactly like after sign-up.
#[tauri::command]
pub async fn login_account(
    state: State<'_, StdMutex<AppState>>,
    server_url: String,
    ticket: String,
    password: String,
    email: Option<String>,
    totp: Option<String>,
    recovery: Option<String>,
) -> Result<String, String> {
    let identity = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.identity.clone()
    };
    let totp = totp.unwrap_or_default();
    let check = crate::backups::recovery_check_of(recovery).await?;
    let name = crate::multidev::this_device_name();
    let Some(email) = email.filter(|e| !e.trim().is_empty()) else {
        return Transport::login_account_checked(&server_url, &identity, &ticket, &password, &name, &totp, &check).await.map_err(|e| e.to_string());
    };
    let secret = {
        let (p, e) = (password.clone(), email.clone());
        tokio::task::spawn_blocking(move || aqua_client_core::backup::auth_secret(&p, &e)).await.map_err(|e| e.to_string())?
    };
    match Transport::login_account_checked(&server_url, &identity, &ticket, &secret, &name, &totp, &check).await {
        Ok(u) => Ok(u),
        Err(e) if e.to_string().contains("wrong email or password") => {
            // An account from before hashed sign-in: try the raw password once,
            // then switch it to the hash so the relay stops seeing it.
            let u = Transport::login_account_checked(&server_url, &identity, &ticket, &password, &name, &totp, &check).await.map_err(|e| e.to_string())?;
            if let Err(e) = Transport::set_password_with(&server_url, &identity, &u, &secret).await {
                tracing::warn!(error = %e, "could not upgrade the stored password");
            }
            Ok(u)
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Register @username to this identity. Requires an already-open
/// transport (so we have an auth token) — call connect_to_server first,
/// then this. Gated by the email `ticket` from verify_email_code.
#[tauri::command]
pub async fn register_username(
    state: State<'_, StdMutex<AppState>>,
    ticket: String,
    username: String,
    display_name: String,
    about: String,
    phone: String,
) -> Result<(), String> {
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.transport.clone().ok_or("not connected — connect first")?
    };
    transport.register_user(&ticket, &username, &display_name, &about, &phone)
        .await
        .map_err(|e| e.to_string())
}

#[derive(Debug, serde::Serialize)]
pub struct DirProfile {
    pub username: String,
    pub display_name: String,
    pub about: String,
    pub phone: String,
    pub is_bot: bool,
    /// Public extras: banner colours, status, pronouns, birthday, …
    pub extra: serde_json::Value,
    /// Server version of the avatar / banner image (0 = none).
    pub avatar_ver: i64,
    pub banner_ver: i64,
    pub music_ver: i64,
    /// The account's ID ("" with an older relay).
    pub uid: String,
    /// Check mark from the relay's @verify bot.
    pub verified: bool,
}

impl From<aqua_client_core::ProfileCard> for DirProfile {
    fn from(c: aqua_client_core::ProfileCard) -> Self {
        DirProfile {
            username: c.username,
            display_name: c.display_name,
            about: c.about,
            phone: c.phone,
            is_bot: c.is_bot,
            extra: if c.extra.is_object() { c.extra } else { serde_json::json!({}) },
            avatar_ver: c.avatar_ver,
            banner_ver: c.banner_ver,
            music_ver: c.music_ver,
            uid: c.uid,
            verified: c.verified,
        }
    }
}

/// A contact's ID now belongs to another @name than the one their chat is
/// under (they were renamed when relays joined, or renamed while I was
/// away): the chat follows the ID. Returns the name it has now.
#[tauri::command]
pub async fn follow_peer_by_uid(app: AppHandle, state: State<'_, StdMutex<AppState>>, old: String, uid: String) -> Result<Option<String>, String> {
    let transport = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transport.clone().ok_or("not connected")?;
    let Some(new) = transport.username_by_uid(&uid).await.map_err(|e| e.to_string())? else { return Ok(None) };
    if new != old {
        if let Ok(mut s) = state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) { apply_peer_rename(&mut s, &old, &new); }
        crate::multidev::invalidate(&old);
        let _ = app.emit("aqua://renamed", serde_json::json!({ "old": old, "new": new }));
        let _ = app.emit("aqua://chats_updated", ());
    }
    Ok(Some(new))
}

#[tauri::command]
pub async fn search_directory(
    state: State<'_, StdMutex<AppState>>,
    query: String,
) -> Result<Vec<DirProfile>, String> {
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.transport.clone()
    };
    let Some(transport) = transport else { return Ok(Vec::new()); };
    let cards = transport.search_users(&query).await.map_err(|e| e.to_string())?;
    Ok(cards.into_iter().map(DirProfile::from).collect())
}

// ---------- @names of public groups and channels (aqua-server group_names) ----

fn live_transport(state: &State<'_, StdMutex<AppState>>) -> Result<std::sync::Arc<aqua_client_core::transport::Transport>, String> {
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    s.transport.clone().ok_or_else(|| "not connected to a server".to_string())
}

async fn group_get(state: &State<'_, StdMutex<AppState>>, path: &str, query: &[(&str, &str)]) -> Result<Option<serde_json::Value>, String> {
    let t = live_transport(state)?;
    let url = format!("{}{path}", t.server_url().trim_end_matches('/'));
    let r = t.http().get(&url).query(query).timeout(std::time::Duration::from_secs(15)).send().await.map_err(|e| e.without_url().to_string())?;
    if r.status().as_u16() == 404 { return Ok(None); }
    if !r.status().is_success() { return Err(format!("HTTP {}", r.status().as_u16())); }
    r.json().await.map(Some).map_err(|e| e.without_url().to_string())
}

/// Public groups / channels whose @name or title has `query`.
#[tauri::command]
pub async fn group_search(state: State<'_, StdMutex<AppState>>, query: String) -> Result<serde_json::Value, String> {
    Ok(group_get(&state, "/v1/groups/search", &[("q", query.as_str())]).await.unwrap_or(None).unwrap_or_else(|| serde_json::json!([])))
}

/// A public group / channel by its @name: `{username, gid, title, kind, admin}` or null.
#[tauri::command]
pub async fn group_lookup(state: State<'_, StdMutex<AppState>>, name: String) -> Result<Option<serde_json::Value>, String> {
    let n: String = name.trim().trim_start_matches('@').chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.').collect();
    if n.is_empty() { return Ok(None); }
    group_get(&state, &format!("/v1/groups/by-name/{n}"), &[]).await
}

/// The owner sets (or, with an empty name, gives up) the group's @name.
#[tauri::command]
pub async fn group_name_set(state: State<'_, StdMutex<AppState>>, gid: String, name: String, title: String, kind: String) -> Result<String, String> {
    let t = live_transport(&state)?;
    let url = format!("{}/v1/groups/name", t.server_url().trim_end_matches('/'));
    let r = t.http().post(&url).bearer_auth(t.bearer().await.map_err(|e| e.to_string())?)
        .json(&serde_json::json!({ "name": name, "gid": gid, "title": title, "kind": kind }))
        .timeout(std::time::Duration::from_secs(15)).send().await.map_err(|e| e.without_url().to_string())?;
    if !r.status().is_success() {
        let body = r.text().await.unwrap_or_default();
        return Err(if body.is_empty() { "the server refused".into() } else { body });
    }
    let v: serde_json::Value = r.json().await.unwrap_or_default();
    Ok(v["name"].as_str().unwrap_or("").to_string())
}

#[tauri::command]
pub async fn fetch_directory_profile(
    state: State<'_, StdMutex<AppState>>,
    username: String,
) -> Result<Option<DirProfile>, String> {
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.transport.clone()
    };
    let Some(transport) = transport else { return Ok(None); };
    let card = transport.get_profile(&username).await.map_err(|e| e.to_string())?;
    Ok(card.map(DirProfile::from))
}

#[tauri::command]
pub async fn publish_profile(
    state: State<'_, StdMutex<AppState>>,
    display_name: String,
    about: String,
    phone: String,
) -> Result<(), String> {
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.transport.clone().ok_or("not connected")?
    };
    transport.update_profile(&display_name, &about, &phone)
        .await
        .map_err(|e| e.to_string())
}

/// Publish the full public profile card, including the `extra` object
/// (banner colours, status line, pronouns, birthday, favourite music…).
#[tauri::command]
pub async fn publish_profile_full(
    state: State<'_, StdMutex<AppState>>,
    display_name: String,
    about: String,
    phone: String,
    extra: serde_json::Value,
) -> Result<(), String> {
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.transport.clone().ok_or("not connected")?
    };
    transport.update_profile_full(&display_name, &about, &phone, &extra)
        .await
        .map_err(|e| e.to_string())
}

// ---------- Profile images (public avatar / banner) -----------------------

fn check_media_kind(kind: &str) -> Result<(), String> {
    // avatar2…avatar5, banner2, banner3: the profile's extra photos and banners.
    if matches!(kind, "avatar" | "banner" | "music" | "avatar2" | "avatar3" | "avatar4" | "avatar5" | "banner2" | "banner3") { Ok(()) } else { Err(format!("unknown profile media kind {kind:?}")) }
}

fn image_mime_for(path: &str) -> Option<&'static str> {
    let l = path.to_ascii_lowercase();
    if l.ends_with(".png") { Some("image/png") }
    else if l.ends_with(".jpg") || l.ends_with(".jpeg") { Some("image/jpeg") }
    else if l.ends_with(".webp") { Some("image/webp") }
    else if l.ends_with(".gif") { Some("image/gif") }
    else { None }
}

fn ext_for_mime(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "audio/mpeg" => "mp3",
        "audio/ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/mp4" => "m4a",
        "audio/aac" => "aac",
        "audio/flac" => "flac",
        "audio/wav" => "wav",
        "audio/webm" => "weba",
        _ => "img",
    }
}

fn profile_cache_dir(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("profile-cache")
}

/// Cache file for `<user>`'s `<kind>` at server version `ver`. Older
/// versions of the same image are removed.
fn write_profile_cache(data_dir: &std::path::Path, user: &str, kind: &str, ver: i64, mime: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = profile_cache_dir(data_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir profile cache: {e}"))?;
    let safe: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')).collect();
    let prefix = format!("{safe}_{kind}_");
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let path = dir.join(format!("{prefix}{ver}.{}", ext_for_mime(mime)));
    std::fs::write(&path, bytes).map_err(|e| format!("write profile cache: {e}"))?;
    Ok(path)
}

#[derive(Debug, serde::Serialize)]
pub struct ProfileImageResult {
    pub ver: i64,
    /// Local cached copy (for the asset protocol).
    pub path: String,
}

async fn upload_profile_image(
    state: State<'_, StdMutex<AppState>>,
    kind: String,
    mime: String,
    bytes: Vec<u8>,
) -> Result<ProfileImageResult, String> {
    check_media_kind(&kind)?;
    let animated_avatar = kind.starts_with("avatar") && aqua_core::avatar::is_animated_avatar(&mime, &bytes);
    let limit = if kind == "music" { 10 } else if animated_avatar || matches!(mime.as_str(), "image/gif" | "video/mp4" | "video/webm") { 3 } else { 8 };
    if bytes.is_empty() || bytes.len() > limit * 1024 * 1024 {
        return Err(format!("file is empty or larger than {limit} MB"));
    }
    let (transport, data_dir) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (s.transport.clone().ok_or("not connected — connect to a server to publish your profile")?, s.data_dir.clone())
    };
    if animated_avatar && !crate::stars::my_star(state).await?
        .is_some_and(|star| aqua_core::avatar::may_set_animated_avatar(star.kind)) {
        return Err("Animated avatars require Premium level 4 or higher".into());
    }
    let ver = transport.upload_profile_media(&kind, &mime, bytes.clone()).await.map_err(|e| e.to_string())?;
    let path = write_profile_cache(&data_dir, transport.username(), &kind, ver, &mime, &bytes)?;
    Ok(ProfileImageResult { ver, path: path.display().to_string() })
}

/// Upload a picked image file as our public avatar / banner.
#[tauri::command]
pub async fn set_profile_image(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    kind: String,
    path: String,
) -> Result<ProfileImageResult, String> {
    if is_uri_pick(&path) {
        let bytes = read_picked_bytes(&app, &path)?;
        if bytes.len() > 40 * 1024 * 1024 {
            return Err("image too large (max 40 MB)".into());
        }
        let mime = infer::get(&bytes)
            .map(|k| k.mime_type())
            .filter(|m| matches!(*m, "image/png" | "image/jpeg" | "image/webp" | "image/gif"))
            .ok_or("pick a PNG, JPG, WEBP or GIF image")?;
        return upload_profile_image(state, kind, mime.to_string(), bytes).await;
    }
    let mime = image_mime_for(&path).ok_or("pick a PNG, JPG, WEBP or GIF image")?;
    let md = std::fs::metadata(&path).map_err(|e| format!("stat: {e}"))?;
    if md.len() > 8 * 1024 * 1024 {
        return Err("image too large (max 8 MB)".into());
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("read: {e}"))?;
    upload_profile_image(state, kind, mime.to_string(), bytes).await
}

/// Upload a picked file as profile media: an animated banner (GIF or a
/// short video — re-encoded silent and small with ffmpeg when available)
/// or the "favourite track" audio file.
#[tauri::command]
pub async fn set_profile_media_file(
    state: State<'_, StdMutex<AppState>>,
    kind: String,
    path: String,
) -> Result<ProfileImageResult, String> {
    check_media_kind(&kind)?;
    let lower = path.to_ascii_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("").to_string();
    let audio_mime = match ext.as_str() {
        "mp3" => Some("audio/mpeg"), "ogg" | "oga" => Some("audio/ogg"), "opus" => Some("audio/opus"),
        "m4a" => Some("audio/mp4"), "aac" => Some("audio/aac"), "flac" => Some("audio/flac"),
        "wav" => Some("audio/wav"), "weba" => Some("audio/webm"), _ => None,
    };
    if kind == "music" {
        let mime = audio_mime.ok_or("pick an audio file: mp3, ogg, opus, m4a, aac, flac or wav")?;
        // Everything but MP3 / Ogg is re-encoded to Opus: an .m4a (ALAC,
        // HE-AAC…) or a big FLAC/WAV often doesn't play for others
        // (WebKitGTK "FormatError") or is over the 10 MB limit.
        if !matches!(ext.as_str(), "mp3" | "ogg" | "oga" | "opus") {
            let out_dir = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.join("outbox") };
            std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
            let out = out_dir.join("profile-track.ogg");
            let mut cmd = tokio::process::Command::new("ffmpeg");
            cmd.args(["-v", "error", "-nostdin", "-y", "-i"]).arg(&path)
                .args(["-vn", "-map_metadata", "0", "-c:a", "libopus", "-b:a", "128k"])
                .arg(&out)
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            #[cfg(windows)]
            {
                cmd.creation_flags(0x0800_0000);
            }
            if let Ok(o) = cmd.output().await {
                if o.status.success() {
                    let bytes = tokio::fs::read(&out).await.map_err(|e| format!("read: {e}"))?;
                    return upload_profile_image(state, kind, "audio/ogg".into(), bytes).await;
                }
            }
            // No ffmpeg: upload the original.
        }
        let bytes = tokio::fs::read(&path).await.map_err(|e| format!("read: {e}"))?;
        return upload_profile_image(state, kind, mime.into(), bytes).await;
    }
    // A big GIF banner is turned into a light WebM loop (the relay keeps
    // animated banners ≤ 3 MB); small GIFs go up as they are.
    let big_gif = ext == "gif" && kind.starts_with("banner")
        && std::fs::metadata(&path).map(|m| m.len() > 2_900_000).unwrap_or(false);
    // Animated avatar from a video (or a big GIF): a square, silent,
    // looping animated WebP — an image, so every <img> that shows avatars
    // plays it (chat list, messages, profile). ≤ 6 s, 360 px, ≤ 3 MB.
    let vid = matches!(ext.as_str(), "mp4" | "webm" | "mov" | "mkv" | "m4v");
    let big_ava_gif = ext == "gif" && kind.starts_with("avatar")
        && std::fs::metadata(&path).map(|m| m.len() > 2_900_000).unwrap_or(false);
    if kind.starts_with("avatar") && (vid || big_ava_gif) {
        let out_dir = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.join("outbox") };
        std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
        let out = out_dir.join("avatar.webp");
        for (fps, side, q) in [(20, 360, 60), (15, 300, 45), (12, 240, 35)] {
            let mut cmd = tokio::process::Command::new("ffmpeg");
            cmd.args(["-v", "error", "-nostdin", "-y", "-t", "6", "-i"]).arg(&path)
                .args(["-an", "-vf", &format!("crop='min(iw,ih)':'min(iw,ih)',scale={side}:{side},fps={fps}"),
                    "-c:v", "libwebp", "-loop", "0", "-q:v", &q.to_string(), "-compression_level", "4"])
                .arg(&out)
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            #[cfg(windows)]
            {
                cmd.creation_flags(0x0800_0000);
            }
            match cmd.output().await {
                Ok(o) if o.status.success() => {
                    let bytes = tokio::fs::read(&out).await.map_err(|e| e.to_string())?;
                    if bytes.len() <= 2_900_000 { return upload_profile_image(state, kind, "image/webp".into(), bytes).await; }
                }
                Ok(_) => return Err("this video couldn't be turned into an avatar".into()),
                Err(_) => return Err("install ffmpeg so a video can become an animated avatar (or pick a GIF under 3 MB)".into()),
            }
        }
        return Err("this video is too long or too busy for an avatar — pick a shorter one".into());
    }
    if big_gif || matches!(ext.as_str(), "mp4" | "webm" | "mov" | "mkv" | "m4v") {
        if !kind.starts_with("banner") {
            return Err("videos can only be a banner".into());
        }
        // Silent, ≤ 8 s, 480 px wide, small: a banner must stay light.
        let out_dir = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.join("outbox") };
        std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
        let out = out_dir.join("banner.webm");
        let mut cmd = tokio::process::Command::new("ffmpeg");
        cmd.args(["-v", "error", "-nostdin", "-y", "-t", "8", "-i"]).arg(&path)
            .args(["-an", "-vf", "scale='min(640,iw)':-2", "-c:v", "libvpx-vp9", "-b:v", "0", "-crf", "42", "-deadline", "good", "-cpu-used", "4", "-row-mt", "1"])
            .arg(&out)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
        }
        let (mime, bytes) = match cmd.output().await {
            Ok(o) if o.status.success() => ("video/webm", tokio::fs::read(&out).await.map_err(|e| e.to_string())?),
            // No ffmpeg: upload as is if it already fits.
            _ if big_gif => return Err("this GIF is over 3 MB — install ffmpeg so it can be shrunk, or pick a smaller one".into()),
            _ => (if ext == "webm" { "video/webm" } else { "video/mp4" }, tokio::fs::read(&path).await.map_err(|e| format!("read: {e}"))?),
        };
        return upload_profile_image(state, kind, mime.into(), bytes).await;
    }
    let mime = image_mime_for(&path).ok_or("pick a PNG, JPG, WEBP, GIF or a short video")?;
    let bytes = tokio::fs::read(&path).await.map_err(|e| format!("read: {e}"))?;
    upload_profile_image(state, kind, mime.into(), bytes).await
}

/// Turn a GIF or a short video into a light, silent WebM loop for a group
/// banner: cropped to 3:1, ≤ 960 px wide, at most 8 seconds. Returns the
/// path of the encoded file (or the original when it is already small and
/// ffmpeg is missing).
#[tauri::command]
pub async fn prepare_banner_video(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    path: String,
    square: Option<bool>,
    crop_x: Option<f64>,
    crop_y: Option<f64>,
) -> Result<String, String> {
    let data_dir = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.clone() };
    let path = if is_uri_pick(&path) { materialize_picked(&app, &data_dir, &path)? } else { path };
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if !matches!(ext.as_str(), "gif" | "mp4" | "webm" | "mov" | "mkv" | "m4v") {
        return Err("pick a GIF or a short video (mp4, webm, mov)".into());
    }
    let size = std::fs::metadata(&path).map(|m| m.len()).map_err(|e| format!("{path}: {e}"))?;
    if size > 200 * 1024 * 1024 {
        return Err("this file is too big for a banner".into());
    }
    let out_dir = data_dir.join("outbox");
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let out = out_dir.join(format!("banner-{}.webm", crate::state::uuid_like()));
    let positioned = crop_x.is_some() || crop_y.is_some();
    let x = crop_x.unwrap_or(0.5);
    let y = crop_y.unwrap_or(0.5);
    if !x.is_finite() || !y.is_finite() || !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return Err("invalid banner position".into());
    }
    let custom_filter;
    let filter = if positioned && !square.unwrap_or(false) {
        custom_filter = format!("crop='trunc(min(iw,ih*3)/2)*2':'trunc(min(ih,iw/3)/2)*2':'(iw-ow)*{x}':'(ih-oh)*{y}',scale='min(960,iw)':-2");
        custom_filter.as_str()
    } else if square.unwrap_or(false) {
        "crop='min(iw,ih)':'min(iw,ih)',scale='min(360,iw)':-2,fps=18"
    } else {
        "crop='min(iw,ih*3)':'min(ih,iw/3)',scale='min(960,iw)':-2"
    };
    let mut cmd = tokio::process::Command::new("ffmpeg");
    cmd.args(["-v", "error", "-nostdin", "-y", "-t", "8", "-i"]).arg(&path)
        .args(["-an", "-vf", filter,
               "-c:v", "libvpx-vp9", "-b:v", "0", "-crf", "40", "-deadline", "good", "-cpu-used", "4", "-row-mt", "1"])
        .arg(&out)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    match cmd.output().await {
        Ok(o) if o.status.success() => {
            let n = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
            if n == 0 {
                return Err("ffmpeg produced nothing".into());
            }
            if n > 4 * 1024 * 1024 {
                let _ = std::fs::remove_file(&out);
                return Err("even shrunk this banner is over 4 MB — pick a shorter clip (3–5 s)".into());
            }
            Ok(out.to_string_lossy().into_owned())
        }
        Ok(o) => Err(format!("ffmpeg: {}", String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("failed"))),
        Err(_) if positioned => Err("Video positioning requires a working ffmpeg encoder on this device; the original was not changed".into()),
        Err(_) if size <= 4 * 1024 * 1024 => Ok(path),
        Err(_) => Err("install ffmpeg so the banner can be shrunk, or pick a file under 4 MB".into()),
    }
}

/// Upload already-encoded image bytes (e.g. a cropped avatar from the editor).
#[tauri::command]
pub async fn set_profile_image_bytes(
    state: State<'_, StdMutex<AppState>>,
    kind: String,
    mime: String,
    bytes: Vec<u8>,
) -> Result<ProfileImageResult, String> {
    if image_mime_for(&format!("x.{}", ext_for_mime(&mime))).is_none() {
        return Err(format!("unsupported image type {mime}"));
    }
    upload_profile_image(state, kind, mime, bytes).await
}

#[tauri::command]
pub async fn clear_profile_image(
    state: State<'_, StdMutex<AppState>>,
    kind: String,
) -> Result<(), String> {
    check_media_kind(&kind)?;
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.transport.clone().ok_or("not connected")?
    };
    transport.clear_profile_media(&kind).await.map_err(|e| e.to_string())
}

/// Device-local switches: keep deleted messages / edit history, blocked people.
#[tauri::command]
pub fn set_local_prefs(
    state: State<'_, StdMutex<AppState>>,
    keep_deleted: bool,
    keep_edits: bool,
    blocked: Vec<String>,
) -> Result<(), String> {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    s.prefs.keep_deleted = keep_deleted;
    s.prefs.keep_edits = keep_edits;
    s.prefs.blocked = blocked.into_iter().collect();
    Ok(())
}

/// Delete a message in a group as an admin (someone else's message).
#[tauri::command]
pub fn delete_group_message_of(
    state: State<'_, StdMutex<AppState>>,
    gid: String,
    author: String,
    text: String,
) -> Result<(), String> {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    apply_delete(&mut s, &gid, &author, &text);
    Ok(())
}

/// Profile-photo privacy: who may download our avatar / banner.
#[tauri::command]
pub async fn set_photo_privacy(
    state: State<'_, StdMutex<AppState>>,
    everybody: bool,
    allow: Vec<String>,
    deny: Vec<String>,
) -> Result<(), String> {
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.transport.clone().ok_or("not connected")?
    };
    transport.set_media_acl(everybody, &allow, &deny).await.map_err(|e| e.to_string())
}

/// Local path of `username`'s avatar / banner at version `ver`, downloading
/// it from the server into the profile cache the first time. `None` when
/// the user has no such image (or we're offline and it isn't cached).
#[tauri::command]
pub async fn profile_media_path(
    state: State<'_, StdMutex<AppState>>,
    username: String,
    kind: String,
    ver: i64,
) -> Result<Option<String>, String> {
    check_media_kind(&kind)?;
    if ver <= 0 {
        return Ok(None);
    }
    let (transport, data_dir) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (s.transport.clone(), s.data_dir.clone())
    };
    let dir = profile_cache_dir(&data_dir);
    let safe: String = username.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')).collect();
    let prefix = format!("{safe}_{kind}_{ver}.");
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with(&prefix) {
                return Ok(Some(e.path().display().to_string()));
            }
        }
    }
    let Some(transport) = transport else { return Ok(None) };
    match transport.fetch_profile_media(&username, &kind, ver).await.map_err(|e| e.to_string())? {
        Some((mime, bytes)) => {
            let path = write_profile_cache(&data_dir, &username, &kind, ver, &mime, &bytes)?;
            Ok(Some(path.display().to_string()))
        }
        None => Ok(None),
    }
}

// ---------- Media library: add / remove ------------------------------------

/// Copy files into the sticker / emoji / GIF library (drag-and-drop onto the
/// picker, "Add to my GIFs" on a received message, …). Returns how many
/// files were added.
#[tauri::command]
pub async fn add_media_files(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    target: String,
    pack: Option<String>,
    paths: Vec<String>,
) -> Result<usize, String> {
    let data_dir = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.data_dir.clone()
    };
    tauri::async_runtime::spawn_blocking(move || {
        let paths = paths.iter().map(|p| materialize_picked(&app, &data_dir, p)).collect::<Result<Vec<_>, _>>()?;
        media::add_files(&data_dir, &target, pack.as_deref(), &paths)
    }).await.map_err(|e| e.to_string())?
}

/// Delete one item from the library (only inside the stickers / gifs dirs).
#[tauri::command]
pub fn delete_media_item(
    state: State<'_, StdMutex<AppState>>,
    path: String,
) -> Result<(), String> {
    let data_dir = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.data_dir.clone()
    };
    let p = PathBuf::from(&path);
    let inside = media::path_is_within(&crate::accounts::shared_root(&data_dir).join("stickers"), &p) || media::path_is_within(&crate::accounts::shared_root(&data_dir).join("gifs"), &p);
    if !inside {
        return Err("not a library item".into());
    }
    std::fs::remove_file(&p).map_err(|e| format!("delete: {e}"))
}

// ---------- Activity (Discord-style rich presence) -------------------------

/// Whether the background detector runs. Toggled from Settings.
pub static ACTIVITY_ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

#[tauri::command]
pub fn set_activity_detection(enabled: bool) {
    ACTIVITY_ENABLED.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

/// What the user is doing right now (empty off Windows or when idle).
#[tauri::command]
pub async fn current_activity() -> Result<Vec<crate::activity::Activity>, String> {
    Ok(crate::activity::detect().await)
}

/// Background loop: re-detect every 15 s and emit `aqua://activity` when
/// the result changes.
pub fn spawn_activity_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last: Option<Vec<crate::activity::Activity>> = None;
        loop {
            if ACTIVITY_ENABLED.load(std::sync::atomic::Ordering::Relaxed) {
                let now = crate::activity::detect().await;
                if last.as_ref() != Some(&now) {
                    let _ = app.emit("aqua://activity", &now);
                    last = Some(now);
                }
            } else if last.as_ref().is_some_and(|l| !l.is_empty()) {
                let _ = app.emit("aqua://activity", Vec::<crate::activity::Activity>::new());
                last = Some(Vec::new());
            }
            tokio::time::sleep(std::time::Duration::from_secs(8)).await;
        }
    });
}

// ---------- Bots ----------------------------------------------------------

/// Start a plaintext chat with a bot (no X3DH). Creates a local bot
/// chat (has_lock=false) and sends the first message via the relay.
#[tauri::command]
pub async fn start_bot_chat(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    bot_username: String,
    first_message: String,
) -> Result<ChatSummary, String> {
    let bot = bot_username.trim().to_lowercase();
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.transport.clone().ok_or("not connected")?
    };
    let summary = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (letter, gradient) = gradient_for(&bot);
        let mut summary = summary_for(&bot, &first_message, true, false);
        summary.letter = letter;
        summary.gradient = gradient;
        summary.has_lock = false; // bots are NOT end-to-end encrypted
        summary.online = true;
        let book = ChatBook {
            summary: summary.clone(),
            messages: vec![text_msg_from_me(&first_message)],
        };
        s.chats.insert(bot.clone(), book);
        s.chat_order.retain(|id| id != &bot);
        s.chat_order.insert(0, bot.clone());
        summary
    };
    transport.send_plaintext(&bot, &first_message).map_err(|e| format!("send: {e}"))?;
    let _ = app.emit("aqua://chats_updated", ());
    Ok(summary)
}

#[derive(Debug, serde::Serialize)]
pub struct BotInfo {
    pub username: String,
    /// Empty when this device never saw it (made elsewhere): reset to get one.
    pub token: String,
    pub display_name: String,
    /// Last 4 characters of the token, from the relay.
    pub hint: String,
}

/// Bot tokens live in the encrypted vault (and so in backups): the relay
/// stores only their hashes and can't show them again.
fn bot_token_key(username: &str) -> String { format!("bot_token:{username}") }

/// Native bot operation lease: account, vault directory, account/lock epoch
/// and transport must still match after async network operations.
#[derive(serde::Deserialize)]
pub struct BotExpectedAccount {
    username: String,
    data_dir: String,
    server_url: String,
}
struct BotScope {
    transport: Arc<Transport>,
    username: Option<String>,
    directory: PathBuf,
    epoch: u64,
    lock_epoch: u64,
    requires_registered: bool,
}
impl BotScope {
    fn acquire(s: &AppState, expected: Option<&BotExpectedAccount>) -> Result<Self, String> {
        let transport = s.transport.as_ref().filter(|t| t.is_alive()).ok_or("not connected")?.clone();
        let username = s.username.clone();
        let requires_registered = expected.is_some();
        if (requires_registered && (!s.registered || username.as_deref().unwrap_or("").is_empty())) || s.media_download_suspended || crate::applock::is_locked() {
            return Err("account unavailable".into());
        }
        if let Some(e) = expected {
            if username.as_deref() != Some(e.username.as_str()) || s.data_dir != PathBuf::from(&e.data_dir)
                || transport.server_url().trim_end_matches('/') != e.server_url.trim_end_matches('/') {
                return Err("account changed".into());
            }
        }
        Ok(Self { transport, username, directory: s.data_dir.clone(), epoch: s.media_download_epoch, lock_epoch: crate::applock::call_generation(), requires_registered })
    }
    fn validate(&self, s: &AppState) -> Result<(), String> {
        if (self.requires_registered && !s.registered) || s.media_download_suspended || crate::applock::is_locked()
            || s.username != self.username || s.data_dir != self.directory
            || s.media_download_epoch != self.epoch || crate::applock::call_generation() != self.lock_epoch
            || !s.transport.as_ref().is_some_and(|t| t.is_alive() && Arc::ptr_eq(t, &self.transport)) {
            return Err("account changed".into());
        }
        Ok(())
    }
}
fn bot_name_ok(name: &str) -> bool {
    (3..=32).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}
fn bot_vault_token(s: &AppState, username: &str, hint: &str) -> Option<String> {
    s.vault.get_record(&bot_token_key(username)).ok().flatten()
        .and_then(|b| String::from_utf8(b).ok())
        .filter(|t| t.starts_with("aqbot_") && (hint.is_empty() || t.ends_with(hint)))
}
#[derive(serde::Serialize)]
pub struct BotSummary {
    username: String,
    display_name: String,
    hint: String,
    token_available: bool,
}
/// List owns only: never returns a raw token into the system-chat list.
#[tauri::command]
pub async fn bot_manager_list(state: State<'_, StdMutex<AppState>>, account: BotExpectedAccount) -> Result<Vec<BotSummary>, String> {
    let scope = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); BotScope::acquire(&s, Some(&account))? };
    let rows = scope.transport.list_bots().await.map_err(|_| "could not load owned bots")?;
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    scope.validate(&s)?;
    Ok(rows.into_iter().filter(|(u,_,_,_)| bot_name_ok(u)).map(|(username,token,display_name,hint)| {
        let token_available = !token.is_empty() || bot_vault_token(&s,&username,&hint).is_some();
        BotSummary {username,display_name,hint,token_available}
    }).collect())
}
/// User explicitly creates or resets a token. Never call legacy register.
#[tauri::command]
pub async fn bot_manager_register(state: State<'_, StdMutex<AppState>>, account: BotExpectedAccount, username: String, display_name: String, operation: String) -> Result<BotInfo, String> {
    let username = username.trim().to_lowercase();
    if !bot_name_ok(&username) || !matches!(operation.as_str(),"create"|"rotate") { return Err("invalid bot name or operation".into()); }
    let scope = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); BotScope::acquire(&s, Some(&account))? };
    let display_name: String = display_name.trim().chars().take(64).collect();
    let (returned,token) = scope.transport.register_bot_strict(&username,&display_name,&operation).await.map_err(|e| -> String {
        match e {
            aqua_client_core::transport::TransportError::Server { status: 404|405, body } if body.trim() != "bot not found" => "bot manager needs a relay update".into(),
            aqua_client_core::transport::TransportError::Server { status: 409, .. } => "username unavailable".into(),
            aqua_client_core::transport::TransportError::Server { status: 404, .. } => "bot not found".into(),
            _ => "bot operation failed".into(),
        }
    })?;
    if returned != username || token.len()!=54 || !token.starts_with("aqbot_") || !token[6..].bytes().all(|b| b.is_ascii_hexdigit()) { return Err("invalid token response".into()); }
    let hint = token[token.len()-4..].to_string();
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    scope.validate(&s)?;
    s.vault.put_record(&bot_token_key(&username),token.as_bytes()).map_err(|_| "bot updated but token could not be saved; reset it again")?;
    Ok(BotInfo { username, token, display_name, hint })
}
/// Explicit reveal: prove membership in the current owner list and confirm
/// that the actual token still authenticates this very bot, not just a hint.
#[tauri::command]
pub async fn bot_manager_token(state: State<'_, StdMutex<AppState>>, account: BotExpectedAccount, username: String) -> Result<Option<String>, String> {
    let username = username.trim().to_lowercase();
    if !bot_name_ok(&username) { return Err("invalid bot name".into()); }
    let scope = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); BotScope::acquire(&s, Some(&account))? };
    let rows = scope.transport.list_bots().await.map_err(|_| "could not load owned bots")?;
    let (_, legacy, _, hint) = rows.into_iter().find(|r| r.0 == username).ok_or("bot not found")?;
    let token = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); scope.validate(&s)?;
        if legacy.starts_with("aqbot_") { Some(legacy) } else { bot_vault_token(&s,&username,&hint) } };
    let Some(token) = token else { return Ok(None); };
    let url = format!("{}/v1/bot/me",scope.transport.server_url().trim_end_matches('/'));
    let r = scope.transport.http().get(url).header("Authorization",format!("Bot {token}")).send().await.map_err(|_| "could not verify token")?;
    if !r.status().is_success() { return Ok(None); }
    let v:serde_json::Value = r.json().await.map_err(|_| "could not verify token")?;
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    scope.validate(&s)?;
    if v.get("username").and_then(|v|v.as_str()) != Some(username.as_str()) { return Ok(None); }
    Ok(Some(token))
}
#[tauri::command]
pub async fn bot_manager_delete(state: State<'_, StdMutex<AppState>>, account: BotExpectedAccount, username: String) -> Result<(), String> {
    let username = username.trim().to_lowercase();
    if !bot_name_ok(&username) { return Err("invalid bot name".into()); }
    let scope = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); BotScope::acquire(&s, Some(&account))? };
    scope.transport.delete_bot(&username).await.map_err(|_| "bot deletion failed")?;
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); scope.validate(&s)?;
    let _ = s.vault.delete_record(&bot_token_key(&username));
    Ok(())
}

/// Register a bot owned by this identity; returns {username, token}.
#[tauri::command]
pub async fn create_bot(
    state: State<'_, StdMutex<AppState>>,
    username: String,
    display_name: String,
) -> Result<BotInfo, String> {
    let scope = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); BotScope::acquire(&s,None)? };
    let display_name = display_name.trim().to_string();
    let (username, token) = scope.transport.register_bot(&username, &display_name)
        .await.map_err(|e| e.to_string())?;
    {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        scope.validate(&s)?;
        let _ = s.vault.put_record(&bot_token_key(&username), token.as_bytes());
    }
    let hint = token.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    Ok(BotInfo { username, token, display_name, hint })
}

/// List bots owned by this identity (with tokens).
#[tauri::command]
pub async fn list_bots(state: State<'_, StdMutex<AppState>>) -> Result<Vec<BotInfo>, String> {
    let scope = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); BotScope::acquire(&s,None)? };
    let rows = scope.transport.list_bots().await.map_err(|e| e.to_string())?;
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    scope.validate(&s)?;
    Ok(rows
        .into_iter()
        .map(|(username, token, display_name, hint)| {
            let token = if !token.is_empty() {
                token // an old relay that still returns it
            } else {
                s.vault.get_record(&bot_token_key(&username)).ok().flatten()
                    .map(|b| String::from_utf8_lossy(&b).to_string())
                    .filter(|t| hint.is_empty() || t.ends_with(&hint))
                    .unwrap_or_default()
            };
            BotInfo { username, token, display_name, hint }
        })
        .collect())
}

/// Delete one of my bots on the relay.
#[tauri::command]
pub async fn delete_bot(state: State<'_, StdMutex<AppState>>, username: String) -> Result<(), String> {
    let scope = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); BotScope::acquire(&s,None)? };
    scope.transport.delete_bot(&username).await.map_err(|e| e.to_string())?;
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    scope.validate(&s)?;
    let _ = s.vault.delete_record(&bot_token_key(&username.trim().to_lowercase()));
    Ok(())
}

/// My share of the relay (aqua-server quota.rs): level, limits, use.
/// `null` from a relay without quotas.
#[tauri::command]
pub async fn server_quota(state: State<'_, StdMutex<AppState>>) -> Result<serde_json::Value, String> {
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.transport.clone().ok_or("not connected")?
    };
    Ok(transport.me_quota().await.map_err(|e| e.to_string())?.unwrap_or(serde_json::Value::Null))
}

/// Bot constructor (aqua-server botmaker.rs): read, save or drop the spec
/// of one of my bots — what the relay answers for it, no code. Signed with
/// the bot's own token (from the vault). `op`: "get" | "put" | "delete".
#[tauri::command]
pub async fn bot_spec(
    state: State<'_, StdMutex<AppState>>,
    username: String,
    op: String,
    spec: Option<serde_json::Value>,
    account: Option<BotExpectedAccount>,
) -> Result<serde_json::Value, String> {
    let username = username.trim().to_lowercase();
    if !bot_name_ok(&username) { return Err("invalid bot name".into()); }
    let scope = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); BotScope::acquire(&s,account.as_ref())? };
    let transport = &scope.transport;
    let rows = transport.list_bots().await.map_err(|_| "could not load owned bots")?;
    let (_,_,_,hint) = rows.into_iter().find(|r| r.0 == username).ok_or("bot not found")?;
    let token = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); scope.validate(&s)?; bot_vault_token(&s,&username,&hint) };
    let base = transport.server_url().trim_end_matches('/');
    let request = |url: String| -> Result<reqwest::RequestBuilder, String> {
        match op.as_str() {
            "get" => Ok(transport.http().get(url)),
            "put" => Ok(transport.http().put(url).json(spec.as_ref().ok_or("no spec")?)),
            "delete" => Ok(transport.http().delete(url)),
            _ => Err("bad op".into()),
        }
    };
    let mut r = request(format!("{base}/v1/botmaker/owned/{username}"))?
        .bearer_auth(transport.bearer().await.map_err(|e| e.to_string())?)
        .send().await.map_err(|e| e.to_string())?;
    if r.status().as_u16() == 404 {
        if let Some(token) = token {
            { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); scope.validate(&s)?; }
            r = request(format!("{base}/v1/botmaker/spec"))?
                .header("Authorization", format!("Bot {token}"))
                .send().await.map_err(|e| e.to_string())?;
        }
    }
    let status = r.status();
    let body = r.text().await.unwrap_or_default();
    { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); scope.validate(&s)?; }
    if status.as_u16() == 404 {
        return Err("this server doesn't have the bot constructor yet — it needs an update".into());
    }
    if !status.is_success() {
        return Err(if body.trim().is_empty() { format!("HTTP {status}") } else { body });
    }
    Ok(serde_json::from_str(&body).unwrap_or(serde_json::Value::Null))
}

// ---------- File transfer -------------------------------------------------

#[derive(Debug, serde::Serialize)]
pub struct AttachResult {
    pub message_id: String,
    pub cid: String,
    pub size: u64,
}

#[tauri::command]
pub async fn attach_file(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    file_path: String,
    caption: Option<String>,
) -> Result<AttachResult, String> {
    attach_file_fwd(state, app, peer_id, file_path, None, None, None, caption, None).await
}

/// Send a file the way the user chose in the send dialog:
/// - `"file"`: as a document (original bytes, no inline preview anywhere)
/// - `"media"`: as photo / video (inline)
/// - `"compressed"`: a video re-encoded with ffmpeg to ≤ 720p H.264/AAC
///   (much smaller; fails with a clear error when ffmpeg is missing).
#[tauri::command]
pub async fn attach_file_as(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    file_path: String,
    mode: String,
    caption: Option<String>,
) -> Result<AttachResult, String> {
    match mode.as_str() {
        "file" => attach_file_fwd(state, app, peer_id, file_path, Some("document".into()), None, None, caption, None).await,
        // View once (Telegram): opened one time, no saving or forwarding,
        // then gone from the device (`once_burn`).
        "once" => attach_file_fwd(state, app, peer_id, file_path, Some("once".into()), None, None, caption, None).await,
        "compressed" => {
            let out_dir = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.join("outbox") };
            std::fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir outbox: {e}"))?;
            let stem = PathBuf::from(&file_path).file_stem().and_then(|s| s.to_str()).unwrap_or("video").to_string();
            let out = out_dir.join(format!("{}.mp4", stem.replace(['/', '\\', ':'], "_")));
            let mut cmd = tokio::process::Command::new("ffmpeg");
            cmd.args(["-v", "error", "-nostdin", "-y", "-i"]).arg(&file_path)
                .args(["-vf", "scale='min(1280,iw)':'min(720,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2",
                       "-c:v", "libx264", "-preset", "veryfast", "-crf", "27", "-pix_fmt", "yuv420p",
                       "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart"])
                .arg(&out)
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            #[cfg(windows)]
            {
                cmd.creation_flags(0x0800_0000);
            }
            let res = cmd.output().await.map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound { "ffmpeg is not installed — sent nothing".to_string() } else { format!("ffmpeg: {e}") }
            })?;
            if !res.status.success() {
                return Err(format!("ffmpeg failed: {}", String::from_utf8_lossy(&res.stderr).lines().last().unwrap_or("")));
            }
            attach_file_fwd(state, app, peer_id, out.display().to_string(), None, Some("video/mp4".into()), None, caption, None).await
        }
        // Live photos (Telegram Tips, 1.2.0-4): a short video shown like a
        // photo — once, looped, or forward-and-back. An Android Motion Photo
        // (a JPEG with the clip inside) sends its clip.
        "live" | "live-loop" | "live-bounce" => {
            let path = if is_motion_photo_path(&file_path) {
                let out_dir = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.join("outbox") };
                std::fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir outbox: {e}"))?;
                let bytes = read_picked_bytes(&app, &file_path)?;
                let clip = motion_photo_clip(&bytes).ok_or("this photo has no motion clip inside")?;
                let stem = PathBuf::from(&file_path).file_stem().and_then(|s| s.to_str()).unwrap_or("live").replace(['/', '\\', ':'], "_");
                let out = out_dir.join(format!("{stem}.mp4"));
                std::fs::write(&out, clip).map_err(|e| e.to_string())?;
                out.display().to_string()
            } else {
                file_path
            };
            attach_file_fwd(state, app, peer_id, path, Some(mode.clone()), Some("video/mp4".into()), None, caption, None).await
        }
        _ => attach_file_fwd(state, app, peer_id, file_path, None, None, None, caption, None).await,
    }
}

fn is_motion_photo_path(p: &str) -> bool {
    let l = p.to_lowercase();
    l.ends_with(".jpg") || l.ends_with(".jpeg") || l.ends_with(".heic")
}

/// The MP4 clip of an Android Motion Photo / Samsung Motion Photo: a JPEG
/// with an MP4 file appended after it. Found by the MP4's `ftyp` box after
/// the JPEG's end (the clip runs to the end of the file).
pub(crate) fn motion_photo_clip(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() < 32 {
        return None;
    }
    let mut i = 4usize;
    while i + 8 <= bytes.len() {
        if &bytes[i..i + 4] == b"ftyp" {
            let start = i - 4;
            let size = u32::from_be_bytes([bytes[start], bytes[start + 1], bytes[start + 2], bytes[start + 3]]) as usize;
            // A real box: 16..=256 bytes, followed by another box header.
            if (16..=256).contains(&size) && start + size + 8 <= bytes.len() && bytes[start + size + 4..start + size + 8].iter().all(|b| b.is_ascii_alphanumeric()) {
                return Some(&bytes[start..]);
            }
        }
        i += 1;
    }
    None
}

/// Does this picked photo carry a motion clip (so it can go as a live photo)?
#[tauri::command]
pub fn has_motion_clip(app: AppHandle, path: String) -> bool {
    if !is_motion_photo_path(&path) {
        return false;
    }
    read_picked_bytes(&app, &path).map(|b| motion_photo_clip(&b).is_some()).unwrap_or(false)
}

/// Bind an async edited-media send to its originating account, transport and
/// lock generation. The epoch changes even when the user switches away and back.
#[derive(Clone)]
pub(crate) struct EditedMediaScope {
    username: Option<String>,
    directory: PathBuf,
    epoch: u64,
    lock_epoch: u64,
    transport: Option<Arc<Transport>>,
}
impl EditedMediaScope {
    fn acquire(s: &AppState) -> Result<Self, String> {
        if !s.registered || s.media_download_suspended || crate::applock::is_locked() {
            return Err("edited video account unavailable".into());
        }
        Ok(Self {
            username: s.username.clone(), directory: s.data_dir.clone(),
            epoch: s.media_download_epoch, lock_epoch: crate::applock::call_generation(),
            transport: s.transport.clone(),
        })
    }
    fn validate(&self, s: &AppState) -> Result<(), String> {
        let same_transport = match (&s.transport, &self.transport) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !s.registered || s.media_download_suspended || crate::applock::is_locked()
            || s.username != self.username || s.data_dir != self.directory
            || s.media_download_epoch != self.epoch
            || crate::applock::call_generation() != self.lock_epoch || !same_transport {
            return Err("edited video account changed".into());
        }
        Ok(())
    }
}
pub(crate) fn validate_edited_scope(scope: Option<&EditedMediaScope>, s: &AppState) -> Result<(), String> {
    if let Some(scope) = scope { scope.validate(s)?; }
    Ok(())
}

/// Export the selected part of a local video, then send it through the
/// regular encrypted attachment pipeline. Keep the result for the sender's preview.
#[tauri::command]
pub async fn send_edited_video(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    file_path: String,
    start_ms: u64,
    end_ms: Option<u64>,
    mute: bool,
    rotation: u16,
    caption: Option<String>,
) -> Result<AttachResult, String> {
    const MAX_MS: u64 = 24 * 60 * 60 * 1000;
    if start_ms >= MAX_MS || end_ms.is_some_and(|end| end <= start_ms || end > MAX_MS)
        || !matches!(rotation, 0 | 90 | 180 | 270)
    {
        return Err("invalid video edit".into());
    }

    let scope = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); EditedMediaScope::acquire(&s)? };
    let data_dir = scope.directory.clone();
    let source = materialize_picked(&app, &data_dir, &file_path)?;
    let source_path = PathBuf::from(&source);
    if !mime_from_extension(&source_path).is_some_and(|mime| mime.starts_with("video/")) {
        return Err("pick a video file".into());
    }
    let spool = data_dir.join("outbox");
    tokio::fs::create_dir_all(&spool).await.map_err(|e| e.to_string())?;
    let dir = tempfile::tempdir_in(spool).map_err(|e| e.to_string())?;
    let name = source_path.file_stem().and_then(|name| name.to_str()).unwrap_or("video");
    let output = dir.path().join(format!("{}-edited.mp4", sanitize_name(name)));
    let destination = output.display().to_string();

    #[cfg(target_os = "android")]
    crate::gallery::android::files("trimVideo", serde_json::json!({
        "source": source, "destination": &destination,
        "startUs": start_ms * 1000, "endUs": end_ms.map(|ms| ms * 1000),
        "mute": mute, "rotation": rotation,
    })).await?;

    #[cfg(not(target_os = "android"))]
    {
        let mut ffmpeg = tokio::process::Command::new("ffmpeg");
        ffmpeg.args(["-v", "error", "-nostdin", "-y", "-ss", &format!("{:.3}", start_ms as f64 / 1000.0), "-i", &source])
            .args(["-map", "0:v:0"]);
        if let Some(end) = end_ms {
            ffmpeg.args(["-t", &format!("{:.3}", (end - start_ms) as f64 / 1000.0)]);
        }
        if mute { ffmpeg.arg("-an"); } else { ffmpeg.args(["-map", "0:a:0?", "-c:a", "aac"]); }
        let rotate = match rotation {
            90 => "transpose=clock,",
            180 => "hflip,vflip,",
            270 => "transpose=cclock,",
            _ => "",
        };
        ffmpeg.args(["-vf", &format!("{rotate}pad=ceil(iw/2)*2:ceil(ih/2)*2"), "-c:v", "libx264", "-pix_fmt", "yuv420p",
            "-preset", "veryfast", "-movflags", "+faststart"])
            .arg(&output).kill_on_drop(true);
        let result = ffmpeg.output().await.map_err(|e| format!("video export (ffmpeg): {e}"))?;
        if !result.status.success() {
            return Err(format!("video export: {}", String::from_utf8_lossy(&result.stderr).lines().last().unwrap_or("failed")));
        }
    }

    let category = mute.then(|| "gif".to_owned());
    // Abort before handing the exported bytes to a different account.
    { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); scope.validate(&s)?; }
    let result = attach_file_fwd_with_progress(state, app, peer_id, destination, category, Some("video/mp4".into()),
        None, caption, None, None, None, Arc::new(std::sync::atomic::AtomicBool::new(false)), Some(&scope)).await;
    if result.is_ok() { let _ = dir.keep(); }
    result
}

/// Send bytes made in the UI (a compressed photo) as a file named `name`.
#[tauri::command]
pub async fn attach_bytes(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    name: String,
    mime: String,
    bytes: Vec<u8>,
    caption: Option<String>,
    view_seconds: Option<u8>,
) -> Result<AttachResult, String> {
    let out_dir = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.join("outbox") };
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir outbox: {e}"))?;
    let once = view_seconds.is_some();
    if view_seconds.is_some_and(|seconds| seconds > 60) {
        return Err("photo timer must be between 1 and 60 seconds".into());
    }
    if once && (!matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp")
        || peer_id == crate::state::SAVED_MESSAGES_ID)
    {
        return Err("View once requires a photo sent to a chat".into());
    }
    // Ordinary previews need a visible directory for the WebKit asset scope.
    let directory = tempfile::Builder::new().prefix(if once { ".tmp" } else { "media-" }).tempdir_in(&out_dir).map_err(|e| format!("prepare outbox: {e}"))?;
    let out = directory.path().join(sanitize_name(&name));
    tokio::fs::write(&out, &bytes).await.map_err(|e| format!("write: {e}"))?;
    let path = out.display().to_string();
    let category = once.then(|| "once".into());
    let result = attach_file_fwd(state, app, peer_id, path, category, Some(mime), None, caption, view_seconds.filter(|seconds| *seconds > 0)).await;
    // Regular outgoing attachments use this as their local preview source.
    if result.is_ok() && !once {
        let _ = directory.keep();
    }
    result
}

#[tauri::command]
pub async fn send_sticker(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    file_path: String,
) -> Result<AttachResult, String> {
    // Only allow sources from inside the local stickers dir.
    {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let allowed = crate::accounts::shared_root(&s.data_dir).join("stickers");
        if !media::path_is_within(&allowed, &PathBuf::from(&file_path)) {
            return Err(format!(
                "sticker path must be under {}",
                allowed.display()
            ));
        }
    }
    attach_file_impl(state, app, peer_id, file_path, Some("sticker".into()), None).await
}

/// Receive raw audio bytes from the frontend (recorded via MediaRecorder),
/// write them to `<data_dir>/voice/<name>`, then push through the same
/// attach pipeline as a sticker, marked `category = "voice"` so the
/// receiver renders an audio bubble labelled "Voice message".
#[tauri::command]
pub async fn send_voice_message(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    name: String,
    mime: String,
    bytes: Vec<u8>,
) -> Result<AttachResult, String> {
    let voice_dir = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.data_dir.join("voice")
    };
    std::fs::create_dir_all(&voice_dir).map_err(|e| format!("mkdir voice: {e}"))?;
    // Sanitise the filename a bit — strip any path separators so we
    // can't be tricked into writing outside voice_dir.
    let safe_name = name.replace(['/', '\\', ':'], "_");
    let out_path = voice_dir.join(&safe_name);
    std::fs::write(&out_path, &bytes).map_err(|e| format!("write voice: {e}"))?;
    attach_file_impl(
        state,
        app,
        peer_id,
        out_path.display().to_string(),
        Some("voice".into()),
        Some(mime),
    ).await
}

/// Save a user-created sticker PNG into the local stickers library at
/// `<data_dir>/stickers/<pack>/<name>.png`. `pack` and `name` are
/// sanitised; the pack folder is created if missing. Returns the full
/// path that was written, so the frontend can refresh the picker.
#[tauri::command]
pub fn save_sticker(
    state: State<'_, StdMutex<AppState>>,
    pack: String,
    name: String,
    bytes: Vec<u8>,
) -> Result<String, String> {
    if bytes.is_empty() { return Err("empty sticker payload".into()); }
    if bytes.len() > 4 * 1024 * 1024 { return Err("sticker too large (max 4 MB)".into()); }
    let safe = |s: &str| s.chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect::<String>()
        .trim()
        .trim_matches('.')
        .to_string();
    let pack_safe = safe(&pack);
    let name_safe = safe(&name);
    if pack_safe.is_empty() { return Err("pack name required".into()); }
    if name_safe.is_empty() { return Err("sticker name required".into()); }
    let data_dir = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.data_dir.clone()
    };
    let pack_dir = crate::accounts::shared_root(&data_dir).join("stickers").join(&pack_safe);
    if crate::media::is_telegram_pack(&pack_dir) {
        return Err("packs from Telegram can't be changed — pick one of yours".into());
    }
    std::fs::create_dir_all(&pack_dir).map_err(|e| format!("mkdir pack: {e}"))?;
    let lower = name_safe.to_ascii_lowercase();
    let final_name = if lower.ends_with(".png") || lower.ends_with(".webp") {
        name_safe
    } else {
        format!("{name_safe}.png")
    };
    // Never overwrite: "😀_sticker.png" → "😀_sticker-2.png".
    let mut path = pack_dir.join(&final_name);
    let (stem, ext) = final_name.rsplit_once('.').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((final_name.clone(), "png".into()));
    let mut n = 2;
    while path.exists() {
        path = pack_dir.join(format!("{stem}-{n}.{ext}"));
        n += 1;
    }
    std::fs::write(&path, &bytes).map_err(|e| format!("write sticker: {e}"))?;
    if let Some(f) = path.file_name().and_then(|n| n.to_str()) {
        crate::stickers::note_added(&pack_dir, f);
    }
    Ok(path.display().to_string())
}

fn own_pack_dir(state: &State<'_, StdMutex<AppState>>, title: &str) -> Result<PathBuf, String> {
    let data_dir = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.clone();
    let root = crate::accounts::shared_root(&data_dir).join("stickers");
    let t = title.trim();
    if t.is_empty() || t.contains(['/', '\\']) || t.starts_with('.') {
        return Err("bad pack name".into());
    }
    let dir = root.join(t);
    if !dir.is_dir() || !media::path_is_within(&root, &dir) {
        return Err("no such pack".into());
    }
    Ok(dir)
}

/// Delete a whole sticker pack folder from the local library.
#[tauri::command]
pub fn delete_sticker_pack(state: State<'_, StdMutex<AppState>>, title: String) -> Result<(), String> {
    let dir = own_pack_dir(&state, &title)?;
    std::fs::remove_dir_all(&dir).map_err(|e| format!("delete pack: {e}"))
}

/// Delete a saved GIF (a file in the device's `gifs/` folder, by name).
#[tauri::command]
pub fn delete_gif(state: State<'_, StdMutex<AppState>>, name: String) -> Result<(), String> {
    let data_dir = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.clone();
    let root = crate::accounts::shared_root(&data_dir).join("gifs");
    let n = name.trim();
    if n.is_empty() || n.contains(['/', '\\']) || n.starts_with('.') {
        return Err("bad name".into());
    }
    let path = root.join(n);
    if !path.is_file() || !media::path_is_within(&root, &path) {
        return Err("no such GIF".into());
    }
    std::fs::remove_file(&path).map_err(|e| format!("delete GIF: {e}"))
}

/// Rename a sticker pack (its folder).
#[tauri::command]
pub fn rename_sticker_pack(state: State<'_, StdMutex<AppState>>, title: String, new_title: String) -> Result<(), String> {
    let dir = own_pack_dir(&state, &title)?;
    if crate::media::is_telegram_pack(&dir) {
        return Err("packs from Telegram can't be renamed".into());
    }
    let n = new_title.trim();
    if n.is_empty() || n.len() > 64 || n.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) || n.starts_with('.') {
        return Err("bad pack name".into());
    }
    let dest = dir.parent().ok_or("bad pack")?.join(n);
    if dest.exists() {
        return Err("a pack with this name already exists".into());
    }
    std::fs::rename(&dir, &dest).map_err(|e| format!("rename pack: {e}"))
}

/// Import a Telegram sticker pack into the local stickers library.
///
/// Ported from the old PipoHuy messenger. `pack_ref` can be a
/// `t.me/addstickers/<name>` link, a bare `@name`, or the short name;
/// `bot_token` is any Telegram bot token (from @BotFather). The pack is
/// fetched straight from the Telegram Bot API and written as a folder of
/// image files under `<data_dir>/stickers/<title>/` — nothing touches our
/// own relay. Returns a report the UI can show (counts, folder).
#[tauri::command]
pub async fn import_telegram_stickers(
    state: State<'_, StdMutex<AppState>>,
    bot_token: String,
    pack_ref: String,
) -> Result<aqua_client_core::ImportReport, String> {
    let stickers_root = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::accounts::shared_root(&s.data_dir).join("stickers")
    };
    std::fs::create_dir_all(&stickers_root).map_err(|e| format!("mkdir stickers: {e}"))?;
    aqua_client_core::import_telegram_pack(&bot_token, &pack_ref, &stickers_root).await
}

/// What the relay offers for sticker packs: `{ telegram, packs: [...] }`.
#[tauri::command]
pub async fn server_packs(state: State<'_, StdMutex<AppState>>) -> Result<serde_json::Value, String> {
    let t = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transport.clone().ok_or("not connected")? };
    t.packs_index().await.map_err(|e| e.to_string())
}

/// Import a pack through the relay (its own Telegram bot token): the relay
/// downloads it once; we copy it into the local sticker library.
#[tauri::command]
pub async fn import_pack_via_server(
    state: State<'_, StdMutex<AppState>>,
    link: String,
) -> Result<aqua_client_core::ImportReport, String> {
    let (t, root) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (s.transport.clone().ok_or("not connected")?, crate::accounts::shared_root(&s.data_dir).join("stickers"))
    };
    let m = t.import_pack(&link).await.map_err(|e| match e {
        aqua_client_core::TransportError::Server { body, .. } if !body.is_empty() => body,
        e => e.to_string(),
    })?;
    save_server_pack(&t, &root, &m).await
}

/// Read-only bounded public-pack inspection; never expose paths or credentials.
#[tauri::command]
pub async fn inspect_owned_pack_link(state: State<'_, StdMutex<AppState>>, link: String, account:crate::stickers::StickerExpectedAccount) -> Result<serde_json::Value, String> {
    let scope={let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);crate::stickers::StickerScope::acquire(&s,&account)?};let t=&scope.transport;
    let name=t.parse_owned_pack_link(&link).map_err(|e|e.to_string())?;
    let m=t.owned_public_manifest(&name).await.map_err(|e|e.to_string())?;
    let(title,kind,rev,files)=crate::stickers::public_manifest_files(&m,&name)?;
    {let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);scope.validate(&s)?;}
    Ok(serde_json::json!({"name":name,"title":title,"type":kind,"rev":rev,"count":files.len(),"share_url":t.owned_pack_link(&name).map_err(|e|e.to_string())?}))
}

/// Import a public personal pack by an actual manifest URL on this relay only.
#[tauri::command]
pub async fn import_owned_pack_link(state: State<'_, StdMutex<AppState>>, link: String, account:crate::stickers::StickerExpectedAccount) -> Result<aqua_client_core::ImportReport, String> {
    let scope={let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);crate::stickers::StickerScope::acquire(&s,&account)?};let t=&scope.transport;
    let name=t.parse_owned_pack_link(&link).map_err(|e|e.to_string())?;
    let m=t.owned_public_manifest(&name).await.map_err(|e|e.to_string())?;
    crate::stickers::install_owned_public_pack(&state,&scope,&name,&m).await
}

async fn save_server_pack(
    t: &aqua_client_core::Transport,
    root: &std::path::Path,
    m: &serde_json::Value,
) -> Result<aqua_client_core::ImportReport, String> {
    let name = m["name"].as_str().unwrap_or_default().to_string();
    let title = m["title"].as_str().unwrap_or(&name).to_string();
    // A pack we already have (maybe under another folder name): update it.
    let existing = std::fs::read_dir(root).ok().and_then(|rd| {
        rd.flatten().map(|e| e.path()).find(|d| crate::media::read_pack_json(d).get("name").and_then(|v| v.as_str()) == Some(name.as_str()))
    });
    let dest = existing.unwrap_or_else(|| root.join(aqua_client_core::sanitize_pack_folder(&title)));
    crate::stickers::apply_manifest(t, &dest, m).await?;
    let files: Vec<String> = std::fs::read_dir(&dest)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| crate::media::classify(n).1).collect())
        .unwrap_or_default();
    let ok = files.len();
    let animated = files.iter().filter(|f| f.ends_with(".tgs")).count();
    let video = files.iter().filter(|f| f.ends_with(".webm")).count();
    Ok(aqua_client_core::ImportReport {
        pack_name: name,
        pack_title: title,
        dir: dest.display().to_string(),
        imported: ok,
        renderable: ok - animated - video,
        animated,
        video,
        total: m["files"].as_array().map(|a| a.len()).unwrap_or(ok),
    })
}

/// Local path of one file of a relay-hosted pack (a custom-emoji reaction
/// from a pack this device doesn't have). Downloaded once, then cached.
#[tauri::command]
pub async fn pack_file_path(
    state: State<'_, StdMutex<AppState>>,
    name: String,
    file: String,
) -> Result<String, String> {
    let ok_part = |x: &str| !x.is_empty() && !x.contains(['/', '\\']) && !x.starts_with('.');
    if !ok_part(&name) || !ok_part(&file) {
        return Err("bad pack file".into());
    }
    let (t, dir) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (s.transport.clone(), s.data_dir.join("packcache").join(&name))
    };
    let path = dir.join(&file);
    if path.exists() {
        return Ok(path.display().to_string());
    }
    let t = t.ok_or("not connected")?;
    let bytes = t.pack_file(&name, &file).await.map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

/// Send a "circle" video message — a short self-cam clip recorded in
/// the browser. Writes to `<data_dir>/circles/<name>` and attaches
/// with `category = "circle"` so the receiver renders it as a round
/// video.
#[tauri::command]
pub async fn send_circle_video(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    name: String,
    mime: String,
    bytes: Vec<u8>,
) -> Result<AttachResult, String> {
    let dir = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.data_dir.join("circles")
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir circles: {e}"))?;
    let safe_name = name.replace(['/', '\\', ':'], "_");
    let out_path = dir.join(&safe_name);
    std::fs::write(&out_path, &bytes).map_err(|e| format!("write circle: {e}"))?;
    attach_file_impl(
        state,
        app,
        peer_id,
        out_path.display().to_string(),
        Some("circle".into()),
        Some(mime),
    ).await
}

/// Allocate a bounded, account-local staging file for a circle video. The
/// WebView sends small chunks over IPC instead of serializing the whole video
/// as a giant JavaScript number array on the UI thread.
#[tauri::command]
pub async fn begin_circle_video_upload(state: State<'_, StdMutex<AppState>>) -> Result<String, String> {
    let root = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.data_dir.join("circles").join(".staging")
    };
    tokio::fs::create_dir_all(&root).await.map_err(|e| format!("create circle staging: {e}"))?;
    if let Ok(mut entries) = tokio::fs::read_dir(&root).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry.metadata().await.ok().and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok()).is_some_and(|age| age > std::time::Duration::from_secs(86_400)) {
                let _ = tokio::fs::remove_dir_all(entry.path()).await;
            }
        }
    }
    let id = crate::state::uuid_like();
    tokio::fs::create_dir(root.join(&id)).await.map_err(|e| format!("create circle upload: {e}"))?;
    Ok(id)
}

fn circle_upload_path(state: &State<'_, StdMutex<AppState>>, id: &str, name: &str) -> Result<PathBuf, String> {
    if id.is_empty() || id.len() > 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid circle upload id".into());
    }
    let safe = sanitize_name(name);
    if safe.is_empty() || safe != name || name.starts_with('.') {
        return Err("invalid circle video name".into());
    }
    let root = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.data_dir.join("circles").join(".staging")
    };
    Ok(root.join(id).join(safe))
}

async fn append_circle_chunk(path: &std::path::Path, offset: u64, bytes: &[u8]) -> Result<u64, String> {
    const CHUNK_LIMIT: usize = 512 * 1024;
    if bytes.is_empty() || bytes.len() > CHUNK_LIMIT { return Err("invalid circle upload chunk size".into()); }
    let current = tokio::fs::metadata(path).await.map(|m| m.len()).unwrap_or(0);
    if current != offset || current.saturating_add(bytes.len() as u64) > aqua_core::MAX_FILE_SIZE {
        return Err("circle upload offset or size mismatch".into());
    }
    let mut file = tokio::fs::OpenOptions::new().create(true).append(true).open(path).await.map_err(|e| e.to_string())?;
    tokio::io::AsyncWriteExt::write_all(&mut file, bytes).await.map_err(|e| e.to_string())?;
    tokio::io::AsyncWriteExt::flush(&mut file).await.map_err(|e| e.to_string())?;
    drop(file);
    tokio::fs::metadata(path).await.map(|m| m.len()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn append_circle_video_upload_chunk(
    state: State<'_, StdMutex<AppState>>, id: String, name: String, offset: u64, bytes: Vec<u8>,
) -> Result<u64, String> {
    let path = circle_upload_path(&state, &id, &name)?;
    append_circle_chunk(&path, offset, &bytes).await
}

#[tauri::command]
pub async fn cancel_circle_video_upload(state: State<'_, StdMutex<AppState>>, id: String) -> Result<(), String> {
    if id.is_empty() || id.len() > 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) { return Err("invalid circle upload id".into()); }
    if let Some(cancel) = circle_upload_cancellations().lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&id) {
        cancel.store(true, std::sync::atomic::Ordering::Release);
    }
    let root = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.data_dir.join("circles").join(".staging").join(id)
    };
    match tokio::fs::remove_dir_all(root).await {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn finish_circle_video_upload(
    state: State<'_, StdMutex<AppState>>, app: AppHandle, peer_id: String, id: String,
    name: String, mime: String, size: u64, transcript: Option<String>,
    account: Option<String>, data_dir: Option<String>,
) -> Result<AttachResult, String> {
    {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if s.media_download_suspended || account.as_deref().is_some_and(|a| s.username.as_deref() != Some(a)) || data_dir.as_deref().is_some_and(|d| s.data_dir.to_string_lossy() != d) {
            return Err("circle account changed".into());
        }
    }
    let transcript = if account.is_some() && data_dir.is_some() { aqua_core::file_transfer::circle_transcript(Some("circle"), transcript.as_deref()) } else { None };
    if size == 0 || size > aqua_core::MAX_FILE_SIZE { return Err("invalid circle video size".into()); }
    let path = circle_upload_path(&state, &id, &name)?;
    let actual = tokio::fs::metadata(&path).await.map_err(|e| e.to_string())?.len();
    if actual != size { return Err("circle video upload is incomplete".into()); }
    let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
    circle_upload_cancellations().lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(id.clone(), cancelled.clone());
    let result = attach_file_fwd_with_progress(
        state.clone(), app, peer_id, path.to_string_lossy().into_owned(), Some("circle".into()), Some(mime),
        None, None, None, transcript, Some(id.clone()), cancelled, None,
    ).await;
    circle_upload_cancellations().lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&id);
    if result.is_ok() { let _ = cancel_circle_video_upload(state, id).await; }
    result
}

/// Accept bytes of a user-edited image from the frontend (produced by
/// the in-app photo editor canvas) and send it through the normal
/// attach pipeline as an image message.
#[tauri::command]
pub async fn send_edited_image(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    name: String,
    mime: String,
    bytes: Vec<u8>,
) -> Result<AttachResult, String> {
    let img_dir = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.data_dir.join("images")
    };
    std::fs::create_dir_all(&img_dir).map_err(|e| format!("mkdir images: {e}"))?;
    let safe_name = name.replace(['/', '\\', ':'], "_");
    let out_path = img_dir.join(&safe_name);
    std::fs::write(&out_path, &bytes).map_err(|e| format!("write image: {e}"))?;
    attach_file_impl(
        state,
        app,
        peer_id,
        out_path.display().to_string(),
        Some("image".into()),
        Some(mime),
    ).await
}

#[tauri::command]
pub async fn send_gif(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    file_path: String,
    caption: Option<String>,
) -> Result<AttachResult, String> {
    {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let allowed = crate::accounts::shared_root(&s.data_dir).join("gifs");
        if !media::path_is_within(&allowed, &PathBuf::from(&file_path)) {
            return Err(format!("gif path must be under {}", allowed.display()));
        }
    }
    // A caption rides in the same message (Telegram: "Captions for GIFs").
    attach_file_fwd(state, app, peer_id, file_path, Some("gif".into()), None, None, caption, None).await
}

// ---------- Picked files on phones -----------------------------------------
//
// On Android the file picker hands back `content://…` URIs, not paths, so
// std::fs can't open them. Read those through the fs plugin (which resolves
// them with Android's ContentResolver) and, where the rest of the pipeline
// wants a real file, copy the bytes into <data_dir>/picked/ under a name
// whose extension matches the sniffed content type.

fn is_uri_pick(path: &str) -> bool {
    path.starts_with("content://") || path.starts_with("file://")
}

/// Bytes of a user-picked file: plain paths via std::fs, URIs via the fs plugin.
pub(crate) fn read_picked_bytes(app: &AppHandle, path: &str) -> Result<Vec<u8>, String> {
    if !is_uri_pick(path) {
        return std::fs::read(path).map_err(|e| format!("read {path}: {e}"));
    }
    use tauri_plugin_fs::FsExt;
    let url = tauri::Url::parse(path).map_err(|e| format!("bad file URI: {e}"))?;
    if url.scheme() == "file" {
        if let Ok(p) = url.to_file_path() {
            return std::fs::read(&p).map_err(|e| format!("read {}: {e}", p.display()));
        }
    }
    app.fs()
        .read(tauri_plugin_fs::FilePath::Url(url))
        .map_err(|e| format!("read picked file: {e}"))
}

/// Preview of a phone pick (`content://…`, no extension to go by): the type
/// is sniffed from the bytes. `{kind, url}` — `url` is a data: URL for images.
#[derive(serde::Serialize)]
pub struct PickedPreview {
    kind: &'static str,
    url: Option<String>,
}

#[tauri::command]
pub async fn picked_preview(app: AppHandle, path: String) -> Result<PickedPreview, String> {
    use base64::Engine;
    if !is_uri_pick(&path) {
        return Err("not a picked URI".into());
    }
    let bytes = tauri::async_runtime::spawn_blocking(move || read_picked_bytes(&app, &path))
        .await
        .map_err(|e| e.to_string())??;
    let k = infer::get(&bytes);
    let kind = match k.map(|k| k.matcher_type()) {
        Some(infer::MatcherType::Image) => "image",
        Some(infer::MatcherType::Video) => "video",
        Some(infer::MatcherType::Audio) => "audio",
        _ => "file",
    };
    let url = (kind == "image" && bytes.len() <= 12 * 1024 * 1024).then(|| {
        format!("data:{};base64,{}", k.map(|k| k.mime_type()).unwrap_or("image/jpeg"), base64::engine::general_purpose::STANDARD.encode(&bytes))
    });
    Ok(PickedPreview { kind, url })
}

/// A real local path for a picked file (copies URI picks into the app dir).
fn materialize_picked(app: &AppHandle, data_dir: &std::path::Path, path: &str) -> Result<String, String> {
    if !is_uri_pick(path) {
        return Ok(path.to_string());
    }
    use std::io::{Read, Write};
    use tauri_plugin_fs::FsExt;
    let uri = tauri::Url::parse(path).map_err(|e| format!("bad file URI: {e}"))?;
    let mut source = if let Ok(local) = uri.to_file_path() {
        std::fs::File::open(local).map_err(|e| format!("open picked file: {e}"))?
    } else {
        let mut options = tauri_plugin_fs::OpenOptions::new();
        options.read(true);
        app.fs().open(tauri_plugin_fs::FilePath::Url(uri), options)
            .map_err(|e| format!("open picked file: {e}"))?
    };
    let mut header = Vec::new();
    (&mut source).take(8192).read_to_end(&mut header).map_err(|e| format!("read picked file: {e}"))?;
    let kind = infer::get(&header);
    let ext = kind.map(|k| k.extension()).unwrap_or("bin");
    let stem = match kind.map(|k| k.matcher_type()) {
        Some(infer::MatcherType::Video) => "video",
        Some(infer::MatcherType::Image) => "photo",
        Some(infer::MatcherType::Audio) => "audio",
        _ => "file",
    };
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dir = data_dir.join("picked");
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir: {e}"))?;
    let name = format!("{stem}-{secs}.{ext}");
    #[cfg(target_os = "android")]
    let name = if path.starts_with("content://") {
        crate::gallery::android::call("fileInfo", serde_json::json!({ "uri": path })).ok()
            .and_then(|info| info["name"].as_str().filter(|n| !n.trim().is_empty()).map(sanitize_name))
            .map(|mut filename| {
                if ext != "bin" && std::path::Path::new(&filename).extension().is_none() {
                    filename.push('.');
                    filename.push_str(ext);
                }
                filename
            })
            .unwrap_or(name)
    } else { name };
    let mut retries = 0;
    let (dest, mut file) = loop {
        let dest = pick_unique_path(&dir, &name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&dest) {
            Ok(file) => break (dest, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && retries < 3 => retries += 1,
            Err(e) => return Err(format!("open picked copy: {e}")),
        }
    };
    if let Err(e) = file.write_all(&header).and_then(|()| std::io::copy(&mut source, &mut file)) {
        drop(file);
        let _ = std::fs::remove_file(&dest);
        return Err(format!("write picked copy: {e}"));
    }
    Ok(dest.display().to_string())
}

/// A local image/video path for previewing a file chosen in the phone gallery.
#[tauri::command]
pub async fn picked_media_path(state: State<'_, StdMutex<AppState>>, app: AppHandle, path: String) -> Result<String, String> {
    let data_dir = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let local = materialize_picked(&app, &data_dir, &path)?;
        let mime = mime_from_extension(std::path::Path::new(&local)).unwrap_or_default();
        if !mime.starts_with("image/") && !mime.starts_with("video/") {
            return Err("not an image or video file".into());
        }
        if !std::path::Path::new(&local).is_file() { return Err("file unavailable".into()); }
        Ok(local)
    }).await.map_err(|e| e.to_string())?
}


/// Shared implementation for attach_file / send_sticker / send_gif.
/// `category` becomes the inline-render hint on both ends.
/// Which pack a sticker file belongs to: `tg:<short name>` for Telegram
/// packs (anyone can add them), `own:<folder>` for packs made here.
fn sticker_pack_ref(path: &std::path::Path) -> Option<String> {
    let dir = path.parent()?;
    let meta = crate::media::read_pack_json(dir);
    if let Some(name) = meta.get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        return Some(format!("tg:{name}"));
    }
    let folder = dir.file_name()?.to_str()?;
    (folder != "stickers").then(|| format!("own:{folder}"))
}

async fn attach_file_impl(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    file_path: String,
    category: Option<String>,
    mime_override: Option<String>,
) -> Result<AttachResult, String> {
    attach_file_fwd(state, app, peer_id, file_path, category, mime_override, None, None, None).await
}

/// Forward a file (re-sent from this device) with a "Forwarded from" header.
#[tauri::command]
pub async fn forward_file(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    file_path: String,
    header: Option<String>,
    category: Option<String>,
) -> Result<AttachResult, String> {
    let header = header.filter(|h| crate::state::split_fwd(&format!("{}{h}\nx", crate::state::FWD_PREFIX)).0.is_some());
    // A sticker / GIF / voice / round video stays one (it used to arrive as
    // a plain video file); a view-once one isn't forwarded as such.
    let category = category.filter(|c| matches!(c.as_str(), "sticker" | "gif" | "voice" | "circle" | "document"));
    attach_file_fwd(state, app, peer_id, file_path, category, None, header, None, None).await
}

async fn attach_file_fwd(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    file_path: String,
    category: Option<String>,
    mime_override: Option<String>,
    fwd: Option<String>,
    caption: Option<String>,
    view_seconds: Option<u8>,
) -> Result<AttachResult, String> {
    attach_file_fwd_with_progress(state, app, peer_id, file_path, category, mime_override, fwd, caption, view_seconds, None, None, Arc::new(std::sync::atomic::AtomicBool::new(false)), None).await
}

async fn attach_file_fwd_with_progress(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    file_path: String,
    category: Option<String>,
    mime_override: Option<String>,
    fwd: Option<String>,
    caption: Option<String>,
    view_seconds: Option<u8>,
    transcript: Option<String>,
    progress_id: Option<String>,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    edited_scope: Option<&EditedMediaScope>,
) -> Result<AttachResult, String> {
    // A bot's chat is unencrypted text only: a file goes end-to-end
    // encrypted, and a bot has no keys — it failed with "fetch_bundle: 404".
    {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        validate_edited_scope(edited_scope, &s)?;
        let bot = !peer_id.starts_with("grp_") && !peer_id.starts_with("dm~") && !peer_id.starts_with("__")
            && s.chats.get(&peer_id).is_some_and(|c| c.summary.live && !c.summary.has_lock);
        if bot {
            return Err("Bots take only text — files can't be sent to a bot".into());
        }
    }
    let transcript = aqua_core::file_transfer::circle_transcript(category.as_deref(), transcript.as_deref());
    let caption = caption.map(|c| c.trim().chars().take(4096).collect::<String>()).filter(|c| !c.is_empty());
    // 1. Read the file from disk (phone picks arrive as content:// URIs).
    let file_path = if is_uri_pick(&file_path) {
        let data_dir = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); validate_edited_scope(edited_scope, &s)?; s.data_dir.clone() };
        materialize_picked(&app, &data_dir, &file_path)?
    } else {
        file_path
    };
    let path = PathBuf::from(&file_path);
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let filename = path.file_name().and_then(|s| s.to_str()).unwrap_or("attachment").to_owned();
    let mime = mime_override.or_else(|| mime_from_extension(&path));
    // A multi-part upload can resume at the relay. Keep the existing path
    // for attachments that can still go directly to a nearby device.
    let nearby_enabled = crate::mesh::enabled(&app);
    let resumable_threshold = if nearby_enabled {
        crate::mesh::BLOB_MAX as u64
    } else {
        aqua_core::file_transfer::UPLOAD_PART_SIZE as u64
    };
    let mut resumable = None;
    if size > resumable_threshold || category.as_deref() == Some("circle") {
        let (transport, data_dir) = {
            let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        validate_edited_scope(edited_scope, &s)?;
            (s.transport.clone(), s.data_dir.clone())
        };
        if let Some(transport) = transport {
            let quota = match transport.me_quota().await {
                Ok(quota) => quota.unwrap_or_default(),
                Err(_) if size <= aqua_core::MAX_FILE_SIZE => serde_json::Value::Null,
                Err(error) => return Err(error.to_string()),
            };
            let supported = quota["resumable_uploads"].as_bool() == Some(true)
                && (category.as_deref() != Some("once") || size > aqua_core::MAX_FILE_SIZE);
            let protocol_max = if supported {
                aqua_core::file_transfer::MAX_RESUMABLE_FILE_SIZE
            } else {
                aqua_core::MAX_FILE_SIZE
            };
            let limit = quota["limits"]["file_max"].as_u64().unwrap_or(protocol_max).min(protocol_max);
            if size > limit { return Err(format!("quota: file_max {limit}")); }
            if supported { resumable = Some((transport, data_dir)); }
        } else if size > aqua_core::MAX_FILE_SIZE {
            return Err("Connect to a relay to upload a large file".into());
        }
    }
    if let Some((transport, data_dir)) = resumable {
        let _upload = crate::large_files::UPLOAD.lock().await;
        { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); validate_edited_scope(edited_scope, &s)?; }
        let pending = crate::large_files::prepare(&app, path.clone(), filename, mime, category, edited_scope.cloned()).await?;
        { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); validate_edited_scope(edited_scope, &s)?; }
        let mut envelope = pending.envelope.clone();
        if envelope.category.as_deref() == Some("sticker") { envelope.pack = sticker_pack_ref(&path); }
        envelope.caption = caption;
        envelope.transcript = transcript;
        envelope.view_seconds = view_seconds;
        let progress_app = app.clone();
        let progress_id = progress_id.clone();
        pending.upload(&transport, blob_kind(envelope.category.as_deref(), envelope.mime.as_deref(), &envelope.filename), move |sent, total| {
            if let Some(id) = progress_id.as_deref() {
                let _ = progress_app.emit("aqua://circle-upload-progress", serde_json::json!({"id": id, "sent": sent, "total": total}));
            }
            !cancelled.load(std::sync::atomic::Ordering::Acquire)
        }).await?;
        { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); validate_edited_scope(edited_scope, &s)?; }
        let saved_path = if peer_id == crate::state::SAVED_MESSAGES_ID {
            let dir = data_dir.join("saved-media").join(&envelope.cid);
            let dest = dir.join(sanitize_name(&envelope.filename));
            if !crate::media::path_is_within(&data_dir.join("saved-media"), &path) {
                tokio::fs::create_dir_all(&dir).await.map_err(|e| e.to_string())?;
                tokio::fs::copy(&path, &dest).await.map_err(|e| e.to_string())?;
                Some(dest.to_string_lossy().into_owned())
            } else { Some(file_path.clone()) }
        } else { None };
        let result = publish_file_offer(&state, &app, peer_id, file_path, envelope, fwd, saved_path, edited_scope).await;
        if result.is_ok() { pending.finish(&state, edited_scope); }
        return result;
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("read {file_path}: {e}"))?;

    // Saved Messages: a copy stays on this device (`saved-media/`), and the
    // file also goes to the relay, encrypted, so my other devices get it —
    // before, it stayed here only and the phone showed an empty frame
    // forever. With no relay it stays local-only, as it was.
    let mut saved_local: Option<(String, String)> = None;
    if peer_id == crate::state::SAVED_MESSAGES_ID {
        let fake_cid = format!("local-{}", crate::state::uuid_like());
        // Copy the attachment into <data_dir>/saved-media/ so it (a)
        // persists even if the user moves/deletes the original, and
        // (b) is always inside read_media_bytes' allowed scope so the
        // inline player/preview can load it. Voice notes / circles /
        // edited images already live under data_dir, but a file picked
        // from an arbitrary folder (e.g. Music) would otherwise be
        // outside scope.
        let saved_path = {
            let data_dir = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); validate_edited_scope(edited_scope, &s)?; s.data_dir.clone() };
            let media_dir = data_dir.join("saved-media");
            if crate::media::path_is_within(&media_dir, &path) {
                file_path.clone()
            } else {
                let dir = media_dir.join(&fake_cid);
                std::fs::create_dir_all(&dir).map_err(|e| format!("create saved media directory: {e}"))?;
                let dest = dir.join(sanitize_name(&filename));
                if let Err(e) = std::fs::write(&dest, &bytes) {
                    let _ = std::fs::remove_file(&dest);
                    let _ = std::fs::remove_dir(&dir);
                    return Err(format!("store saved media: {e}"));
                }
                dest.display().to_string()
            }
        };
        saved_local = Some((saved_path, fake_cid));
    }
    // Local-only Saved message (no relay to put the file on). Its own copies
    // of what's moved further down (mime, caption…).
    let lo = (
        fwd.clone(), filename.clone(), mime.clone(), category.clone(), caption.clone(),
        if category.as_deref() == Some("sticker") { sticker_pack_ref(&path) } else { None },
    );
    let save_local_only = |saved_path: String, fake_cid: String, size: u64| -> Result<AttachResult, String> {
        let msg = ChatMessage {
            meta: lo.0.as_deref().and_then(|h| crate::state::split_fwd(&format!("{}{h}\nx", crate::state::FWD_PREFIX)).0)
                .map(|f| crate::state::MsgMeta { fwd: Some(f), ..Default::default() }),
            id: format!("m-{}", crate::state::uuid_like()),
            from: "me".into(),
            time: hhmm_now(),
            at: crate::state::now_at(),
            kind: MessageKind::File {
                cid: fake_cid.clone(),
                key_b64: String::new(),
                nonce_b64: String::new(),
                name: lo.1.clone(),
                size,
                mime: lo.2.clone(),
                category: lo.3.clone(),
                pack: lo.5.clone(),
                saved_at: Some(saved_path),
                caption: lo.4.clone(),
                transcript: transcript.clone(),
                view_seconds: None,
                chunk: None,
            },
        };
        let message_id = msg.id.clone();
        {
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        validate_edited_scope(edited_scope, &s)?;
            let preview = crate::state::one_line_preview(&msg.kind);
            push_own_message(&mut s, &peer_id, msg, &preview);
        }
        let _ = app.emit("aqua://chats_updated", ());
        Ok(AttachResult { message_id, cid: fake_cid, size })
    };
    if let Some((p, c)) = &saved_local {
        if state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transport.is_none() {
            return save_local_only(p.clone(), c.clone(), bytes.len() as u64);
        }
    }

    // 2. Encrypt + get CID + envelope. Videos are sealed in pieces so they
    //    play while downloading (aqua_core::encrypt_file_streaming).
    let streamed = bytes.len() > 1024 * 1024
        && category.as_deref() != Some("once")
        && (mime.as_deref().is_some_and(|m| m.starts_with("video/")) || category.as_deref().is_some_and(|c| c == "video" || c == "compressed"));
    // Played while downloading, an MP4 needs its index first ("faststart");
    // phone videos keep it at the end. Moved without re-encoding, if ffmpeg
    // is there; else the file goes as it is.
    let bytes = if edited_scope.is_none() && streamed && matches!(mime.as_deref(), Some("video/mp4") | Some("video/quicktime")) {
        faststart(&state, &path).await.unwrap_or(bytes)
    } else {
        bytes
    };
    let (envelope, ciphertext) = if streamed {
        aqua_core::encrypt_file_streaming(&bytes, &filename, mime, category.clone())
    } else {
        encrypt_file_with_category(&bytes, &filename, mime, category.clone())
    }
    .map_err(|e| format!("encrypt_file: {e}"))?;
    let mut envelope = envelope;
    if category.as_deref() == Some("sticker") {
        envelope.pack = sticker_pack_ref(&path);
    }
    envelope.caption = caption;
    envelope.transcript = transcript.clone();
    envelope.view_seconds = view_seconds;
    let cid = envelope.cid.clone();
    let size = envelope.size;

    // 3. Upload the ciphertext blob. No relay right now: a file small
    //    enough waits on this device instead — contacts on the same Wi-Fi
    //    or over Bluetooth take it from here, the relay gets it once it's
    //    back (mesh.rs). Before, a file couldn't be sent without a relay.
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        validate_edited_scope(edited_scope, &s)?;
        s.transport.clone()
    };
    let nearby = ciphertext.len() <= crate::mesh::BLOB_MAX && nearby_enabled;
    let spare = nearby.then(|| ciphertext.clone());
    let up = match &transport {
        Some(t) if !(nearby && crate::mesh::relay_down()) => t
            .upload_attachment(&envelope, ciphertext, blob_kind(envelope.category.as_deref(), envelope.mime.as_deref(), &envelope.filename))
            .await
            .map_err(|e| format!("upload_blob: {e}")),
        Some(_) => Err("the relay is away".to_string()),
        None => Err("not connected".to_string()),
    };
    { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); validate_edited_scope(edited_scope, &s)?; }
    if let Err(e) = up {
        // Saved Messages without the relay: kept here only, as before.
        if let Some((p, c)) = saved_local.take() {
            return save_local_only(p, c, size);
        }
        match spare {
            Some(b) => crate::mesh::keep_blob(&app, &cid, &b)?,
            None => return Err(e),
        }
    }

    publish_file_offer(&state, &app, peer_id, file_path, envelope, fwd, saved_local.map(|(path, _)| path), edited_scope).await
}

async fn publish_file_offer(
    state: &State<'_, StdMutex<AppState>>,
    app: &AppHandle,
    peer_id: String,
    file_path: String,
    envelope: FileEnvelope,
    fwd: Option<String>,
    saved_path: Option<String>,
    edited_scope: Option<&EditedMediaScope>,
) -> Result<AttachResult, String> {
    {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        validate_edited_scope(edited_scope, &s)?;
        if envelope.category.as_deref() == Some("circle") && s.media_download_suspended { return Err("circle account changed".into()); }
    }
    let cid = envelope.cid.clone();
    let size = envelope.size;
    let source = (envelope.category.as_deref() != Some("once")).then_some(file_path);
    let offer_text = envelope.to_message_text();
    let offer_text = match &fwd {
        Some(h) => format!("{}{h}\n{offer_text}", crate::state::FWD_PREFIX),
        None => offer_text,
    };

    // Saved Messages: shown here from the local copy; my other devices get
    // the offer (with the key) and fetch the file from the relay.
    if let Some(saved_path) = saved_path {
        let mut msg = text_msg_from_me(&offer_text);
        if let MessageKind::File { saved_at, .. } = &mut msg.kind {
            *saved_at = Some(saved_path);
        }
        let message_id = msg.id.clone();
        {
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        validate_edited_scope(edited_scope, &s)?;
            push_own_message(&mut s, &peer_id, msg, &offer_text);
        }
        let _ = app.emit("aqua://chats_updated", ());
        let (a, t) = (app.clone(), offer_text.clone());
        tauri::async_runtime::spawn(async move {
            crate::multidev::sync_raw(&a, &crate::multidev::wrap_sync(crate::state::SAVED_MESSAGES_ID, &t)).await;
        });
        return Ok(AttachResult { message_id, cid, size });
    }

    // Groups / channels: the blob is uploaded once; the offer (with the
    // file key) fans out to every member over their own E2EE sessions.
    if peer_id.starts_with("grp_") {
        let r = group_send(app.clone(), state.clone(), peer_id.clone(), offer_text.clone(), None, None).await?;
        {
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        validate_edited_scope(edited_scope, &s)?;
            if let Some(book) = s.chats.get_mut(&peer_id) {
                if let Some(m) = book.messages.iter_mut().find(|m| m.id == r.id) {
                    if let MessageKind::File { saved_at, .. } = &mut m.kind {
                        *saved_at = source;
                    }
                }
            }
        }
        let _ = app.emit("aqua://chats_updated", ());
        return Ok(AttachResult { message_id: r.id, cid, size });
    }

    let is_live = { let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner); validate_edited_scope(edited_scope, &s)?; s.chats.get(&peer_id).map(|c| c.summary.live).unwrap_or(false) };
    if !is_live {
        return Err("no live session with peer".into());
    }
    crate::multidev::fanout(app, &peer_id, &offer_text, true).await?;

    // 5. Reflect it locally as a File message with saved_at pointing
    //    at the sender's source file (so the UI can render inline
    //    without re-fetching through the blob store).
    let mut msg = text_msg_from_me(&offer_text);
    if let MessageKind::File { saved_at, .. } = &mut msg.kind {
        *saved_at = source;
    }
    let message_id = msg.id.clone();
    {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        validate_edited_scope(edited_scope, &s)?;
        push_own_message(&mut s, &peer_id, msg, &offer_text);
    }
    let _ = app.emit("aqua://chats_updated", ());
    Ok(AttachResult { message_id, cid, size })
}

// ---------- Local media library ------------------------------------------

#[tauri::command]
pub fn list_local_media(
    state: State<'_, StdMutex<AppState>>,
) -> Result<media::LocalMediaList, String> {
    let dir = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.data_dir.clone()
    };
    Ok(media::scan(&dir))
}

/// The sticker manager needs only pack summaries. Run disk enumeration off
/// the UI/main thread and reject a stale account or lock transition.
#[tauri::command]
pub async fn list_sticker_pack_summaries(
    state: State<'_, StdMutex<AppState>>,
    account: BotExpectedAccount,
) -> Result<Vec<media::StickerPackSummary>, String> {
    let (dir, epoch, lock_epoch) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !s.registered || s.media_download_suspended || crate::applock::is_locked()
            || s.username.as_deref() != Some(account.username.as_str())
            || s.data_dir != PathBuf::from(&account.data_dir)
            || s.server_url.as_deref().map(|x| x.trim_end_matches('/')) != Some(account.server_url.trim_end_matches('/')) {
            return Err("account unavailable or changed".into());
        }
        (s.data_dir.clone(), s.media_download_epoch, crate::applock::call_generation())
    };
    let result = tauri::async_runtime::spawn_blocking(move || media::sticker_pack_summaries(&dir))
        .await.map_err(|e| e.to_string())?;
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !s.registered || s.media_download_suspended || crate::applock::is_locked()
        || s.username.as_deref() != Some(account.username.as_str())
        || s.data_dir != PathBuf::from(&account.data_dir)
        || s.media_download_epoch != epoch || crate::applock::call_generation() != lock_epoch
        || s.server_url.as_deref().map(|x| x.trim_end_matches('/')) != Some(account.server_url.trim_end_matches('/')) {
        return Err("account unavailable or changed".into());
    }
    Ok(result)
}

/// Copy a stored attachment to a user-chosen destination (the "Save
/// as…" action on a file card). Source must be a real file; we don't
/// restrict the destination since the user picked it via the native
/// save dialog.
#[tauri::command]
pub fn copy_file_to(app: AppHandle, source: String, dest: String) -> Result<(), String> {
    // Android's "Save as" hands back a content:// URI, not a path: std::fs
    // can't write there ("Could not save file" in the viewer). The system
    // opens it for us, through the fs plugin, as it does for picked files.
    if is_uri_pick(&dest) {
        use tauri_plugin_fs::FsExt;
        let url = tauri::Url::parse(&dest).map_err(|e| format!("bad file URI: {e}"))?;
        if url.scheme() == "file" {
            if let Ok(p) = url.to_file_path() {
                std::fs::copy(&source, &p).map_err(|e| format!("copy: {e}"))?;
                return Ok(());
            }
        }
        let mut opts = tauri_plugin_fs::OpenOptions::new();
        opts.read(false).write(true).truncate(true).create(true);
        let mut out = app.fs().open(tauri_plugin_fs::FilePath::Url(url), opts).map_err(|e| format!("open {dest}: {e}"))?;
        let mut src = std::fs::File::open(&source).map_err(|e| format!("read {source}: {e}"))?;
        std::io::copy(&mut src, &mut out).map_err(|e| format!("copy: {e}"))?;
        out.sync_all().ok();
        return Ok(());
    }
    std::fs::copy(&source, &dest).map_err(|e| format!("copy: {e}"))?;
    Ok(())
}

/// Publish an explicitly saved attachment in Android's public Downloads.
/// Automatic media downloads keep using the private application cache.
#[tauri::command]
pub async fn export_download(
    state: State<'_, StdMutex<AppState>>,
    peer_id: String,
    message_id: String,
) -> Result<bool, String> {
    #[cfg(target_os = "android")]
    {
        let (data_dir, path) = {
            let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let message = s.chats.get(&peer_id)
                .and_then(|book| book.messages.iter().find(|message| message.id == message_id))
                .ok_or("unknown message")?;
            let MessageKind::File { saved_at: Some(path), category, .. } = &message.kind else {
                return Err("the attachment has not been downloaded".into());
            };
            if category.as_deref() == Some("once") {
                return Err("a view-once attachment cannot be exported".into());
            }
            (s.data_dir.clone(), path.clone())
        };
        let candidate = std::path::Path::new(&path);
        if !media::path_is_within(&data_dir, candidate) {
            // The user can export attachments from a custom directory through the picker.
            return Ok(false);
        }
        let name = candidate.file_name().and_then(|n| n.to_str()).unwrap_or("attachment").to_string();
        let result = tauri::async_runtime::spawn_blocking(move || {
            crate::gallery::android::call("saveDownload", serde_json::json!({ "source": path, "name": name }))
        }).await.map_err(|e| e.to_string())??;
        Ok(result["saved"].as_bool().unwrap_or_default())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (state, peer_id, message_id);
        Ok(false)
    }
}

/// Read an image/video file the user picked from anywhere on their
/// disk, for the frontend to use as a wallpaper or inside the photo
/// editor. Capped at 8 MB and only allows media extensions so a
/// hostile frontend can't exfiltrate arbitrary files via this
/// command.
#[tauri::command]
pub fn read_user_image(app: AppHandle, path: String) -> Result<Vec<u8>, String> {
    if is_uri_pick(&path) {
        let bytes = read_picked_bytes(&app, &path)?;
        if bytes.len() > 40 * 1024 * 1024 {
            return Err("image too large (max 40 MB)".into());
        }
        if !infer::is_image(&bytes) {
            return Err("not an image file".into());
        }
        return Ok(bytes);
    }
    let p = PathBuf::from(&path);
    let ext = p.extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp") {
        return Err(format!("not an image file ({ext})"));
    }
    let md = std::fs::metadata(&p).map_err(|e| format!("stat: {e}"))?;
    if md.len() > 40 * 1024 * 1024 {
        return Err("image too large (max 40 MB)".into());
    }
    std::fs::read(&p).map_err(|e| format!("read: {e}"))
}

/// Read a user-chosen font file (for the theme editor's custom UI font).
/// Only font extensions, capped at 12 MB.
#[tauri::command]
pub fn read_user_font(path: String) -> Result<Vec<u8>, String> {
    let p = PathBuf::from(&path);
    let ext = p.extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "ttf" | "otf" | "woff" | "woff2") {
        return Err(format!("not a font file ({ext})"));
    }
    let md = std::fs::metadata(&p).map_err(|e| format!("stat: {e}"))?;
    if md.len() > 12 * 1024 * 1024 {
        return Err("font too large (max 12 MB)".into());
    }
    std::fs::read(&p).map_err(|e| format!("read: {e}"))
}

/// Read raw bytes from a file for the frontend to render inline.
/// Scoped: path must be inside the data_dir (stickers/gifs/downloads
/// cache) OR the OS Downloads/Aquamarine folder we save received
/// attachments into.
#[tauri::command]
pub fn read_media_bytes(
    state: State<'_, StdMutex<AppState>>,
    path: String,
) -> Result<Vec<u8>, String> {
    let data_dir = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.data_dir.clone()
    };
    let downloads = downloads_dir(&data_dir);
    let candidate = PathBuf::from(&path);
    // Preferred: files inside our own dirs (stickers/gifs/voice/circles/
    // images/saved-media/downloads cache). Those are always allowed.
    let shared = crate::accounts::shared_root(&data_dir);
    let in_scope = media::path_is_within(&data_dir, &candidate)
        || media::path_is_within(&downloads, &candidate)
        || media::path_is_within(&shared.join("stickers"), &candidate)
        || media::path_is_within(&shared.join("gifs"), &candidate);
    // Fallback: a media file the user themselves attached from anywhere
    // on disk, so the SENDER's own inline preview works. This is the
    // user's own machine and they already explicitly picked the file
    // (attach_file / read_user_image read arbitrary paths too), so the
    // only guard we add is a media-extension + size check.
    if !in_scope {
        let ext = candidate.extension().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase()).unwrap_or_default();
        let is_media_ext = matches!(ext.as_str(),
            "png"|"jpg"|"jpeg"|"gif"|"webp"|"bmp"|"svg"
            |"mp3"|"m4a"|"aac"|"wav"|"ogg"|"oga"|"opus"|"flac"|"weba"
            |"mp4"|"m4v"|"webm"|"mov"|"mkv"|"avi"
        );
        if !is_media_ext {
            return Err("path is outside the allowed media directories".into());
        }
    }
    // Soft cap at 20MB so a hostile frontend can't force a huge
    // allocation.
    let md = std::fs::metadata(&candidate).map_err(|e| format!("stat: {e}"))?;
    if md.len() > 20 * 1024 * 1024 {
        return Err("file too large to inline".into());
    }
    std::fs::read(&candidate).map_err(|e| format!("read: {e}"))
}

/// Where received files go: `Downloads/Aquamarine` on desktop; on phones
/// the app's own storage. (Android's shared Download folder is not reliably
/// writable without MediaStore, and the webview's asset protocol can only
/// show files inside the app dirs — media saved there never appeared.)
pub(crate) fn downloads_dir(data_dir: &std::path::Path) -> PathBuf {
    crate::storage::downloads_dir(data_dir)
}

#[derive(Debug, serde::Serialize)]
pub struct DownloadResult {
    pub saved_path: String,
}

// Foreground and background media queues can overlap when a user leaves
// a chat during a download. Serialize only identical ciphertext requests
// within the same account/epoch; independent files keep their parallel lanes.
type DownloadSlotKey = (PathBuf, u64, String);
type DownloadSlot = tokio::sync::Mutex<()>;

fn media_download_slot(dir: &std::path::Path, epoch: u64, cid: &str) -> Arc<DownloadSlot> {
    type Slots = std::collections::HashMap<DownloadSlotKey, std::sync::Weak<DownloadSlot>>;
    static SLOTS: std::sync::OnceLock<StdMutex<Slots>> = std::sync::OnceLock::new();
    let key = (dir.to_path_buf(), epoch, cid.to_owned());
    let mut slots = SLOTS.get_or_init(|| StdMutex::new(Slots::new()))
        .lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // Keep only active transfers and waiters, not a permanent entry per file.
    slots.retain(|_, value| value.strong_count() != 0);
    if let Some(slot) = slots.get(&key).and_then(std::sync::Weak::upgrade) {
        return slot;
    }
    let slot = Arc::new(DownloadSlot::new(()));
    slots.insert(key, Arc::downgrade(&slot));
    slot
}

#[cfg(test)]
mod media_download_slot_tests {
    use super::media_download_slot;
    use std::{path::Path, sync::Arc};

    #[tokio::test]
    async fn concurrent_views_share_a_download_but_other_accounts_epochs_and_files_do_not() {
        let dir = Path::new("synthetic-primary");
        let foreground = media_download_slot(dir, 1, "same-cid");
        let background = media_download_slot(dir, 1, "same-cid");
        assert!(Arc::ptr_eq(&foreground, &background));

        let running = foreground.lock_owned().await;
        assert!(background.try_lock().is_err());
        for other in [
            media_download_slot(Path::new("synthetic-secondary"), 1, "same-cid"),
            media_download_slot(dir, 2, "same-cid"),
            media_download_slot(dir, 1, "another-cid"),
        ] {
            assert!(other.try_lock().is_ok());
        }
        drop(running);
        let _next = background.lock_owned().await;
    }
}

#[tauri::command]
pub async fn download_file(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    message_id: String,
) -> Result<DownloadResult, String> {
    // Extract envelope from the stored message.
    let (envelope, epoch, data_dir, transport, chat_name) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if s.media_download_suspended { return Err("account switching".into()); }
        let book = s.chats.get(&peer_id).ok_or("unknown peer")?;
        let msg = book.messages.iter().find(|m| m.id == message_id)
            .ok_or("unknown message id")?;
        let envelope = match &msg.kind {
            MessageKind::File { cid, key_b64, nonce_b64, name, size, mime, category, chunk, .. } => {
                if category.as_deref() == Some("once-seen")
                    || (category.as_deref() == Some("once") && once_consumed(&s, cid)?)
                {
                    return Err("view-once media was already opened".into());
                }
                let key = URL_SAFE_NO_PAD.decode(key_b64)
                    .map_err(|e| format!("bad key: {e}"))?;
                let nonce = URL_SAFE_NO_PAD.decode(nonce_b64)
                    .map_err(|e| format!("bad nonce: {e}"))?;
                let key: [u8; 32] = key.try_into().map_err(|_| "bad key length".to_string())?;
                let nonce: [u8; 12] = nonce.try_into().map_err(|_| "bad nonce length".to_string())?;
                FileEnvelope {
                    cid: cid.clone(),
                    key,
                    nonce,
                    filename: name.clone(),
                    size: *size,
                    mime: mime.clone(),
                    category: category.clone(),
                    pack: None,
                    caption: None, transcript: None,
                    view_seconds: None,
                    chunk: *chunk,
                }
            }
            _ => return Err("message is not a file".into()),
        };
        (envelope, s.media_download_epoch, s.data_dir.clone(), s.transport.clone(), book.summary.name.clone())
    };

    // Keep the guard across the existing-copy check and the final publish.
    // Waiters revalidate the owning message/epoch in that check; if the
    // first request failed, the next one may retry instead of reusing a
    // partial file. View-once retains its separate consumption semantics.
    let _download_guard = if envelope.category.as_deref() == Some("once") {
        None
    } else {
        Some(media_download_slot(&data_dir, epoch, &envelope.cid).lock_owned().await)
    };

    // The same file (same blob) already saved for another message — a
    // sticker sent twice, a forwarded photo: point at that copy instead of
    // downloading it again as "name (1).jpg".
    let have = if envelope.category.as_deref() == Some("once") { None } else {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        ensure_download_owner(&s, epoch, &peer_id, &message_id, &envelope.cid)?;
        s.chats.values().flat_map(|b| b.messages.iter()).find_map(|m| match &m.kind {
            MessageKind::File { cid, category, saved_at: Some(p), .. }
                if *cid == envelope.cid && category.as_deref() != Some("once")
                    && std::path::Path::new(p).is_file() => Some(p.clone()),
            _ => None,
        })
    };
    if let Some(saved_str) = have {
        {
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            ensure_download_owner(&s, epoch, &peer_id, &message_id, &envelope.cid)?;
            set_saved_at_in_state(&mut s, &peer_id, &message_id, &saved_str)?;
        }
        let _ = app.emit("aqua://chats_updated", ());
        return Ok(DownloadResult { saved_path: saved_str });
    }

    // Download blob. (A CID that isn't a hash — an old message, a local
    // "Saved Messages" one — never becomes a URL path.)
    if !aqua_core::valid_cid(&envelope.cid) {
        return Err("this file is not available".into());
    }
    // Save to Downloads/Aquamarine.
    // View once: inside the app's own data, never in Downloads (and wiped
    // once looked at, `once_burn`).
    // Everything else: a folder per chat (Downloads/Aquamarine/<chat name>/),
    // like Telegram — files of a chat stay together and easy to find.
    let base = if envelope.category.as_deref() == Some("once") {
        data_dir.join("once")
    } else {
        media_folder(&data_dir, &envelope).join(chat_folder(&chat_name, &peer_id))
    };
    std::fs::create_dir_all(&base).map_err(|e| format!("mkdir: {e}"))?;
    if envelope.size > aqua_core::MAX_FILE_SIZE {
        let transport = transport.ok_or("not connected")?;
        // Stage into an automatically cleaned directory on the same filesystem.
        let staged = tempfile::tempdir_in(&base).map_err(|e| e.to_string())?;
        let staged_path = staged.path().join("payload");
        let cid = envelope.cid.clone();
        let filename = envelope.filename.clone();
        crate::large_files::download(&transport, envelope, staged_path.clone()).await?;
        let saved_path = {
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            ensure_download_owner(&s, epoch, &peer_id, &message_id, &cid)?;
            let path = pick_unique_path(&base, &filename);
            std::fs::rename(&staged_path, &path).map_err(|e| e.to_string())?;
            let saved_path = path.to_string_lossy().into_owned();
            set_saved_at_in_state(&mut s, &peer_id, &message_id, &saved_path)?;
            saved_path
        };
        let _ = app.emit("aqua://chats_updated", ());
        return Ok(DownloadResult { saved_path });
    }

    // Came from a contact nearby (same Wi-Fi / Bluetooth, mesh.rs): no relay needed.
    let nearby = crate::mesh::local_blob(&data_dir, &envelope.cid);
    let from_nearby = nearby.is_some();
    let ciphertext = match nearby {
        Some(b) => b,
        None => {
            let transport = transport.ok_or("not connected")?;
            transport.download_blob(&envelope.cid).await
                .map_err(|e| format!("download_blob: {e}"))?
        }
    };

    // Decrypt.
    let plaintext = decrypt_file(&envelope, &ciphertext)
        .map_err(|e| format!("decrypt_file: {e}"))?;

    // Stage and sync without holding AppState: even a large clip must not
    // pause the chat UI. Publish only while the original account is valid.
    use std::io::Write;
    let same = base.join(sanitize_name(&envelope.filename));
    let reusable = std::fs::read(&same).map(|b| b == plaintext).unwrap_or(false);
    let mut tmp = tempfile::NamedTempFile::new_in(&base).map_err(|e| e.to_string())?;
    tmp.write_all(&plaintext).map_err(|e| format!("write: {e}"))?;
    tmp.as_file().sync_all().map_err(|e| format!("sync: {e}"))?;
    let save_path = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        ensure_download_owner(&s, epoch, &peer_id, &message_id, &envelope.cid)?;
        let path = if reusable && same.is_file() {
            same
        } else {
            let mut attempts = 0;
            loop {
                let path = pick_unique_path(&base, &envelope.filename);
                match tmp.persist_noclobber(&path) {
                    Ok(_) => break path,
                    Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists && attempts < 10 => {
                        tmp = e.file;
                        attempts += 1;
                    }
                    Err(e) => return Err(format!("save: {}", e.error)),
                }
            }
        };
        set_saved_at_in_state(&mut s, &peer_id, &message_id, &path.to_string_lossy())?;
        crate::storage::trim(&mut s);
        path
    };
    let saved_str = save_path.to_string_lossy().to_string();
    if from_nearby {
        crate::mesh::blob_used(&app, &envelope.cid);
    }
    let _ = app.emit("aqua://chats_updated", ());
    Ok(DownloadResult { saved_path: saved_str })
}

/// A chat's folder name: its name as shown, safe for every file system
/// (no separators, no dots at the ends — Windows), else its id.
fn media_folder(dir: &std::path::Path, env: &aqua_core::FileEnvelope) -> PathBuf {
    let account = if crate::accounts::shared_root(dir) == dir {
        "primary"
    } else {
        dir.file_name().and_then(|s| s.to_str()).unwrap_or("primary")
    };
    let category = env.category.as_deref();
    let folder = match crate::storage::kind_of(&env.filename, env.mime.as_deref(), category) {
        "images" => "pic",
        "videos" => "video",
        "audio" if category == Some("voice") => "audio",
        "audio" => "music",
        "stickers" => "stickers",
        _ => "documents",
    };
    downloads_dir(dir).join(account).join(folder)
}

fn chat_folder(name: &str, id: &str) -> String {
    let n = name.trim();
    let n = if n.is_empty() { id } else { n };
    let clean: String = sanitize_name(&n.replace(['/', '\\'], "_")).chars().take(64).collect();
    clean.trim().trim_end_matches('.').to_string()
}

/// Native download commit is tied to the originating account and message.
pub(crate) fn ensure_download_owner(s: &AppState, epoch: u64, peer_id: &str, message_id: &str, cid: &str) -> Result<(), String> {
    if s.media_download_suspended || s.media_download_epoch != epoch {
        return Err("account changed during download".into());
    }
    let message = s.chats.get(peer_id).and_then(|b| b.messages.iter().find(|m| m.id == message_id));
    if message.is_some_and(|m| matches!(&m.kind, MessageKind::File { cid: c, category, .. } if c == cid && category.as_deref() != Some("once-seen")) && !m.meta.as_ref().is_some_and(|meta| meta.deleted)) {
        Ok(())
    } else {
        Err("download message changed".into())
    }
}

pub(crate) fn set_saved_at_in_state(s: &mut AppState, peer_id: &str, message_id: &str, path: &str) -> Result<(), String> {
    let mut changed = false;
    if let Some(book) = s.chats.get_mut(peer_id) {
        if let Some(msg) = book.messages.iter_mut().find(|m| m.id == message_id) {
            if let MessageKind::File { saved_at, .. } = &mut msg.kind {
                let path = path.to_string();
                changed = saved_at.as_deref() != Some(path.as_str());
                *saved_at = Some(path);
            }
        }
    }
    if changed { crate::history::mark_dirty(s, peer_id); }
    Ok(())
}

// ---------- Streamed video: plays while it downloads ------------------------

/// How far a streamed file has come.
struct StreamProg {
    path: PathBuf,
    avail: u64,
    done: bool,
    err: Option<String>,
}
type StreamSlot = Arc<(StdMutex<StreamProg>, std::sync::Condvar)>;

fn streams() -> &'static StdMutex<std::collections::HashMap<String, (StreamSlot, String)>> {
    static S: std::sync::OnceLock<StdMutex<std::collections::HashMap<String, (StreamSlot, String)>>> = std::sync::OnceLock::new();
    S.get_or_init(|| StdMutex::new(std::collections::HashMap::new()))
}

/// A logout/relaunch invalidates active progressive video streams and URLs.
pub(crate) fn cancel_media_streams() {
    let mut active = streams().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for (_, (slot, _)) in active.drain() {
        let (lock, cv) = &*slot;
        let mut progress = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        progress.err = Some("account changed during stream".into());
        cv.notify_all();
    }
    crate::media_server::unregister_streams();
}

fn generic_stream_category_allowed(category: Option<&str>) -> bool {
    !matches!(category, Some("once" | "once-seen"))
}

/// Reads a streamed file from `pos` to `end`, waiting for bytes that
/// haven't arrived yet.
struct WaitReader {
    slot: StreamSlot,
    file: Option<std::fs::File>,
    pos: u64,
    end: u64,
}

impl std::io::Read for WaitReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use std::io::{Seek, SeekFrom};
        if self.pos > self.end || buf.is_empty() {
            return Ok(0);
        }
        let (lock, cv) = &*self.slot;
        let (avail, path) = {
            let mut g = lock.lock().map_err(|_| std::io::Error::other("stream"))?;
            let started = std::time::Instant::now();
            while g.avail <= self.pos && !g.done && g.err.is_none() {
                let (ng, _) = cv.wait_timeout(g, std::time::Duration::from_secs(5)).map_err(|_| std::io::Error::other("stream"))?;
                g = ng;
                if started.elapsed() > std::time::Duration::from_secs(120) {
                    return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the download stalled"));
                }
            }
            if let Some(e) = &g.err { return Err(std::io::Error::other(e.clone())); }
            if g.avail <= self.pos { return Ok(0); }
            (g.avail, g.path.clone())
        };
        if self.file.is_none() {
            self.file = Some(std::fs::File::open(&path)?);
        }
        let f = self.file.as_mut().expect("opened");
        f.seek(SeekFrom::Start(self.pos))?;
        let want = (buf.len() as u64).min(avail - self.pos).min(self.end + 1 - self.pos) as usize;
        let n = f.read(&mut buf[..want])?;
        self.pos += n as u64;
        Ok(n)
    }
}

fn mp4_needs_full_file(mut data: &[u8]) -> bool {
    while data.len() >= 8 {
        let size = u32::from_be_bytes(data[..4].try_into().unwrap()) as u64;
        match &data[4..8] {
            b"moov" | b"moof" => return false,
            b"mdat" => return true,
            _ => {}
        }
        let (size, header) = if size == 1 && data.len() >= 16 {
            (u64::from_be_bytes(data[8..16].try_into().unwrap()), 16)
        } else { (size, 8) };
        if size < header || size > data.len() as u64 { break; }
        data = &data[size as usize..];
    }
    false
}

/// A video sealed in pieces (FileEnvelope.chunk): a loopback URL that plays
/// it while it downloads; the finished file is saved like a download. A
/// file that's already here gets its plain URL.
#[tauri::command]
pub async fn stream_file(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    message_id: String,
) -> Result<String, String> {
    let (envelope, saved, epoch, data_dir, transport, chat_name) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if s.media_download_suspended { return Err("account switching".into()); }
        let book = s.chats.get(&peer_id).ok_or("unknown peer")?;
        let msg = book.messages.iter().find(|m| m.id == message_id).ok_or("unknown message id")?;
        let (envelope, saved) = match &msg.kind {
            MessageKind::File { cid, key_b64, nonce_b64, name, size, mime, category, chunk, saved_at, .. } => {
                if !generic_stream_category_allowed(category.as_deref()) { return Err("view once requires its own player".into()); }
                let key: [u8; 32] = URL_SAFE_NO_PAD.decode(key_b64).map_err(|e| format!("bad key: {e}"))?
                    .try_into().map_err(|_| "bad key length".to_string())?;
                let nonce: [u8; 12] = URL_SAFE_NO_PAD.decode(nonce_b64).map_err(|e| format!("bad nonce: {e}"))?
                    .try_into().map_err(|_| "bad nonce length".to_string())?;
                (FileEnvelope { cid: cid.clone(), key, nonce, filename: name.clone(), size: *size, mime: mime.clone(),
                    category: category.clone(), pack: None, caption: None, transcript: None, view_seconds: None, chunk: *chunk }, saved_at.clone())
            }
            _ => return Err("message is not a file".into()),
        };
        (envelope, saved, s.media_download_epoch, s.data_dir.clone(), s.transport.clone(), book.summary.name.clone())
    };
    if let Some(p) = saved.filter(|p| std::path::Path::new(p).is_file()) {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        ensure_download_owner(&s, epoch, &peer_id, &message_id, &envelope.cid)?;
        return crate::media_server::url_for(std::path::Path::new(&p));
    }
    let chunk = envelope.chunk.ok_or("this file isn't streamed")?;
    // The CID names the part file below: only a real hash.
    if !aqua_core::valid_cid(&envelope.cid) {
        return Err("this file is not available".into());
    }
    // It came nearby (mesh.rs): open the local copy whole, no streaming.
    let here = crate::mesh::has_blob(&data_dir, &envelope.cid);
    if here {
        let r = download_file(state, app, peer_id, message_id).await?;
        return crate::media_server::url_for(std::path::Path::new(&r.saved_path));
    }
    let ext: String = std::path::Path::new(&envelope.filename).extension().and_then(|e| e.to_str()).unwrap_or("mp4").chars().filter(|c| c.is_ascii_alphanumeric()).take(5).collect();
    let mime = envelope.mime.clone().unwrap_or_else(|| "video/mp4".into());
    // Already streaming: the same URL — unless that download failed (then
    // it goes, and a new one starts below).
    let stream_key = format!("{epoch}:{}", envelope.cid);
    {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        ensure_download_owner(&s, epoch, &peer_id, &message_id, &envelope.cid)?;
        let mut m = streams().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((slot, url)) = m.get(&stream_key) {
            let dead = slot.0.lock().map(|g| g.err.is_some()).unwrap_or(true);
            if !dead {
                return Ok(url.clone());
            }
            m.remove(&stream_key);
        }
    }
    // No relay: say so now, before a URL with nothing behind it is handed
    // out (that was a player stuck at 0:00 forever, opened before connecting).
    let transport = transport.ok_or("not connected")?;
    // The chat's own folder, like download_file.
    let base = media_folder(&data_dir, &envelope).join(chat_folder(&chat_name, &peer_id));
    std::fs::create_dir_all(&base).map_err(|e| format!("mkdir: {e}"))?;
    let part = base.join(format!(".{}-{}.aqpart", &envelope.cid[..16.min(envelope.cid.len())], crate::state::uuid_like()));
    std::fs::write(&part, b"").map_err(|e| format!("write: {e}"))?;
    let slot: StreamSlot = Arc::new((StdMutex::new(StreamProg { path: part.clone(), avail: 0, done: false, err: None }), std::sync::Condvar::new()));

    // The loopback URL: Range requests read the part file, waiting as needed.
    let total = envelope.size;
    let sl = slot.clone();
    let mime2 = mime.clone();
    let f: crate::media_server::RemoteFn = Arc::new(move |range: Option<String>| {
        // The download failed: an error (502), not a body that never comes.
        if let Some(e) = sl.0.lock().ok().and_then(|g| g.err.clone()) {
            return Err(e);
        }
        let (start, end, partial) = match range.as_deref().and_then(|r| crate::media_server::parse_range(r, total)) {
            Some((a, b)) => (a, b, true),
            None => (0, total.saturating_sub(1), false),
        };
        let n = end + 1 - start;
        let mut headers = vec![
            ("Content-Type".to_string(), mime2.clone()),
            ("Accept-Ranges".to_string(), "bytes".to_string()),
            ("Cache-Control".to_string(), "no-store".to_string()),
        ];
        if partial { headers.push(("Content-Range".to_string(), format!("bytes {start}-{end}/{total}"))); }
        Ok(crate::media_server::Remote {
            status: if partial { 206 } else { 200 },
            headers,
            len: Some(n as usize),
            body: Box::new(WaitReader { slot: sl.clone(), file: None, pos: start, end }),
        })
    });
    let url = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Err(e) = ensure_download_owner(&s, epoch, &peer_id, &message_id, &envelope.cid) {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        let mut active = streams().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, existing_url)) = active.get(&stream_key) {
            let _ = std::fs::remove_file(&part);
            return Ok(existing_url.clone());
        }
        let url = match crate::media_server::remote_url(&format!("stream:{stream_key}"), &ext, f) {
            Ok(url) => url,
            Err(e) => { let _ = std::fs::remove_file(&part); return Err(e); }
        };
        active.insert(stream_key.clone(), (slot.clone(), url.clone()));
        url
    };

    let app2 = app.clone();
    let (fail_peer, fail_msg) = (peer_id.clone(), message_id.clone());
    tauri::async_runtime::spawn(async move {
        use sha2::Digest;
        use std::io::Write;
        let (lock, cv) = &*slot;
        let cid = envelope.cid.clone();
        let part_f = part.clone();
        let fail = |e: String| {
            // First off the list and off the loopback server (its URL answers
            // 404 now), then marked failed: a retry that sees the mark starts a
            // fresh stream that this one can no longer tear down. Its half file goes.
            if let Ok(mut m) = streams().lock().or_else(|e| Ok::<_, ()>(e.into_inner())) {
                if m.get(&stream_key).is_some_and(|(current, _)| Arc::ptr_eq(current, &slot)) {
                    m.remove(&stream_key);
                    crate::media_server::unregister_remote(&format!("stream:{stream_key}"));
                }
            }
            let _ = std::fs::remove_file(&part_f);
            if let Ok(mut g) = lock.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) { g.err = Some(e.clone()); }
            cv.notify_all();
            // The chat hears it (it then fetches the file whole, or shows the error with "Retry").
            tracing::warn!(%cid, error = %e, "stream failed");
            let _ = app2.emit("aqua://stream_failed", serde_json::json!({ "peer_id": fail_peer, "message_id": fail_msg }));
        };
        let mut out = match std::fs::OpenOptions::new().append(true).open(&part) {
            Ok(f) => f,
            Err(e) => { fail(format!("write: {e}")); return; }
        };
        let piece = chunk as usize + aqua_core::CHUNK_TAG;
        let pieces = aqua_core::chunk_count(envelope.size, chunk);
        let mut hasher = sha2::Sha256::new();
        let mut buf: Vec<u8> = Vec::with_capacity(piece * 2);
        let mut i: u64 = 0;
        let mut written: u64 = 0;
        let mut broken: Option<String> = None;
        let mut open_ready = |buf: &mut Vec<u8>, i: &mut u64, written: &mut u64, at_end: bool| -> Result<(), String> {
            while buf.len() >= piece || (at_end && !buf.is_empty()) {
                let take = buf.len().min(piece);
                let sealed: Vec<u8> = buf.drain(..take).collect();
                let plain = aqua_core::decrypt_chunk(&envelope, *i, &sealed).map_err(|e| format!("decrypt: {e}"))?;
                if *i == 0 && matches!(mime.as_str(), "video/mp4" | "video/quicktime") && mp4_needs_full_file(&plain) {
                    return Err("MP4 index follows media data".into());
                }
                out.write_all(&plain).map_err(|e| format!("write: {e}"))?;
                *written += plain.len() as u64;
                *i += 1;
                if let Ok(mut g) = lock.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) { g.avail = *written; }
                cv.notify_all();
            }
            Ok(())
        };
        let r = transport.download_blob_with(&envelope.cid, |bytes| {
            if lock.lock().map(|g| g.err.is_some()).unwrap_or(true) { return false; }
            hasher.update(bytes);
            buf.extend_from_slice(bytes);
            if let Err(e) = open_ready(&mut buf, &mut i, &mut written, false) { broken = Some(e); return false; }
            true
        }).await;
        if let Some(e) = broken { drop(out); fail(e); return; }
        if let Err(e) = r { drop(out); fail(format!("download: {e}")); return; }
        if lock.lock().map(|g| g.err.is_some()).unwrap_or(true) { drop(out); fail("account changed during stream".into()); return; }
        if let Err(e) = open_ready(&mut buf, &mut i, &mut written, true) { fail(e); return; }
        if i != pieces || written != envelope.size || hex::encode(hasher.finalize()) != envelope.cid {
            fail("the file arrived damaged".into());
            return;
        }
        if let Err(e) = out.sync_all() { drop(out); fail(format!("sync: {e}")); return; }
        drop(out);
        // Done: give it its real name, like a normal download.
        let st = app2.state::<StdMutex<AppState>>();
        let final_path = {
            let mut s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Err(e) = ensure_download_owner(&s, epoch, &peer_id, &message_id, &envelope.cid) {
                fail(e); return;
            }
            let dest = pick_unique_path(&base, &envelope.filename);
            if let Err(e) = std::fs::rename(&part, &dest) { fail(format!("save: {e}")); return; }
            let _ = set_saved_at_in_state(&mut s, &peer_id, &message_id, &dest.to_string_lossy());
            dest
        };
        if let Ok(mut g) = lock.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) { g.path = final_path.clone(); g.done = true; }
        cv.notify_all();
        let _ = app2.emit("aqua://chats_updated", ());
        if let Ok(mut m) = streams().lock().or_else(|e| Ok::<_, ()>(e.into_inner())) { m.remove(&stream_key); }
    });
    Ok(url)
}

/// Open a received file in the system's app for it (PDF viewer, player…).
/// Only files the app saved itself — never an arbitrary path.
#[tauri::command]
pub fn open_saved_file(state: State<'_, StdMutex<AppState>>, path: String) -> Result<(), String> {
    let (data_dir, known) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let known = s.chats.values().flat_map(|b| b.messages.iter()).any(|m| matches!(&m.kind, MessageKind::File { saved_at: Some(p), .. } if *p == path));
        (s.data_dir.clone(), known)
    };
    // Only a path the app itself wrote for a message (`saved_at` is local,
    // never sent by anyone) — wherever the download folder was at the time.
    let _ = &data_dir;
    if !known {
        return Err("not a file saved by Aquamarine".into());
    }
    let p = std::path::Path::new(&path).canonicalize().map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    let r = std::process::Command::new("xdg-open").arg(&p).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&p).spawn();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(&p).spawn();
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let r: std::io::Result<std::process::Child> = Err(std::io::Error::other("opening files is not supported here"));
    r.map(|_| ()).map_err(|e| e.to_string())
}

// ---- Article media (videos in carousels, music playlists) ---------------

fn media_cache_dir(data_dir: &std::path::Path) -> PathBuf {
    crate::storage::media_cache_dir(data_dir)
}

fn media_ext(mime: Option<&str>, name: &str) -> String {
    let from_name = std::path::Path::new(name).extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
    if let Some(e) = from_name.filter(|e| e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric())) {
        return e;
    }
    match mime.unwrap_or("") {
        "video/mp4" => "mp4", "video/webm" => "webm", "video/quicktime" => "mov", "video/x-matroska" => "mkv",
        "audio/mpeg" => "mp3", "audio/mp4" => "m4a", "audio/ogg" => "ogg", "audio/flac" => "flac",
        "audio/wav" => "wav", "audio/opus" => "opus", "audio/webm" => "weba", "audio/aac" => "aac",
        "image/png" => "png", "image/jpeg" => "jpg", "image/webp" => "webp", "image/gif" => "gif",
        _ => "bin",
    }.into()
}

fn cached_media(dir: &std::path::Path, cid: &str) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with(cid) && n[cid.len()..].starts_with('.') && !n.ends_with(".part") {
            return Some(e.path());
        }
    }
    None
}

/// Encrypt + upload a video / audio file for an article and return its
/// reference (CID + key). The plaintext is kept in the local media cache so
/// the sender plays it without downloading it back.
#[tauri::command]
pub async fn upload_attachment(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    file_path: String,
    keep: Option<bool>,
    story: Option<bool>,
) -> Result<crate::state::ArticleMedia, String> {
    let data_dir = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.clone() };
    let file_path = if is_uri_pick(&file_path) { materialize_picked(&app, &data_dir, &file_path)? } else { file_path };
    let path = PathBuf::from(&file_path);
    let size = std::fs::metadata(&path).map(|m| m.len()).map_err(|e| format!("{file_path}: {e}"))?;
    if size > aqua_core::MAX_FILE_SIZE {
        return Err(format!("file is too large: {} MB (limit {} MB)", size / (1024 * 1024), aqua_core::MAX_FILE_SIZE / (1024 * 1024)));
    }
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("media").to_string();
    let mime = mime_from_extension(&path);
    let kind = match mime.as_deref() {
        Some(m) if m.starts_with("video/") => "video",
        Some(m) if m.starts_with("audio/") => "audio",
        // Group / channel photos and banners (and article images).
        Some(m) if m.starts_with("image/") => "image",
        _ => return Err(format!("{name}: not an image, video or audio file")),
    };
    let cache = media_cache_dir(&data_dir);
    std::fs::create_dir_all(&cache).map_err(|e| format!("mkdir: {e}"))?;
    let ext = media_ext(mime.as_deref(), &name);

    // Saved Messages never leave this device.
    if peer_id == crate::state::SAVED_MESSAGES_ID {
        let cid = format!("local-{}", crate::state::uuid_like());
        tokio::fs::copy(&path, cache.join(format!("{cid}.{ext}"))).await.map_err(|e| format!("copy: {e}"))?;
        return Ok(crate::state::ArticleMedia {
            kind: kind.into(), cid, key_b64: String::new(), nonce_b64: String::new(),
            name, size, mime, poster: None, duration: None,
        });
    }

    let bytes = tokio::fs::read(&path).await.map_err(|e| format!("read {file_path}: {e}"))?;
    let (envelope, ciphertext) = encrypt_file_with_category(&bytes, &name, mime.clone(), Some(kind.into()))
        .map_err(|e| format!("encrypt_file: {e}"))?;
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.transport.clone().ok_or("not connected")?
    };
    // Images are group photos / banners: kept by the relay for months.
    // `keep` asks the same for an animated (video) banner.
    let keep = (kind == "image" || keep == Some(true)) && ciphertext.len() <= 4 * 1024 * 1024;
    // A story: the relay keeps it across its restarts for the story's life.
    let story = story == Some(true);
    transport.upload_blob_full(&envelope.cid, ciphertext, keep, story, Some(blob_kind(envelope.category.as_deref(), envelope.mime.as_deref(), &envelope.filename))).await.map_err(|e| format!("upload_blob: {e}"))?;
    let _ = tokio::fs::write(cache.join(format!("{}.{ext}", envelope.cid)), &bytes).await;
    Ok(crate::state::ArticleMedia {
        kind: kind.into(),
        cid: envelope.cid.clone(),
        key_b64: URL_SAFE_NO_PAD.encode(envelope.key),
        nonce_b64: URL_SAFE_NO_PAD.encode(envelope.nonce),
        name,
        size,
        mime,
        poster: None,
        duration: None,
    })
}

/// One of my live stories: if the relay no longer has its file (its cache
/// was cleared by a restart or an update, or it's a new relay), encrypt the
/// file on this device again with the story's own key and nonce — the same
/// ciphertext, the same CID — and put it back, so the reference everyone
/// already holds works again. `Ok(true)` = it was missing and is back.
#[tauri::command]
pub async fn restore_story_file(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    media: crate::state::ArticleMedia,
    local: Option<String>,
) -> Result<bool, String> {
    let media = media.sane().ok_or("bad media reference")?;
    if media.cid.starts_with("local-") { return Ok(false); }
    let (data_dir, transport) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (s.data_dir.clone(), s.transport.clone().ok_or("not connected")?)
    };
    if transport.has_blob(&media.cid).await.map_err(|e| format!("has_blob: {e}"))? {
        return Ok(false);
    }
    // The plaintext: the copy the upload left in the media cache, or the
    // file the story was made from.
    let cache = media_cache_dir(&data_dir);
    let path = match cached_media(&cache, &media.cid) {
        Some(p) => p,
        None => {
            let l = local.filter(|l| !l.is_empty()).ok_or("the story's file isn't on this device")?;
            PathBuf::from(if is_uri_pick(&l) { materialize_picked(&app, &data_dir, &l)? } else { l })
        }
    };
    let key: [u8; 32] = URL_SAFE_NO_PAD.decode(&media.key_b64).map_err(|e| format!("bad key: {e}"))?
        .try_into().map_err(|_| "bad key length".to_string())?;
    let nonce: [u8; 12] = URL_SAFE_NO_PAD.decode(&media.nonce_b64).map_err(|e| format!("bad nonce: {e}"))?
        .try_into().map_err(|_| "bad nonce length".to_string())?;
    let plain = tokio::fs::read(&path).await.map_err(|e| format!("read: {e}"))?;
    let ciphertext = aqua_core::crypto::aead_encrypt(&key, &nonce, media.name.as_bytes(), &plain)
        .map_err(|e| format!("encrypt: {e}"))?;
    if aqua_core::hex_sha256(&ciphertext) != media.cid.to_ascii_lowercase() {
        return Err("the file on this device has changed".into());
    }
    let keep = media.kind == "image" && ciphertext.len() <= 4 * 1024 * 1024;
    let kind = if media.kind == "video" { "video" } else { "photo" };
    transport.upload_blob_full(&media.cid, ciphertext, keep, true, Some(kind)).await.map_err(|e| format!("upload_blob: {e}"))?;
    Ok(true)
}

/// Let the webview preview a media file the user just picked (for posters
/// and the composer preview) even when it lives outside the default asset
/// scope, e.g. on another drive.
#[tauri::command]
pub fn allow_media_preview(app: AppHandle, path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    let mime = mime_from_extension(&p).unwrap_or_default();
    if !(mime.starts_with("video/") || mime.starts_with("audio/") || mime.starts_with("image/")) {
        return Err("not a media file".into());
    }
    app.asset_protocol_scope().allow_file(&p).map_err(|e| e.to_string())
}

/// Local path of an article video / track: from the cache, or downloaded
/// from the relay and decrypted on first use.
#[tauri::command]
pub async fn fetch_attachment(
    state: State<'_, StdMutex<AppState>>,
    media: crate::state::ArticleMedia,
) -> Result<String, String> {
    let media = media.sane().ok_or("bad media reference")?;
    let data_dir = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.clone() };
    let cache = media_cache_dir(&data_dir);
    std::fs::create_dir_all(&cache).map_err(|e| format!("mkdir: {e}"))?;
    if let Some(p) = cached_media(&cache, &media.cid) {
        return Ok(p.to_string_lossy().into());
    }
    if media.cid.starts_with("local-") {
        return Err("this file only exists on the device it was added on".into());
    }
    let key: [u8; 32] = URL_SAFE_NO_PAD.decode(&media.key_b64).map_err(|e| format!("bad key: {e}"))?
        .try_into().map_err(|_| "bad key length".to_string())?;
    let nonce: [u8; 12] = URL_SAFE_NO_PAD.decode(&media.nonce_b64).map_err(|e| format!("bad nonce: {e}"))?
        .try_into().map_err(|_| "bad nonce length".to_string())?;
    let envelope = FileEnvelope {
        cid: media.cid.clone(), key, nonce,
        filename: media.name.clone(), size: media.size,
        mime: media.mime.clone(), category: Some(media.kind.clone()), pack: None, caption: None, transcript: None, view_seconds: None, chunk: None,
    };
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.transport.clone().ok_or("not connected")?
    };
    let ciphertext = transport.download_blob(&media.cid).await.map_err(|e| format!("download_blob: {e}"))?;
    let plain = decrypt_file(&envelope, &ciphertext).map_err(|e| format!("decrypt_file: {e}"))?;
    let ext = media_ext(media.mime.as_deref(), &media.name);
    let out = cache.join(format!("{}.{ext}", media.cid));
    let part = cache.join(format!("{}.{ext}.part", media.cid));
    tokio::fs::write(&part, &plain).await.map_err(|e| format!("write: {e}"))?;
    tokio::fs::rename(&part, &out).await.map_err(|e| format!("rename: {e}"))?;
    Ok(out.to_string_lossy().into())
}

fn mime_from_extension(path: &std::path::Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    Some(match ext.as_str() {
        // images
        "png"  => "image/png".into(),
        "jpg" | "jpeg" => "image/jpeg".into(),
        "gif"  => "image/gif".into(),
        "webp" => "image/webp".into(),
        "bmp"  => "image/bmp".into(),
        "svg"  => "image/svg+xml".into(),
        // audio
        "mp3"  => "audio/mpeg".into(),
        "m4a"  => "audio/mp4".into(),
        "aac"  => "audio/aac".into(),
        "wav"  => "audio/wav".into(),
        "ogg" | "oga" => "audio/ogg".into(),
        "opus" => "audio/opus".into(),
        "flac" => "audio/flac".into(),
        "weba" => "audio/webm".into(),
        // video
        "mp4" | "m4v" => "video/mp4".into(),
        "webm" => "video/webm".into(),
        "mov"  => "video/quicktime".into(),
        "mkv"  => "video/x-matroska".into(),
        "avi"  => "video/x-msvideo".into(),
        // docs / misc
        "pdf"  => "application/pdf".into(),
        "txt"  => "text/plain".into(),
        "md"   => "text/markdown".into(),
        "json" => "application/json".into(),
        "zip"  => "application/zip".into(),
        _      => return None,
    })
}

/// Only the last part of a sender-chosen name: no folders, no "..".
fn sanitize_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let clean: String = base.chars().filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')).collect();
    let clean = clean.trim_matches('.').trim().to_string();
    if clean.is_empty() { "file".into() } else { clean.chars().take(180).collect() }
}

fn pick_unique_path(dir: &std::path::Path, filename: &str) -> PathBuf {
    let filename = &sanitize_name(filename);
    let mut candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let stem = std::path::Path::new(filename)
        .file_stem().and_then(|s| s.to_str()).unwrap_or(filename);
    let ext = std::path::Path::new(filename)
        .extension().and_then(|s| s.to_str());
    for i in 1..1000 {
        let name = match ext {
            Some(e) => format!("{stem} ({i}).{e}"),
            None    => format!("{stem} ({i})"),
        };
        candidate = dir.join(&name);
        if !candidate.exists() { return candidate; }
    }
    candidate
}

// ---------- Start chat / connect ------------------------------------------

#[tauri::command]
pub async fn start_chat_with(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_username: String,
    first_message: String,
) -> Result<ChatSummary, String> {
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.transport.clone().ok_or("not connected")?
    };
    // Only people who exist: a registered @name (profile card) or at least
    // a device that published keys. Otherwise no chat is made.
    let peer_username = peer_username.trim().trim_start_matches('@').to_lowercase();
    if peer_username.is_empty() || peer_username.starts_with("__") || peer_username.starts_with("grp_") {
        return Err("No such user".into());
    }
    let mut known = matches!(transport.get_profile(&peer_username).await, Ok(Some(_)))
        || transport.fetch_bundle(&peer_username).await.is_ok();
    // An account ID (10 digits) instead of a @name.
    let mut peer_username = peer_username;
    if !known && peer_username.len() == 10 && peer_username.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(Some(name)) = transport.username_by_uid(&peer_username).await {
            peer_username = name;
            known = true;
        }
    }
    if !known {
        return Err(format!("No user @{peer_username} on this server"));
    }
    // X3DH with each of the peer's devices (the first message rides along),
    // and a copy for my other devices so the chat appears there too.
    crate::multidev::fanout(&app, &peer_username, &first_message, true).await?;

    // Update the chat store.
    let summary = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

        let mut summary = summary_for(&peer_username, &first_message, true, false);
        summary.online = true;
        let book = ChatBook {
            summary: summary.clone(),
            messages: vec![text_msg_from_me(&first_message)],
        };
        s.chats.insert(peer_username.clone(), book);
        s.chat_order.retain(|id| id != &peer_username);
        s.chat_order.insert(0, peer_username.clone());
        summary
    };

    let _ = app.emit("aqua://chats_updated", ());
    Ok(summary)
}

// ---------- Meeting without a relay (QR) ----------------------------------
//
// "Show my QR" carries my keys (identity + signed prekey, no one-time key)
// and a one-time pass for nearby delivery (mesh.rs). Whoever scans it starts
// an E2EE chat from those keys alone; the first message reaches me over
// Bluetooth / the same Wi-Fi when we're close, or through a relay that knows
// both of us. Nothing secret is in the QR — it's what the relay would hand
// out anyway, plus a 15-minute pass.

#[derive(serde::Serialize, serde::Deserialize)]
struct MeetCard {
    v: u8,
    /// @username and device address (`user~dev`).
    u: String,
    a: String,
    /// Display name, for the chat.
    #[serde(default)]
    n: String,
    /// bincode(PreKeyBundle), base64url.
    b: String,
    /// The one-time pass.
    k: String,
    /// My Bluetooth address (Briar-style): the other side dials it directly,
    /// no pairing. Empty where the system hides it (Android).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    bt: String,
}

#[tauri::command]
pub fn meet_qr(state: State<'_, StdMutex<AppState>>, name: Option<String>) -> Result<String, String> {
    use base64::Engine;
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let user = s.username.clone().ok_or("sign in first")?;
    let (spk, _) = s.vault.latest_signed_prekey().map_err(|e| e.to_string())?.ok_or("no keys yet — connect to a server once")?;
    let bundle = aqua_core::keys::PreKeyBundle { identity: s.identity.public(), signed_prekey: spk.public(), one_time_prekey: None };
    let dev = crate::multidev::device_id(s.identity.public().dh_pub.as_bytes());
    let card = MeetCard {
        v: 1,
        a: format!("{user}~{dev}"),
        u: user,
        n: name.unwrap_or_default().chars().take(40).collect(),
        b: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bincode::serialize(&bundle).map_err(|e| e.to_string())?),
        k: crate::mesh::issue_meet(),
        bt: crate::mesh::own_bt_address().unwrap_or_default(),
    };
    // Compact (v2): bytes in base32 capitals, so the QR uses its dense
    // alphanumeric mode — the JSON-in-base64 one was too fine to scan.
    let _ = &card.a;
    Ok(format!("AQUA:M2:{}", base32_encode(&meet_pack(&card)?)))
}

const B32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn base32_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 8 / 5 + 1);
    let (mut buf, mut bits) = (0u32, 0u32);
    for &b in data {
        buf = (buf << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            out.push(B32[((buf >> (bits - 5)) & 31) as usize] as char);
            bits -= 5;
        }
    }
    if bits > 0 {
        out.push(B32[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn base32_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 5 / 8);
    let (mut buf, mut bits) = (0u32, 0u32);
    for c in s.trim().bytes() {
        let v = B32.iter().position(|&x| x == c.to_ascii_uppercase())? as u32;
        buf = ((buf << 5) | v) & 0xFFFF;
        bits += 5;
        if bits >= 8 {
            out.push((buf >> (bits - 8)) as u8);
            bits -= 8;
        }
    }
    Some(out)
}

/// v2 bytes: 2 ‖ pass(12) ‖ bt(6, zeros = none) ‖ len+user ‖ len+name ‖ bincode(bundle).
fn meet_pack(c: &MeetCard) -> Result<Vec<u8>, String> {
    let mut out = vec![2u8];
    let pass = hex::decode(&c.k).map_err(|e| e.to_string())?;
    if pass.len() != 12 { return Err("bad pass".into()); }
    out.extend_from_slice(&pass);
    let mut bt = [0u8; 6];
    let hexs: String = c.bt.chars().filter(|x| x.is_ascii_hexdigit()).collect();
    if let Ok(b) = hex::decode(&hexs) { if b.len() == 6 { bt.copy_from_slice(&b); } }
    out.extend_from_slice(&bt);
    let u = c.u.as_bytes();
    if u.len() > 64 { return Err("name too long".into()); }
    out.push(u.len() as u8);
    out.extend_from_slice(u);
    // The display name, cut to 24 bytes on a character boundary.
    let mut n = String::new();
    for ch in c.n.chars() { if n.len() + ch.len_utf8() > 24 { break; } n.push(ch); }
    out.push(n.len() as u8);
    out.extend_from_slice(n.as_bytes());
    use base64::Engine;
    out.extend_from_slice(&base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&c.b).map_err(|e| e.to_string())?);
    Ok(out)
}

fn meet_unpack(b: &[u8]) -> Option<MeetCard> {
    use base64::Engine;
    if b.first() != Some(&2) || b.len() < 1 + 12 + 6 + 2 { return None; }
    let k = hex::encode(&b[1..13]);
    let btb = &b[13..19];
    let bt = if btb.iter().all(|x| *x == 0) { String::new() } else { btb.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(":") };
    let mut i = 19;
    let ul = *b.get(i)? as usize; i += 1;
    let u = std::str::from_utf8(b.get(i..i + ul)?).ok()?.to_string(); i += ul;
    let nl = *b.get(i)? as usize; i += 1;
    let n = std::str::from_utf8(b.get(i..i + nl)?).ok()?.to_string(); i += nl;
    let bundle = b.get(i..)?;
    Some(MeetCard { v: 2, a: String::new(), u, n, b: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bundle), k, bt })
}

/// Scanned someone's meet QR: remember their keys and pass, say hi.
/// Returns their @username (the chat's id).
#[tauri::command]
pub async fn meet_accept(app: AppHandle, state: State<'_, StdMutex<AppState>>, code: String) -> Result<String, String> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let code = code.trim();
    let mut card: MeetCard = if let Some(d) = code.strip_prefix("AQUA:M2:").or_else(|| code.strip_prefix("aqua:m2:")) {
        base32_decode(d).and_then(|b| meet_unpack(&b)).ok_or("damaged code")?
    } else {
        let d = code.strip_prefix("aqua:meet?d=").ok_or("not an Aquamarine meet code")?;
        let c: MeetCard = serde_json::from_slice(&b64.decode(d).map_err(|_| "damaged code")?).map_err(|_| "damaged code")?;
        if c.v != 1 {
            return Err("this code is from a newer app — update Aquamarine".into());
        }
        c
    };
    let bundle: aqua_core::keys::PreKeyBundle = bincode::deserialize(&b64.decode(&card.b).map_err(|_| "damaged code")?).map_err(|_| "damaged code")?;
    bundle.verify().map_err(|_| "the keys in this code don't check out")?;
    let dev = crate::multidev::device_id(bundle.identity.dh_pub.as_bytes());
    // v2 doesn't carry the device address: it follows from the keys.
    if card.v == 2 {
        card.a = format!("{}~{dev}", card.u);
    }
    if card.a != format!("{}~{dev}", card.u) || card.u.is_empty() {
        return Err("the keys in this code don't check out".into());
    }
    if state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).username.as_deref() == Some(card.u.as_str()) {
        return Err("that's your own code".into());
    }
    crate::multidev::remember_met(&card.a, bundle);
    crate::mesh::hold_meet(&card.k);
    if !card.bt.is_empty() {
        crate::mesh::add_direct(&app, &card.bt);
    }
    let hello = "👋";
    let had = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.contains_key(&card.u);
    crate::multidev::fanout(&app, &card.u, hello, true).await?;
    {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !had {
            let mut summary = summary_for(&card.u, hello, true, false);
            if !card.n.trim().is_empty() {
                summary.name = card.n.clone();
            }
            s.chats.insert(card.u.clone(), ChatBook { summary, messages: vec![text_msg_from_me(hello)] });
        } else if let Some(book) = s.chats.get_mut(&card.u) {
            book.messages.push(text_msg_from_me(hello));
        }
        s.chat_order.retain(|id| id != &card.u);
        s.chat_order.insert(0, card.u.clone());
    }
    let _ = app.emit("aqua://chats_updated", ());
    // Look for them nearby right away.
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = crate::mesh::mesh_sync_now(app2).await;
    });
    Ok(card.u)
}

// ---------- Call signaling ------------------------------------------------

/// Magic prefix for a WebRTC call signal piggybacked on the E2EE text
/// channel. Payload after the colon is caller-defined JSON (SDP offer,
/// SDP answer, ICE candidate, hangup — the frontend owns the shape).
pub const CALL_PREFIX: &str = "AQUA-CALL:v1:";

/// Control-message prefixes carried over the same E2EE text channel but
/// intercepted on receive so they never appear as chat bubbles.
pub const POLLVOTE_PREFIX: &str = "[pollvote:v1]";
pub const POLLCLOSE_PREFIX: &str = "[pollclose:v1]";
pub const SEEN_PREFIX: &str = "[seen:v1]";
/// "I compared our safety code and marked your key verified" (or took it
/// back): `{"c": <the code's hex>, "on": bool}`. Both sides marked = a
/// whole sun in the chat header (FingerprintModal.svelte).
pub const KEYOK_PREFIX: &str = "[keyok:v1]";
pub const STATUS_PREFIX: &str = "[status:v1]";
/// "Listen together" (ui/src/lib/music.ts): the host's player state —
/// track, position, play/pause — for the peers following along.
pub const LISTEN_PREFIX: &str = "[listen:v1]";
pub const REACT_PREFIX: &str = "[react:v1]";
/// Group metadata snapshot (title, members, roles, settings), fanned out
/// to members so everyone converges on the newest `version`.
/// Peer is typing (transient, 1:1). Carries no body.
pub const TYPING_PREFIX: &str = "[typing:v1]";
/// Edit a previously-sent message: JSON `{old, new}` (matched by exact text).
pub const EDIT_PREFIX: &str = "[edit:v1]";
/// Delete a previously-sent message: JSON `{text}` (matched by exact text).
pub const DEL_PREFIX: &str = "[del:v1]";
/// The sender changed their @username: JSON `{old, new}`. The chat, the
/// sessions and group memberships move to the new name.
pub const REN_PREFIX: &str = "[ren:v1]";
pub const GRPINFO_PREFIX: &str = "[grpinfo:v1]";
/// A member's own edits that don't need an admin: `{gid, tag}` (member tag,
/// when the group lets members set their own).
pub const GRPSELF_PREFIX: &str = "[grpself:v1]";
/// A join request to a group admin: `{gid, title, note}`.
pub const GRPJOIN_PREFIX: &str = "[grpjoin:v1]";
/// "I left this group": `{gid}` — everyone drops the sender from their copy.
pub const GRPLEAVE_PREFIX: &str = "[grpleave:v1]";
/// Group control (poll votes, reactions): fanned out, never stored.
pub const GRPCTL_PREFIX: &str = "[grpctl:v1]";
/// Generic chat control for UI features (event RSVPs, shared task ticks…):
/// `[ctl:v1]{"t":type,…}`. Never stored; the UI gets `aqua://ctl`.
pub const CTL_PREFIX: &str = "[ctl:v1]";
/// Group voice / video chat signalling (join, leave, offer, answer, ice).
pub const GCALL_PREFIX: &str = "[gcall:v1]";
/// A group chat message: JSON `{gid, author, body}` where `body` is the
/// usual tagged text (plain / `[reply:v1]` / `[poll:v1]` / custom emoji).
pub const GRPMSG_PREFIX: &str = "[grpmsg:v1]";
/// Channel direct messages: `{gid, user, body}` — a subscriber (`user`)
/// writes privately to a channel's admins; the admins answer in the same
/// thread. Goes to the admins and to `user` only, never to other subscribers.
pub const CDM_PREFIX: &str = "[cdm:v1]";

/// The chat of one subscriber's direct messages with a channel.
pub fn cdm_chat_id(gid: &str, user: &str) -> String { format!("dm~{gid}~{user}") }

fn parse_cdm_chat_id(id: &str) -> Option<(String, String)> {
    let rest = id.strip_prefix("dm~")?;
    let (gid, user) = rest.split_once('~')?;
    (!gid.is_empty() && !user.is_empty()).then(|| (gid.to_string(), user.to_string()))
}

/// The channel takes direct messages (an admin switched it on).
fn direct_on(g: &Group) -> bool {
    g.kind == "channel" && g.settings.extra.get("direct").and_then(|v| v.as_bool()).unwrap_or(false)
}

/// Make sure the direct-messages chat exists here.
fn ensure_cdm_book(s: &mut AppState, g: &Group, user: &str) -> String {
    let id = cdm_chat_id(&g.id, user);
    let me = s.username.clone().unwrap_or_default();
    // Names without words, so they read the same in every language.
    let name = if user == me { format!("✉ {}", g.title) } else { format!("{user} → {}", g.title) };
    match s.chats.get_mut(&id) {
        Some(b) => { b.summary.name = name; }
        None => {
            let mut summary = crate::state::summary_for(&id, "", false, false);
            summary.name = name;
            summary.letter = g.title.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "#".into());
            if !g.gradient.is_empty() { summary.gradient = g.gradient.clone(); }
            s.chats.insert(id.clone(), crate::state::ChatBook { summary, messages: Vec::new() });
            s.chat_order.insert(0, id.clone());
        }
    }
    id
}

/// Open (create) my direct-messages chat with a channel; admins open a
/// subscriber's thread with `user`.
#[tauri::command]
pub fn channel_dm_open(state: State<'_, StdMutex<AppState>>, gid: String, user: Option<String>) -> Result<String, String> {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let me = s.username.clone().ok_or("not registered")?;
    let g = s.groups.get(&gid).cloned().ok_or("unknown channel")?;
    if !direct_on(&g) { return Err("This channel doesn't take direct messages.".into()); }
    let user = user.filter(|u| !u.is_empty()).unwrap_or_else(|| me.clone());
    if user != me && !g.is_admin(&me) { return Err("not an admin".into()); }
    if g.is_banned(&user) { return Err("banned".into()); }
    Ok(ensure_cdm_book(&mut s, &g, &user))
}

/// Send a direct message in a channel's thread (`dm~gid~user`).
async fn channel_dm_send(app: &AppHandle, chat_id: &str, text: &str) -> Result<SendResult, String> {
    let (gid, user) = parse_cdm_chat_id(chat_id).ok_or("bad chat")?;
    let state: State<'_, StdMutex<AppState>> = app.state();
    let (me, g, out) = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let me = s.username.clone().ok_or("not registered")?;
        let g = s.groups.get(&gid).cloned().ok_or("unknown channel")?;
        if !direct_on(&g) { return Err("This channel doesn't take direct messages.".into()); }
        if g.is_banned(&me) || (user != me && !g.is_admin(&me)) { return Err("You can't write here.".into()); }
        ensure_cdm_book(&mut s, &g, &user);
        let msg = text_msg_from_me(text);
        let out = SendResult { id: msg.id.clone(), time: msg.time.clone() };
        push_own_message(&mut s, chat_id, msg, text);
        (me, g, out)
    };
    let wire = format!("{CDM_PREFIX}{}", serde_json::json!({ "gid": gid, "user": user, "body": text }));
    let mut to: Vec<String> = g.members.iter().filter(|m| g.is_admin(&m.username)).map(|m| m.username.clone()).collect();
    if !to.contains(&user) { to.push(user.clone()); }
    for m in to.iter().filter(|m| **m != me) {
        if let Err(e) = deliver_to_member(app, m, &wire).await {
            tracing::warn!(member = %m, %e, "channel dm: delivery failed");
        }
    }
    crate::multidev::sync_raw(app, &wire).await;
    Ok(out)
}

/// Send a raw control payload to a peer over the E2EE session WITHOUT
/// recording it as a chat message. Used for poll votes and read
/// receipts. No-op-safe: fails quietly if there's no live session.
#[tauri::command]
pub async fn send_control(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    peer_id: String,
    payload: String,
) -> Result<(), String> {
    {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if s.chats.get(&peer_id).map(|c| !c.summary.live).unwrap_or(true) {
            return Ok(()); // nothing to do without a live session
        }
        if s.transport.is_none() { return Ok(()); }
    }
    // Edits / deletions of my messages show on my other devices too.
    let sync = payload.starts_with(EDIT_PREFIX) || payload.starts_with(DEL_PREFIX) || payload.starts_with(CTL_PREFIX);
    crate::multidev::fanout(&app, &peer_id, &payload, sync).await
}

// ---------- Groups / supergroups / channels --------------------------------

/// Deliver a payload to one member over the E2EE session, establishing a
/// fresh session via X3DH if none exists yet (the payload rides as the
/// initial message). Used for group fan-out.
async fn deliver_to_member(app: &AppHandle, member: &str, payload: &str) -> Result<(), String> {
    // Every device of the member (each has its own session).
    crate::multidev::fanout(app, member, payload, false).await
}

#[tauri::command]
pub fn list_groups(state: State<'_, StdMutex<AppState>>) -> Result<Vec<Group>, String> {
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    Ok(s.groups.values().cloned().collect())
}

/// Create a group / supergroup / channel. Fans out the initial `[grpinfo]`
/// snapshot to every member (which also establishes sessions with them).
#[tauri::command]
pub async fn create_group(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    kind: String,
    title: String,
    description: String,
    members: Vec<String>,
) -> Result<Group, String> {
    let me = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.username.clone().ok_or("not registered")?
    };
    let id = format!("grp_{}", crate::state::uuid_like());
    let (_, gradient) = gradient_for(&title);

    let mut member_list = vec![GroupMember { username: me.clone(), role: "owner".into(), extra: Default::default() }];
    for u in &members {
        let u = u.trim().to_lowercase();
        if !u.is_empty() && u != me && !member_list.iter().any(|m| m.username == u) {
            member_list.push(GroupMember { username: u, role: "member".into(), extra: Default::default() });
        }
    }

    let group = Group {
        id: id.clone(),
        kind: kind.clone(),
        title: title.trim().to_string(),
        description: description.trim().to_string(),
        gradient,
        owner: me.clone(),
        members: member_list,
        settings: GroupSettings::default(),
        created_at: hhmm_now(),
        version: 1,
        extra: Default::default(),
    };

    // Persist + surface as a chat locally.
    {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.groups.insert(id.clone(), group.clone());
        save_groups(&s.data_dir, &s.groups);
        if !s.chats.contains_key(&id) {
            s.chats.insert(id.clone(), ChatBook {
                summary: group_summary(&group, &group.description),
                messages: Vec::new(),
            });
            s.chat_order.insert(0, id.clone());
        }
    }

    // Fan the snapshot out to the other members.
    let snapshot = format!("{GRPINFO_PREFIX}{}", serde_json::to_string(&group).unwrap_or_default());
    for m in group.members.iter().filter(|m| m.username != me) {
        if let Err(e) = deliver_to_member(&app, &m.username, &snapshot).await {
            tracing::warn!(member = %m.username, %e, "create_group: snapshot delivery failed");
        }
    }
    crate::multidev::sync_raw(&app, &snapshot).await;

    let _ = app.emit("aqua://chats_updated", ());
    let _ = app.emit("aqua://groups_updated", ());
    Ok(group)
}

/// Replace a group's metadata (title / settings / members / roles) and fan
/// the new snapshot out. Only owner/admins may call it meaningfully.
#[tauri::command]
pub async fn update_group(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    group: Group,
) -> Result<Group, String> {
    save_group_update(app, state, group, None).await
}

const TRANSFER_PREFIX: &str = "[ownership-accept:v1]";

async fn save_group_update(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    group: Group,
    transfer: Option<(&str, &str)>,
) -> Result<Group, String> {
    let (me, mut next) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (s.username.clone().ok_or("not registered")?, group)
    };
    next.version += 1;

    // Recipients = union of old + new members (so removed members are told).
    let mut recipients: Vec<String> = next.members.iter().map(|m| m.username.clone()).collect();
    {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(old) = s.groups.get(&next.id) {
            for key in ["discussion_group", "discussion_channel", "discussion_history"] {
                if old.settings.extra.get(key) != next.settings.extra.get(key) { return Err("use discussion settings to change the link".into()); }
            }
            if old.kind == "channel" && me != old.owner
                && old.settings.extra.get("own_post_edits") != next.settings.extra.get("own_post_edits") {
                return Err("only the channel owner can set the edit policy".into());
            }
            let old_offer = old.extra.get("ownership_offer");
            let new_offer = next.extra.get("ownership_offer");
            if old.kind == "community" {
                if old_offer != new_offer && me != old.owner { return Err("only the owner can offer ownership".into()); }
                if old.owner != next.owner {
                    let (actor, offer) = transfer.ok_or("ownership transfer requires acceptance")?;
                    let value = old_offer.ok_or("ownership offer expired")?;
                    if me != old.owner || actor != next.owner || !old.is_member(actor) || old.is_banned(actor)
                        || value["id"].as_str() != Some(offer) || value["to"].as_str() != Some(actor)
                        || value["expires"].as_i64().unwrap_or(0) <= crate::state::now_at().unwrap_or(i64::MAX)
                        || next.version != old.version + 1 {
                        return Err("ownership offer expired".into());
                    }
                }
            }
            if !crate::state::accept_group_snapshot(Some(old), &next, &me) {
                return Err("group update is not allowed".into());
            }
            for m in &old.members {
                if !recipients.contains(&m.username) { recipients.push(m.username.clone()); }
            }
        }
        s.groups.insert(next.id.clone(), next.clone());
        save_groups(&s.data_dir, &s.groups);
        if let Some(book) = s.chats.get_mut(&next.id) {
            book.summary.name = next.title.clone();
            book.summary.gradient = next.gradient.clone();
            book.summary.channel = next.kind == "channel";
        }
    }

    let snapshot = format!("{GRPINFO_PREFIX}{}", serde_json::to_string(&next).unwrap_or_default());
    for m in recipients.iter().filter(|u| *u != &me) {
        if let Err(e) = deliver_to_member(&app, m, &snapshot).await {
            tracing::warn!(member = %m, %e, "update_group: snapshot delivery failed");
        }
    }
    crate::multidev::sync_raw(&app, &snapshot).await;

    let _ = app.emit("aqua://chats_updated", ());
    let _ = app.emit("aqua://groups_updated", ());
    Ok(next)
}

#[tauri::command]
pub async fn community_offer(
    app: AppHandle, state: State<'_, StdMutex<AppState>>, gid: String, to: String,
) -> Result<Group, String> {
    let mut group = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let group = s.groups.get(&gid).ok_or("unknown community")?;
        if group.kind != "community" || s.username.as_deref() != Some(group.owner.as_str())
            || group.owner == to || !group.is_member(&to) || group.is_banned(&to) {
            return Err("ownership can only be offered to an active member".into());
        }
        group.clone()
    };
    group.extra.insert("ownership_offer".into(), serde_json::json!({
        "id": crate::state::uuid_like(), "to": to,
        "expires": crate::state::now_at().ok_or("clock unavailable")? + 86_400_i64
    }));
    save_group_update(app, state, group, None).await
}

#[tauri::command]
pub async fn community_accept(
    app: AppHandle, state: State<'_, StdMutex<AppState>>, gid: String,
) -> Result<(), String> {
    let (owner, id) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let group = s.groups.get(&gid).ok_or("unknown community")?;
        let me = s.username.as_deref().ok_or("not registered")?;
        let offer = group.extra.get("ownership_offer").ok_or("no ownership offer")?;
        if group.kind != "community" || offer["to"].as_str() != Some(me) || !group.is_member(me)
            || group.is_banned(me) || offer["expires"].as_i64().unwrap_or(0) <= crate::state::now_at().unwrap_or(i64::MAX) {
            return Err("ownership offer expired".into());
        }
        (group.owner.clone(), offer["id"].as_str().ok_or("invalid offer")?.to_owned())
    };
    let body = format!("{TRANSFER_PREFIX}{id}");
    let wire = format!("{GRPCTL_PREFIX}{}", serde_json::json!({ "gid": gid, "body": body }));
    deliver_to_member(&app, &owner, &wire).await
}

async fn accept_ownership(app: AppHandle, gid: String, actor: String, id: String) {
    let state: State<'_, StdMutex<AppState>> = app.state();
    let mut group = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(group) = s.groups.get(&gid) else { return };
        if group.kind != "community" || s.username.as_deref() != Some(group.owner.as_str()) { return; }
        group.clone()
    };
    for member in &mut group.members {
        if member.username == group.owner { member.role = "admin".into(); }
        if member.username == actor { member.role = "owner".into(); }
    }
    group.owner.clone_from(&actor);
    group.extra.remove("ownership_offer");
    if let Err(e) = save_group_update(app.clone(), state, group, Some((&actor, &id))).await {
        tracing::debug!(%e, "ownership transfer ignored");
    }
}

#[tauri::command]
pub fn link_discussion(app: AppHandle, state: State<'_, StdMutex<AppState>>, channel: String, discussion: Option<String>) -> Result<Group, String> {
    let (me, snapshots) = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let me = s.username.clone().ok_or("not registered")?;
        let mut post = s.groups.get(&channel).filter(|g| g.kind == "channel" && g.owner == me)
            .cloned().ok_or("only the channel owner can link a discussion")?;
        let previous = post.settings.extra.get("discussion_group").and_then(|v| v.as_str()).map(str::to_owned);
        if previous == discussion { return Ok(post); }
        let candidate = discussion.as_ref().map(|id| {
            s.groups.get(id).filter(|g| matches!(g.kind.as_str(), "group" | "supergroup") && g.owner == me
                && g.settings.extra.get("discussion_channel").and_then(|v| v.as_str()).is_none_or(|c| c == channel))
                .cloned().ok_or("select a group you own which is available for linking")
        }).transpose()?;
        let mut snapshots = Vec::new();
        let now = crate::state::msg_secs();
        if let Some(previous) = previous {
            let history = post.settings.extra.entry("discussion_history").or_insert_with(|| serde_json::json!([]));
            if let Some(items) = history.as_array_mut() {
                items.push(serde_json::json!({ "group": previous, "through": now }));
            }
            if let Some(mut group) = s.groups.get(&previous).filter(|g| g.owner == me).cloned() {
                group.settings.extra.remove("discussion_channel");
                group.version += 1;
                snapshots.push(group);
            }
        }
        post.settings.extra.remove("discussion_group");
        if let Some(mut group) = candidate {
            post.settings.extra.insert("discussion_group".into(), serde_json::json!(group.id));
            group.settings.extra.insert("discussion_channel".into(), serde_json::json!(channel));
            group.settings.extra.insert("comments".into(), serde_json::json!(true));
            group.version += 1;
            snapshots.push(group);
        }
        post.version += 1;
        snapshots.push(post);
        for group in &snapshots { s.groups.insert(group.id.clone(), group.clone()); }
        save_groups(&s.data_dir, &s.groups);
        (me, snapshots)
    };
    for group in &snapshots {
        let wire = format!("{GRPINFO_PREFIX}{}", serde_json::to_string(group).map_err(|e| e.to_string())?);
        let recipients = group.members.iter().filter(|m| m.username != me).map(|m| m.username.clone()).collect();
        group_outbox(&app).send((recipients, wire)).map_err(|_| "the sending queue stopped".to_owned())?;
    }
    let _ = app.emit("aqua://groups_updated", ());
    snapshots.into_iter().last().ok_or_else(|| "unknown channel".into())
}

/// Leave a group locally and drop its chat. (Other members keep it; they'll
/// simply stop receiving from us.)
#[tauri::command]
pub async fn leave_group(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    gid: String,
) -> Result<(), String> {
    let (me, others) = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let me = s.username.clone().unwrap_or_default();
        let others: Vec<String> = s.groups.get(&gid)
            .map(|g| g.members.iter().map(|m| m.username.clone()).filter(|u| u != &me).collect())
            .unwrap_or_default();
        s.groups.remove(&gid);
        save_groups(&s.data_dir, &s.groups);
        s.chats.remove(&gid);
        s.chat_order.retain(|id| id != &gid);
        (me, others)
    };
    let wire = format!("{GRPLEAVE_PREFIX}{}", serde_json::json!({ "gid": gid }));
    for u in others.iter().filter(|u| *u != &me) {
        let _ = deliver_to_member(&app, u, &wire).await;
    }
    let _ = app.emit("aqua://chats_updated", ());
    let _ = app.emit("aqua://groups_updated", ());
    Ok(())
}

/// Set my own member tag in a group (Telegram's member tags / "prefix").
/// Allowed when the group lets members edit their own tags, or I'm an admin.
#[tauri::command]
pub async fn group_set_my_tag(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    gid: String,
    tag: String,
) -> Result<(), String> {
    let tag: String = tag.trim().chars().take(24).collect();
    let (me, recipients) = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let me = s.username.clone().ok_or("not registered")?;
        let g = s.groups.get_mut(&gid).ok_or("unknown group")?;
        if g.perm("edit_own_tags") == "admins" && !g.is_admin(&me) {
            return Err("Only admins can set member tags in this group".into());
        }
        if let Some(m) = g.members.iter_mut().find(|m| m.username == me) {
            m.extra.insert("tag".into(), serde_json::Value::String(tag.clone()));
        }
        let recipients: Vec<String> = g.members.iter().map(|m| m.username.clone()).filter(|u| u != &me).collect();
        save_groups(&s.data_dir, &s.groups);
        (me, recipients)
    };
    let wire = format!("{GRPSELF_PREFIX}{}", serde_json::json!({ "gid": gid, "tag": tag }));
    for u in recipients.iter().filter(|u| *u != &me) {
        let _ = deliver_to_member(&app, u, &wire).await;
    }
    let _ = app.emit("aqua://groups_updated", ());
    Ok(())
}

/// Ask a group's admin to let me in (from a server tag / public link).
#[tauri::command]
pub async fn group_request_join(
    app: AppHandle,
    gid: String,
    admin: String,
    title: String,
    note: String,
) -> Result<(), String> {
    let note: String = note.chars().take(200).collect();
    let wire = format!("{GRPJOIN_PREFIX}{}", serde_json::json!({ "gid": gid, "title": title, "note": note }));
    deliver_to_member(&app, &admin, &wire).await
}

/// Send a message to a group by fanning it out to every other member.
#[tauri::command]
pub async fn group_send(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    gid: String,
    body: String,
    silent: Option<bool>,
    as_gid: Option<String>,
) -> Result<SendResult, String> {
    let silent = silent.unwrap_or(false);
    let (me, group, room, as_of) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let g = s.groups.get(&gid).cloned().ok_or("unknown group")?;
        let room = crate::state::resolve_room(&g, s.active_rooms.get(&gid).map(String::as_str));
        let me = s.username.clone().ok_or("not registered")?;
        // "Send as": this group itself, or another group / channel I run.
        let as_of = match as_gid.as_deref().filter(|x| !x.is_empty()) {
            Some(a) => {
                let og = s.groups.get(a).ok_or("unknown group to send as")?;
                if !og.is_admin(&me) { return Err("Only its admins can write as it.".into()); }
                let name = og.settings.public_link.trim().trim_start_matches('@').to_string();
                let kind = match og.kind.as_str() { "channel" => "channel", "supergroup" => "supergroup", _ => "group" };
                Some(serde_json::json!({ "gid": og.id, "title": og.title, "kind": kind, "name": name }))
            }
            None => None,
        };
        (me, g, room, as_of)
    };

    // Permission: the same rule every receiver applies (state.rs may_post).
    if !crate::state::may_post_in(&group, &me, &body, room.as_ref()) {
        return Err("You can't post this here.".into());
    }
    let room_id = room.map(|r| r.id);

    let post_id = format!("p-{}", crate::state::uuid_like());
    // Local echo.
    let out = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (kind, mut meta) = crate::state::classify_full(&body, room_id.clone());
        if let Some(a) = &as_of {
            let mut a = a.clone();
            a["ok"] = serde_json::Value::Bool(true);
            meta.get_or_insert_with(Default::default).as_ = Some(a);
        }
        meta.get_or_insert_with(Default::default).post_id = Some(post_id.clone());
        let msg = ChatMessage {
            meta,
            id: format!("m-{}", crate::state::uuid_like()),
            from: me.clone(),
            time: hhmm_now(),
            at: crate::state::now_at(),
            kind,
        };
        let out = (msg.id.clone(), msg.time.clone());
        if let Some(book) = s.chats.get_mut(&gid) {
            book.summary.preview = preview_for(&msg.kind);
            book.summary.preview_by_me = true;
            book.summary.preview_from = None;
            book.summary.time = msg.time.clone();
            book.messages.push(msg);
        }
        if let Some(pos) = s.chat_order.iter().position(|id| id == &gid) {
            if pos > 0 { s.chat_order.remove(pos); s.chat_order.insert(0, gid.clone()); }
        }
        out
    };

    // The message shows in the chat now — not after it has gone to every
    // member's every device one by one (seconds in a big group).
    let _ = app.emit("aqua://own_sent", serde_json::json!({ "peer_id": gid }));

    // Fan out in the background, to all members at once.
    // `sil`: a silent post (the channel's 🔔 off) — no sound, no notification.
    // `as`: sent as a group / channel; older apps don't know the field and
    // show the real sender, which is safe.
    let mut env = serde_json::json!({ "gid": gid, "author": me, "body": body, "room": room_id, "post_id": post_id });
    if silent { env["sil"] = serde_json::Value::Bool(true); }
    if let Some(a) = as_of { env["as"] = a; }
    let wire = format!("{GRPMSG_PREFIX}{env}");
    let members: Vec<String> = group.members.iter().filter(|m| m.username != me).map(|m| m.username.clone()).collect();
    group_outbox(&app).send((members, wire)).map_err(|_| "the sending queue stopped".to_string())?;

    Ok(SendResult { id: out.0, time: out.1 })
}

/// Group messages go out from one queue, in the order they were sent (two
/// quick messages never arrive swapped): each to all members at once.
type GroupJob = (Vec<String>, String);
fn group_outbox(app: &AppHandle) -> tokio::sync::mpsc::UnboundedSender<GroupJob> {
    static TX: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<GroupJob>> = std::sync::OnceLock::new();
    TX.get_or_init(|| {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<GroupJob>();
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            while let Some((members, wire)) = rx.recv().await {
                let sends = members.iter().map(|m| {
                    let (app, wire) = (&app, &wire);
                    async move {
                        if let Err(e) = deliver_to_member(app, m, wire).await {
                            tracing::warn!(member = %m, %e, "group_send: delivery failed");
                        }
                    }
                });
                futures_util::future::join_all(sends).await;
                crate::multidev::sync_raw(&app, &wire).await;
            }
        });
        tx
    })
    .clone()
}

/// The room the UI has open in a supergroup: group sends without an
/// explicit room (text, files, stickers, polls) go there.
#[tauri::command]
pub fn set_group_room(state: State<'_, StdMutex<AppState>>, gid: String, room: String) -> Result<(), String> {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if room.is_empty() { s.active_rooms.remove(&gid); } else { s.active_rooms.insert(gid, room); }
    Ok(())
}

/// A `[ctl:v1]` control to the owner and admins of a group only (channel
/// view receipts: subscribers tell the admins, nobody else).
#[tauri::command]
pub async fn group_control_admins(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    gid: String,
    body: String,
) -> Result<(), String> {
    if !body.starts_with(CTL_PREFIX) || body.len() > 8 * 1024 {
        return Err("unsupported group control".into());
    }
    let (me, group) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let g = s.groups.get(&gid).cloned().ok_or("unknown group")?;
        (s.username.clone().ok_or("not registered")?, g)
    };
    if !group.is_member(&me) || group.is_banned(&me) {
        return Err("not a member".into());
    }
    let wire = format!("{GRPCTL_PREFIX}{}", serde_json::json!({ "gid": gid, "body": body }));
    for m in group.members.iter().filter(|m| m.username != me && group.is_admin(&m.username)) {
        if let Err(e) = deliver_to_member(&app, &m.username, &wire).await {
            tracing::warn!(member = %m.username, %e, "group_control_admins: delivery failed");
        }
    }
    Ok(())
}

/// Send a group control payload (a poll vote, a reaction) to every member.
/// Nothing is stored in the chat — receivers turn it into the same event a
/// 1:1 control message would raise, tagged with the group id.
#[tauri::command]
pub async fn group_control(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    gid: String,
    body: String,
) -> Result<(), String> {
    if !(body.starts_with(POLLVOTE_PREFIX) || body.starts_with(REACT_PREFIX) || body.starts_with(POLLCLOSE_PREFIX)
        || body.starts_with(EDIT_PREFIX) || body.starts_with(DEL_PREFIX) || body.starts_with(TYPING_PREFIX)
        || body.starts_with(GCALL_PREFIX) || body.starts_with(CTL_PREFIX)) {
        return Err("unsupported group control".into());
    }
    let (me, group) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let g = s.groups.get(&gid).cloned().ok_or("unknown group")?;
        (s.username.clone().ok_or("not registered")?, g)
    };
    if !group.is_member(&me) || group.is_banned(&me) {
        return Err("not a member".into());
    }
    let wire = format!("{GRPCTL_PREFIX}{}", serde_json::json!({ "gid": gid, "body": body }));
    for m in group.members.iter().filter(|m| m.username != me) {
        if let Err(e) = deliver_to_member(&app, &m.username, &wire).await {
            tracing::warn!(member = %m.username, %e, "group_control: delivery failed");
        }
    }
    Ok(())
}

/// Group-call signalling to ONE member (offer / answer / ICE). Same wire as
/// `group_control`, so the receiver checks membership the same way.
#[tauri::command]
pub async fn group_control_to(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    gid: String,
    to: String,
    body: String,
) -> Result<(), String> {
    if !body.starts_with(GCALL_PREFIX) {
        return Err("unsupported group control".into());
    }
    let ok = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let me = s.username.clone().unwrap_or_default();
        s.groups.get(&gid).map(|g| g.is_member(&me) && g.is_member(&to)).unwrap_or(false)
    };
    if !ok {
        return Err("not a member".into());
    }
    let wire = format!("{GRPCTL_PREFIX}{}", serde_json::json!({ "gid": gid, "body": body }));
    deliver_to_member(&app, &to, &wire).await
}

/// Handle a decrypted group control payload (info snapshot or message).
/// Returns true if the text was a group payload and was consumed.
pub fn route_group_payload_pub(app: &AppHandle, from: &str, text: &str) -> bool {
    route_group_payload(app, from, text)
}

/// A message (or an edit / deletion) I sent to `to` from another device.
pub fn own_device_message(app: &AppHandle, to: &str, inner: &str) {
    let state: State<'_, StdMutex<AppState>> = app.state();
    let Ok(mut s) = state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) else { return };
    let me = s.username.clone().unwrap_or_default();
    if let Some(body) = inner.strip_prefix(EDIT_PREFIX) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let old = v.get("old").and_then(|x| x.as_str()).unwrap_or("");
            let new = v.get("new").and_then(|x| x.as_str()).unwrap_or("");
            if !old.is_empty() { apply_edit_at(&mut s, to, &me, old, new, v.get("at").and_then(|x| x.as_i64()), None); }
        }
        drop(s);
        let _ = app.emit("aqua://chats_updated", ());
        return;
    }
    if let Some(body) = inner.strip_prefix(DEL_PREFIX) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let t = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
            // The peer's message, deleted for both from my other device.
            let author = v.get("author").and_then(|x| x.as_str()).filter(|a| *a == to).unwrap_or(me.as_str()).to_string();
            if !t.is_empty() { apply_delete_at(&mut s, to, &author, t, v.get("at").and_then(|x| x.as_i64())); }
        }
        drop(s);
        let _ = app.emit("aqua://chats_updated", ());
        return;
    }
    if let Some(body) = inner.strip_prefix(CTL_PREFIX) {
        drop(s);
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let _ = app.emit("aqua://ctl", serde_json::json!({ "from": me, "chat": to, "body": v, "own": true }));
        }
        return;
    }
    if let Some(body) = inner.strip_prefix(crate::autodelete::TTL_PREFIX) {
        crate::autodelete::handle_control(&mut s, to, body, "");
        drop(s);
        let _ = app.emit("aqua://chats_updated", ());
        let _ = app.emit("aqua://own_sent", serde_json::json!({ "peer_id": to }));
        return;
    }
    // Something "to me" from my own other device isn't a chat with myself.
    if to == me || to.is_empty() { return; }
    // Per-device state (typing, read marks, presence…) isn't mirrored.
    for p in [CALL_PREFIX, POLLVOTE_PREFIX, POLLCLOSE_PREFIX, SEEN_PREFIX, STATUS_PREFIX, REACT_PREFIX, TYPING_PREFIX, LISTEN_PREFIX, KEYOK_PREFIX] {
        if inner.starts_with(p) { return; }
    }
    if !s.chats.contains_key(to) {
        let mut summary = crate::state::summary_for(to, "", true, false);
        summary.live = true;
        s.chats.insert(to.to_string(), ChatBook { summary, messages: Vec::new() });
        s.chat_order.retain(|id| id != to);
        s.chat_order.insert(0, to.to_string());
    }
    let msg = text_msg_from_me(inner);
    push_own_message(&mut s, to, msg, inner);
    drop(s);
    let _ = app.emit("aqua://chats_updated", ());
    let _ = app.emit("aqua://own_sent", serde_json::json!({ "peer_id": to }));
}

fn route_group_payload(app: &AppHandle, from: &str, text: &str) -> bool {
    if let Some(body) = text.strip_prefix(CDM_PREFIX) {
        let state: State<'_, StdMutex<AppState>> = app.state();
        let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
        let (gid, user, inner) = (v["gid"].as_str().unwrap_or(""), v["user"].as_str().unwrap_or(""), v["body"].as_str().unwrap_or(""));
        if gid.is_empty() || user.is_empty() || inner.is_empty() || inner.len() > 16 * 1024 { return true; }
        let (chat, time, preview, scope) = {
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let me = s.username.clone().unwrap_or_default();
            let Some(g) = s.groups.get(gid).cloned() else { return true };
            // The subscriber themselves or an admin wrote it; it's for me
            // as an admin, or as that subscriber.
            let sender_ok = (from == user && !g.is_banned(user)) || g.is_admin(from);
            let mine_to_see = me == user || g.is_admin(&me);
            if !direct_on(&g) || !sender_ok || !mine_to_see { return true; }
            let chat = ensure_cdm_book(&mut s, &g, user);
            let time = hhmm_now();
            let preview = if from == me {
                push_own_message(&mut s, &chat, text_msg_from_me(inner), inner);
                None
            } else {
                let (kind, mut meta) = crate::state::classify_full(inner, None);
                if let Some(key) = mention_key(&me, from, inner) {
                    meta.get_or_insert_with(Default::default).unread_ping = Some(key);
                }
                let preview = preview_for(&kind);
                if let Some(book) = s.chats.get_mut(&chat) {
                    book.messages.push(ChatMessage { meta, id: format!("d-{}", crate::state::uuid_like()), from: from.to_string(), time: time.clone(), at: crate::state::now_at(), kind });
                    book.summary.preview = preview.clone();
                    book.summary.preview_by_me = false;
                    book.summary.time = time.clone();
                    book.summary.unread += 1;
                }
                if let Some(pos) = s.chat_order.iter().position(|id| *id == chat) {
                    if pos > 0 { s.chat_order.remove(pos); s.chat_order.insert(0, chat.clone()); }
                }
                Some(preview)
            };
            (chat, time, preview, notification_scope(&s))
        };
        if let Some(preview) = preview {
            crate::bgnotify::incoming(app, &chat, &preview, from, inner, &scope);
            let _ = app.emit("aqua://incoming", IncomingEventPayload { account_scope: Some(scope), preview: Some(preview), peer_id: chat, text: inner.to_string(), time, is_new_chat: false });
        } else {
            let _ = app.emit("aqua://own_sent", serde_json::json!({ "peer_id": chat }));
        }
        let _ = app.emit("aqua://chats_updated", ());
        return true;
    }
    if let Some(body) = text.strip_prefix(GRPINFO_PREFIX) {
        let state: State<'_, StdMutex<AppState>> = app.state();
        if let Ok(g) = serde_json::from_str::<Group>(body) {
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // Only the group's admins may change it, never backwards in time.
            let accept = crate::state::accept_group_snapshot(s.groups.get(&g.id), &g, from);
            if !accept {
                tracing::warn!(%from, gid = %g.id, "rejected group snapshot from non-admin / stale");
            }
            // Removed from the group → drop it locally.
            let me = s.username.clone().unwrap_or_default();
            if accept && !g.is_member(&me) {
                s.groups.remove(&g.id);
                save_groups(&s.data_dir, &s.groups);
                s.chats.remove(&g.id);
                s.chat_order.retain(|id| id != &g.id);
                drop(s);
                let _ = app.emit("aqua://chats_updated", ());
                let _ = app.emit("aqua://groups_updated", ());
                return true;
            }
            if accept {
                let is_new = !s.chats.contains_key(&g.id);
                if let Some(book) = s.chats.get_mut(&g.id) {
                    book.summary.name = g.title.clone();
                    book.summary.gradient = g.gradient.clone();
                    book.summary.channel = g.kind == "channel";
                } else {
                    s.chats.insert(g.id.clone(), ChatBook {
                        summary: group_summary(&g, &g.description),
                        messages: Vec::new(),
                    });
                    s.chat_order.insert(0, g.id.clone());
                }
                s.groups.insert(g.id.clone(), g);
                save_groups(&s.data_dir, &s.groups);
                drop(s);
                if is_new { let _ = app.emit("aqua://chats_updated", ()); }
                let _ = app.emit("aqua://groups_updated", ());
            }
        }
        return true;
    }

    if let Some(body) = text.strip_prefix(GRPMSG_PREFIX) {
        let state: State<'_, StdMutex<AppState>> = app.state();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let gid = v.get("gid").and_then(|x| x.as_str()).unwrap_or("").to_string();
            // The author is whoever's E2EE session delivered it — a claimed
            // "author" field can't impersonate someone else.
            let author = from.to_string();
            let inner = v.get("body").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let post_id = v["post_id"].as_str().filter(|id| post_id_ok(id));
            let silent = v.get("sil").and_then(|x| x.as_bool()) == Some(true);
            if gid.is_empty() { return true; }
            // The same post / comment can reach this device twice (the relay
            // and a copy synced from my other device, a resend after a
            // reconnect): it showed twice in the chat, the thread and Replies.
            if post_id.is_none() && group_repeat(&gid, &author, &inner) { return true; }
            let time = hhmm_now();
            let (mine, preview, scope) = {
                let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                // Only accept messages for groups we know about, from members
                // who are allowed to post this (in this room).
                let room = match s.groups.get(&gid) {
                    Some(g) => {
                        let room = crate::state::resolve_room(g, v.get("room").and_then(|x| x.as_str()));
                        if !crate::state::may_post_in(g, &author, &inner, room.as_ref()) { return true; }
                        room
                    }
                    None => return true,
                };
                let is_comment = inner.starts_with(crate::state::COMMENT_PREFIX);
                let (kind, mut meta) = crate::state::classify_full(&inner, room.map(|r| r.id));
                if let Some(key) = s.username.as_deref().filter(|me| *me != author)
                    .and_then(|me| mention_key(me, &author, &inner)) {
                    meta.get_or_insert_with(Default::default).unread_ping = Some(key);
                }
                if let Some(id) = post_id {
                    if s.chats.get(&gid).is_some_and(|book| book.messages.iter().any(|msg| {
                        msg.from == author && msg.meta.as_ref().and_then(|m| m.post_id.as_deref()) == Some(id)
                    })) { return true; }
                    meta.get_or_insert_with(Default::default).post_id = Some(id.to_owned());
                }
                // "Sent as": this group itself only from one of its admins
                // (checked here, `ok`); another group / channel is checked
                // by the UI against its public @name's owner.
                if let Some(a) = v.get("as").filter(|a| a.get("gid").and_then(|x| x.as_str()).is_some_and(|x| x.starts_with("grp_"))) {
                    let agid = a["gid"].as_str().unwrap_or("");
                    // Checked: the title is the one I know, not the claimed one.
                    let (ok, known) = match s.groups.get(agid) {
                        Some(og) => (og.is_admin(&author), Some(og.title.clone())),
                        None => (false, None),
                    };
                    let mut a = serde_json::json!({
                        "gid": agid,
                        "title": known.unwrap_or_else(|| a.get("title").and_then(|x| x.as_str()).unwrap_or("").chars().take(64).collect::<String>()),
                        "kind": a.get("kind").and_then(|x| x.as_str()).unwrap_or("channel"),
                        "name": a.get("name").and_then(|x| x.as_str()).unwrap_or(""),
                    });
                    a["ok"] = serde_json::Value::Bool(ok);
                    meta.get_or_insert_with(Default::default).as_ = Some(a);
                }
                let preview = preview_for(&kind);
                let s_me = s.username.clone();
                let mine = s_me.as_deref() == Some(author.as_str());
                if let Some(book) = s.chats.get_mut(&gid) {
                    book.messages.push(ChatMessage {
                        meta,
                        id: format!("g-{}", crate::state::uuid_like()),
                        from: author.clone(),
                        time: time.clone(),
                        at: crate::state::now_at(),
                        kind,
                    });
                    // A comment under a channel post lives in its thread: it
                    // isn't the channel's last message, nor its unread.
                    if !is_comment {
                        book.summary.preview = preview.clone();
                        // Posted from another device of mine: it's my message.
                        book.summary.preview_by_me = mine;
                        book.summary.preview_from = if mine { None } else { Some(author.clone()) };
                        book.summary.time = time.clone();
                        if !mine { book.summary.unread += 1; }
                    }
                }
                if let Some(pos) = s.chat_order.iter().position(|id| id == &gid).filter(|_| !is_comment) {
                    if pos > 0 { s.chat_order.remove(pos); s.chat_order.insert(0, gid.clone()); }
                }
                if let Some(me) = s_me.as_deref().filter(|me| *me != author.as_str()) {
                    let me = me.to_string();
                    let gname = s.groups.get(&gid).map(|g| g.title.clone()).unwrap_or_default();
                    if let Some(note) = reply_note(&me, &author, &gname, &inner) {
                        push_replies(&mut s, note, &time);
                        let _ = app.emit("aqua://incoming", IncomingEventPayload { account_scope: None, preview: None,
                            peer_id: crate::state::REPLIES_ID.into(), text: format!("@{author}: {}", reply_text(&inner)), time: time.clone(), is_new_chat: false,
                        });
                    }
                }
                (mine, (!silent).then(|| format!("@{author}: {preview}")), notification_scope(&s))
            };
            if mine {
                let _ = app.emit("aqua://chats_updated", ());
                let _ = app.emit("aqua://own_sent", serde_json::json!({ "peer_id": gid }));
                return true;
            }
            if let Some(preview) = &preview { crate::bgnotify::incoming(app, &gid, preview, &author, &inner, &scope); }
            let _ = app.emit("aqua://incoming", IncomingEventPayload {
                account_scope: Some(scope),
                preview,
                peer_id: gid,
                text: if silent { String::new() } else { inner },
                time,
                is_new_chat: false,
            });
        }
        return true;
    }

    if let Some(body) = text.strip_prefix(GRPSELF_PREFIX) {
        let state: State<'_, StdMutex<AppState>> = app.state();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let gid = v.get("gid").and_then(|x| x.as_str()).unwrap_or("");
            let tag: String = v.get("tag").and_then(|x| x.as_str()).unwrap_or("").chars().take(24).collect();
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut changed = false;
            if let Some(g) = s.groups.get_mut(gid) {
                let allowed = g.perm("edit_own_tags") != "admins" || g.is_admin(from);
                if allowed {
                    if let Some(m) = g.members.iter_mut().find(|m| m.username == from) {
                        m.extra.insert("tag".into(), serde_json::Value::String(tag));
                        changed = true;
                    }
                }
            }
            if changed {
                save_groups(&s.data_dir, &s.groups);
                drop(s);
                let _ = app.emit("aqua://groups_updated", ());
            }
        }
        return true;
    }

    if let Some(body) = text.strip_prefix(GRPJOIN_PREFIX) {
        let state: State<'_, StdMutex<AppState>> = app.state();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let gid = v.get("gid").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let note: String = v.get("note").and_then(|x| x.as_str()).unwrap_or("").chars().take(200).collect();
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let me = s.username.clone().unwrap_or_default();
            let mut changed = false;
            if let Some(g) = s.groups.get_mut(&gid) {
                if g.is_admin(&me) && !g.is_member(from) && !g.is_banned(from) {
                    let list = g.extra.entry("requests").or_insert_with(|| serde_json::json!([]));
                    if let Some(arr) = list.as_array_mut() {
                        if !arr.iter().any(|r| r.get("username").and_then(|u| u.as_str()) == Some(from)) && arr.len() < 500 {
                            arr.push(serde_json::json!({ "username": from, "note": note, "at": hhmm_now() }));
                            changed = true;
                        }
                    }
                }
            }
            if changed {
                save_groups(&s.data_dir, &s.groups);
                drop(s);
                let _ = app.emit("aqua://groups_updated", ());
                let _ = app.emit("aqua://group_join_request", serde_json::json!({ "gid": gid, "from": from }));
            }
        }
        return true;
    }

    if let Some(body) = text.strip_prefix(GRPCTL_PREFIX) {
        let state: State<'_, StdMutex<AppState>> = app.state();
        let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else { return true };
        let gid = v.get("gid").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let inner = v.get("body").and_then(|x| x.as_str()).unwrap_or("");
        let ok = {
            let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.groups.get(&gid).map(|g| g.is_member(from) && !g.is_banned(from)).unwrap_or(false)
        };
        if !ok {
            return true;
        }
        if let Some(id) = inner.strip_prefix(TRANSFER_PREFIX) {
            if !id.is_empty() && id.len() <= 64 {
                tauri::async_runtime::spawn(accept_ownership(app.clone(), gid.clone(), from.to_owned(), id.to_owned()));
            }
        } else if let Some(b) = inner.strip_prefix(POLLVOTE_PREFIX) {
            if let Ok(vote) = serde_json::from_str::<serde_json::Value>(b) {
                let _ = app.emit("aqua://poll_vote", serde_json::json!({ "from": from, "vote": vote, "gid": gid }));
            }
        } else if let Some(b) = inner.strip_prefix(POLLCLOSE_PREFIX) {
            if let Ok(c) = serde_json::from_str::<serde_json::Value>(b) {
                let _ = app.emit("aqua://poll_close", serde_json::json!({ "from": from, "close": c, "gid": gid }));
            }
        } else if let Some(b) = inner.strip_prefix(REACT_PREFIX) {
            if let Ok(r) = serde_json::from_str::<serde_json::Value>(b) {
                let _ = app.emit("aqua://reaction", serde_json::json!({ "from": from, "react": r, "gid": gid }));
            }
        } else if let Some(b) = inner.strip_prefix(GCALL_PREFIX) {
            if let Ok(sig) = serde_json::from_str::<serde_json::Value>(b) {
                let _ = app.emit("aqua://gcall", serde_json::json!({ "from": from, "gid": gid, "signal": sig }));
            }
        } else if inner.starts_with(TYPING_PREFIX) {
            let _ = app.emit("aqua://typing", serde_json::json!({ "from": from, "gid": gid }));
        } else if let Some(b) = inner.strip_prefix(CTL_PREFIX) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(b) {
                let _ = app.emit("aqua://ctl", serde_json::json!({ "from": from, "chat": gid, "body": v }));
            }
        } else if let Some(b) = inner.strip_prefix(EDIT_PREFIX) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(b) {
                let changed = {
                    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if s.groups.get(&gid).is_some_and(|g| g.kind == "channel") {
                        receive_post_edit(&mut s, &gid, from, &v)
                    } else {
                        let old = v["old"].as_str().unwrap_or("");
                        let new = v["new"].as_str().unwrap_or("");
                        !old.is_empty() && apply_edit_at(&mut s, &gid, from, old, new, v["at"].as_i64(), None).is_some()
                    }
                };
                if changed { let _ = app.emit("aqua://chats_updated", ()); }
            }
        } else if let Some(b) = inner.strip_prefix(DEL_PREFIX) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(b) {
                let t = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
                // Admins with the right may delete other people's messages.
                let target = v.get("author").and_then(|x| x.as_str()).unwrap_or(from).to_string();
                if !t.is_empty() {
                    if let Ok(mut s) = state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) {
                        let ok = target == from || s.groups.get(&gid).map(|g| crate::state::can_delete_others(g, from)).unwrap_or(false);
                        // What it was, for the owner's "Recent actions".
                        let me = s.username.clone();
                        let at = v.get("at").and_then(|x| x.as_i64());
                        let was = s.chats.get(&gid).and_then(|b| del_target(b, &me, &target, t, at).map(|i| preview_for(&b.messages[i].kind)));
                        if ok && apply_delete_at(&mut s, &gid, &target, t, at) {
                            let _ = app.emit("aqua://group_deleted", serde_json::json!({
                                "gid": gid, "by": from, "author": target, "preview": was.unwrap_or_default(),
                            }));
                        }
                    }
                    let _ = app.emit("aqua://chats_updated", ());
                    let _ = app.emit("aqua://incoming", IncomingEventPayload { account_scope: None, preview: None, peer_id: gid.clone(), text: String::new(), time: hhmm_now(), is_new_chat: false });
                }
            }
        }
        return true;
    }

    if let Some(body) = text.strip_prefix(GRPLEAVE_PREFIX) {
        let state: State<'_, StdMutex<AppState>> = app.state();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let gid = v.get("gid").and_then(|x| x.as_str()).unwrap_or("");
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut changed = false;
            if let Some(g) = s.groups.get_mut(gid) {
                if g.owner != from {
                    let before = g.members.len();
                    g.members.retain(|m| m.username != from);
                    changed = g.members.len() != before;
                }
            }
            if changed {
                save_groups(&s.data_dir, &s.groups);
                drop(s);
                let _ = app.emit("aqua://groups_updated", ());
            }
        }
        return true;
    }

    false
}

#[tauri::command]
pub async fn send_call_signal(
    app: AppHandle,
    state: State<'_, StdMutex<AppState>>,
    peer_id: String,
    signal_json: String,
) -> Result<(), String> {
    {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if s.chats.get(&peer_id).map(|c| !c.summary.live).unwrap_or(true) {
            return Err("no live session with peer".into());
        }
    }
    let plaintext = format!("{CALL_PREFIX}{signal_json}");
    // Answered or declined here: my other devices stop ringing.
    let kind = serde_json::from_str::<serde_json::Value>(&signal_json).ok()
        .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(str::to_string)).unwrap_or_default();
    let sync = kind == "answer" || kind == "reject";
    crate::multidev::fanout(&app, &peer_id, &plaintext, sync).await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CallSignalEvent {
    pub from: String,
    pub signal: serde_json::Value,
}

// ---------- Incoming reader dispatch ---------------------------------------

pub(crate) async fn handle_incoming(app: &AppHandle, inc: aqua_client_core::Incoming) {
    use aqua_client_core::Incoming::*;
    // Times written while handling it are when it was sent, not now.
    let sent = &crate::state::SENT_AT;
    match inc {
        Initial { from, message, ts } => sent.scope(ts, on_incoming_initial(app, from, message)).await,
        Envelope { from, envelope, ts } => sent.scope(ts, on_incoming_envelope(app, from, envelope)).await,
        Plaintext { from, text, ts } => sent.scope(ts, on_incoming_plaintext(app, from, text)).await,
        Closed => {
            crate::mesh::relay_lost();
            tracing::info!("transport closed by server");
            let _ = app.emit("aqua://disconnected", ());
        }
        Error(e) => {
            crate::mesh::relay_lost();
            tracing::warn!(err = %e, "transport error");
            let _ = app.emit("aqua://transport_error", e);
        }
    }
}

/// An un-encrypted message from a bot. There's no Session; we just
/// append it to a (bot) chat, creating one if needed. Bot chats are
/// marked `has_lock = false` so the UI shows them as not E2EE.
async fn on_incoming_plaintext(app: &AppHandle, from: String, text: String) {
    let state: State<'_, StdMutex<AppState>> = app.state();
    let time = hhmm_now();
    // Chats are per account: "vpst~fbab0a51…" is a device of @vpst. My own
    // devices never get a chat of their own.
    let from = crate::multidev::base_user(&from).to_string();
    if state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).ok().and_then(|s| s.username.clone()).as_deref() == Some(from.as_str()) {
        // My devices always encrypt: an unencrypted one "from me" is forged.
        tracing::warn!("an unencrypted message from my own account — dropped");
        return;
    }
    // The chat was made as an encrypted one (opened from search, or my
    // other device wrote first) but this is a bot: make it a bot chat, so
    // its buttons and mini app work. Only when the directory says it's a bot —
    // a relay can't turn a person's chat into an unencrypted one this way.
    let locked = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.get(&from).is_some_and(|c| c.summary.has_lock);
    if locked {
        let t = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transport.clone();
        // Can't ask (offline): shown as before, the chat stays as it is.
        let bot = match t {
            Some(t) => t.get_profile(&from).await.ok().map(|p| p.is_some_and(|p| p.is_bot)),
            None => None,
        };
        if bot == Some(false) {
            tracing::warn!(peer = %from, "an unencrypted message in an encrypted chat with a person — dropped");
            return;
        }
        if bot == Some(true) {
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(c) = s.chats.get_mut(&from) {
                c.summary.has_lock = false;
            }
        }
    }
    if is_control_text(text.trim_start()) { return; }
    let is_new_chat;
    let (preview, scope) = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        is_new_chat = !s.chats.contains_key(&from);
        if is_new_chat {
            let (letter, gradient) = gradient_for(&from);
            let summary = ChatSummary { unread_mentions: 0, preview_from: None, last_at: None,
                id: from.clone(),
                name: from.clone(),
                letter, gradient,
                preview: text.clone(),
                preview_is_typing: false, preview_by_me: false, has_lock: false,
                time: time.clone(),
                unread: 0, online: true, verified: false, channel: false, live: true,
            };
            s.chats.insert(from.clone(), ChatBook { summary, messages: Vec::new() });
            s.chat_order.retain(|id| id != &from);
            s.chat_order.insert(0, from.clone());
        }
        let preview = push_peer_message(&mut s, &from, text.clone(), &time);
        if is_new_chat {
            if let Some(b) = s.chats.get_mut(&from) { b.summary.preview = crate::state::strip_bot_keyboard(&text); }
        }
        (preview, notification_scope(&s))
    };
    crate::bgnotify::incoming(&app, &from, &preview, &from, &text, &scope);
    let _ = app.emit("aqua://incoming", IncomingEventPayload { account_scope: Some(scope), preview: Some(preview),
        peer_id: from,
        text: crate::state::strip_bot_keyboard(&text),
        time,
        is_new_chat,
    });
}

/// Sealed message: store its key with the condition on my relay.
#[tauri::command]
pub async fn capsule_create(state: State<'_, StdMutex<AppState>>, body: serde_json::Value) -> Result<(), String> {
    let t = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transport.clone().ok_or("not connected to a server")? };
    t.capsule_put(&body).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn capsules_mine(state: State<'_, StdMutex<AppState>>) -> Result<serde_json::Value, String> {
    let t = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transport.clone().ok_or("not connected to a server")? };
    t.capsules_mine().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn capsule_stop(state: State<'_, StdMutex<AppState>>, id: String, forever: bool) -> Result<(), String> {
    let t = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transport.clone().ok_or("not connected to a server")? };
    t.capsule_stop(&id, forever).await.map_err(|e| e.to_string())
}

/// Ask the sender's relay to open a sealed message (relay URL from the message).
#[tauri::command]
pub async fn capsule_open(state: State<'_, StdMutex<AppState>>, server_url: String, id: String) -> Result<serde_json::Value, String> {
    if !(server_url.starts_with("http://") || server_url.starts_with("https://")) || server_url.len() > 200 {
        return Err("bad relay address".into());
    }
    let identity = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).identity.clone() };
    Transport::capsule_open_at(&server_url, &identity, &id).await.map_err(|e| e.to_string())
}

/// Send text to a bot WITHOUT showing it in the chat: a pressed button
/// (`[cb:v1]…`) or mini app data (`[wad:v1]…`).
#[tauri::command]
pub async fn bot_send_raw(state: State<'_, StdMutex<AppState>>, peer_id: String, text: String) -> Result<(), String> {
    if !(text.starts_with("[cb:v1]") || text.starts_with("[wad:v1]")) {
        return Err("only button presses and mini app data go this way".into());
    }
    let transport = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let bot_chat = s.chats.get(&peer_id).map(|c| c.summary.live && !c.summary.has_lock).unwrap_or(false);
        if !bot_chat { return Err("not a bot chat".into()); }
        s.transport.clone().ok_or("not connected to a server")?
    };
    transport.send_plaintext(&peer_id, &text).map_err(|e| format!("send: {e}"))
}

/// Hand one message to a bot without a chat with it (1.2.0-4): a guest bot
/// mentioned in another chat, or the bot secretary of my account. Bots
/// aren't end-to-end encrypted — the UI says so before turning these on.
#[tauri::command]
pub async fn bot_hand_over(state: State<'_, StdMutex<AppState>>, bot: String, text: String) -> Result<(), String> {
    let bot = bot.trim().trim_start_matches('@').to_lowercase();
    let transport = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transport.clone().ok_or("not connected to a server")? };
    let card = transport.get_profile(&bot).await.map_err(|e| e.to_string())?;
    if !card.is_some_and(|c| c.is_bot) {
        return Err(format!("@{bot} isn't a bot"));
    }
    let text: String = text.chars().take(4000).collect();
    transport.send_plaintext(&bot, &text).map_err(|e| format!("send: {e}"))
}

#[derive(serde::Serialize)]
pub struct WebAppInit { pub init_data: String, pub signed: bool }

/// initData for a bot's mini app, signed by the relay with the bot token.
#[tauri::command]
pub async fn webapp_init(state: State<'_, StdMutex<AppState>>, bot: String, start_param: Option<String>) -> Result<WebAppInit, String> {
    let t = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transport.clone().ok_or("not connected to a server")? };
    let (init_data, signed) = t.webapp_init(&bot, start_param.as_deref().unwrap_or("")).await.map_err(|e| e.to_string())?;
    Ok(WebAppInit { init_data, signed })
}

/// The bot's menu button (mini app) — `{"type":"default"}` when it has none.
#[tauri::command]
pub async fn webapp_menu(state: State<'_, StdMutex<AppState>>, bot: String) -> Result<serde_json::Value, String> {
    let t = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transport.clone().ok_or("not connected to a server")? };
    t.webapp_menu(&bot).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn bot_commands(state: State<'_, StdMutex<AppState>>, bot: String) -> Result<serde_json::Value, String> {
    let t = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transport.clone().ok_or("not connected to a server")? };
    t.bot_commands(&bot).await.map_err(|e| e.to_string())
}

async fn on_incoming_initial(
    app: &AppHandle,
    addr: String,
    message: aqua_core::wire::InitialMessage,
) {
    let state: State<'_, StdMutex<AppState>> = app.state();
    if let Some(text) = crate::incoming_crypto::accept_initial(state.inner(), &addr, &message) {
        on_incoming_text(app, &addr, text).await;
    }
}

async fn on_incoming_envelope(
    app: &AppHandle,
    addr: String,
    envelope: aqua_core::wire::Envelope,
) {
    use crate::incoming_crypto::EnvelopeResult;
    let state: State<'_, StdMutex<AppState>> = app.state();
    match crate::incoming_crypto::decrypt_envelope(state.inner(), &addr, &envelope) {
        EnvelopeResult::Decrypted(text) => on_incoming_text(app, &addr, text).await,
        EnvelopeResult::RepairNeeded => crate::multidev::repair_session(app, &addr),
        EnvelopeResult::Duplicate => {}
    }
}

/// Is this a control payload (presence, typing, edits, group traffic…)
/// rather than a message to show? Those must never become a bubble, even
/// when one happens to open a new session (X3DH initial message).
pub(crate) fn is_control_text(text: &str) -> bool {
    if text.starts_with(TRANSFER_PREFIX) || text.starts_with(THREAD_READ_PREFIX) { return true; }
    text.starts_with(CALL_PREFIX)
        || [POLLVOTE_PREFIX, POLLCLOSE_PREFIX, SEEN_PREFIX, STATUS_PREFIX, LISTEN_PREFIX, REACT_PREFIX, TYPING_PREFIX,
            EDIT_PREFIX, DEL_PREFIX, REN_PREFIX, CTL_PREFIX, GCALL_PREFIX, GRPINFO_PREFIX, GRPSELF_PREFIX,
            GRPJOIN_PREFIX, GRPLEAVE_PREFIX, GRPCTL_PREFIX, GRPMSG_PREFIX, CDM_PREFIX, crate::autodelete::TTL_PREFIX,
            crate::history_sync::HPOKE_PREFIX, crate::history_sync::HKEYREQ_PREFIX, crate::history_sync::HKEY_PREFIX,
            crate::devtrust::DEVOK_PREFIX, crate::devtrust::DEVNO_PREFIX, READ_PREFIX, KEYOK_PREFIX,
            "[hist:v1]", "[histack:v1]"]
            .iter().any(|p| text.starts_with(p))
}

/// A decrypted payload from `addr` (a device of some account): control
/// messages are applied, the rest lands in the chat.
async fn on_incoming_text(app: &AppHandle, addr: &str, text: String) {
    let state: State<'_, StdMutex<AppState>> = app.state();
    let from = crate::multidev::base_user(addr).to_string();
    // Sent by another device of mine.
    if state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).ok().and_then(|s| s.username.clone()).as_deref() == Some(from.as_str()) {
        // Only from my devices that are approved (devtrust.rs): a device the
        // relay or a password thief added gets nothing and says nothing.
        let trusted = state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).ok().map(|s| match crate::devtrust::session_id(&s, addr) {
            Some(id) => crate::devtrust::is_trusted(&s, &id),
            None => false,
        }).unwrap_or(false);
        if !trusted {
            tracing::info!(%addr, "a message from my device that isn't approved — ignored");
            crate::devtrust::untrusted_seen(app);
            return;
        }
        if text.starts_with(crate::devtrust::DEVOK_PREFIX) || text.starts_with(crate::devtrust::DEVNO_PREFIX) {
            crate::devtrust::on_control(app, &text);
            return;
        }
        // The shared history of my devices (history_sync.rs).
        // 1.1.0-5 sent history device to device; that's on the relay now.
        if text.starts_with("[hist:v1]") || text.starts_with("[histack:v1]") {
            return;
        }
        if text.starts_with(crate::history_sync::HPOKE_PREFIX) {
            crate::history_sync::on_poke();
            return;
        }
        if text.starts_with(crate::history_sync::HKEYREQ_PREFIX) {
            crate::history_sync::on_key_request(app, addr);
            return;
        }
        if let Some(body) = text.strip_prefix(crate::history_sync::HKEY_PREFIX) {
            crate::history_sync::on_key(app, body);
            return;
        }
        if let Some(body) = text.strip_prefix(READ_PREFIX).or_else(|| text.strip_prefix(THREAD_READ_PREFIX)) {
            on_read_elsewhere(app, body);
            return;
        }
        crate::multidev::handle_own_device(app, &text);
        return;
    }
    // A device of theirs that their own devices never signed onto their list
    // (devlists.rs): the relay could have added it. Look once more — the
    // list may just be new — then drop the message.
    let peer_dh = state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).ok().and_then(|s| s.sessions.get(addr).map(|x| x.peer.dh_pub.as_bytes().to_vec()));
    if let Some(dh) = peer_dh {
        if !crate::devlists::allowed(app, &from, &dh) {
            let t = state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).ok().and_then(|s| s.transport.clone());
            // Not on the list yet, but signed in to their account: a new
            // phone of theirs (multidev::device_ok; its device list is
            // cached). Asked first: the list used to be fetched afresh for
            // every single message from such a device, one after another.
            let relay_has = match &t { Some(t) => crate::multidev::device_ok(app, t, &from, addr, &dh).await, None => false };
            if !relay_has {
                if let Some(t) = &t {
                    crate::devlists::refresh(app, t, &from, false).await;
                }
            }
            if !relay_has && !crate::devlists::allowed(app, &from, &dh) {
                tracing::warn!(%addr, "a message from a device that isn't on the sender's signed list — dropped");
                let _ = app.emit("aqua://devlist_refused", serde_json::json!({ "user": from, "why": "unlisted device" }));
                return;
            }
        }
    }

    // Blocked people: everything is dropped except group traffic (their
    // messages in shared groups stay visible, like Telegram).
    let blocked = state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).map(|s| s.prefs.blocked.contains(&from)).unwrap_or(false);
    if blocked && !(text.starts_with(GRPMSG_PREFIX) || text.starts_with(GRPINFO_PREFIX) || text.starts_with(GRPCTL_PREFIX)
        || text.starts_with(GRPLEAVE_PREFIX) || text.starts_with(GRPSELF_PREFIX)) {
        return;
    }

    // They changed their @username.
    if let Some(body) = text.strip_prefix(REN_PREFIX) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let old = v["old"].as_str().unwrap_or("").to_string();
            let new = v["new"].as_str().unwrap_or("").trim().to_lowercase();
            let valid = new.len() >= 3 && new.len() <= 32 && new.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.');
            // Only for themselves: the notice comes from the old name.
            if old == from && valid {
                if let Ok(mut s) = state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())) { apply_peer_rename(&mut s, &old, &new); }
                crate::multidev::invalidate(&old);
                let _ = app.emit("aqua://renamed", serde_json::json!({ "old": old, "new": new }));
                let _ = app.emit("aqua://chats_updated", ());
            }
        }
        return;
    }

    // Dispatch based on payload prefix.
    if let Some(signal_body) = text.strip_prefix(CALL_PREFIX) {
        if crate::rtc2_product::receive(app,addr,signal_body){ return; }
        // Call signals bypass the chat log entirely — the CallModal
        // on the frontend consumes them.
        match serde_json::from_str::<serde_json::Value>(signal_body) {
            Ok(signal) => {
                let _ = app.emit("aqua://call_signal", CallSignalEvent { from, signal });
            }
            Err(e) => tracing::warn!(?e, "bad call signal json"),
        }
        return;
    }

    // Poll votes — control messages, not chat entries. The frontend
    // tallies them per poll id.
    if let Some(body) = text.strip_prefix(POLLVOTE_PREFIX) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let _ = app.emit("aqua://poll_vote", serde_json::json!({ "from": from, "vote": v }));
        }
        return;
    }

    // Poll closed by its author.
    if let Some(body) = text.strip_prefix(POLLCLOSE_PREFIX) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let _ = app.emit("aqua://poll_close", serde_json::json!({ "from": from, "close": v }));
        }
        return;
    }

    // UI controls (event RSVPs, task ticks…).
    if let Some(body) = text.strip_prefix(CTL_PREFIX) {
        // Only opened a fresh session (multidev::repair_session).
        if body == crate::multidev::RESET_BODY {
            return;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let _ = app.emit("aqua://ctl", serde_json::json!({ "from": from, "chat": from, "body": v }));
        }
        return;
    }

    // The peer compared our safety code (or took the mark back).
    if let Some(body) = text.strip_prefix(KEYOK_PREFIX) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let _ = app.emit("aqua://keyok", serde_json::json!({ "from": from, "code": v["c"].as_str().unwrap_or(""), "on": v["on"].as_bool().unwrap_or(false) }));
        }
        return;
    }

    // Read receipts — peer opened the chat and has seen our messages.
    if text.strip_prefix(SEEN_PREFIX).is_some() {
        let _ = app.emit("aqua://seen", serde_json::json!({ "from": from }));
        return;
    }

    // Presence — peer's current status / now-playing. Control message,
    // not a chat entry.
    if let Some(body) = text.strip_prefix(STATUS_PREFIX) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let _ = app.emit("aqua://presence", serde_json::json!({ "from": from, "presence": v }));
        }
        return;
    }
    if let Some(body) = text.strip_prefix(LISTEN_PREFIX) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let _ = app.emit("aqua://listen", serde_json::json!({ "from": from, "data": v }));
        }
        return;
    }

    // Reaction — peer added/removed an emoji reaction, keyed by a stable
    // content key both sides compute identically. Control message.
    if let Some(body) = text.strip_prefix(REACT_PREFIX) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let _ = app.emit("aqua://reaction", serde_json::json!({ "from": from, "react": v }));
        }
        return;
    }

    // Typing indicator — transient, never a chat entry.
    if text.strip_prefix(TYPING_PREFIX).is_some() {
        let _ = app.emit("aqua://typing", serde_json::json!({ "from": from }));
        return;
    }

    // Edit — replace a prior message from this peer whose text matches `old`.
    if let Some(body) = text.strip_prefix(EDIT_PREFIX) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let old = v.get("old").and_then(|x| x.as_str()).unwrap_or("");
            let new = v.get("new").and_then(|x| x.as_str()).unwrap_or("");
            if !old.is_empty() {
                let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                apply_edit_at(&mut s, &from, &from, old, new, v.get("at").and_then(|x| x.as_i64()), None);
            }
            let _ = app.emit("aqua://chats_updated", ());
            let _ = app.emit("aqua://incoming", IncomingEventPayload { account_scope: None, preview: None,
                peer_id: from, text: String::new(), time: hhmm_now(), is_new_chat: false,
            });
        }
        return;
    }

    // Delete — remove a prior message from this peer whose text matches.
    if let Some(body) = text.strip_prefix(DEL_PREFIX) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
            let t = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
            if !t.is_empty() {
                let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                // In a 1:1 chat either side may delete any message for both,
                // as in Telegram: `author` names whose message it was.
                let mine = v.get("author").and_then(|x| x.as_str())
                    .is_some_and(|a| s.username.as_deref() == Some(a));
                let at = v.get("at").and_then(|x| x.as_i64());
                if mine {
                    apply_delete_at(&mut s, &from, "me", t, at);
                } else {
                    apply_delete_at(&mut s, &from, &from, t, at);
                }
            }
            let _ = app.emit("aqua://chats_updated", ());
            let _ = app.emit("aqua://incoming", IncomingEventPayload { account_scope: None, preview: None,
                peer_id: from, text: String::new(), time: hhmm_now(), is_new_chat: false,
            });
        }
        return;
    }

    // Auto-delete timer of this chat, set by the peer.
    if let Some(body) = text.strip_prefix(crate::autodelete::TTL_PREFIX) {
        {
            let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            crate::autodelete::handle_control(&mut s, &from, body, &from);
        }
        let _ = app.emit("aqua://chats_updated", ());
        let _ = app.emit("aqua://incoming", IncomingEventPayload { account_scope: None, preview: None,
            peer_id: from, text: String::new(), time: hhmm_now(), is_new_chat: false,
        });
        return;
    }

    // Group metadata / group message — routed into the group's chat.
    if route_group_payload(app, &from, &text) {
        return;
    }

    // Normal (text or file) message path. A service payload that got this
    // far isn't a message: no bubble — and no empty chat with its sender
    // (a "contact" nobody wrote to appeared that way).
    if is_control_text(text.trim_start()) { return; }
    let time = hhmm_now();
    let mut is_new_chat = false;
    let (preview, scope) = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // No chat with them here (new, or deleted on this device): open
        // one — before, only a session's first message did, and later ones
        // into a deleted chat were lost without a trace.
        if !s.chats.contains_key(&from) {
            is_new_chat = true;
            let (letter, gradient) = gradient_for(&from);
            let summary = ChatSummary { unread_mentions: 0, preview_from: None, last_at: None,
                id: from.clone(),
                name: from.clone(),
                letter, gradient,
                preview: String::new(),
                // push_peer_message counts it (it started at 1: a first
                // message showed 2 unread).
                preview_is_typing: false, preview_by_me: false, has_lock: true,
                time: time.clone(),
                unread: 0, online: true, verified: false, channel: false, live: true,
            };
            s.chats.insert(from.clone(), ChatBook { summary, messages: Vec::new() });
            s.chat_order.retain(|id| id != &from);
            s.chat_order.insert(0, from.clone());
        }
        let preview = push_peer_message(&mut s, &from, text.clone(), &time);
        // An encrypted message: the chat is an encrypted one.
        if let Some(b) = s.chats.get_mut(&from) { b.summary.has_lock = true; }
        (preview, notification_scope(&s))
    };
    // Phones in the background: before, only a session's first message
    // was announced (bgnotify.rs) — the ordinary ones stayed silent.
    crate::bgnotify::incoming(app, &from, &preview, &from, &text, &scope);
    let _ = app.emit("aqua://incoming", IncomingEventPayload { account_scope: Some(scope), preview: Some(preview),
        peer_id: from,
        text,
        time,
        is_new_chat,
    });
}

// ---------- Local chat mutations ------------------------------------------

/// A call in the chat's history, like Telegram ("Outgoing call · 2:15",
/// "Missed call"): a local line on this device, `[call:v1]{dir,status,dur}`
/// as a system message — the UI draws it, nothing is sent.
#[tauri::command]
pub fn note_call(
    state: State<'_, StdMutex<AppState>>,
    app: AppHandle,
    peer_id: String,
    direction: String,
    status: String,
    duration: u64,
    video: bool,
) -> Result<(), String> {
    {
        let mut s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        note_call_locked(&mut s,&peer_id,&direction,&status,duration,video);
    }
    let _=app.emit("aqua://chats_updated",());
    Ok(())
}

pub(crate) fn note_call_locked(s:&mut AppState,peer_id:&str,direction:&str,status:&str,duration:u64,video:bool){
    if !s.chats.contains_key(peer_id){return}
    let dir = if direction == "in" { "in" } else { "out" };
    let status = match status { "completed" | "missed" | "rejected" | "failed" => status, _ => "missed" };
    let text = format!("[call:v1]{}", serde_json::json!({ "dir": dir, "status": status, "dur": duration.min(86_400 * 3), "video": video }));
    let msg=ChatMessage{meta:None,id:format!("call-{}",crate::state::uuid_like()),from:"system".into(),time:hhmm_now(),at:crate::state::now_at(),kind:MessageKind::System{text:text.clone()}};
    push_own_message(s,peer_id,msg,&text);
    if let Some(b)=s.chats.get_mut(peer_id){b.summary.preview_by_me=dir=="out";}
}

fn push_own_message(s: &mut AppState, peer_id: &str, msg: ChatMessage, _text: &str) {
    if let Some(book) = s.chats.get_mut(peer_id) {
        book.summary.preview = preview_for(&msg.kind);
        book.summary.preview_by_me = true;
        book.summary.preview_is_typing = false;
        // The chat stays what it is: a bot chat (no lock) must not turn into
        // an encrypted one by my own message — its buttons showed as raw `[kb:v1]`.
        book.summary.time = hhmm_now();
        book.messages.push(msg);
    }
    if let Some(pos) = s.chat_order.iter().position(|id| id == peer_id) {
        if pos > 0 {
            s.chat_order.remove(pos);
            s.chat_order.insert(0, peer_id.to_string());
        }
    }
}

// ---------- Edit / delete message helpers ----------------------------------

/// Replace the text of the most recent message in `chat_id` authored by
/// `author` whose current text equals `old`. Edits Text and Reply kinds.
/// Does message author `from` match `author`? ("me" also matches our own
/// username — group echoes are stored under the username.)
fn author_is(s_user: &Option<String>, from: &str, author: &str) -> bool {
    from == author || (author == "me" && s_user.as_deref() == Some(from)) || (from == "me" && s_user.as_deref() == Some(author))
}

/// Edit the message `old` names: this device's `id` when it's mine and
/// known, else the one of that text closest to `at` (1.20.1-8), else the
/// latest — which used to be the only rule: editing an older one of two
/// same-text messages changed the newer one. Returns the edited one's time.
fn apply_edit_at(s: &mut AppState, chat_id: &str, author: &str, old: &str, new: &str, at: Option<i64>, id: Option<&str>) -> Option<Option<i64>> {
    let mut changed = None;
    let me = s.username.clone();
    let keep = s.prefs.keep_edits;
    if let Some(book) = s.chats.get_mut(chat_id) {
        let hit = |m: &ChatMessage| author_is(&me, &m.from, author)
            && (matches!(&m.kind, MessageKind::Text { text } if text == old) || matches!(&m.kind, MessageKind::Reply { text, .. } if text == old));
        let by_id = id.and_then(|id| book.messages.iter().position(|m| m.id == id && hit(m)));
        let pos = by_id.or_else(|| {
            let hits = book.messages.iter().enumerate().filter(|(_, m)| hit(m));
            match at {
                Some(at) => hits.min_by_key(|(i, m)| (m.at.map(|t| (t - at).abs()).unwrap_or(i64::MAX), std::cmp::Reverse(*i))).map(|(i, _)| i),
                None => hits.last().map(|(i, _)| i),
            }
        });
        if let Some(m) = pos.and_then(|p| book.messages.get_mut(p)) {
            if keep {
                m.meta.get_or_insert_with(Default::default).edits.push(old.to_string());
            }
            match &mut m.kind {
                MessageKind::Text { text } => *text = new.to_string(),
                MessageKind::Reply { text, .. } => *text = new.to_string(),
                _ => {}
            }
            changed = Some(m.at);
        }
        if changed.is_some() {
            if let Some(last) = book.messages.last() {
                book.summary.preview = preview_for(&last.kind);
            }
        }
    }
    if changed.is_some() {
        crate::history::mark_dirty(s, chat_id);
    }
    changed
}

/// What both sides find a message by for "delete for everyone": the text of
/// a text message or reply (old clients send only that), the blob of a file
/// (photo, sticker, voice…), the id of a poll, a hash of anything else.
pub fn del_key(kind: &MessageKind) -> String {
    use sha2::Digest;
    match kind {
        MessageKind::Text { text } | MessageKind::Reply { text, .. } => text.clone(),
        MessageKind::File { cid, .. } => format!("\u{1}file:{cid}"),
        MessageKind::Poll { id, .. } => format!("\u{1}poll:{id}"),
        other => {
            let d = sha2::Sha256::digest(serde_json::to_string(other).unwrap_or_default().as_bytes());
            format!("\u{1}h:{}", d[..12].iter().map(|b| format!("{b:02x}")).collect::<String>())
        }
    }
}

/// Remove the most recent message in `chat_id` authored by `author` whose
/// `del_key` is `key`. Deleted means deleted, on every side (owner's rule):
/// nothing stays behind marked "deleted".
fn apply_delete(s: &mut AppState, chat_id: &str, author: &str, key: &str) -> bool {
    apply_delete_at(s, chat_id, author, key, None)
}

/// The message a `[del:v1]` means. With its time (`at`, since 1.20.1-8) the
/// closest one of those with the same text — before, always the latest: of
/// two "ok"s, deleting the older took the newer one away on the other side.
fn del_target(book: &crate::state::ChatBook, me: &Option<String>, author: &str, key: &str, at: Option<i64>) -> Option<usize> {
    let hits = book.messages.iter().enumerate().filter(|(_, m)| author_is(me, &m.from, author) && del_key(&m.kind) == key);
    match at {
        Some(at) => hits.min_by_key(|(i, m)| (m.at.map(|t| (t - at).abs()).unwrap_or(i64::MAX), std::cmp::Reverse(*i))).map(|(i, _)| i),
        None => hits.last().map(|(i, _)| i),
    }
}

fn apply_delete_at(s: &mut AppState, chat_id: &str, author: &str, key: &str, at: Option<i64>) -> bool {
    let me = s.username.clone();
    if let Some(book) = s.chats.get_mut(chat_id) {
        if let Some(pos) = del_target(book, &me, author, key, at) {
            let gone = book.messages.remove(pos);
            book.summary.preview = book
                .messages
                .last()
                .map(|m| preview_for(&m.kind))
                .unwrap_or_default();
            crate::history_sync::tombstone(s, chat_id, &[gone]);
            return true;
        }
    }
    false
}

/// For "delete for everyone": each message's key, author and preview
/// (the group's "Recent actions" keeps the preview).
#[tauri::command]
pub fn message_keys(state: State<'_, StdMutex<AppState>>, peer_id: String, ids: Vec<String>) -> Result<Vec<serde_json::Value>, String> {
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let me = s.username.clone().unwrap_or_default();
    let Some(book) = s.chats.get(&peer_id) else { return Ok(vec![]) };
    Ok(book
        .messages
        .iter()
        .filter(|m| ids.contains(&m.id))
        .map(|m| {
            let author = if m.from == "me" { me.as_str() } else { m.from.as_str() };
            serde_json::json!({ "id": m.id, "key": del_key(&m.kind), "author": author, "preview": preview_for(&m.kind), "at": m.at })
        })
        .collect())
}

/// Edit one of my own messages locally. The frontend separately relays an
/// `[edit:v1]` control to the peer for non-local chats.
#[tauri::command]
pub fn edit_message(
    state: State<'_, StdMutex<AppState>>,
    peer_id: String,
    old_text: String,
    new_text: String,
    id: Option<String>,
) -> Result<Option<i64>, String> {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if s.groups.get(&peer_id).is_some_and(|g| g.kind == "channel") { return Err("use the channel post editor".into()); }
    // The edited message's time goes with the `[edit:v1]`, so the other
    // side changes that one too (see apply_edit_at).
    Ok(apply_edit_at(&mut s, &peer_id, "me", &old_text, &new_text, None, id.as_deref()).flatten())
}

fn post_id_ok(id: &str) -> bool {
    id.strip_prefix("p-").is_some_and(|v| !v.is_empty() && v.len() <= 48 && v.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn editable_post(msg: &ChatMessage) -> Option<&str> {
    if msg.meta.as_ref().is_some_and(|m| m.deleted) { return None; }
    match &msg.kind {
        MessageKind::Text { text } | MessageKind::Reply { text, .. } if !text.starts_with(crate::state::COMMENT_PREFIX) => Some(text),
        _ => None,
    }
}

fn legacy_text_key(author: &str, text: &str) -> String {
    let mut digest = 0x811c9dc5_u32;
    for char in "t:".encode_utf16().chain(text.encode_utf16()) {
        digest = (digest ^ u32::from(char)).wrapping_mul(0x01000193);
    }
    let mut bytes = [b'0'; 7];
    let mut digits = bytes.len();
    loop {
        digits -= 1;
        bytes[digits] = b"0123456789abcdefghijklmnopqrstuvwxyz"[(digest % 36) as usize];
        digest /= 36;
        if digest == 0 { break; }
    }
    format!("{author}:{}", std::str::from_utf8(&bytes[digits..]).expect("ASCII digits"))
}

fn receive_post_edit(s: &mut AppState, gid: &str, editor: &str, edit: &serde_json::Value) -> bool {
    let Some(group) = s.groups.get(gid).filter(|g| g.kind == "channel") else { return false; };
    let Some(new) = edit["new"].as_str().filter(|v| !v.trim().is_empty() && v.len() <= 16 * 1024 && !is_control_text(v.trim_start())) else { return false; };
    let target = edit["author"].as_str().unwrap_or(editor);
    if !crate::state::can_edit_channel_post(group, editor, target) { return false; }
    let audit = s.username.as_deref().is_some_and(|me| group.is_admin(me));
    let signatures = group.settings.sign_messages;
    let now = crate::state::msg_secs();
    let edited = edit["edited_at"].as_i64().filter(|&t| t > 0 && t <= now.saturating_add(300)).unwrap_or(now).min(now);
    let Some(book) = s.chats.get_mut(gid) else { return false; };
    let mut matches = book.messages.iter_mut().filter(|m| {
        if !author_is(&s.username, &m.from, target) { return false; }
        let Some(old) = editable_post(m) else { return false; };
        if let Some(id) = edit["post_id"].as_str() {
            return post_id_ok(id) && m.meta.as_ref().and_then(|meta| meta.post_id.as_deref()) == Some(id);
        }
        editor == target && edit["old"].as_str() == Some(old) && edit["at"].as_i64().is_none_or(|t| m.at == Some(t))
    });
    let Some(msg) = matches.next() else { return false; };
    if matches.next().is_some() { return false; }
    let meta = msg.meta.get_or_insert_with(Default::default);
    if meta.edited_at.is_some_and(|t| t > edited) { return false; }
    if meta.post_legacy_key.is_none() {
        if let MessageKind::Text { text } = &msg.kind { meta.post_legacy_key = Some(legacy_text_key(target, text)); }
    }
    let old = match &mut msg.kind {
        MessageKind::Text { text } | MessageKind::Reply { text, .. } if text != new => std::mem::replace(text, new.into()),
        _ => return false,
    };
    meta.edited_at = Some(edited);
    if signatures && !meta.editor_signatures.iter().any(|name| name == editor) {
        if meta.editor_signatures.len() == 32 { meta.editor_signatures.remove(0); }
        meta.editor_signatures.push(editor.to_owned());
    }
    if audit && now.saturating_sub(edited) < 86_400 {
        meta.edit_audit.retain(|audit| now.saturating_sub(audit.at) < 86_400);
        meta.edit_audit.push(crate::state::PostEdit { editor: editor.to_owned(), at: edited, previous: old });
    }
    if let Some(last) = book.messages.last() { book.summary.preview = preview_for(&last.kind); }
    crate::history::mark_dirty(s, gid);
    true
}

#[tauri::command]
pub fn edit_channel_post(app: AppHandle, state: State<'_, StdMutex<AppState>>, gid: String, id: String, text: String) -> Result<(), String> {
    let (members, edit) = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let me = s.username.clone().ok_or("not registered")?;
        let group = s.groups.get(&gid).ok_or("unknown channel")?;
        let msg = s.chats.get(&gid).and_then(|b| b.messages.iter().find(|msg| msg.id == id)).ok_or("unknown post")?;
        let author = if msg.from == "me" { me.clone() } else { msg.from.clone() };
        if !crate::state::can_edit_channel_post(group, &me, &author) { return Err("this post cannot be edited by your account".into()); }
        let old = editable_post(msg).ok_or("this type of post cannot be edited")?;
        let post_id = msg.meta.as_ref().and_then(|m| m.post_id.as_deref());
        if post_id.is_none() && author != me { return Err("this older post can only be edited by its author".into()); }
        let mut edit = serde_json::json!({ "new": text, "author": author, "edited_at": crate::state::msg_secs(), "at": msg.at });
        if let Some(post_id) = post_id { edit["post_id"] = serde_json::json!(post_id); }
        // Only author edits have a representation understood by old clients.
        if author == me { edit["old"] = serde_json::json!(old); }
        let members = group.members.iter().filter(|m| m.username != me).map(|m| m.username.clone()).collect();
        if !receive_post_edit(&mut s, &gid, &me, &edit) { return Err("post changed or is no longer available".into()); }
        (members, edit)
    };
    let body = format!("{EDIT_PREFIX}{edit}");
    let wire = format!("{GRPCTL_PREFIX}{}", serde_json::json!({ "gid": gid, "body": body }));
    group_outbox(&app).send((members, wire)).map_err(|_| "the sending queue stopped".to_owned())?;
    let _ = app.emit("aqua://chats_updated", ());
    Ok(())
}

/// Delete one of my own messages locally. The frontend separately relays a
/// `[del:v1]` control to the peer for non-local chats.
#[tauri::command]
pub fn delete_message(
    state: State<'_, StdMutex<AppState>>,
    peer_id: String,
    text: String,
) -> Result<(), String> {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    apply_delete(&mut s, &peer_id, "me", &text);
    Ok(())
}

fn once_consumed(state: &AppState, cid: &str) -> Result<bool, String> {
    state.vault.get_record(&format!("once-consumed:{cid}")).map(|record| record.is_some()).map_err(|e| e.to_string())
}

/// Keep the consumed marker across app restarts and remove the decrypted copy.
#[tauri::command]
pub fn once_burn(state: State<'_, StdMutex<AppState>>, peer_id: String, message_id: String) -> Result<(), String> {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(MessageKind::File { cid, category, .. }) = s.chats.get(&peer_id)
        .and_then(|book| book.messages.iter().find(|m| m.id == message_id)).map(|m| &m.kind)
    else { return Ok(()) };
    if category.as_deref() == Some("once-seen") { return Ok(()) }
    if category.as_deref() != Some("once") { return Err("not a view-once message".into()) }
    s.vault.put_record(&format!("once-consumed:{cid}"), &[1]).map_err(|e| e.to_string())?;

    let data_dir = s.data_dir.clone();
    if let Some(MessageKind::File { category, saved_at, .. }) = s.chats.get_mut(&peer_id)
        .and_then(|book| book.messages.iter_mut().find(|m| m.id == message_id)).map(|m| &mut m.kind)
    {
        if let Some(path) = saved_at.take().map(PathBuf::from) {
            if media::path_is_within(&data_dir, &path) {
                let _ = std::fs::remove_file(&path);
            }
        }
        *category = Some("once-seen".into());
    }
    Ok(())
}

/// Remove messages from this device by id without sending a deletion to peers.
#[tauri::command]
pub fn delete_messages_local(
    state: State<'_, StdMutex<AppState>>,
    peer_id: String,
    ids: Vec<String>,
) -> Result<usize, String> {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(book) = s.chats.get_mut(&peer_id) else { return Ok(0) };
    let before = book.messages.len();
    let gone: Vec<ChatMessage> = book.messages.iter().filter(|m| ids.contains(&m.id)).cloned().collect();
    book.messages.retain(|m| !ids.contains(&m.id));
    let removed = before - book.messages.len();
    if removed > 0 {
        book.summary.preview = book.messages.last().map(|m| preview_for(&m.kind)).unwrap_or_default();
        crate::history_sync::tombstone(&s, &peer_id, &gone);
    }
    Ok(removed)
}

/// The UI's offset from UTC (minutes, east positive). Message times are
/// written in local time from now on; the first call also moves the times
/// stored before (they were UTC).
#[tauri::command]
pub fn set_tz_offset(app: AppHandle, state: State<'_, StdMutex<AppState>>, minutes: i32) -> Result<(), String> {
    crate::state::set_tz_offset(minutes);
    let n = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = std::fs::write(s.data_dir.join(crate::state::TZ_FILE), crate::state::tz_offset().to_string());
        crate::state::localize_old_times(&mut s)
    };
    if n > 0 {
        let _ = app.emit("aqua://chats_updated", ());
    }
    Ok(())
}

/// The chat was read: its unread counter goes to zero. Before, only the UI
/// zeroed it, and the next chat-list refresh brought every message read in
/// the open chat back as "unread".
#[tauri::command]
pub fn mark_chat_read(app: AppHandle, state: State<'_, StdMutex<AppState>>, peer_id: String, clear_mentions: Option<bool>) -> Result<(), String> {
    let through = crate::state::msg_secs();
    let (was_unread, t, me) = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let was = s.chats.get(&peer_id).map(|b| b.summary.unread > 0).unwrap_or(false);
        if let Some(book) = s.chats.get_mut(&peer_id) {
            book.summary.unread = 0;
        }
        let pings = clear_mentions.unwrap_or(true) && clear_ping_markers(&mut s, &peer_id, "", through);
        (was || pings, s.transport.clone(), s.username.clone().unwrap_or_default())
    };
    // Read here — read on my other devices too: they kept the counter and
    // rang for messages already read (READ_PREFIX, handled below).
    if was_unread {
        let handle = app.clone();
        let peer = peer_id.clone();
        tauri::async_runtime::spawn_blocking(move || crate::bgnotify::clear_chat(&handle, &peer));
        let _ = app.emit("aqua://chats_updated", ());
        if let Some(t) = t {
            let payload = format!("{READ_PREFIX}{}", serde_json::json!({ "peer": peer_id, "through": through, "clear_mentions": clear_mentions.unwrap_or(true) }));
            tauri::async_runtime::spawn(async move { crate::multidev::to_my_devices(&app, &t, &me, &payload).await; });
        }
    }
    Ok(())
}

/// "I read this chat" between devices of one account.
pub const READ_PREFIX: &str = "[read:v1]";

/// Another device of mine read a chat: no unread counter here either, and
/// the UI drops its notifications for it.
pub(crate) fn on_read_elsewhere(app: &AppHandle, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else { return; };
    let Some(peer) = value["peer"].as_str() else { return; };
    let through = value["through"].as_i64().unwrap_or_else(crate::state::msg_secs);
    let state: State<'_, StdMutex<AppState>> = app.state();
    {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(thread) = value["thread"].as_str().filter(|x| !x.is_empty()) {
            if !clear_ping_markers(&mut s, peer, thread, through) { return; }
        } else {
            if let Some(book) = s.chats.get_mut(peer) { book.summary.unread = 0; }
            if value["clear_mentions"].as_bool().unwrap_or(true) { clear_ping_markers(&mut s, peer, "", through); }
        }
    }
    if value["thread"].is_null() {
        crate::bgnotify::clear_chat(app, peer);
        let _ = app.emit("aqua://read_elsewhere", serde_json::json!({ "peer_id": peer }));
    }
    let _ = app.emit("aqua://chats_updated", ());
}

/// Change my @username. The relay renames the account (the old name forwards
/// for a while), then every contact I have a session with is told, over the
/// still-open connection, so their chat with me moves to the new name. The
/// UI reconnects under the new name afterwards.
#[tauri::command]
pub async fn change_username(app: AppHandle, state: State<'_, StdMutex<AppState>>, username: String) -> Result<String, String> {
    let wanted = username.trim().trim_start_matches('@').to_lowercase();
    let (transport, old, peers) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let t = s.transport.clone().ok_or("not connected")?;
        let me = s.username.clone().ok_or("not registered")?;
        let mut peers: Vec<String> = s.sessions.keys().map(|k| crate::multidev::base_user(k).to_string()).filter(|p| p != &me).collect();
        peers.sort();
        peers.dedup();
        (t, me, peers)
    };
    if wanted == old {
        return Ok(old);
    }
    let new = transport.change_username(&wanted).await.map_err(|e| e.to_string())?;
    let payload = format!("{REN_PREFIX}{}", serde_json::json!({ "old": old, "new": new }));
    // My other devices first (to myself = to my devices only).
    let _ = crate::multidev::fanout(&app, &old, &payload, false).await;
    for p in &peers {
        if let Err(e) = crate::multidev::fanout(&app, p, &payload, false).await {
            tracing::warn!(peer = %p, %e, "rename notice not sent");
        }
    }
    {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let email = s.email.clone();
        s.mark_registered(new.clone(), email);
        s.save_connection_hints();
        // My own name in group member lists.
        rename_member_everywhere(&mut s, &old, &new);
    }
    let _ = app.emit("aqua://chats_updated", ());
    Ok(new)
}

fn rename_member_everywhere(s: &mut AppState, old: &str, new: &str) {
    for g in s.groups.values_mut() {
        for m in &mut g.members {
            if m.username == old { m.username = new.to_string(); }
        }
    }
}

/// A contact changed their @username: their chat, sessions (in memory and in
/// the vault, every device: old~dev → new~dev) and group memberships move.
pub fn apply_peer_rename(s: &mut AppState, old: &str, new: &str) {
    if old == new || s.username.as_deref() == Some(new) {
        return;
    }
    if let Some(mut book) = s.chats.remove(old) {
        book.summary.id = new.to_string();
        if book.summary.name == old { book.summary.name = new.to_string(); }
        for m in &mut book.messages {
            if m.from == old { m.from = new.to_string(); }
        }
        match s.chats.get_mut(new) {
            // A chat under the new name already (they wrote from it first): one chat.
            Some(cur) => {
                let mut all = std::mem::take(&mut book.messages);
                all.append(&mut cur.messages);
                cur.messages = all;
            }
            None => { s.chats.insert(new.to_string(), book); }
        }
    }
    for id in &mut s.chat_order {
        if id == old { *id = new.to_string(); }
    }
    let mut seen = std::collections::HashSet::new();
    s.chat_order.retain(|id| seen.insert(id.clone()));
    let mut keys: Vec<String> = s.sessions.keys().filter(|k| crate::multidev::base_user(k) == old).cloned().collect();
    for k in s.vault.list_session_peer_ids().unwrap_or_default() {
        if let Some(a) = k.strip_suffix(crate::state::PREV_SESSION) {
            if crate::multidev::base_user(a) == old { let _ = s.vault.delete_session(&k); }
            continue;
        }
        if crate::multidev::base_user(&k) == old && !keys.contains(&k) { keys.push(k); }
    }
    s.prev_sessions.retain(|k, _| crate::multidev::base_user(k) != old);
    for k in keys {
        let nk = format!("{new}{}", &k[old.len()..]);
        let sess = s.sessions.remove(&k).or_else(|| s.vault.load_session(&k).ok().flatten());
        if let Some(sess) = sess {
            if let Err(e) = s.vault.save_session(&nk, &sess) { tracing::warn!(?e, "rename: save_session"); }
            let _ = s.vault.delete_session(&k);
            s.sessions.insert(nk, sess);
        }
    }
    rename_member_everywhere(s, old, new);
    crate::history::mark_dirty(s, new);
}

/// "Delete chat" on this device, as in Telegram: the history is gone (the
/// next flush drops its vault record); a new message from them starts the
/// chat again. Saved Messages are only emptied. Groups are left, not deleted.
#[tauri::command]
pub fn delete_chat(state: State<'_, StdMutex<AppState>>, peer_id: String) -> Result<(), String> {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if peer_id.starts_with("grp_") {
        return Err("leave the group instead".into());
    }
    if peer_id == crate::state::SAVED_MESSAGES_ID {
        let gone = s.chats.get(&peer_id).map(|b| b.messages.clone()).unwrap_or_default();
        if let Some(book) = s.chats.get_mut(&peer_id) {
            book.messages.clear();
            book.summary.preview = String::new();
            book.summary.unread = 0;
        }
        crate::history_sync::tombstone(&s, &peer_id, &gone);
        return Ok(());
    }
    // On my other devices it goes too (history_sync.rs).
    let gone = s.chats.get(&peer_id).map(|b| b.messages.clone()).unwrap_or_default();
    crate::history_sync::tombstone(&s, &peer_id, &gone);
    s.chats.remove(&peer_id);
    s.chat_order.retain(|c| c != &peer_id);
    Ok(())
}

fn push_peer_message(s: &mut AppState, peer_id: &str, text: String, time: &str) -> String {
    // A service payload ("[keyok:v1]{…}", "[status:v1]…") is never a bubble,
    // whatever path it came by (repair, mesh, history from another device).
    if is_control_text(text.trim_start()) {
        return String::new();
    }
    let (kind, mut meta) = crate::state::classify_full(&text, None);
    if let Some(key) = s.username.as_deref().filter(|_| !peer_id.starts_with("__"))
        .and_then(|me| mention_key(me, peer_id, &text)) {
        meta.get_or_insert_with(Default::default).unread_ping = Some(key);
    }
    let preview = preview_for(&kind);
    if let Some(book) = s.chats.get_mut(peer_id) {
        book.messages.push(ChatMessage { meta,
            // Unique: "in-{time}-{len}" came back after a deletion (same
            // minute, same length) and two messages shared one id.
            id: format!("in-{}", crate::state::uuid_like()),
            from: peer_id.to_string(),
            time: time.to_string(),
            at: crate::state::now_at(),
            kind,
        });
        book.summary.preview = preview.clone();
        book.summary.preview_from = None;
        book.summary.preview_by_me = false;
        book.summary.preview_is_typing = false;
        // The lock is the caller's: a bot's message (unencrypted) put it back
        // and the bot's buttons flashed and turned into raw `[kb:v1]`.
        book.summary.time = time.to_string();
        book.summary.unread = book.summary.unread.saturating_add(1);
    }
    if let Some(pos) = s.chat_order.iter().position(|id| id == peer_id) {
        if pos > 0 {
            s.chat_order.remove(pos);
            s.chat_order.insert(0, peer_id.to_string());
        }
    }
    preview
}

/// What the relay's admin panel counts a file as (only this label leaves
/// the device in the clear — never the name or the content).
/// The MP4 / MOV with its index moved to the front (`-c copy -movflags
/// +faststart`); None when ffmpeg isn't there or fails.
async fn faststart(state: &State<'_, StdMutex<AppState>>, path: &std::path::Path) -> Option<Vec<u8>> {
    let out_dir = { state.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).ok()?.data_dir.join("outbox") };
    std::fs::create_dir_all(&out_dir).ok()?;
    let out = out_dir.join(format!("fs-{}.mp4", crate::state::uuid_like()));
    let mut cmd = tokio::process::Command::new("ffmpeg");
    cmd.args(["-v", "error", "-nostdin", "-y", "-i"]).arg(path)
        .args(["-map", "0", "-c", "copy", "-movflags", "+faststart"])
        .arg(&out)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    let ok = cmd.output().await.ok().is_some_and(|o| o.status.success());
    let bytes = if ok { tokio::fs::read(&out).await.ok().filter(|b| !b.is_empty()) } else { None };
    let _ = tokio::fs::remove_file(&out).await;
    bytes
}

pub(crate) fn blob_kind(category: Option<&str>, mime: Option<&str>, name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    match category {
        Some("sticker") => return "sticker",
        Some("emoji") => return "emoji",
        Some("gif") => return "gif",
        Some("voice") => return "voice",
        Some("circle") => return "video",
        _ => {}
    }
    let m = mime.unwrap_or("");
    if m == "image/gif" || lower.ends_with(".gif") { "gif" }
    else if m.starts_with("image/") { "photo" }
    else if m.starts_with("video/") { "video" }
    else if m.starts_with("audio/") { "audio" }
    else { "file" }
}

/// The words of a group message, whatever wraps them (reply, comment).
fn reply_text(inner: &str) -> String {
    // A transcript is optional speech metadata, not a deliberate @mention.
    // Never put raw file keys, JSON or transcript in Replies notifications.
    if inner.starts_with(aqua_core::file_transfer::OFFER_PREFIX) {
        return FileEnvelope::from_message_text(inner).ok().and_then(|e| e.caption).unwrap_or_default();
    }
    for p in ["[reply:v1]", "[cmt:v1]"] {
        if let Some(j) = inner.strip_prefix(p) {
            let v: serde_json::Value = serde_json::from_str(j).unwrap_or_default();
            return v.get(if p == "[cmt:v1]" { "t" } else { "text" }).and_then(|x| x.as_str()).unwrap_or("").to_string();
        }
    }
    inner.to_string()
}

/// Is this group message for me — an answer to my message, a comment
/// answering my comment, or an @mention? Then what "Replies" shows: a
/// reply quoting what was answered.
fn reply_note(me: &str, author: &str, group: &str, inner: &str) -> Option<String> {
    let me_l = me.to_lowercase();
    let quoted = if let Some(j) = inner.strip_prefix("[reply:v1]") {
        let v: serde_json::Value = serde_json::from_str(j).ok()?;
        let qa = v.get("quoted_author").and_then(|x| x.as_str()).unwrap_or("");
        (qa.trim_start_matches('@').to_lowercase() == me_l).then(|| v.get("quoted_text").and_then(|x| x.as_str()).unwrap_or("").to_string())
    } else if let Some(j) = inner.strip_prefix("[cmt:v1]") {
        let v: serde_json::Value = serde_json::from_str(j).ok()?;
        let re = v.get("re");
        let qa = re.and_then(|r| r.get("a")).and_then(|x| x.as_str()).unwrap_or("");
        (qa.trim_start_matches('@').to_lowercase() == me_l).then(|| re.and_then(|r| r.get("t")).and_then(|x| x.as_str()).unwrap_or("").to_string())
    } else {
        None
    };
    let text = reply_text(inner);
    let mentioned = || {
        let lower = text.to_lowercase();
        if me_l.is_empty() { return false; }
        let tag = format!("@{me_l}");
        let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '@');
        lower.match_indices(&tag).any(|(i, _)| !lower[..i].ends_with(word) && !lower[i + tag.len()..].starts_with(word))
    };
    let quoted = match quoted {
        Some(q) => q,
        None if (!inner.starts_with('[') || inner.starts_with("[reply:v1]") || inner.starts_with("[cmt:v1]")) && mentioned() => String::new(),
        None => return None,
    };
    let where_ = if group.is_empty() { String::new() } else { format!(" · {group}") };
    let body = format!("@{author}{where_}\n{text}");
    Some(if quoted.is_empty() {
        body
    } else {
        format!("[reply:v1]{}", serde_json::json!({ "quoted_author": me, "quoted_text": quoted, "text": body }))
    })
}

fn notification_scope(s: &AppState) -> (String,String) {
    (s.username.clone().unwrap_or_default(), s.data_dir.display().to_string())
}
pub(crate) fn mention_key(me: &str, author: &str, text: &str) -> Option<String> {
    if reply_note(me, author, "", text).is_some() {
        return Some(text.strip_prefix(crate::state::COMMENT_PREFIX)
            .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
            .and_then(|v| v["to"].as_str().map(str::to_owned)).unwrap_or_default());
    }
    None
}

fn clear_ping_markers(s: &mut AppState, peer: &str, thread: &str, through: i64) -> bool {
    let Some(book) = s.chats.get_mut(peer) else { return false; };
    let mut changed = false;
    for m in &mut book.messages {
        if m.at.is_none_or(|at| at <= through) {
            if let Some(meta) = &mut m.meta {
                if meta.unread_ping.as_deref() == Some(thread) {
                    meta.unread_ping = None;
                    changed = true;
                }
            }
        }
    }
    if changed { crate::history::mark_dirty(s, peer); }
    changed
}

fn clear_visible_ping_ids(messages: &mut [ChatMessage], ids: &[String]) -> bool {
    let ids: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
    let mut changed = false;
    for m in messages {
        if ids.contains(m.id.as_str()) {
            if let Some(meta) = m.meta.as_mut().filter(|m| !m.deleted) {
                changed |= meta.unread_ping.take().is_some();
            }
        }
    }
    changed
}

fn ping_account_matches(current_user: Option<&str>, current_dir: &std::path::Path, account: &str, data_dir: &str) -> bool {
    current_user == Some(account) && current_dir.to_string_lossy() == data_dir
}

/// Mark only the locally displayed message IDs, never every ping in a room.
#[tauri::command]
pub fn mark_visible_mentions(app: AppHandle, state: State<'_, StdMutex<AppState>>, peer_id: String, ids: Vec<String>, account: String, data_dir: String) {
    if ids.is_empty() || ids.len() > 128 { return; }
    let changed = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !ping_account_matches(s.username.as_deref(), &s.data_dir, &account, &data_dir) { return; }
        let Some(book) = s.chats.get_mut(&peer_id) else { return; };
        let changed = clear_visible_ping_ids(&mut book.messages, &ids);
        if changed { crate::history::mark_dirty(&mut s, &peer_id); }
        changed
    };
    if changed { let _ = app.emit("aqua://chats_updated", ()); }
}

const THREAD_READ_PREFIX: &str = "[thread-pings-read:v1]";

#[tauri::command]
pub fn mark_thread_mentions(app: AppHandle, state: State<'_, StdMutex<AppState>>, peer_id: String, thread: String) {
    if thread.is_empty() || thread.len() > 128 { return; }
    let through = crate::state::msg_secs();
    let (transport, me) = {
        let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !clear_ping_markers(&mut s, &peer_id, &thread, through) { return; }
        (s.transport.clone(), s.username.clone().unwrap_or_default())
    };
    let _ = app.emit("aqua://chats_updated", ());
    if let Some(t) = transport {
        let wire = format!("{THREAD_READ_PREFIX}{}", serde_json::json!({ "peer": peer_id, "thread": thread, "through": through }));
        tauri::async_runtime::spawn(async move { crate::multidev::to_my_devices(&app, &t, &me, &wire).await; });
    }
}

/// True when this (group, author, text) already arrived within the last
/// minute — a second delivery of the same message, not a new one.
fn group_repeat(gid: &str, author: &str, inner: &str) -> bool {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::time::{Duration, Instant};
    static SEEN: StdMutex<Option<std::collections::HashMap<u64, Instant>>> = StdMutex::new(None);
    let mut h = DefaultHasher::new();
    (gid, author, inner).hash(&mut h);
    let key = h.finish();
    let now = Instant::now();
    let mut g = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let m = g.get_or_insert_with(std::collections::HashMap::new);
    m.retain(|_, t| now.duration_since(*t) < Duration::from_secs(60));
    if m.contains_key(&key) {
        return true;
    }
    m.insert(key, now);
    false
}

fn push_replies(s: &mut AppState, text: String, time: &str) {
    use crate::state::REPLIES_ID;
    if !s.chats.contains_key(REPLIES_ID) {
        let summary = ChatSummary { unread_mentions: 0, preview_from: None, last_at: None,
            id: REPLIES_ID.into(),
            name: "Replies".into(),
            letter: "↩".into(),
            gradient: "linear-gradient(135deg, #2AABEE 0%, #00E5C7 100%)".into(),
            preview: String::new(),
            preview_is_typing: false, preview_by_me: false, has_lock: false,
            time: time.to_string(),
            unread: 0, online: false, verified: true, channel: true,
            live: false,
        };
        s.chats.insert(REPLIES_ID.into(), crate::state::ChatBook { summary, messages: Vec::new() });
        s.chat_order.insert(0, REPLIES_ID.into());
    }
    push_peer_message(s, REPLIES_ID, text, time);
    if let Some(b) = s.chats.get_mut(REPLIES_ID) {
        b.summary.has_lock = false;
        // At most 500: it's a feed, not an archive.
        let n = b.messages.len();
        if n > 500 { b.messages.drain(..n - 500); }
    }
}

#[cfg(test)]
mod replies_tests {
    use super::reply_note;
    #[test]
    fn circle_transcripts_never_trigger_mentions_or_replies() {
        let (mut env, _) = aqua_core::file_transfer::encrypt_file_with_category(b"video", "clip.webm", None, Some("circle".into())).unwrap();
        env.transcript = Some("spoken @anna".into());
        assert_eq!(super::mention_key("anna", "bob", &env.to_message_text()), None);
        assert_eq!(super::reply_text(&env.to_message_text()), "");
        env.caption = Some("actual written @anna".into());
        assert_eq!(super::reply_text(&env.to_message_text()), "actual written @anna");
        assert!(super::mention_key("anna", "bob", &env.to_message_text()).is_some());
    }

    #[test]
    fn unread_pings_include_explicit_replies_without_matching_username_prefixes() {
        assert_eq!(super::mention_key("anna", "bob", "Привет, @anna!"), Some(String::new()));
        assert_eq!(super::mention_key("anna", "bob", "Привет, @annabel!"), None);
        assert_eq!(super::mention_key("anna", "bob", r#"[reply:v1]{"quoted_author":"anna","quoted_text":"a","text":"b"}"#), Some(String::new()));
        assert_eq!(super::mention_key("anna", "bob", r#"[cmt:v1]{"to":"post-1","t":"b","re":{"a":"anna","t":"a"}}"#), Some("post-1".into()));
    }

    #[test]
    fn visible_mentions_are_exact_and_account_scoped() {
        use super::{ChatMessage, MessageKind};
        let msg = |id: &str, thread: &str, deleted: bool| {
            let mut meta = crate::state::MsgMeta::default();
            meta.deleted = deleted;
            meta.unread_ping = Some(thread.into());
            ChatMessage { id: id.into(), from: "bob".into(), time: "00:00".into(), at: Some(1), kind: MessageKind::Text { text: "test".into() }, meta: Some(meta) }
        };
        let mut messages = vec![msg("top", "", false), msg("bottom", "", false), msg("comment", "thread", false), msg("deleted", "", true)];
        assert!(super::clear_visible_ping_ids(&mut messages, &["bottom".into(), "deleted".into()]));
        assert!(messages[0].meta.as_ref().unwrap().unread_ping.is_some());
        assert!(messages[1].meta.as_ref().unwrap().unread_ping.is_none());
        assert!(messages[2].meta.as_ref().unwrap().unread_ping.is_some());
        assert!(messages[3].meta.as_ref().unwrap().unread_ping.is_some());
        assert!(!super::clear_visible_ping_ids(&mut messages, &["bottom".into()]));
        assert!(!super::ping_account_matches(Some("bob"), std::path::Path::new("/a"), "alice", "/a"));
        assert!(!super::ping_account_matches(Some("alice"), std::path::Path::new("/b"), "alice", "/a"));
        assert_eq!(super::mention_key("anna", "bob", "x@anna"), None);
        assert_eq!(super::mention_key("anna", "bob", r#"[reply:v1]{"quoted_author":"eve","quoted_text":"@anna","text":"hi"}"#), None);
        assert_eq!(super::mention_key("anna", "bob", r#"[reply:v1]{"quoted_author":"eve","quoted_text":"old","text":"hi @anna!"}"#), Some(String::new()));
        assert_eq!(super::mention_key("anna", "bob", r#"[file:v1]{"caption":"@anna","category":"once"}"#), None);
    }

    #[test]
    fn progressive_stream_rejects_view_once_and_revokes_old_session() {
        use super::{generic_stream_category_allowed, cancel_media_streams, streams, StreamSlot, StreamProg, WaitReader};
        use std::{io::{Read, Write}, sync::{Arc, Mutex as StdMutex}};
        assert!(!generic_stream_category_allowed(Some("once")));
        assert!(!generic_stream_category_allowed(Some("once-seen")));
        assert!(generic_stream_category_allowed(Some("video")));
        assert!(generic_stream_category_allowed(None));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.aqpart");
        std::fs::write(&path, b"synthetic video bytes").unwrap();
        let slot: StreamSlot = Arc::new((StdMutex::new(StreamProg { path, avail: 20, done: false, err: None }), std::sync::Condvar::new()));
        let provider: crate::media_server::RemoteFn = Arc::new(|_| Ok(crate::media_server::Remote { status: 200, headers: vec![], len: Some(1), body: Box::new(std::io::Cursor::new(vec![1u8])) }));
        let url = crate::media_server::remote_url("stream:regression:active", "mp4", provider.clone()).unwrap();
        let completed = crate::media_server::remote_url("stream:regression:completed", "mp4", provider.clone()).unwrap();
        let unrelated = crate::media_server::remote_url("regression:unrelated", "mp3", provider).unwrap();
        streams().lock().unwrap().insert("regression:active".into(), (slot.clone(), url.clone()));
        let get = |u: &str| -> u16 {
            let (host, path) = u.strip_prefix("http://").unwrap().split_once('/').unwrap();
            let mut s = std::net::TcpStream::connect(host).unwrap();
            s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            write!(s, "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").unwrap();
            let mut raw = Vec::new(); s.read_to_end(&mut raw).unwrap();
            String::from_utf8_lossy(&raw).split_whitespace().nth(1).unwrap().parse().unwrap()
        };
        assert_eq!(get(&url), 200);
        assert_eq!(get(&completed), 200);
        cancel_media_streams();
        assert_eq!(get(&url), 404);
        assert_eq!(get(&completed), 404);
        assert_eq!(get(&unrelated), 200);
        let mut reader = WaitReader { slot, file: None, pos: 0, end: 10 };
        assert!(reader.read(&mut [0; 10]).is_err(), "an existing reader must not read buffered bytes after cancellation");
        crate::media_server::unregister_remote("regression:unrelated");
    }

    #[test]
    fn mp4_only_waits_if_media_precedes_the_index() {
        assert!(super::mp4_needs_full_file(&[0,0,0,8,b'f',b't',b'y',b'p',0,0,0,8,b'm',b'd',b'a',b't']));
        assert!(!super::mp4_needs_full_file(&[0,0,0,8,b'm',b'o',b'o',b'v',0,0,0,8,b'm',b'd',b'a',b't']));
    }

    #[test]
    fn file_names_stay_in_their_folder() {
        assert_eq!(super::sanitize_name("../../.bashrc"), "bashrc");
        assert_eq!(super::sanitize_name("C:\\Windows\\evil.exe"), "evil.exe");
        assert_eq!(super::sanitize_name("photo.jpg"), "photo.jpg");
        assert_eq!(super::sanitize_name(".."), "file");
    }

    #[test]
    fn control_payloads_never_become_bubbles() {
        assert!(super::is_control_text(r#"[status:v1]{"online":"offline","pp":{"birthday":"27 февраля"}}"#));
        assert!(super::is_control_text("[typing:v1]"));
        assert!(super::is_control_text(r#"[keyok:v1]{"c":"39fe","on":true}"#));
        assert!(super::is_control_text("AQUA-CALL:v1:{}"));
        assert!(super::is_control_text(r#"[grpmsg:v1]{"gid":"g"}"#));
        assert!(!super::is_control_text("привет"));
        assert!(super::is_control_text(r#"[cdm:v1]{"gid":"grp_x","user":"ann","body":"hi"}"#));
        assert_eq!(super::parse_cdm_chat_id(&super::cdm_chat_id("grp_ab12", "ann")), Some(("grp_ab12".into(), "ann".into())));
        assert_eq!(super::parse_cdm_chat_id("dm~grp_x"), None);
        assert!(!super::is_control_text(r#"[reply:v1]{"q":"x","t":"y"}"#));
        let m = crate::state::ChatMessage {
            id: "1".into(), from: "vpst".into(), time: "18:22".into(), at: None,
            kind: crate::state::MessageKind::Text { text: "[status:v1]{}".into() }, meta: None,
        };
        assert!(crate::state::stray_control(&m));
    }

    #[test]
    fn replies_finds_what_is_for_me() {
        let r = reply_note("bob", "ann", "Club", r#"[reply:v1]{"quoted_author":"bob","quoted_text":"hi","text":"hey"}"#).unwrap();
        assert!(r.starts_with("[reply:v1]") && r.contains("@ann · Club"));
        assert!(reply_note("bob", "ann", "Club", r#"[reply:v1]{"quoted_author":"eve","quoted_text":"hi","text":"hey"}"#).is_none());
        assert!(reply_note("bob", "ann", "Club", r#"[cmt:v1]{"to":"k","t":"yes","re":{"a":"bob","t":"no?"}}"#).is_some());
        assert!(reply_note("bob", "ann", "Club", "ping @bob, look").is_some());
        assert!(reply_note("bob", "ann", "Club", "ping @bobby").is_none());
        assert!(reply_note("bob", "ann", "Club", "just text").is_none());
    }
}

#[cfg(test)]
mod live_photo_tests {
    use super::motion_photo_clip;

    #[test]
    fn finds_the_clip_after_the_jpeg() {
        let mut f = vec![0xFF, 0xD8, 0xFF, 0xE1];
        f.extend_from_slice(b"...exif... ftyp in text should not count ...");
        f.extend_from_slice(&[0xFF, 0xD9]);
        let clip_at = f.len();
        f.extend_from_slice(&[0, 0, 0, 24]);
        f.extend_from_slice(b"ftypmp42\0\0\0\0isommp42");
        f.extend_from_slice(&[0, 0, 0, 8]);
        f.extend_from_slice(b"moov");
        assert_eq!(motion_photo_clip(&f).map(|c| c.len()), Some(f.len() - clip_at));
        assert!(motion_photo_clip(&[0xFF, 0xD8, 0xFF, 0xD9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).is_none());
    }
}

/// Machine translation of public text (the "What's new" notes) through
/// Google's free endpoint. Nothing private goes here: the notes are public.
#[tauri::command]
pub async fn translate_text(text: String, to: String) -> Result<String, String> {
    if text.len() > 20_000 { return Err("too long".into()); }
    let to: String = to.chars().filter(|c| c.is_ascii_alphabetic() || *c == '-').take(8).collect();
    let body = reqwest::Client::new()
        .post("https://translate.googleapis.com/translate_a/single")
        .query(&[("client", "gtx"), ("sl", "auto"), ("tl", to.as_str()), ("dt", "t")])
        .form(&[("q", text.as_str())])
        .timeout(std::time::Duration::from_secs(20))
        .send().await.map_err(|e| e.to_string())?
        .error_for_status().map_err(|e| e.to_string())?
        .text().await.map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let out: String = v.get(0).and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|s| s.get(0)?.as_str()).collect()).unwrap_or_default();
    if out.is_empty() { Err("no translation".into()) } else { Ok(out) }
}

#[cfg(test)]
mod meet_code_tests {
    #[test]
    fn meet_code_v2_round_trip() {
        use base64::Engine;
        let c = super::MeetCard { v: 1, a: String::new(), u: "vpst".into(), n: "Влад ✨ очень длинное имя".into(),
            b: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([7u8; 150]),
            k: "00112233445566778899aabb".into(), bt: "AA:BB:CC:DD:EE:FF".into() };
        let packed = super::meet_pack(&c).unwrap();
        let text = super::base32_encode(&packed);
        assert!(text.chars().all(|x| x.is_ascii_uppercase() || ('2'..='7').contains(&x)));
        let back = super::meet_unpack(&super::base32_decode(&text).unwrap()).unwrap();
        assert_eq!((back.u.as_str(), back.k.as_str(), back.bt.as_str(), back.b.as_str()), ("vpst", c.k.as_str(), "AA:BB:CC:DD:EE:FF", c.b.as_str()));
        assert!(back.n.len() <= 24 && c.n.starts_with(&back.n));
    }
}

#[cfg(test)]
mod delete_target_tests {
    use super::*;

    fn msg(id: &str, text: &str, at: Option<i64>) -> ChatMessage {
        ChatMessage { meta: None, id: id.into(), from: "me".into(), time: "10:00".into(), at, kind: MessageKind::Text { text: text.into() } }
    }

    #[test]
    fn the_message_of_that_time_goes_not_the_latest_twin() {
        let summary = crate::state::summary_for("ann", "", false, false);
        let book = crate::state::ChatBook { summary, messages: vec![msg("a", "ok", Some(1000)), msg("b", "hi", Some(1500)), msg("c", "ok", Some(2000))] };
        let me = Some("vlad".to_string());
        let key = del_key(&book.messages[0].kind);
        assert_eq!(del_target(&book, &me, "me", &key, Some(1003)), Some(0), "the older twin, by its time");
        assert_eq!(del_target(&book, &me, "me", &key, Some(1998)), Some(2));
        assert_eq!(del_target(&book, &me, "me", &key, None), Some(2), "an older app: the latest, as before");
        assert_eq!(del_target(&book, &me, "me", "nope", Some(1000)), None);
    }
}

#[cfg(test)]
mod circle_upload_tests {
    #[tokio::test]
    async fn circle_chunks_are_bounded_ordered_and_recoverable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("circle.webm");
        let first = vec![0x31; 512 * 1024];
        let second = vec![0x72; 33];
        assert_eq!(super::append_circle_chunk(&path, 0, &first).await.unwrap(), first.len() as u64);
        assert!(super::append_circle_chunk(&path, 0, &second).await.is_err(), "stale offset must be rejected");
        assert_eq!(super::append_circle_chunk(&path, first.len() as u64, &second).await.unwrap(), (first.len() + second.len()) as u64);
        assert!(super::append_circle_chunk(&path, (first.len() + second.len()) as u64, &vec![0; 512 * 1024 + 1]).await.is_err(), "oversized IPC chunk must be rejected");
        let got = tokio::fs::read(path).await.unwrap();
        assert_eq!(&got[..first.len()], first.as_slice());
        assert_eq!(&got[first.len()..], second.as_slice());
    }
}

// Use GTK directly on Linux so WebKit never has to own the Wayland clipboard.
#[cfg(target_os = "linux")]
#[tauri::command]
pub fn copy_png_linux(request: tauri::ipc::Request<'_>) -> Result<(), String> {
    use gtk::gdk_pixbuf::{PixbufLoader, prelude::PixbufLoaderExt};
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("expected PNG".into()) };
    if bytes.len() < 24 || bytes.len() > 64 * 1024 * 1024 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("invalid or oversized PNG".into());
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    if width.saturating_mul(height) > 32_000_000 { return Err("image too large".into()); }
    let loader = PixbufLoader::with_type("png").map_err(|e| e.to_string())?;
    let written = loader.write(bytes);
    let closed = loader.close();
    written.and(closed).map_err(|e| e.to_string())?;
    let image = loader.pixbuf().ok_or("invalid PNG")?;
    gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_image(&image);
    Ok(())
}

/// Copy plain text through GTK when WebKit's clipboard API is unavailable.
#[cfg(target_os = "linux")]
#[tauri::command]
pub fn copy_text_linux(text: String) -> Result<(), String> {
    if text.len() > 1024 * 1024 { return Err("text too large".into()); }
    gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text(&text);
    Ok(())
}

#[cfg(test)]
mod chat_order_regressions {
    use super::*;
    #[test]
    fn recent_incoming_beats_undated_and_out_of_order_history() {
        let root = tempfile::tempdir().unwrap();
        let state = AppState::boot(root.path().to_path_buf()).unwrap();
        let mut s = state.lock().unwrap();
        s.username = Some("fixture".into());
        s.chats.clear(); s.chat_order.clear();
        let msg = |id: &str, at: Option<i64>, text: &str| ChatMessage {
            id: id.into(), from: "peer".into(), time: "12:00".into(), at,
            kind: MessageKind::Text { text: text.into() }, meta: None,
        };
        let rows = [
            ("empty", vec![]),
            ("legacy", vec![msg("l", None, "legacy")]),
            ("old", vec![msg("o", Some(100), "old")]),
            ("arrived", vec![msg("a", Some(200), "latest"), msg("b", Some(90), "replayed")]),
            ("tie", vec![msg("t", Some(200), "same second")]),
            ("grp_test", vec![msg("p", Some(150), "post"), msg("c", Some(300), "[cmt:v1]{ }")]),
        ];
        for (id,messages) in rows {
            let mut summary=crate::state::summary_for(id,"",false,false);
            summary.unread=3;
            s.chats.insert(id.into(),ChatBook { summary,messages });
            s.chat_order.push(id.into());
        }
        let list=chat_summaries(&s);
        let ids:Vec<_>=list.iter().map(|c|c.id.as_str()).collect();
        assert_eq!(ids,["arrived","tie","grp_test","old","empty","legacy"]);
        assert_eq!(list[0].preview,"latest");assert_eq!(list[0].unread,3);
        // A visible deletion may legitimately expose an older preview.
        s.chats.get_mut("arrived").unwrap().messages[0].meta=Some(crate::state::MsgMeta { deleted:true,..Default::default() });
        let ids:Vec<_>=chat_summaries(&s).into_iter().map(|c|c.id).collect();
        assert_eq!(ids,["tie","grp_test","old","arrived","empty","legacy"]);
    }
}

#[cfg(test)]
mod edited_media_scope_tests {
    use super::*;
    #[test]
    fn same_account_allowed_switched_or_logged_out_account_denied() {
        let root = tempfile::tempdir().unwrap();
        let state = AppState::boot(root.path().to_path_buf()).unwrap();
        let mut s = state.lock().unwrap();
        s.registered = true;
        s.username = Some("fixture_a".into());
        let scope = EditedMediaScope::acquire(&s).unwrap();
        assert!(scope.validate(&s).is_ok());
        s.media_download_suspended = true;
        assert!(scope.validate(&s).is_err());
        s.media_download_suspended = false;
        s.log_out();
        assert!(scope.validate(&s).is_err());
        s.registered = true;
        s.username = Some("fixture_b".into());
        assert!(scope.validate(&s).is_err());
        s.username = Some("fixture_a".into());
        assert!(scope.validate(&s).is_err(), "even same account after relogin has a stale epoch");
    }
}
