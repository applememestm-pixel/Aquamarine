//! Sign-in protection of my account, kept by the relay: two-step codes
//! (TOTP, like Google Authenticator) and "no sign-in on new devices".
//! See `aqua-server/src/totp.rs` and `docs/accounts.md`.

use std::sync::Mutex as StdMutex;

use tauri::State;

use crate::state::AppState;

/// One call to `/v1/me/<path>`: over the connection, or — when the relay
/// doesn't let the app connect until two-step codes are set up — signed in
/// over HTTP to `server_url`.
async fn call(state: &State<'_, StdMutex<AppState>>, server_url: Option<String>, method: &str, path: &str, body: Option<serde_json::Value>) -> Result<serde_json::Value, String> {
    let (t, identity, known) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (s.transport.clone(), s.identity.clone(), s.server_url.clone())
    };
    match (t, server_url.filter(|u| !u.is_empty()).or(known)) {
        (Some(t), _) => {
            let r = t.me_call(method, path, body).await.map_err(err)?;
            // A security change (password, two-step, devices, recovery…):
            // seal the account again so the network takes it (1.21.0-23).
            if method != "GET" && path != "seal" {
                let t = t.clone();
                tokio::spawn(async move { let _ = t.reseal().await; });
            }
            Ok(r)
        }
        (None, Some(url)) => aqua_client_core::Transport::me_call_at(&url, &identity, method, path, body).await.map_err(err),
        (None, None) => Err("not connected".into()),
    }
}

fn err(e: aqua_client_core::TransportError) -> String {
    let m = e.to_string();
    if m.contains("404") { "this server doesn't support it yet — it needs updating".into() } else { m }
}

/// `{lock, totp, backup_left}`.
#[tauri::command]
pub async fn security_get(state: State<'_, StdMutex<AppState>>, server_url: Option<String>) -> Result<serde_json::Value, String> {
    call(&state, server_url, "GET", "security", None).await
}

#[tauri::command]
pub async fn security_set_lock(state: State<'_, StdMutex<AppState>>, lock: bool, code: Option<String>) -> Result<serde_json::Value, String> {
    let body = serde_json::json!({ "lock": lock, "code": code.unwrap_or_default() });
    call(&state, None, "PUT", "security", Some(body)).await
}

/// `{secret, uri}` for the authenticator app. `code`: with codes already
/// on, a current one moves them to another app.
#[tauri::command]
pub async fn totp_setup(state: State<'_, StdMutex<AppState>>, server_url: Option<String>, code: Option<String>) -> Result<serde_json::Value, String> {
    call(&state, server_url, "POST", "2fa/setup", Some(serde_json::json!({ "code": code.unwrap_or_default() }))).await
}

/// `{backup: [...]}`.
#[tauri::command]
pub async fn totp_enable(state: State<'_, StdMutex<AppState>>, code: String, server_url: Option<String>) -> Result<serde_json::Value, String> {
    call(&state, server_url, "POST", "2fa/enable", Some(serde_json::json!({ "code": code }))).await
}

#[tauri::command]
pub async fn totp_disable(state: State<'_, StdMutex<AppState>>, code: String) -> Result<(), String> {
    call(&state, None, "POST", "2fa/disable", Some(serde_json::json!({ "code": code }))).await.map(|_| ())
}

/// A new set of backup codes: `{backup: [...]}`.
#[tauri::command]
pub async fn totp_backup(state: State<'_, StdMutex<AppState>>, code: String) -> Result<serde_json::Value, String> {
    call(&state, None, "POST", "2fa/backup", Some(serde_json::json!({ "code": code }))).await
}

/// A pass for a private (solo) server of my network: `{pass, expires, home}`.
/// Valid 10 minutes, once (see `aqua-server`: `pass_create`).
#[tauri::command]
pub async fn pass_create(state: State<'_, StdMutex<AppState>>) -> Result<serde_json::Value, String> {
    call(&state, None, "POST", "pass", Some(serde_json::json!({}))).await
}

/// Link the Telegram account a confirmed sign-in ticket names.
#[tauri::command]
pub async fn tg_link(state: State<'_, StdMutex<AppState>>, ticket: String, telegram_login: Option<bool>) -> Result<serde_json::Value, String> {
    call(&state, None, "POST", "tg", Some(serde_json::json!({ "ticket": ticket, "telegram_login": telegram_login }))).await
}

/// Unlink Telegram.
#[tauri::command]
pub async fn tg_unlink(state: State<'_, StdMutex<AppState>>) -> Result<serde_json::Value, String> {
    call(&state, None, "DELETE", "tg", None).await
}

// Sensitive support commands are not accessible from chat popouts or a
// navigated main WebView. Tauri's local-origin ACL also denies remote frames.
fn support_origin(url:&reqwest::Url)->bool {
    url.port().is_none() && url.username().is_empty() && url.password().is_none() &&
      matches!((url.scheme(),url.host_str()),("tauri",Some("localhost"))|("http"|"https",Some("tauri.localhost")))
}
fn support_main(window:&tauri::WebviewWindow)->Result<(),String>{
    if window.label()!="main"||!window.url().ok().as_ref().is_some_and(support_origin){return Err("Secure support is available only in the main application window".into());}Ok(())
}
#[cfg(test)] mod support_origin_tests {
    #[test] fn support_origin_only_local_main_app(){
        for u in ["tauri://localhost/","http://tauri.localhost/index.html","https://tauri.localhost/"] {assert!(super::support_origin(&reqwest::Url::parse(u).unwrap()));}
        for u in ["http://localhost:1420/","https://other.example/","http://tauri.localhost.evil.invalid/","https://tauri.localhost:1234/","file:///tmp/index.html"] {assert!(!super::support_origin(&reqwest::Url::parse(u).unwrap()));}
    }
}
// The support feed uses the current registered account and authenticated relay,
// never a user-supplied username/URL. Reject stale responses across account switches.
#[tauri::command]
pub async fn support_feed(window:tauri::WebviewWindow,state: State<'_, StdMutex<AppState>>) -> Result<serde_json::Value,String> {
    support_main(&window)?;
    support_call(&state,"GET","support",None).await
}
#[tauri::command]
pub async fn support_policy(window:tauri::WebviewWindow,state: State<'_, StdMutex<AppState>>, enabled:bool, recovery_phrase:Option<String>) -> Result<serde_json::Value,String> {
    support_main(&window)?;
    // Pin the account before the potentially expensive local derivation.
    // Otherwise a quick account switch could forward the old account's proof.
    let expected={let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);if !s.registered||crate::applock::is_locked(){return Err("account unavailable".into())}(s.identity.public().dh_pub,s.server_url.clone())};
    // User enters the saved key, derive the existing proof locally.
    let check=if enabled { crate::backups::recovery_check_of(recovery_phrase).await? } else { String::new() };
    if enabled && check.is_empty(){return Err("Enter your saved 24-word recovery key".into());}
    support_call_scoped(&state,"PUT","support",Some(serde_json::json!({"enabled":enabled,"recovery_check":check})),Some(expected)).await
}
#[tauri::command]
pub async fn support_decide(window:tauri::WebviewWindow,state: State<'_, StdMutex<AppState>>, id:String, allow:bool) -> Result<serde_json::Value,String> {
    support_main(&window)?;
    support_call(&state,"POST","support/decide",Some(serde_json::json!({"id":id,"allow":allow}))).await
}
fn secure_support_url(url:&str)->bool {
    let Ok(u)=reqwest::Url::parse(url) else{return false;};
    u.scheme()=="https" || (u.scheme()=="http" && matches!(u.host_str(),Some("localhost"|"127.0.0.1"|"[::1]")))
}
async fn support_call(state:&State<'_,StdMutex<AppState>>,method:&str,path:&str,body:Option<serde_json::Value>)->Result<serde_json::Value,String>{
    support_call_scoped(state,method,path,body,None).await
}
async fn support_call_scoped(state:&State<'_,StdMutex<AppState>>,method:&str,path:&str,body:Option<serde_json::Value>,expected:Option<(aqua_core::crypto::DhPublic,Option<String>)>)->Result<serde_json::Value,String>{
    let (t,identity,url)={let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);if !s.registered||crate::applock::is_locked(){return Err("account unavailable".into())}let key=s.identity.public().dh_pub;let url=s.server_url.clone();if expected.as_ref().is_some_and(|(k,u)|k!=&key||u!=&url){return Err("account changed".into())}(s.transport.clone().ok_or("not connected")?,key,url)};
    if !url.as_deref().is_some_and(secure_support_url){return Err("Secure support requires HTTPS".into());}
    let response=t.me_call(method,path,body).await.map_err(|e|e.to_string())?;
    let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !s.registered||crate::applock::is_locked()||s.identity.public().dh_pub!=identity||s.server_url!=url{return Err("account changed".into())}Ok(response)
}
#[tauri::command]
pub async fn support_finish(window:tauri::WebviewWindow,state:State<'_,StdMutex<AppState>>,server_url:String,id:String,code:String)->Result<String,String>{
    support_main(&window)?;
    if !secure_support_url(&server_url){return Err("Secure support requires HTTPS".into());}
    let identity={let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);if s.registered{return Err("already registered".into())}s.identity.clone()};
    let value=aqua_client_core::Transport::me_call_at(&server_url,&identity,"POST","support/finish",Some(serde_json::json!({"id":id,"code":code}))).await.map_err(|e|e.to_string())?;
    let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);if s.registered||s.identity.public().dh_pub!=identity.public().dh_pub{return Err("account changed".into())}
    value["username"].as_str().map(str::to_owned).ok_or("invalid support response".into())
}
