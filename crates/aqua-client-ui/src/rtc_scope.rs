//! Experimental native sender for an opt-in same-account 1:1 RTC broker.
//! Not exposed via Tauri commands or selected by the ordinary call UI.
//! The broker must own this scope and cancel it before releasing the child.
//! Existing authenticated E2EE session only; no X3DH or device-list refresh
//! is performed on behalf of a renderer.
use std::{path::PathBuf, sync::{Arc, Weak}, time::{Duration, Instant}};
use aqua_client_core::Transport;
use aqua_core::session::Session;
use crate::{applock, commands::CALL_PREFIX, multidev, state::AppState};

const MAX_SIGNAL: usize = 65_536;
const LEASE_LIFETIME: Duration = Duration::from_secs(8*60*60);

pub(crate) struct CallScope {
    account: String,
    directory: PathBuf,
    account_epoch: u64,
    lock_epoch: u64,
    transport: Weak<Transport>,
    permit: aqua_client_core::transport::EphemeralPermit,
    peer: String,
    addr: String,
    peer_dh: [u8; 32],
    started: Instant,
    cancelled: bool,
}

impl CallScope {
    /// Native caller chooses an authenticated existing device address.
    /// Never grant a scope from untrusted renderer-supplied account identity.
    pub(crate) fn acquire(s: &AppState, peer: &str, addr: &str) -> Result<Self, String> {
        let t = s.transport.as_ref().filter(|t| t.is_alive()).ok_or("not connected")?;
        let account = s.username.as_ref().filter(|u| !u.is_empty()).ok_or("not registered")?;
        let session = s.sessions.get(addr).ok_or("no existing E2EE session")?;
        if applock::is_locked() || s.media_download_suspended || !s.registered ||
            peer == account || peer.starts_with("__") || peer.starts_with("grp_") ||
            peer != multidev::base_user(addr) ||
            !s.chats.get(peer).is_some_and(|c| c.summary.live) {
            return Err("not an eligible live call".into());
        }
        let dh = *session.peer.dh_pub.as_bytes();
        if !crate::devlists::allowed_from_disk(&s.data_dir, peer, &dh) {
            return Err("device isn't on the accepted list".into());
        }
        Ok(Self {
            account: account.clone(), directory: s.data_dir.clone(),
            account_epoch: s.media_download_epoch, lock_epoch: applock::call_generation(),
            transport: Arc::downgrade(t), permit:t.ephemeral_permit(), peer: peer.into(), addr: addr.into(),
            peer_dh: dh, started: Instant::now(), cancelled: false,
        })
    }
    pub(crate) fn cancel(&mut self) { self.cancelled = true; self.permit.cancel(); }

    pub(crate) fn validate(&self, s: &AppState) -> Result<(), String> {
        if self.cancelled || !self.permit.valid() || self.started.elapsed() > LEASE_LIFETIME ||
            s.media_download_epoch != self.account_epoch || s.data_dir != self.directory ||
            s.username.as_ref() != Some(&self.account) ||
            applock::call_generation() != self.lock_epoch || applock::is_locked() ||
            s.media_download_suspended || !s.registered ||
            !s.chats.get(&self.peer).is_some_and(|c| c.summary.live) ||
            !s.transport.as_ref().is_some_and(|t| t.is_alive() &&
                Weak::ptr_eq(&self.transport, &Arc::downgrade(t))) ||
            !s.sessions.get(&self.addr).is_some_and(|session| session.peer.dh_pub.as_bytes() == &self.peer_dh) ||
            !crate::devlists::allowed_from_disk(&s.data_dir, &self.peer, &self.peer_dh) {
            return Err("stale or cancelled call scope".into());
        }
        Ok(())
    }

    /// The caller must validate again under AppState lock before using async ICE results.
    pub(crate) fn ice_request(&self, s: &AppState) -> Result<(Arc<Transport>, aqua_client_core::transport::EphemeralPermit), String> {
        self.validate(s)?;
        Ok((self.transport.upgrade().ok_or("transport disconnected")?, self.permit.clone()))
    }

    /// Entire validation/encryption/persistence/enqueue is synchronous under
    /// the caller's AppState lock. No await, old connection, or offline outbox.
    /// A failed vault write does not advance the in-memory ratchet or send.
    pub(crate) fn send(&self, s: &mut AppState, signal: &str) -> Result<(), String> {
        self.validate(s)?;
        validate_signal(signal)?;
        self.send_validated(s, signal)
    }
    // Frame fields can only be constructed by the native negotiated protocol
    // or parsed strictly at authenticated incoming boundary.
    pub(crate) fn send_rtc2(&self,s:&mut AppState,frame:&crate::rtc2::Frame)->Result<(),String>{
        self.validate(s)?;
        let encoded=frame.encode();
        crate::rtc2::Frame::parse(&encoded,crate::rtc2::now()).map_err(str::to_string)?;
        self.send_validated(s,&encoded)
    }
    // Revoke queued prior signals; terminal frame gets a fresh permit on
    // the same validated transport. Already written bytes cannot be recalled.
    pub(crate) fn send_terminal(&mut self,s:&mut AppState,frame:&crate::rtc2::Frame)->Result<(),String>{
        self.validate(s)?;
        self.permit.cancel();
        self.permit=s.transport.as_ref().ok_or("not connected")?.ephemeral_permit();
        self.send_rtc2(s,frame)
    }
    fn send_validated(&self,s:&mut AppState,signal:&str)->Result<(),String>{
        let payload = format!("{CALL_PREFIX}{signal}");
        let mut bytes = bincode::serialize(s.sessions.get(&self.addr).ok_or("session lost")?)
            .map_err(|_| "copy session failed")?;
        let copied = bincode::deserialize::<Session>(&bytes);
        bytes.fill(0);
        let mut session = copied.map_err(|_| "copy session failed")?;
        let env = session.encrypt(payload.as_bytes()).map_err(|_| "encrypt failed")?;
        self.validate(s)?;
        s.vault.save_session(&self.addr, &session).map_err(|_| "save session failed")?;
        s.sessions.insert(self.addr.clone(), session);
        // Never register an ephemeral envelope with client retransmission.
        // Server inbox expiry and same-call nonce still require a negotiated
        // protocol; this function remains opt-in and not user reachable.
        s.transport.as_ref().ok_or("not connected")?
            .send_envelope_ephemeral(&self.addr, &env,&self.permit).map_err(|_| "transport disconnected".into())
    }
}

// A narrow subset matching the audio-only sidecar's already-reviewed shape.
// Full state/nonce gate is separately staged; this is a second native boundary.
pub(crate) fn validate_signal(signal: &str) -> Result<(), String> {
    if signal.len() > MAX_SIGNAL { return Err("signal too large".into()); }
    let v: serde_json::Value = serde_json::from_str(signal).map_err(|_| "bad signal")?;
    let o = v.as_object().ok_or("bad signal")?;
    let valid = match o.get("type").and_then(|v| v.as_str()) {
        Some("offer" | "answer") => o.len() == 2 && o.get("sdp").and_then(|v| v.as_str())
            .is_some_and(|s| s.starts_with("v=0") && !s.contains('\0')),
        Some("ice") => o.len() == 2 && o.get("candidate").and_then(|v| v.as_object()).is_some_and(|c|
            c.get("candidate").and_then(|v| v.as_str()).is_some_and(|s| !s.is_empty() && s.len() <= 2048 && !s.contains('\0')) &&
            c.iter().all(|(k,v)| match k.as_str() {
                "candidate" => true,
                "sdpMid" | "usernameFragment" => v.is_null() || v.as_str().is_some_and(|s| s.len() <= 256 && !s.contains('\0')),
                "sdpMLineIndex" => v.is_null() || v.as_u64().is_some_and(|n| n < 64),
                _ => false,
            })),
        Some("hangup" | "reject") => o.iter().all(|(k,v)| k == "type" ||
            k == "reason" && v.as_str().is_some_and(|s| s.len() <= 80 && !s.contains('\0'))),
        _ => false,
    };
    if valid { Ok(()) } else { Err("unsupported RTC signal".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_denies_missing_transport_and_invalid_signals() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::boot(dir.path().to_path_buf()).unwrap();
        let s = state.lock().unwrap();
        assert!(CallScope::acquire(&s, "peer", "peer").is_err());
        assert!(validate_signal(r#"{"type":"offer","sdp":"v=0\r\n"}"#).is_ok());
        assert!(validate_signal(r#"{"type":"ice","candidate":{"candidate":"x","sdpMid":"0","sdpMLineIndex":0}}"#).is_ok());
        assert!(validate_signal(r#"{"type":"hangup"}"#).is_ok());
        for bad in [r#"{"type":"read_file","path":"x"}"#, r#"{"type":"offer","sdp":"v=0","peer":"other"}"#,
            r#"{"type":"ice","candidate":{"candidate":"x","sdpMLineIndex":-1}}"#, r#"{"type":"hangup","elsewhere":true}"#] {
            assert!(validate_signal(bad).is_err(), "{bad}");
        }
    }
    // Explicitly invoked only with a loopback synthetic relay in a private network.
    #[tokio::test]
    #[ignore = "requires disposable local QA relay"]
    async fn scoped_real_transport_and_revocation() {
        use aqua_core::keys::{SignedPreKey, PreKeyBundle};
        use aqua_client_core::Incoming;
        let url = "http://127.0.0.1:18766";
        assert_eq!(std::env::var("AQUA_RTC_SCOPE_QA").as_deref(), Ok("isolated"));
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::boot(dir.path().to_path_buf()).unwrap();
        let alice = state.lock().unwrap().identity.clone();
        let bob_dir=tempfile::tempdir().unwrap();
        let bob_state=AppState::boot(bob_dir.path().to_path_buf()).unwrap();
        let bob=bob_state.lock().unwrap().identity.clone();
        for (id, name) in [(&alice, "qascopedalice"), (&bob, "qascopedbob")] {
            let secret = aqua_client_core::backup::auth_secret("QA-only-synthetic-pass", name);
            Transport::signup_account(url, id, name, &secret, name, "").await.unwrap();
        }
        let (a, mut alice_rx) = Transport::connect(url, "qascopedalice", &alice).await.unwrap();
        let (b, mut rx) = Transport::connect(url, "qascopedbob", &bob).await.unwrap();
        let spk = SignedPreKey::generate(1, &bob);
        let bundle = PreKeyBundle { identity: bob.public(), signed_prekey: spk.public(), one_time_prekey: None };
        let (session, initial) = Session::start_as_initiator(&alice, &bundle, b"synthetic chat").unwrap();
        let (mut bob_session, _) = Session::accept_initial(&bob, spk, None, &initial).unwrap();
        let mut scope = {
            let mut s = state.lock().unwrap();
            s.username = Some("qascopedalice".into());
            s.registered = true;
            s.transport = Some(Arc::new(a));
            s.chats.insert("qascopedbob".into(), crate::state::ChatBook {
                summary: crate::state::summary_for("qascopedbob", "", false, false), messages: vec![] });
            s.vault.save_session("qascopedbob", &session).unwrap();
            s.sessions.insert("qascopedbob".into(), session);
            let scope = CallScope::acquire(&s, "qascopedbob", "qascopedbob").unwrap();
            assert!(CallScope::acquire(&s, "wrong", "qascopedbob").is_err());
            scope.send(&mut s, r#"{"type":"offer","sdp":"v=0"}"#).unwrap();
            scope
        };
        let inc = tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.unwrap().unwrap();
        let Incoming::Envelope { from, envelope, .. } = inc else { panic!("expected encrypted envelope"); };
        assert_eq!(from, "qascopedalice");
        assert_eq!(bob_session.decrypt(&envelope).unwrap(), format!(r#"{CALL_PREFIX}{{"type":"offer","sdp":"v=0"}}"#).as_bytes());
        let bob_scope={
            let mut s=bob_state.lock().unwrap();
            s.username=Some("qascopedbob".into());s.registered=true;s.transport=Some(Arc::new(b));
            s.chats.insert("qascopedalice".into(),crate::state::ChatBook{summary:crate::state::summary_for("qascopedalice","",false,false),messages:vec![]});
            s.vault.save_session("qascopedalice",&bob_session).unwrap();
            s.sessions.insert("qascopedalice".into(),bob_session);
            CallScope::acquire(&s,"qascopedalice","qascopedalice").unwrap()
        };
        use crate::rtc2::{Conversation,Frame,Event,now};
        use serde_json::json;
        async fn frame(rx:&mut tokio::sync::mpsc::UnboundedReceiver<Incoming>,state:&std::sync::Mutex<AppState>,peer:&str)->Frame{
            let incoming=tokio::time::timeout(Duration::from_secs(8),rx.recv()).await.unwrap().unwrap();
            let Incoming::Envelope{from,envelope,..}=incoming else{panic!("expected envelope")};
            assert_eq!(peer,from);
            let mut s=state.lock().unwrap();
            let body=s.sessions.get_mut(peer).unwrap().decrypt(&envelope).unwrap();
            let txt=String::from_utf8(body).unwrap();
            Frame::parse(txt.strip_prefix(CALL_PREFIX).unwrap(),now()).unwrap()
        }
        let (mut ac,p)=Conversation::start(now());
        scope.send_rtc2(&mut state.lock().unwrap(),&p).unwrap();
        let probe=frame(&mut rx,&bob_state,"qascopedalice").await;
        let (mut bc,r)=Conversation::respond(&probe,now()).unwrap();
        assert!(ac.outgoing(json!({"type":"offer","sdp":"v=0"}),now()).is_err());
        bob_scope.send_rtc2(&mut bob_state.lock().unwrap(),&r).unwrap();
        assert_eq!(ac.receive(&frame(&mut alice_rx,&state,"qascopedbob").await,now()),Ok(Event::Ready));
        let o=ac.outgoing(json!({"type":"offer","sdp":"v=0"}),now()).unwrap();
        scope.send_rtc2(&mut state.lock().unwrap(),&o).unwrap();
        let offer=frame(&mut rx,&bob_state,"qascopedalice").await;
        assert_eq!(bc.receive(&offer,now()),Ok(Event::Ring));
        assert!(bc.outgoing(json!({"type":"answer","sdp":"v=0"}),now()).is_err());
        bc.accept(now()).unwrap();
        let ans=bc.outgoing(json!({"type":"answer","sdp":"v=0"}),now()).unwrap();
        bob_scope.send_rtc2(&mut bob_state.lock().unwrap(),&ans).unwrap();
        assert_eq!(ac.receive(&frame(&mut alice_rx,&state,"qascopedbob").await,now()),Ok(Event::Answer));
        let h=ac.outgoing(json!({"type":"hangup"}),now()).unwrap();scope.send_rtc2(&mut state.lock().unwrap(),&h).unwrap();
        assert_eq!(bc.receive(&frame(&mut rx,&bob_state,"qascopedalice").await,now()),Ok(Event::End));
        assert!(bc.receive(&offer,now()).is_err());
        {
            let mut s = state.lock().unwrap();
            let before = bincode::serialize(s.sessions.get("qascopedbob").unwrap()).unwrap();
            let before_disk = bincode::serialize(&s.vault.load_session("qascopedbob").unwrap().unwrap()).unwrap();
            assert!(scope.send(&mut s, r#"{"type":"read_file"}"#).is_err());
            s.media_download_epoch += 1;
            assert!(scope.send(&mut s, r#"{"type":"hangup"}"#).is_err());
            let other = CallScope::acquire(&s, "qascopedbob", "qascopedbob").unwrap();
            s.media_download_suspended = true;
            assert!(other.send(&mut s, r#"{"type":"hangup"}"#).is_err());
            s.media_download_suspended = false;
            let before_writer = CallScope::acquire(&s,"qascopedbob","qascopedbob").unwrap();
            s.transport.as_ref().unwrap().revoke_ephemeral();
            assert!(before_writer.send(&mut s,r#"{"type":"hangup"}"#).is_err());
            let before_lock = CallScope::acquire(&s, "qascopedbob", "qascopedbob").unwrap();
            crate::applock::revoke_call_scopes();
            assert!(before_lock.send(&mut s, r#"{"type":"hangup"}"#).is_err());
            let before_list = CallScope::acquire(&s, "qascopedbob", "qascopedbob").unwrap();
            std::fs::write(s.data_dir.join("dev-lists.json"), b"invalid JSON").unwrap();
            assert!(before_list.send(&mut s, r#"{"type":"hangup"}"#).is_err());
            std::fs::remove_file(s.data_dir.join("dev-lists.json")).unwrap();
            let mut cancel = CallScope::acquire(&s, "qascopedbob", "qascopedbob").unwrap();
            cancel.cancel();
            assert!(cancel.send(&mut s, r#"{"type":"hangup"}"#).is_err());
            scope.cancel();
            assert_eq!(before, bincode::serialize(s.sessions.get("qascopedbob").unwrap()).unwrap());
            assert_eq!(before_disk, bincode::serialize(&s.vault.load_session("qascopedbob").unwrap().unwrap()).unwrap());
            s.log_out();
            assert!(other.send(&mut s, r#"{"type":"hangup"}"#).is_err());
        }
        assert!(tokio::time::timeout(Duration::from_millis(300), rx.recv()).await.is_err());
    }
}
