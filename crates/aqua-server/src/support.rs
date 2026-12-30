//! Dedicated server-authenticated system support channel. This is not a user,
//! a bot token, an E2EE message, or a forgeable chat sender. No code stored clear.
use super::{now_secs, DirError, Directory};
use crate::{AppState, Caller};
use axum::{extract::State, http::StatusCode, Json};
use rand_core::{OsRng, RngCore};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
const TTL: u64 = 300;
const LIMIT: i64 = 5;
const MAX_PENDING: i64 = 8;
type Err = (StatusCode, String);
fn denied() -> Err {
    (
        StatusCode::FORBIDDEN,
        "trusted device approval required".into(),
    )
}
fn gone() -> Err {
    (StatusCode::GONE, "approval expired or unavailable".into())
}
fn db_err(_: rusqlite::Error) -> Err {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "support storage error".into(),
    )
}
fn token_ok(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}
fn random_id() -> String {
    let mut b = [0u8; 16];
    OsRng.fill_bytes(&mut b);
    hex::encode(b)
}
fn otp() -> String {
    let bound = 100_000_000u32;
    let max = u32::MAX - u32::MAX % bound;
    loop {
        let n = OsRng.next_u32();
        if n < max {
            return format!("{:08}", n % bound);
        }
    }
}
fn proof(key: &[u8; 32], id: &str, code: &str) -> Vec<u8> {
    aqua_core::crypto::hmac_sha256(key, format!("aqua-support-v1\0{id}\0{code}").as_bytes())
        .to_vec()
}
fn fingerprint(db: &Connection, uid: &str) -> rusqlite::Result<(String, Vec<u8>)> {
    let (u, p, s, r): (String, String, String, String) = db.query_row(
        "SELECT username,password,security,recovery FROM users WHERE uid=?1 AND is_bot=0",
        [uid],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let mut h = Sha256::new();
    for v in [p, s, r] {
        h.update((v.len() as u64).to_be_bytes());
        h.update(v.as_bytes())
    }
    Ok((u, h.finalize().to_vec()))
}
fn uid(db: &Connection, user: &str) -> rusqlite::Result<String> {
    db.query_row(
        "SELECT uid FROM users WHERE username=?1 AND is_bot=0",
        [user],
        |r| r.get(0),
    )
}
fn enabled_uid(db: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(db
        .query_row(
            "SELECT enabled FROM support_policy WHERE uid=?1",
            [id],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .unwrap_or(0)
        == 1)
}
fn actor(db: &Connection, dh: &[u8; 32]) -> Result<(String, String, bool), Err> {
    let u = Directory::find_device_account(db, dh).ok_or_else(denied)?;
    let (id, primary): (String, Vec<u8>) = db
        .query_row(
            "SELECT uid,identity_dh FROM users WHERE username=?1 AND is_bot=0",
            [&u],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db_err)?;
    Ok((u, id, primary.as_slice() == dh))
}
pub(super) fn schema(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS support_policy(uid TEXT PRIMARY KEY,enabled INTEGER NOT NULL DEFAULT 0); CREATE TABLE IF NOT EXISTS support_pending(id TEXT PRIMARY KEY,uid TEXT NOT NULL,dh BLOB NOT NULL,device TEXT NOT NULL,created INTEGER NOT NULL,expires INTEGER NOT NULL,state INTEGER NOT NULL DEFAULT 0,attempts INTEGER NOT NULL DEFAULT 0,credential BLOB NOT NULL,code_hash BLOB,approver BLOB); CREATE INDEX IF NOT EXISTS support_pending_uid ON support_pending(uid,expires); CREATE INDEX IF NOT EXISTS support_pending_dh ON support_pending(dh,expires);")
}
impl Directory {
    pub(super) fn support_enabled_for(db: &Connection, user: &str) -> Result<bool, DirError> {
        Ok(enabled_uid(db, &uid(db, user)?)?)
    }
    pub(super) fn support_begin(
        &self,
        db: &Connection,
        user: &str,
        dh: &[u8; 32],
        name: &str,
    ) -> Result<Option<String>, DirError> {
        let id = uid(db, user)?;
        if !enabled_uid(db, &id)? {
            return Ok(None);
        }
        let now = now_secs() as i64;
        db.execute("DELETE FROM support_pending WHERE expires<?1", [now])?;
        if let Some(existing)=db.query_row("SELECT id FROM support_pending WHERE uid=?1 AND dh=?2 AND state IN (0,1) AND expires>=?3",params![id,dh.as_slice(),now],|r|r.get(0)).optional()?{return Ok(Some(existing))}
        let n: i64 = db.query_row(
            "SELECT COUNT(*) FROM support_pending WHERE uid=?1 AND expires>=?2",
            params![id, now],
            |r| r.get(0),
        )?;
        if n >= MAX_PENDING {
            return Err(DirError::TooManyTries);
        }
        let nonce = random_id();
        let (_, cred) = fingerprint(db, &id)?;
        db.execute("INSERT INTO support_pending(id,uid,dh,device,created,expires,credential) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![nonce,id,dh.as_slice(),name.trim().chars().take(48).collect::<String>(),now,now+TTL as i64,cred])?;
        Ok(Some(nonce))
    }
    pub(crate) fn support_blocks(&self, dh: &[u8; 32]) -> bool {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT 1 FROM support_pending WHERE dh=?1 AND state IN (0,1) AND expires>=?2 LIMIT 1",
            params![dh.as_slice(), now_secs() as i64],
            |_| Ok(()),
        )
        .optional()
        .map(|v| v.is_some())
        .unwrap_or(true)
    }
    /// Fail closed if the table cannot be read, including federation startup/admin config.
    pub(crate) fn support_any_enabled(&self) -> bool {
        self.db
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .query_row(
                "SELECT 1 FROM support_policy p JOIN users u ON p.uid=u.uid WHERE p.enabled=1 AND u.is_bot=0 LIMIT 1",
                [],
                |_| Ok(()),
            )
            .optional()
            .map(|r| r.is_some())
            .unwrap_or(true)
    }
    /// A pending identity may use only its explicitly verified emergency recovery route,
    /// and only for the account that issued the outstanding request.
    pub(super) fn support_recovery_scope(
        db: &Connection,
        username: &str,
        dh: &[u8; 32],
    ) -> Result<(), DirError> {
        let requested:Option<String>=db.query_row("SELECT uid FROM support_pending WHERE dh=?1 AND state IN (0,1) AND expires>=?2 ORDER BY created DESC LIMIT 1",params![dh.as_slice(),now_secs() as i64],|r|r.get(0)).optional()?;
        if let Some(target) = requested {
            if uid(db, username)? != target {
                return Err(DirError::NotOwner);
            }
        }
        Ok(())
    }
    pub(super) fn support_recovery_complete(
        db: &Connection,
        username: &str,
        dh: &[u8; 32],
    ) -> Result<(), DirError> {
        let id = uid(db, username)?;
        db.execute("UPDATE support_pending SET state=2,code_hash=NULL WHERE uid=?1 AND dh=?2 AND state IN (0,1)",params![id,dh.as_slice()])?;
        Ok(())
    }
    pub(crate) fn support_protected_user(&self, u: &str) -> Result<bool, DirError> {
        Self::support_enabled_for(&self.db.lock().unwrap(), u)
    }
    fn support_feed(&self, dh: &[u8; 32]) -> Result<Value, Err> {
        let db = self.db.lock().unwrap();
        let (_, id, primary) = actor(&db, dh)?;
        let on = enabled_uid(&db, &id).map_err(db_err)?;
        let mut q=db.prepare("SELECT id,device,created,expires,state FROM support_pending WHERE uid=?1 AND expires>=?2 ORDER BY created DESC LIMIT 8").map_err(db_err)?;
        let entries=q.query_map(params![id,now_secs() as i64],|r|Ok(json!({"id":r.get::<_,String>(0)?,"device":r.get::<_,String>(1)?,"created":r.get::<_,i64>(2)?,"expires":r.get::<_,i64>(3)?,"state":r.get::<_,i64>(4)?}))).map_err(db_err)?.collect::<Result<Vec<_>,_>>().map_err(db_err)?;
        Ok(
            json!({"kind":"aquamarine-system-support-v1","enabled":on,"primary":primary,"entries":entries}),
        )
    }
    fn support_set(&self, dh: &[u8; 32], enabled: bool, recovery_check: &str) -> Result<(), Err> {
        let mut db = self.db.lock().unwrap();
        let t = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let (user, id, primary) = actor(&t, dh)?;
        if !primary {
            return Err(denied());
        }
        if enabled {
            let (sec, recovery, password): (String, String, String) = t
                .query_row(
                    "SELECT security,recovery,password FROM users WHERE username=?1",
                    [user],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .map_err(db_err)?;
            // The existing hash-derived recovery credential must be proven,
            // not merely present. Both checks and the policy write share one
            // immediate transaction. Never retain or log the supplied check.
            if recovery.is_empty() || password.is_empty() {
                return Err((
                    StatusCode::CONFLICT,
                    "Set up and save your password and 24-word recovery key first".into(),
                ));
            }
            if !(32..=128).contains(&recovery_check.len())
                || !super::subtle_eq(
                    super::recovery_hash(recovery_check.trim()).as_bytes(),
                    recovery.as_bytes(),
                )
            {
                return Err((
                    StatusCode::CONFLICT,
                    "The saved recovery key was not verified. Enter your own current 24 words"
                        .into(),
                ));
            }
            if !serde_json::from_str::<super::Security>(&sec)
                .unwrap_or_default()
                .portable()
            {
                return Err((
                    StatusCode::CONFLICT,
                    "Set up two-step verification first".into(),
                ));
            }
        }
        t.execute("INSERT INTO support_policy(uid,enabled) VALUES(?1,?2) ON CONFLICT(uid) DO UPDATE SET enabled=excluded.enabled",params![id,enabled as i64]).map_err(db_err)?;
        if !enabled {
            t.execute(
                "UPDATE support_pending SET state=3,code_hash=NULL WHERE uid=?1 AND state IN (0,1)",
                [id],
            )
            .map_err(db_err)?;
        }
        t.commit().map_err(db_err)
    }
    fn support_decide(&self, dh: &[u8; 32], id: &str, allow: bool) -> Result<Value, Err> {
        if !token_ok(id) {
            return Err(gone());
        }
        let mut db = self.db.lock().unwrap();
        let t = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let (_, user, _) = actor(&t, dh)?;
        let (owner, expires, state, credential): (String, i64, i64, Vec<u8>) = t
            .query_row(
                "SELECT uid,expires,state,credential FROM support_pending WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(|_| gone())?;
        if owner != user {
            return Err(denied());
        }
        if expires < now_secs() as i64
            || state != 0
            || !enabled_uid(&t, &owner).map_err(db_err)?
            || fingerprint(&t, &owner).map_err(db_err)?.1 != credential
        {
            return Err(gone());
        }
        let code = allow.then(otp);
        let hash = code.as_ref().map(|c| proof(&self.otp_key, id, c));
        t.execute(
            "UPDATE support_pending SET state=?2,code_hash=?3,approver=?4 WHERE id=?1",
            params![id, if allow { 1 } else { 3 }, hash, dh.as_slice()],
        )
        .map_err(db_err)?;
        t.commit().map_err(db_err)?;
        Ok(json!({"id":id,"code":code,"expires":expires}))
    }
    fn support_finish(&self, dh: &[u8; 32], id: &str, code: &str) -> Result<String, Err> {
        if !token_ok(id) || code.len() != 8 || !code.bytes().all(|c| c.is_ascii_digit()) {
            return Err(gone());
        }
        let mut db = self.db.lock().unwrap();
        let t = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let (owner,key,device,expires,state,attempts,cred,hash,approver):(String,Vec<u8>,String,i64,i64,i64,Vec<u8>,Option<Vec<u8>>,Option<Vec<u8>>)=t.query_row("SELECT uid,dh,device,expires,state,attempts,credential,code_hash,approver FROM support_pending WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?))).map_err(|_|gone())?;
        if key.as_slice() != dh {
            return Err(denied());
        }
        if expires < now_secs() as i64
            || state != 1
            || attempts >= LIMIT
            || !enabled_uid(&t, &owner).map_err(db_err)?
        {
            return Err(gone());
        }
        let (username, current) = fingerprint(&t, &owner).map_err(db_err)?;
        let approver = approver
            .and_then(|x| <[u8; 32]>::try_from(x).ok())
            .ok_or_else(gone)?;
        if current != cred
            || Directory::find_device_account(&t, &approver).as_deref() != Some(&username)
            || Directory::find_device_account(&t, dh).is_some()
        {
            return Err(gone());
        }
        let p = proof(&self.otp_key, id, code);
        if hash
            .as_deref()
            .map(|h| h.ct_eq(&p).unwrap_u8() != 1)
            .unwrap_or(true)
        {
            t.execute("UPDATE support_pending SET attempts=attempts+1,state=CASE WHEN attempts+1>=?2 THEN 3 ELSE state END WHERE id=?1",params![id,LIMIT]).map_err(db_err)?;
            t.commit().map_err(db_err)?;
            return Err((StatusCode::UNAUTHORIZED, "invalid approval code".into()));
        }
        Directory::append_device(&t, &username, dh, &device, now_secs()).map_err(|_| denied())?;
        t.execute(
            "UPDATE support_pending SET state=2,code_hash=NULL WHERE id=?1",
            [id],
        )
        .map_err(db_err)?;
        t.commit().map_err(db_err)?;
        Ok(username)
    }
}
#[derive(Deserialize)]
pub(crate) struct Policy {
    enabled: bool,
    #[serde(default)]
    recovery_check: String,
}
#[derive(Deserialize)]
pub(crate) struct Decision {
    id: String,
    allow: bool,
}
#[derive(Deserialize)]
pub(crate) struct Finish {
    id: String,
    code: String,
}
pub(crate) async fn feed(
    State(s): State<AppState>,
    Caller(dh): Caller,
) -> Result<Json<Value>, Err> {
    s.directory.support_feed(&dh).map(Json)
}
pub(crate) async fn policy(
    State(s): State<AppState>,
    Caller(dh): Caller,
    Json(b): Json<Policy>,
) -> Result<StatusCode, Err> {
    // Read lock remains held through the DB transaction; admin federation
    // edits take the write lock then read the same DB, preventing a race.
    let fed = s.fed.read().map_err(|_| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "Relay configuration unavailable".into(),
        )
    })?;
    if b.enabled && (fed.is_some() || !s.require_registration) {
        return Err((
            StatusCode::CONFLICT,
            "Device authorization is unavailable on federated or legacy open relays".into(),
        ));
    }
    s.directory
        .support_set(&dh, b.enabled, &b.recovery_check)
        .map(|_| StatusCode::NO_CONTENT)
}
pub(crate) async fn decide(
    State(s): State<AppState>,
    Caller(dh): Caller,
    Json(b): Json<Decision>,
) -> Result<Json<Value>, Err> {
    s.directory.support_decide(&dh, &b.id, b.allow).map(Json)
}
pub(crate) async fn finish(
    State(s): State<AppState>,
    Caller(dh): Caller,
    Json(b): Json<Finish>,
) -> Result<Json<Value>, Err> {
    let username = s.directory.support_finish(&dh, &b.id, &b.code)?;
    s.fed_kick.notify_waiters();
    Ok(Json(json!({"username":username})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aqua_core::keys::IdentityKeyPair;
    use axum::{
        body::{to_bytes, Body},
        http::Request,
    };
    use std::sync::Arc;
    use tower::ServiceExt;
    async fn call(
        ro: axum::Router,
        method: &str,
        path: &str,
        token: &str,
        b: Value,
    ) -> (StatusCode, String) {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", format!("Bearer {token}"))
            .header("x-aqua-version", "2.0.0")
            .header("content-type", "application/json")
            .body(Body::from(b.to_string()))
            .unwrap();
        let r = ro.oneshot(req).await.unwrap();
        let status = r.status();
        let text = String::from_utf8_lossy(&to_bytes(r.into_body(), 1024 * 1024).await.unwrap())
            .to_string();
        (status, text)
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn actual_support_router_authorizes_only_exact_device() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("support.sqlite");
        let owner = IdentityKeyPair::generate();
        let candidate = IdentityKeyPair::generate();
        let outsider = IdentityKeyPair::generate();
        let old = *owner.public().dh_pub.as_bytes();
        let new = *candidate.public().dh_pub.as_bytes();
        let other = *outsider.public().dh_pub.as_bytes();
        let mut s = AppState::isolated(temp.path().join("blobs"), None);
        let d = Directory::open_path(path.to_str().unwrap()).unwrap();
        for (k, dh) in [(&owner, old), (&candidate, new), (&outsider, other)] {
            d.bind_identity_sign(&dh, k.public().sign_pub.as_bytes())
                .unwrap();
        }
        d.register_plain("proofowner", &old, "test-password", "")
            .unwrap();
        d.register_plain("proofother", &other, "test-password", "")
            .unwrap();
        let secret = d.totp_setup("proofowner").unwrap();
        let code = format!(
            "{:06}",
            crate::totp::code_at(
                &crate::totp::unbase32(&secret).unwrap(),
                crate::totp::now_step()
            )
        );
        let backups = d.totp_enable("proofowner", &code).unwrap();
        s.directory = Arc::new(d);
        let a = s.auth.mint_token(old).0;
        let b = s.auth.mint_token(new).0;
        let c = s.auth.mint_token(other).0;
        let ro = crate::app(s.clone());
        let recovery = "a".repeat(64); // fixture check, not recovery words
        let (status, body) = call(
            ro.clone(),
            "PUT",
            "/v1/me/support",
            &a,
            json!({"enabled":true,"recovery_check":recovery}),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert!(!s.directory.support_any_enabled());
        s.directory
            .set_recovery("proofowner", &old, &recovery)
            .unwrap();
        let (status, body) = call(
            ro.clone(),
            "PUT",
            "/v1/me/support",
            &a,
            json!({"enabled":true,"recovery_check":"b".repeat(64)}),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert!(!s.directory.support_any_enabled());
        let mut open = s.clone();
        open.require_registration = false;
        assert_eq!(
            call(
                crate::app(open),
                "PUT",
                "/v1/me/support",
                &a,
                json!({"enabled":true,"recovery_check":recovery})
            )
            .await
            .0,
            StatusCode::CONFLICT
        );
        *s.fed.write().unwrap() = crate::fed::Fed::new(crate::fed::FedConfig {
            secret: "test-only-federation-secret".into(),
            mode: "network".into(),
            public_url: "http://127.0.0.1:9".into(),
            ephemeral: true,
            ..Default::default()
        });
        assert!(s.fed.read().unwrap().is_some());
        assert_eq!(
            call(
                ro.clone(),
                "PUT",
                "/v1/me/support",
                &a,
                json!({"enabled":true,"recovery_check":recovery})
            )
            .await
            .0,
            StatusCode::CONFLICT
        );
        *s.fed.write().unwrap() = None;
        assert_eq!(
            call(
                ro.clone(),
                "PUT",
                "/v1/me/support",
                &a,
                json!({"enabled":true,"recovery_check":recovery})
            )
            .await
            .0,
            StatusCode::NO_CONTENT
        );
        assert!(s.directory.support_any_enabled());
        // Use an ephemeral injected config; avoid reading/saving a host config.
        *s.fed.write().unwrap() = crate::fed::Fed::new(crate::fed::FedConfig {
            secret: "test-only-federation-secret".into(),
            mode: "network".into(),
            public_url: "http://127.0.0.1:9".into(),
            ephemeral: true,
            ..Default::default()
        });
        assert!(crate::fed::admin_update(&s, |c| {
            c.secret = "test-only-federation-secret".into();
            c.mode = "network".into();
            c.ephemeral = true;
        })
        .is_err());
        assert!(s.fed.read().unwrap().is_some());
        *s.fed.write().unwrap() = None;
        let (status,body)=call(ro.clone(),"POST","/v1/users/signin",&b,json!({"username":"proofowner","password":"test-password","totp":backups[0],"device_name":"fixture"})).await;
        assert_eq!(status, StatusCode::PRECONDITION_REQUIRED, "{body}");
        let id = body.strip_prefix("pending-device:").unwrap().to_owned();
        assert!(s.directory.device_role("proofowner", &new).is_none());
        for path in ["/v1/me/support", "/v1/me/devices", "/v1/backup"] {
            assert_eq!(
                call(ro.clone(), "GET", path, &b, Value::Null).await.0,
                StatusCode::FORBIDDEN
            );
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let live = ro.clone();
        let serve = tokio::spawn(async move {
            axum::serve(listener, live).await.unwrap();
        });
        let ws = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/v1/ws?user=proofowner&token={b}&v=2.0.0"
        ))
        .await;
        assert!(
            matches!(ws,Err(tokio_tungstenite::tungstenite::Error::Http(r)) if r.status()==StatusCode::FORBIDDEN)
        );
        serve.abort();
        let (st, body) = call(ro.clone(), "GET", "/v1/me/support", &a, Value::Null).await;
        assert_eq!(st, StatusCode::OK);
        assert!(body.contains(&id));
        assert!(!body.contains("code_hash"));
        assert!(!call(ro.clone(), "GET", "/v1/me/support", &c, Value::Null)
            .await
            .1
            .contains(&id));
        assert_eq!(
            call(
                ro.clone(),
                "POST",
                "/v1/me/support/decide",
                &c,
                json!({"id":id,"allow":true})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            call(
                ro.clone(),
                "POST",
                "/v1/me/support/finish",
                &b,
                json!({"id":id,"code":"12345678"})
            )
            .await
            .0,
            StatusCode::GONE
        );
        let (st, res) = call(
            ro.clone(),
            "POST",
            "/v1/me/support/decide",
            &a,
            json!({"id":id,"allow":true}),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{res}");
        let result: Value = serde_json::from_str(&res).unwrap();
        let code = result["code"].as_str().unwrap();
        assert_eq!(code.len(), 8);
        assert!(!call(ro.clone(), "GET", "/v1/me/support", &a, Value::Null)
            .await
            .1
            .contains(code));
        assert_eq!(
            call(
                ro.clone(),
                "POST",
                "/v1/me/support/finish",
                &c,
                json!({"id":id,"code":code})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            call(
                ro.clone(),
                "POST",
                "/v1/me/support/decide",
                &a,
                json!({"id":id,"allow":true})
            )
            .await
            .0,
            StatusCode::GONE
        );
        let x = call(
            ro.clone(),
            "POST",
            "/v1/me/support/finish",
            &b,
            json!({"id":id,"code":code}),
        );
        let y = call(
            ro.clone(),
            "POST",
            "/v1/me/support/finish",
            &b,
            json!({"id":id,"code":code}),
        );
        let (x, y) = tokio::join!(x, y);
        let mut codes = [x.0.as_u16(), y.0.as_u16()];
        codes.sort();
        assert_eq!(codes, [200, 410]);
        assert_eq!(s.directory.device_role("proofowner", &new), Some(false));
        assert_eq!(
            call(ro.clone(), "GET", "/v1/me/devices", &b, Value::Null)
                .await
                .0,
            StatusCode::OK
        );
        let emergency = IdentityKeyPair::generate();
        let emergency_dh = *emergency.public().dh_pub.as_bytes();
        s.directory
            .bind_identity_sign(&emergency_dh, emergency.public().sign_pub.as_bytes())
            .unwrap();
        let e = s.auth.mint_token(emergency_dh).0;
        let (st,body)=call(ro.clone(),"POST","/v1/users/signin",&e,json!({"username":"proofowner","password":"test-password","totp":backups[1],"device_name":"lost-device fixture"})).await;
        assert_eq!(st, StatusCode::PRECONDITION_REQUIRED, "{body}");
        let pending = body.strip_prefix("pending-device:").unwrap().to_owned();
        assert!(s.directory.support_blocks(&emergency_dh));
        // Pending proof is not a generic signin bypass: different account,
        // no recovery, and incorrect recovery all remain denied.
        assert_eq!(
            call(
                ro.clone(),
                "POST",
                "/v1/users/signin",
                &e,
                json!({"username":"proofother","password":"test-password","recovery":recovery})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            call(
                ro.clone(),
                "POST",
                "/v1/users/signin",
                &e,
                json!({"username":"proofowner","password":"test-password","totp":backups[2]})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        assert_ne!(call(ro.clone(),"POST","/v1/users/signin",&e,json!({"username":"proofowner","password":"test-password","recovery":"b".repeat(64)})).await.0,StatusCode::OK);
        assert!(s.directory.support_blocks(&emergency_dh));
        assert_eq!(
            call(
                ro.clone(),
                "POST",
                "/v1/users/signin",
                &e,
                json!({"username":"proofowner","password":"test-password","recovery":recovery})
            )
            .await
            .0,
            StatusCode::OK
        );
        assert!(!s.directory.support_blocks(&emergency_dh));
        assert_eq!(
            s.directory.device_role("proofowner", &emergency_dh),
            Some(false)
        );
        assert_eq!(
            call(
                ro.clone(),
                "POST",
                "/v1/me/support/finish",
                &e,
                json!({"id":pending,"code":"12345678"})
            )
            .await
            .0,
            StatusCode::GONE
        );
        // Reboot with an approved, still-pending request. DB policy and
        // pending membership survive; old token and volatile HMAC code do not.
        let reboot_key = IdentityKeyPair::generate();
        let reboot_dh = *reboot_key.public().dh_pub.as_bytes();
        s.directory
            .bind_identity_sign(&reboot_dh, reboot_key.public().sign_pub.as_bytes())
            .unwrap();
        let prior_token = s.auth.mint_token(reboot_dh).0;
        let (st,body)=call(ro.clone(),"POST","/v1/users/signin",&prior_token,json!({"username":"proofowner","password":"test-password","totp":backups[2],"device_name":"reboot fixture"})).await;
        assert_eq!(st, StatusCode::PRECONDITION_REQUIRED, "{body}");
        let reboot_id = body.strip_prefix("pending-device:").unwrap().to_owned();
        let (st, body) = call(
            ro.clone(),
            "POST",
            "/v1/me/support/decide",
            &a,
            json!({"id":reboot_id,"allow":true}),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let response: Value = serde_json::from_str(&body).unwrap();
        let prior_code = response["code"].as_str().unwrap().to_owned();
        {
            let db = s.directory.db.lock().unwrap();
            let hash: Vec<u8> = db
                .query_row(
                    "SELECT code_hash FROM support_pending WHERE id=?1",
                    [&reboot_id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(hash.len(), 32);
            assert_ne!(hash.as_slice(), prior_code.as_bytes());
            let saved: String = db
                .query_row(
                    "SELECT recovery FROM users WHERE username='proofowner'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(saved, super::super::recovery_hash(&recovery));
            assert_ne!(saved, recovery);
        }
        drop(ro);
        drop(s);
        let mut restarted = AppState::isolated(temp.path().join("blobs"), None);
        restarted.directory = Arc::new(Directory::open_path(path.to_str().unwrap()).unwrap());
        assert!(restarted.directory.support_any_enabled());
        assert!(restarted.directory.support_blocks(&reboot_dh));
        assert!(restarted
            .directory
            .device_role("proofowner", &reboot_dh)
            .is_none());
        let ro2 = crate::app(restarted.clone());
        let new_token = restarted.auth.mint_token(reboot_dh).0;
        let trusted_token = restarted.auth.mint_token(old).0;
        assert_eq!(
            call(
                ro2.clone(),
                "POST",
                "/v1/me/support/finish",
                &prior_token,
                json!({"id":reboot_id,"code":prior_code})
            )
            .await
            .0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            call(
                ro2.clone(),
                "POST",
                "/v1/me/support/finish",
                &new_token,
                json!({"id":reboot_id,"code":prior_code})
            )
            .await
            .0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            call(
                ro2.clone(),
                "POST",
                "/v1/me/support/decide",
                &trusted_token,
                json!({"id":reboot_id,"allow":true})
            )
            .await
            .0,
            StatusCode::GONE
        );
        assert!(restarted.directory.support_blocks(&reboot_dh));
        assert!(restarted
            .directory
            .device_role("proofowner", &reboot_dh)
            .is_none());
        // Synthetic expiration in disposable DB, no wall-clock sleeping.
        restarted
            .directory
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE support_pending SET expires=?2 WHERE id=?1",
                params![reboot_id, now_secs() as i64 - 1],
            )
            .unwrap();
        assert_eq!(
            call(
                ro2.clone(),
                "POST",
                "/v1/me/support/finish",
                &new_token,
                json!({"id":reboot_id,"code":prior_code})
            )
            .await
            .0,
            StatusCode::GONE
        );
        assert_eq!(
            call(
                ro2.clone(),
                "POST",
                "/v1/users/signin",
                &new_token,
                json!({"username":"proofowner","password":"test-password","recovery":recovery})
            )
            .await
            .0,
            StatusCode::OK
        );
        assert_eq!(
            restarted.directory.device_role("proofowner", &reboot_dh),
            Some(false)
        );
        assert_eq!(
            call(
                ro2,
                "POST",
                "/v1/me/support/finish",
                &new_token,
                json!({"id":reboot_id,"code":prior_code})
            )
            .await
            .0,
            StatusCode::GONE
        );
    }
}
