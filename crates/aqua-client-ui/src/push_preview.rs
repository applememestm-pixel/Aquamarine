//! Notification previews from a read-only vault and the relay's pending queue.

use std::{collections::HashMap, path::Path};

use aqua_client_core::Vault;
#[cfg(target_os = "android")]
use aqua_client_core::{MasterKey, Transport};
use aqua_core::{
    keys::IdentityKeyPair,
    session::Session,
    wire::{Envelope, InitialMessage, PayloadKind, RelayMessage},
};
use serde::Serialize;

use crate::{bgnotify, commands, devlists, history, multidev, state};

#[derive(Serialize)]
pub(crate) struct Preview {
    pub id: String,
    pub chat: String,
    pub title: String,
    pub body: String,
    pub hidden: bool,
}

#[cfg(target_os = "android")]
async fn pending(dir: &Path, key: MasterKey) -> anyhow::Result<Vec<Preview>> {
    let (Some(url), Some(me)) = state::load_connection_hints(dir) else {
        return Ok(Vec::new());
    };
    let vault = Vault::open_read_only(&dir.join("vault.sqlite"), key)?;
    let (Some(identity), Some(prefs)) = (vault.load_identity()?, bgnotify::persisted_prefs(&vault))
    else {
        return Ok(Vec::new());
    };
    if !prefs.enabled {
        return Ok(Vec::new());
    }
    let queue = Transport::push_inbox(&url, &identity).await?;
    render_queue(dir, &vault, &identity, &me, &prefs, queue)
}

fn render_queue(
    dir: &Path,
    vault: &Vault,
    identity: &IdentityKeyPair,
    me: &str,
    prefs: &bgnotify::Prefs,
    queue: Vec<RelayMessage>,
) -> anyhow::Result<Vec<Preview>> {
    let groups = history::load_groups(vault).unwrap_or_default();
    let mut sessions = HashMap::new();
    let mut previews = Vec::new();
    for message in queue {
        let sender = multidev::base_user(&message.from);
        if sender == me || sender.starts_with("__") {
            continue;
        }
        let Some(text) = decrypt(vault, identity, &mut sessions, dir, &message) else {
            continue;
        };
        let (chat, inner) = if let Some(group) = text.strip_prefix(commands::GRPMSG_PREFIX) {
            let Ok(value) = serde_json::from_str::<serde_json::Value>(group) else {
                continue;
            };
            if value["sil"].as_bool() == Some(true) {
                continue;
            }
            let (Some(gid), Some(inner)) = (value["gid"].as_str(), value["body"].as_str()) else {
                continue;
            };
            let Some(group) = groups.get(gid) else {
                continue;
            };
            let room = state::resolve_room(group, value["room"].as_str());
            if !state::may_post_in(group, sender, inner, room.as_ref()) {
                continue;
            }
            (gid.to_owned(), inner.to_owned())
        } else {
            if prefs.blocked.iter().any(|id| id == sender)
                || commands::is_control_text(text.trim_start())
            {
                continue;
            }
            (sender.to_owned(), text)
        };
        if !bgnotify::allowed(prefs, &chat) || prefs.muted.contains(&chat) {
            continue;
        }
        let Some(id) = message.id else { continue };
        let app_locked = vault.get_record(crate::applock::KEY)?.is_some();
        let name = history::load_summary(vault, sender)
            .map(|chat| chat.name)
            .unwrap_or_else(|| sender.to_owned());
        let kind = state::classify_full(&inner, None).0;
        let (title, body, hidden) =
            bgnotify::message_preview(prefs, app_locked, &chat, name, &state::preview_for(&kind));
        previews.push(Preview {
            id,
            chat,
            title,
            body,
            hidden,
        });
    }
    Ok(previews)
}

fn decrypt(
    vault: &Vault,
    identity: &IdentityKeyPair,
    sessions: &mut HashMap<String, Session>,
    dir: &Path,
    message: &RelayMessage,
) -> Option<String> {
    let sender = multidev::base_user(&message.from);
    let plain = match message.kind {
        PayloadKind::Initial => {
            let initial: InitialMessage = bincode::deserialize(&message.payload).ok()?;
            if !devlists::allowed_from_disk(dir, sender, initial.sender_identity.dh_pub.as_bytes())
                || vault.initial_seen(&multidev::envelope_hash(&initial.ciphertext))
            {
                return None;
            }
            let (spk, _) = vault.latest_signed_prekey().ok()??;
            let opk = initial
                .used_opk_id
                .and_then(|id| vault.peek_one_time_prekey(id).ok().flatten());
            let (session, plain) = Session::accept_initial(identity, spk, opk, &initial).ok()?;
            sessions.insert(message.from.clone(), session);
            plain
        }
        PayloadKind::Envelope => {
            let envelope: Envelope = bincode::deserialize(&message.payload).ok()?;
            if let std::collections::hash_map::Entry::Vacant(slot) =
                sessions.entry(message.from.clone())
            {
                slot.insert(vault.load_session(&message.from).ok()??);
            }
            let session = sessions.get_mut(&message.from)?;
            if !devlists::allowed_from_disk(dir, sender, session.peer.dh_pub.as_bytes()) {
                return None;
            }
            session.decrypt(&envelope).ok()?
        }
        _ => return None,
    };
    Some(String::from_utf8_lossy(&plain).into_owned())
}

/// Invoked on the Android job's worker thread. Kotlin unwraps the local vault
/// key through Android Keystore before entering Rust.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_app_aquamarine_messenger_AquaFcmJob_nativePreviews(
    mut env: jni::JNIEnv<'_>,
    _this: jni::objects::JObject<'_>,
    dir: jni::objects::JString<'_>,
    key: jni::objects::JByteArray<'_>,
) -> jni::sys::jstring {
    let run = || -> anyhow::Result<String> {
        let path: String = env.get_string(&dir)?.into();
        let key = env.convert_byte_array(&key)?;
        let key = MasterKey(key.as_slice().try_into()?);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let previews = runtime.block_on(async {
            tokio::time::timeout(
                std::time::Duration::from_secs(12),
                pending(Path::new(&path), key),
            )
            .await?
        })?;
        Ok(serde_json::to_string(&previews)?)
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
        Ok(Ok(json)) => env
            .new_string(json)
            .map(|result| result.into_raw())
            .unwrap_or_default(),
        _ => std::ptr::null_mut(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aqua_client_core::MasterKey;
    use aqua_core::keys::{OneTimePreKey, PreKeyBundle, SignedPreKey};

    #[test]
    fn protected_queue_previews_do_not_consume_keys_or_sessions() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("vault.sqlite");
        let key = MasterKey::generate();
        let stored = Vault::open(&path, key.clone()).unwrap();
        let alice = IdentityKeyPair::generate();
        let bob = IdentityKeyPair::generate();
        let spk = SignedPreKey::generate(1, &bob);
        let opk = OneTimePreKey::generate(7);
        stored
            .save_signed_prekey(&spk, std::time::SystemTime::now())
            .unwrap();
        stored.save_one_time_prekey(&opk).unwrap();
        let bundle = PreKeyBundle {
            identity: bob.public(),
            signed_prekey: spk.public(),
            one_time_prekey: Some(opk.public()),
        };
        let (mut session, initial) =
            Session::start_as_initiator(&alice, &bundle, b"First message").unwrap();
        let followup = session.encrypt(b"Second message").unwrap();
        let message = |id: &str, kind, payload| RelayMessage {
            from: "alice".into(),
            to: "bob".into(),
            kind,
            payload,
            ts: None,
            id: Some(id.into()),
        };
        let queue = vec![
            message(
                "first",
                PayloadKind::Initial,
                bincode::serialize(&initial).unwrap(),
            ),
            message(
                "second",
                PayloadKind::Envelope,
                bincode::serialize(&followup).unwrap(),
            ),
        ];
        let readonly = Vault::open_read_only(&path, key).unwrap();
        let mut prefs = bgnotify::Prefs {
            enabled: true,
            preview: "full".into(),
            new_text: "New message".into(),
            locked_text: "Locked chat".into(),
            ..Default::default()
        };
        let render = |prefs: &bgnotify::Prefs| {
            render_queue(home.path(), &readonly, &bob, "bob", prefs, queue.clone()).unwrap()
        };
        let previews = render(&prefs);
        assert_eq!(previews.len(), 2);
        assert_eq!(previews[0].title, "alice");
        assert_eq!(previews[0].body, "First message");
        assert_eq!(previews[1].body, "Second message");

        prefs.preview = "none".into();
        assert!(render(&prefs)
            .iter()
            .all(|note| note.title == "Aquamarine" && note.body == "New message"));
        prefs.preview = "full".into();
        prefs.locked.push("alice".into());
        assert!(render(&prefs)
            .iter()
            .all(|note| note.hidden && note.body == "Locked chat"));
        prefs.locked.clear();
        stored
            .put_record(crate::applock::KEY, b"configured")
            .unwrap();
        assert!(render(&prefs)
            .iter()
            .all(|note| note.hidden && note.title == "Aquamarine"));
        prefs.muted.push("alice".into());
        assert!(render(&prefs).is_empty());
        prefs.muted.clear();
        prefs.blocked.push("alice".into());
        assert!(render(&prefs).is_empty());

        assert!(stored.load_session("alice").unwrap().is_none());
        assert!(stored.peek_one_time_prekey(7).unwrap().is_some());
        assert!(!stored.initial_seen(&multidev::envelope_hash(&initial.ciphertext)));
        assert!(readonly.put_record("unexpected-write", b"no").is_err());
    }
}
