//! Chat history on disk.
//!
//! Every chat — its sidebar summary and all messages — is one record in
//! the encrypted vault (`hist:<chat id>`), JSON compressed with DEFLATE
//! and sealed with ChaCha20-Poly1305 like the rest of the vault. Groups
//! are one more record (`groups`). A background flush writes only the
//! chats whose content changed since the last write.
//!
//! Before this, 1:1 and group history lived only in memory, and "Saved
//! Messages" / `groups.json` sat on disk as plain JSON; both legacy files
//! are migrated into the vault and removed.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};

use aqua_client_core::Vault;
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use serde::{Deserialize, Serialize};

use crate::state::{AppState, ChatMessage, ChatSummary, Group};

pub const PREFIX: &str = "hist:";
const GROUPS_KEY: &str = "groups";
/// Chats that are generated on the fly and never stored.
const EPHEMERAL: &[&str] = &["welcome"];

#[derive(Deserialize)]
struct Stored {
    summary: ChatSummary,
    messages: Vec<ChatMessage>,
}

#[derive(Serialize)]
struct StoredRef<'a> {
    summary: &'a ChatSummary,
    messages: &'a [ChatMessage],
}

pub fn compress(data: &[u8]) -> Vec<u8> {
    let mut enc = DeflateEncoder::new(Vec::with_capacity(data.len() / 3), Compression::new(6));
    let _ = enc.write_all(data);
    enc.finish().unwrap_or_default()
}

pub fn decompress(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len() * 3);
    DeflateDecoder::new(data).read_to_end(&mut out).ok()?;
    Some(out)
}

fn hash_of(bytes: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// Every stored chat, most recently written first.
pub fn load_all(vault: &Vault) -> Vec<(String, ChatSummary, Vec<ChatMessage>)> {
    let mut out = Vec::new();
    for key in vault.record_keys(PREFIX).unwrap_or_default() {
        let Some(id) = key.strip_prefix(PREFIX) else { continue };
        let Ok(Some(raw)) = vault.get_record(&key) else { continue };
        let Some(json) = decompress(&raw) else { continue };
        match serde_json::from_slice::<Stored>(&json) {
            Ok(st) => out.push((id.to_string(), st.summary, st.messages)),
            Err(e) => tracing::warn!(chat = id, error = %e, "stored chat could not be read"),
        }
    }
    out
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn load_summary(vault: &Vault, id: &str) -> Option<ChatSummary> {
    #[derive(Deserialize)]
    struct SummaryOnly {
        summary: ChatSummary,
    }

    let raw = vault.get_record(&format!("{PREFIX}{id}")).ok()??;
    let json = decompress(&raw)?;
    let stored: SummaryOnly = serde_json::from_slice(&json).ok()?;
    Some(stored.summary)
}

pub fn load_groups(vault: &Vault) -> Option<HashMap<String, Group>> {
    let raw = vault.get_record(GROUPS_KEY).ok().flatten()?;
    let json = decompress(&raw)?;
    let list: Vec<Group> = serde_json::from_slice(&json).ok()?;
    Some(list.into_iter().map(|g| (g.id.clone(), g)).collect())
}

/// Cheap change detector: no serialisation of the messages. Appends,
/// removals, summary changes and edits/deletions recorded in `meta` move
/// it; in-place edits without history are flagged via `mark_dirty`.
fn fingerprint(book: &crate::state::ChatBook) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_vec(&book.summary).unwrap_or_default().hash(&mut h);
    book.messages.len().hash(&mut h);
    if let Some(m) = book.messages.last() { m.id.hash(&mut h); }
    for m in &book.messages {
        if let Some(meta) = &m.meta {
            m.id.hash(&mut h);
            meta.deleted.hash(&mut h);
            meta.edits.len().hash(&mut h);
        }
        // Local media paths can be updated in place after an incoming file
        // is saved. Include them in the cheap fingerprint so an older flush
        // snapshot cannot overwrite the newly saved path.
        if let crate::state::MessageKind::File { saved_at, .. } = &m.kind {
            m.id.hash(&mut h);
            saved_at.hash(&mut h);
        }
    }
    h.finish()
}

/// Force `chat` to be rewritten on the next flush (in-place edits).
pub fn mark_dirty(s: &mut AppState, chat: &str) {
    s.hist_fp.remove(chat);
}

/// Write whatever changed. Cheap when nothing did (a fingerprint per chat,
/// no serialisation); called every few seconds and on exit.
/// Write the history now (the app goes to the background — Android may end
/// it there without a word — or relaunches / updates): the 3-second loop
/// in lib.rs could lose the last messages.
#[tauri::command]
pub fn history_flush(state: tauri::State<'_, std::sync::Mutex<AppState>>) {
    let mut s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    flush(&mut s);
}

pub fn flush_app(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(st) = app.try_state::<std::sync::Mutex<AppState>>() {
        let mut s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        flush(&mut s);
    }
}

/// A changed chat, ready to be compressed and written.
struct Job {
    id: String,
    fp: u64,
    h: u64,
    /// What the vault held for it when the job was made.
    before: Option<u64>,
    json: Vec<u8>,
}

/// The chats that changed since the last write (serialised; cheap when none did).
fn jobs(s: &mut AppState) -> Vec<Job> {
    let mut out = Vec::new();
    let ids: Vec<String> = s.chats.keys().cloned().collect();
    for id in ids {
        if EPHEMERAL.contains(&id.as_str()) {
            continue;
        }
        let Some(book) = s.chats.get(&id) else { continue };
        let fp = fingerprint(book);
        if s.hist_fp.get(&id) == Some(&fp) {
            continue;
        }
        let Ok(json) = serde_json::to_vec(&StoredRef { summary: &book.summary, messages: &book.messages }) else { continue };
        let h = hash_of(&json);
        if s.hist_hashes.get(&id) == Some(&h) {
            s.hist_fp.insert(id, fp);
            continue;
        }
        let before = s.hist_hashes.get(&id).copied();
        out.push(Job { id, fp, h, before, json });
    }
    out
}

/// Write compressed jobs. One that another flush overtook meanwhile (it
/// wrote something newer) is skipped — the next round looks again.
fn store(s: &mut AppState, done: Vec<(Job, Vec<u8>)>) -> usize {
    let mut written = 0;
    for (job, packed) in done {
        if s.hist_hashes.get(&job.id).copied() != job.before {
            continue;
        }
        let Some(book) = s.chats.get(&job.id) else { continue };
        // Compression is outside the lock; this small fingerprint check
        // rejects stale snapshots without serializing the whole chat here.
        if fingerprint(book) != job.fp { continue; }
        match s.vault.put_record(&format!("{PREFIX}{}", job.id), &packed) {
            Ok(()) => {
                s.hist_hashes.insert(job.id.clone(), job.h);
                s.hist_fp.insert(job.id, job.fp);
                written += 1;
            }
            Err(e) => tracing::warn!(chat = %job.id, error = %e, "saving chat history failed"),
        }
    }
    written
}

/// The background flush: compression (the slow part for a long chat) runs
/// without the app's lock. `flush` did it all under the lock every 3 s, and
/// sending, receiving and the UI stood still meanwhile.
pub fn flush_unlocked(st: &std::sync::Mutex<AppState>) {
    let todo = {
        let mut s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        static LAST_SWEEP: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
        use std::sync::atomic::Ordering::Relaxed;
        let now = crate::state::msg_secs();
        if LAST_SWEEP.fetch_update(Relaxed, Relaxed, |last| (now.saturating_sub(last) >= 60).then_some(now)).is_ok() {
            let mut changed = Vec::new();
            for (id, chat) in s.chats.iter_mut().filter(|(id, chat)| id.starts_with("grp_") && chat.summary.channel) {
                let mut expired = false;
                for meta in chat.messages.iter_mut().filter_map(|m| m.meta.as_mut()) {
                    let previous = meta.edit_audit.len();
                    meta.edit_audit.retain(|edit| now.saturating_sub(edit.at) < 86_400);
                    expired |= previous != meta.edit_audit.len();
                }
                if expired { changed.push(id.clone()); }
            }
            for id in changed { mark_dirty(&mut s, &id); }
        }
        jobs(&mut s)
    };
    let done: Vec<(Job, Vec<u8>)> = todo.into_iter().map(|j| { let c = compress(&j.json); (j, c) }).collect();
    let mut s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let written = store(&mut s, done);
    finish(&mut s, written);
}

pub fn flush(s: &mut AppState) {
    let done: Vec<(Job, Vec<u8>)> = jobs(s).into_iter().map(|j| { let c = compress(&j.json); (j, c) }).collect();
    let written = store(s, done);
    finish(s, written);
}

/// Deleted chats, the groups, the old plain files.
fn finish(s: &mut AppState, written: usize) {
    let mut written = written;
    // Chats that were deleted.
    let gone: Vec<String> = s.hist_hashes.keys().filter(|k| !k.starts_with('\u{0}') && !s.chats.contains_key(*k)).cloned().collect();
    for id in gone {
        let _ = s.vault.delete_record(&format!("{PREFIX}{id}"));
        s.hist_hashes.remove(&id);
        s.hist_fp.remove(&id);
    }
    // Groups, in a stable order so the hash only moves on real changes.
    let mut groups: Vec<&Group> = s.groups.values().collect();
    groups.sort_by(|a, b| a.id.cmp(&b.id));
    if let Ok(json) = serde_json::to_vec(&groups) {
        let h = hash_of(&json);
        let key = "\u{0}groups".to_string();
        if s.hist_hashes.get(&key) != Some(&h) && s.vault.put_record(GROUPS_KEY, &compress(&json)).is_ok() {
            s.hist_hashes.insert(key, h);
            written += 1;
        }
    }
    if written > 0 {
        // The plain-JSON files of older versions are now in the vault.
        for legacy in [crate::state::SAVED_MESSAGES_FILE, crate::state::GROUPS_FILE] {
            let p = s.data_dir.join(legacy);
            if p.exists() {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_survives_a_restart_and_legacy_files_move_in() {
        let dir = tempfile::tempdir().unwrap();
        // An old install: Saved Messages as plain JSON.
        std::fs::write(
            dir.path().join(crate::state::SAVED_MESSAGES_FILE),
            r#"[{"id":"m-old","from":"me","time":"10:00","kind":{"type":"text","content":{"text":"legacy note"}}}]"#,
        ).unwrap();
        {
            let st = crate::state::AppState::boot(dir.path().to_path_buf()).unwrap();
            let mut s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(s.chats[crate::state::SAVED_MESSAGES_ID].messages.len(), 1);
            let mut book = s.chats[crate::state::SAVED_MESSAGES_ID].summary.clone();
            book.id = "alice".into();
            book.name = "Alice".into();
            s.chats.insert("alice".into(), crate::state::ChatBook {
                summary: book,
                messages: vec![crate::state::text_msg_from_me("hi alice")],
            });
            flush(&mut s);
        }
        assert!(!dir.path().join(crate::state::SAVED_MESSAGES_FILE).exists(), "plain JSON should be gone");
        let st = crate::state::AppState::boot(dir.path().to_path_buf()).unwrap();
        let s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(s.chats["alice"].messages.len(), 1);
        assert_eq!(s.chats["alice"].summary.name, "Alice");
        assert_eq!(s.chats[crate::state::SAVED_MESSAGES_ID].messages[0].id, "m-old");
        assert_eq!(s.chat_order[0], crate::state::SAVED_MESSAGES_ID);
        // Nothing readable on disk.
        let raw = std::fs::read(dir.path().join("vault.sqlite")).unwrap();
        assert!(!raw.windows(8).any(|w| w == b"hi alice"));
    }
    #[test]
    fn stale_pending_snapshot_cannot_erase_saved_media_path_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let media = dir.path().join("accounts").join("alice").join("pic").join("incoming.jpg");
        std::fs::create_dir_all(media.parent().unwrap()).unwrap();
        let bytes = b"four photo bytes";
        std::fs::write(&media, bytes).unwrap();
        {
            let st = crate::state::AppState::boot(dir.path().to_path_buf()).unwrap();
            let mut s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let summary = crate::state::summary_for("alice", "", false, false);
            s.chats.insert("alice".into(), crate::state::ChatBook { summary, messages: vec![] });
            flush(&mut s); // establish the vault baseline

            let msg = crate::state::ChatMessage {
                meta: None, id: "incoming-file".into(), from: "alice".into(),
                time: "10:00".into(), at: Some(1),
                kind: crate::state::MessageKind::File {
                    cid: "test-cid".into(), key_b64: "key".into(), nonce_b64: "nonce".into(),
                    name: "incoming.jpg".into(), size: bytes.len() as u64, mime: Some("image/jpeg".into()),
                    category: Some("image".into()), pack: None, saved_at: None, caption: None, transcript: None,
                    view_seconds: None, chunk: None,
                },
            };
            s.chats.get_mut("alice").unwrap().messages.push(msg);
            let pending: Vec<(Job, Vec<u8>)> = jobs(&mut s).into_iter()
                .map(|job| { let packed = compress(&job.json); (job, packed) }).collect();
            assert_eq!(pending.len(), 1, "incoming file must be pending persistence");

            crate::commands::set_saved_at_in_state(&mut s, "alice", "incoming-file", &media.to_string_lossy()).unwrap();
            assert_eq!(store(&mut s, pending), 0, "the stale snapshot must be rejected");
            flush(&mut s);
        }
        let st = crate::state::AppState::boot(dir.path().to_path_buf()).unwrap();
        let s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let file = s.chats["alice"].messages.iter().find_map(|m| match &m.kind {
            crate::state::MessageKind::File { saved_at, .. } => saved_at.as_deref(), _ => None,
        }).expect("saved local path must survive reopening the vault");
        assert_eq!(file, media.to_string_lossy());
        assert_eq!(std::fs::read(file).unwrap(), bytes);
    }

    #[test]
    fn saved_media_survives_restart_in_separate_account_vaults() {
        let root = tempfile::tempdir().unwrap();
        let profiles = [("alice", b"alice video bytes".as_slice()), ("bob", b"bob photo bytes".as_slice())];
        let mut expected = Vec::new();
        for (user, bytes) in profiles {
            let profile = root.path().join(user);
            let media = profile.join("accounts").join(user).join(if user == "alice" { "video" } else { "pic" }).join("media.bin");
            std::fs::create_dir_all(media.parent().unwrap()).unwrap();
            std::fs::write(&media, bytes).unwrap();
            {
                let st = crate::state::AppState::boot(profile.clone()).unwrap();
                let mut s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let summary = crate::state::summary_for("peer", "", false, false);
                s.chats.insert("peer".into(), crate::state::ChatBook { summary, messages: vec![crate::state::ChatMessage {
                    meta: None, id: "incoming-media".into(), from: "peer".into(), time: "10:00".into(), at: Some(1),
                    kind: crate::state::MessageKind::File {
                        cid: format!("test-cid-{user}"), key_b64: "key".into(), nonce_b64: "nonce".into(),
                        name: "media.bin".into(), size: bytes.len() as u64, mime: None,
                        category: Some(if user == "alice" { "video" } else { "image" }.into()),
                        pack: None, saved_at: None, caption: None, transcript: None, view_seconds: None, chunk: None,
                    },
                }] });
                crate::commands::set_saved_at_in_state(&mut s, "peer", "incoming-media", &media.to_string_lossy()).unwrap();
                flush(&mut s);
            }
            expected.push((profile, media, bytes.to_vec()));
        }
        for (profile, media, bytes) in expected {
            let st = crate::state::AppState::boot(profile).unwrap();
            let s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let saved = match &s.chats["peer"].messages[0].kind {
                crate::state::MessageKind::File { saved_at: Some(path), .. } => path,
                _ => panic!("profile media path was not restored"),
            };
            assert_eq!(saved, media.to_string_lossy().as_ref());
            assert_eq!(std::fs::read(saved).unwrap(), bytes);
        }
    }

    #[test]
    fn received_video_can_serve_local_ranges_after_offline_vault_restart() {
        use std::io::{Read, Write};
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("recipient");
        let media = profile.join("video").join("incoming.mp4");
        std::fs::create_dir_all(media.parent().unwrap()).unwrap();
        // Synthetic payload isolates persistence and HTTP byte-range handling
        // from codec availability; this does not assert video decoding.
        let bytes: Vec<u8> = (0u8..=255).cycle().take(5000).collect();
        let relay_blob = root.path().join("relay-blob");
        std::fs::write(&relay_blob, &bytes).unwrap();
        {
            let st = crate::state::AppState::boot(profile.clone()).unwrap();
            let mut s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let summary = crate::state::summary_for("sender", "", false, false);
            s.chats.insert("sender".into(), crate::state::ChatBook { summary, messages: vec![crate::state::ChatMessage {
                meta: None, id: "incoming-video".into(), from: "sender".into(), time: "10:00".into(), at: Some(1),
                kind: crate::state::MessageKind::File {
                    cid: aqua_core::hex_sha256(&bytes), key_b64: "key".into(), nonce_b64: "nonce".into(),
                    name: "incoming.mp4".into(), size: bytes.len() as u64, mime: Some("video/mp4".into()),
                    category: Some("video".into()), pack: None, saved_at: None, caption: None, transcript: None, view_seconds: None, chunk: None,
                },
            }] });
            std::fs::copy(&relay_blob, &media).unwrap();
            crate::commands::set_saved_at_in_state(&mut s, "sender", "incoming-video", &media.to_string_lossy()).unwrap();
            flush(&mut s);
        }
        std::fs::remove_file(&relay_blob).unwrap();
        let st = crate::state::AppState::boot(profile).unwrap();
        let s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(s.transport.is_none(), "test must not connect to a relay");
        let path = match &s.chats["sender"].messages[0].kind {
            crate::state::MessageKind::File { saved_at: Some(path), .. } => path,
            _ => panic!("received video lost its saved path"),
        };
        let url = crate::media_server::url_for(std::path::Path::new(path)).unwrap();
        let (host, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let mut socket = std::net::TcpStream::connect(host).unwrap();
        socket.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
        write!(socket, "GET /{path} HTTP/1.1\r\nHost: {host}\r\nRange: bytes=512-1023\r\nConnection: close\r\n\r\n").unwrap();
        let mut response = Vec::new();
        socket.read_to_end(&mut response).unwrap();
        let split = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let header = String::from_utf8_lossy(&response[..split]);
        assert!(header.starts_with("HTTP/1.1 206"), "{header}");
        assert_eq!(&response[split + 4..], &bytes[512..1024]);
    }

    #[test]
    fn background_download_rejects_stale_session_before_commit() {
        let root = tempfile::tempdir().unwrap();
        let st = crate::state::AppState::boot(root.path().to_path_buf()).unwrap();
        let mut s = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.chats.insert("sender".into(), crate::state::ChatBook {
            summary: crate::state::summary_for("sender", "", false, false),
            messages: vec![crate::state::ChatMessage {
                meta: None, id: "video".into(), from: "sender".into(), time: "10:00".into(), at: Some(1),
                kind: crate::state::MessageKind::File {
                    cid: "original".into(), key_b64: "key".into(), nonce_b64: "nonce".into(),
                    name: "video.mp4".into(), size: 100, mime: Some("video/mp4".into()),
                    category: Some("video".into()), pack: None, saved_at: None, caption: None, transcript: None, view_seconds: None, chunk: None,
                },
            }],
        });
        let epoch = s.media_download_epoch;
        assert!(crate::commands::ensure_download_owner(&s, epoch, "sender", "video", "original").is_ok());
        assert!(crate::commands::ensure_download_owner(&s, epoch, "sender", "video", "other").is_err());
        s.log_out();
        assert!(crate::commands::ensure_download_owner(&s, epoch, "sender", "video", "original").is_err());
        let current = s.media_download_epoch;
        s.media_download_suspended = true;
        assert!(crate::commands::ensure_download_owner(&s, current, "sender", "video", "original").is_err());
    }

    #[test]
    fn deflate_roundtrip_and_shrinks_chat_json() {
        let msg = r#"{"id":"m-1","from":"me","time":"12:00","kind":{"type":"text","content":{"text":"hello there"}}},"#;
        let json = format!("[{}]", msg.repeat(500).trim_end_matches(','));
        let c = compress(json.as_bytes());
        assert!(c.len() * 10 < json.len(), "{} vs {}", c.len(), json.len());
        assert_eq!(decompress(&c).unwrap(), json.as_bytes());
    }
}
