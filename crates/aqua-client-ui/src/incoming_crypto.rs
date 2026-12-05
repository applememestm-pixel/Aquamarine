//! Decrypt incoming relay messages and persist their session state.

use std::sync::Mutex;

use aqua_core::{
    session::Session,
    wire::{Envelope, InitialMessage},
};

use crate::state::AppState;

pub(crate) fn accept_initial(
    state: &Mutex<AppState>,
    addr: &str,
    message: &InitialMessage,
) -> Option<String> {
    // A second copy of a first message (relay + Bluetooth / Wi-Fi): taken
    // again it would replace the session with a fresh one — back to its start.
    if crate::multidev::already_decrypted(&message.ciphertext) {
        return None;
    }

    // SPK + optional OPK from the vault under the lock. The OPK is only read
    // here; it is used up together with saving the session (REV-004).
    // Reserve this first message first (REV-005): copies from the relay and
    // Bluetooth / Wi-Fi are handled at once, and both passed the check.
    let hash = crate::multidev::envelope_hash(&message.ciphertext);
    let Some(_reserved) = crate::multidev::InitialGuard::reserve(hash) else {
        return None;
    };
    let (identity_clone, spk, opk) = {
        let s = state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // The same first message again after a restart (the in-memory set
        // is empty then): taken again it would replace the session.
        if s.vault.initial_seen(&hash) {
            return None;
        }
        let identity = s.identity.clone();
        let spk = match s.vault.latest_signed_prekey() {
            Ok(Some((spk, _))) => spk,
            _ => {
                tracing::warn!("no SPK for incoming initial");
                return None;
            }
        };
        let opk = message
            .used_opk_id
            .and_then(|id| s.vault.peek_one_time_prekey(id).ok().flatten());
        drop(s);
        (identity, spk, opk)
    };

    // Run the crypto outside the lock.
    let (session, plain) = match Session::accept_initial(&identity_clone, spk, opk, message) {
        Ok(x) => x,
        Err(e) => {
            tracing::warn!(?e, "accept_initial failed");
            return None;
        }
    };
    let plain_text = String::from_utf8_lossy(&plain).to_string();

    // The session belongs to the sender's DEVICE; the chat to the account.
    {
        let mut s = state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Session + used-up prekey + replay mark in one transaction. If it
        // fails, nothing changed: the message isn't taken (a copy of it can
        // still open the session), and it isn't shown either.
        match s
            .vault
            .commit_initial(addr, &session, message.used_opk_id, &hash)
        {
            Ok(true) => {}
            Ok(false) => return None,
            Err(e) => {
                tracing::warn!(?e, "commit_initial failed — first message not taken");
                return None;
            }
        }
        // Only now, when it's stored: marked earlier, a copy of a message
        // whose commit failed would have been dropped as "already read".
        crate::multidev::note_decrypted(&message.ciphertext);
        // Both sides opened a session at once: theirs arrives after ours was
        // already in use. Keep ours — what they sent with it still decrypts.
        if let Some(old) = s.sessions.insert(addr.to_owned(), session) {
            let _ = s
                .vault
                .save_session(&format!("{addr}{}", crate::state::PREV_SESSION), &old);
            s.prev_sessions.insert(addr.to_owned(), old);
        }
    }
    crate::multidev::note_sender(addr);
    Some(plain_text)
}

pub(crate) enum EnvelopeResult {
    Decrypted(String),
    Duplicate,
    RepairNeeded,
}

pub(crate) fn decrypt_envelope(
    state: &Mutex<AppState>,
    addr: &str,
    envelope: &Envelope,
) -> EnvelopeResult {
    // Decrypt and persist state. Keep this scope narrow so we don't
    // hold the state lock across the subsequent emit.
    let text = {
        let mut s = state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let plain = {
            let Some(session) = s.sessions.get_mut(addr) else {
                drop(s);
                if crate::multidev::already_decrypted(&envelope.ciphertext) {
                    return EnvelopeResult::Duplicate;
                }
                tracing::warn!(peer = %addr, "envelope for unknown session — starting a new one with the device");
                return EnvelopeResult::RepairNeeded;
            };
            match session.decrypt(envelope) {
                Ok(p) => p,
                // Sent with the session a crossing one replaced: it works —
                // make it the current one again (Signal does the same), so
                // both ends settle on one session.
                Err(e) => match s.prev_sessions.get_mut(addr).map(|p| p.decrypt(envelope)) {
                    Some(Ok(p)) => {
                        let prev = s.prev_sessions.remove(addr).expect("just used");
                        if let Some(cur) = s.sessions.insert(addr.to_owned(), prev) {
                            s.prev_sessions.insert(addr.to_owned(), cur);
                        }
                        if let Some(cur) = s.prev_sessions.get(addr) {
                            let _ = s.vault.save_session(
                                &format!("{addr}{}", crate::state::PREV_SESSION),
                                cur,
                            );
                        }
                        tracing::info!(peer = %addr, "message from the previous session — switched back to it");
                        p
                    }
                    _ => {
                        drop(s);
                        // A second copy of what already came: nothing wrong.
                        if crate::multidev::already_decrypted(&envelope.ciphertext) {
                            return EnvelopeResult::Duplicate;
                        }
                        tracing::warn!(?e, peer = %addr, "decrypt failed — starting a new session with the device");
                        return EnvelopeResult::RepairNeeded;
                    }
                },
            }
        };
        crate::multidev::note_decrypted(&envelope.ciphertext);
        if let Some(session) = s.sessions.get(addr) {
            if let Err(e) = s.vault.save_session(addr, session) {
                tracing::warn!(?e, "save_session after decrypt");
            }
        }
        String::from_utf8_lossy(&plain).to_string()
    };
    EnvelopeResult::Decrypted(text)
}
