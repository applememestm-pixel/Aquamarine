//! Several accounts on one device (hold your avatar on the main page to
//! switch). Each account is a whole data directory — vault, history, media —
//! so nothing mixes: the first account is the app's data directory itself,
//! the others live in `accounts/<slot>/` under it, and `accounts.json` there
//! names the active one. The data directory is picked once, at start, so a
//! switch rewrites the pointer and relaunches the app.
//!
//! The UI keeps per-account things in the webview's localStorage too (pins,
//! folders, privacy, …): on a switch it hands that over and gets the other
//! account's copy back (`webstore.json` in each directory).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

/// The app's data directory before any account is picked (the first
/// account's home, and where `accounts/` and the pointer live).
pub struct Base(pub PathBuf);

/// Accounts one app may hold at once (the owner's rule, 1.20.1-3).
pub const MAX_ACCOUNTS: usize = 3;

const POINTER: &str = "accounts.json";
const STORE: &str = "webstore.json";
// Account directory/pointer and WebView snapshot transactions share this
// process-local lock. In particular, forget cannot remove a slot mid-switch.
static ACCOUNT_IO: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn account_io() -> std::sync::MutexGuard<'static, ()> {
    ACCOUNT_IO.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Serialize, Deserialize, Default)]
struct Pointer {
    #[serde(default)]
    active: String,
}

fn valid_slot(s: &str) -> bool {
    s.is_empty() || (s.len() <= 16 && s.chars().all(|c| c.is_ascii_alphanumeric()))
}

fn dir_of(base: &Path, slot: &str) -> PathBuf {
    if slot.is_empty() { base.to_path_buf() } else { base.join("accounts").join(slot) }
}

fn active(base: &Path) -> String {
    let p: Pointer = std::fs::read(base.join(POINTER))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if valid_slot(&p.active) && dir_of(base, &p.active).is_dir() { p.active } else { String::new() }
}

fn set_active(base: &Path, slot: &str) -> Result<(), String> {
    let bytes = serde_json::to_vec(&Pointer { active: slot.to_string() }).map_err(|e| e.to_string())?;
    crate::fsx::write_atomic(&base.join(POINTER), &bytes).map_err(|e| e.to_string())
}

/// The data directory of the account the app starts with.
/// Stickers, GIFs and emoji packs are the device's, not an account's: every
/// account (on any server) sees the same ones. The first account lives in
/// the base folder itself, the others in `accounts/<slot>` — both map to it.
pub fn shared_root(data_dir: &Path) -> PathBuf {
    match data_dir.parent() {
        Some(p) if p.file_name().is_some_and(|n| n == "accounts") => p.parent().map(Path::to_path_buf).unwrap_or_else(|| data_dir.to_path_buf()),
        _ => data_dir.to_path_buf(),
    }
}

pub fn resolve(base: &Path) -> PathBuf {
    dir_of(base, &active(base))
}

fn slots(base: &Path) -> Vec<String> {
    let mut out = vec![String::new()];
    if let Ok(rd) = std::fs::read_dir(base.join("accounts")) {
        let mut more: Vec<String> = rd
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|s| !s.is_empty() && valid_slot(s))
            .collect();
        more.sort();
        out.extend(more);
    }
    out
}

/// The @username whose keys a logged-out slot still holds (`last-account.json`).
fn kept_name(dir: &Path) -> Option<String> {
    read_json(dir.join(crate::state::LAST_ACCOUNT_FILE))["username"].as_str().map(str::to_string)
}

fn read_json(path: PathBuf) -> serde_json::Value {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

#[derive(Serialize)]
pub struct AccountSlot {
    pub slot: String,
    pub registered: bool,
    pub username: Option<String>,
    pub server_url: Option<String>,
    pub active: bool,
    /// Logged out (or never finished): the @username whose keys it still
    /// holds, if known (`last-account.json`).
    pub last: Option<String>,
    /// It has keys (a vault): an account there can be signed into again.
    pub has_keys: bool,
}

/// The account slot the app runs as ("main" when there's only one).
pub fn active_slot(app: &AppHandle) -> String {
    base_of(app).map(|b| active(&b)).unwrap_or_else(|_| "main".into())
}

fn base_of(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.try_state::<Base>().ok_or("accounts unavailable")?.0.clone())
}

#[tauri::command]
pub fn accounts_list(app: AppHandle) -> Result<Vec<AccountSlot>, String> {
    let _guard = account_io();
    let base = base_of(&app)?;
    let cur = active(&base);
    Ok(slots(&base)
        .into_iter()
        .map(|slot| {
            let dir = dir_of(&base, &slot);
            let acct = read_json(dir.join("account.json"));
            let conn = read_json(dir.join("connection.json"));
            let registered = acct["registered"].as_bool().unwrap_or(false);
            let username = acct["username"].as_str().or_else(|| conn["username"].as_str()).map(str::to_string);
            let last = kept_name(&dir);
            AccountSlot {
                last,
                has_keys: dir.join("vault.sqlite").is_file(),
                active: slot == cur,
                registered,
                username: if registered { username } else { None },
                server_url: conn["server_url"].as_str().map(str::to_string),
                slot,
            }
        })
        .collect())
}

#[derive(Serialize)]
pub struct Switched {
    pub slot: String,
    /// The other account's saved localStorage (JSON), if it has one.
    pub store: Option<String>,
}

/// Make `slot` the account the app starts with ("new" makes a fresh one).
/// `store` is this account's localStorage, kept for when it comes back.
/// Takes effect on `app_relaunch`.
fn validate_store(store: &str) -> Result<(), String> {
    serde_json::from_str::<std::collections::HashMap<String, String>>(store)
        .map(|_| ())
        .map_err(|_| "Invalid account storage".to_string())
}

fn read_store(dir: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(dir.join(STORE)) {
        Ok(value) => { validate_store(&value)?; Ok(Some(value)) }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Could not read account storage: {error}")),
    }
}

fn save_store(dir: &Path, store: &str) -> Result<(), String> {
    validate_store(store)?;
    crate::fsx::write_atomic(&dir.join(STORE), store.as_bytes())
        .map_err(|error| format!("Could not save account storage: {error}"))
}

fn switch_at(base: &Path, slot: String, store: &str) -> Result<Switched, String> {
    // Reject invalid snapshots before allocating any new account directory.
    validate_store(store)?;
    let cur = active(base);
    let (target, allocate) = if slot == "new" {
        let all = slots(base);
        let registered = |s: &str| read_json(dir_of(base, s).join("account.json"))["registered"].as_bool().unwrap_or(false);
        // An "Add account" left unfinished: back to it, not one more. Not a
        // slot that was logged out of: its keys are that account's (one
        // account per key — a new one couldn't sign up there).
        if let Some(s) = all.iter().find(|s| **s != cur && !registered(s) && kept_name(&dir_of(base, s)).is_none()) {
            (s.clone(), false)
        } else if all.len() >= MAX_ACCOUNTS {
            return Err(format!("max-accounts:{MAX_ACCOUNTS}"));
        } else {
            ((1..1000).map(|n| format!("a{n}")).find(|s| !dir_of(base, s).exists()).ok_or("too many accounts")?, true)
        }
    } else {
        // The explicit "new" path is the only one allowed to allocate a slot.
        if !valid_slot(&slot) || !slots(base).contains(&slot) {
            return Err("unknown account slot".into());
        }
        (slot, false)
    };
    if !valid_slot(&target) {
        return Err("bad account".into());
    }
    let dir = dir_of(base, &target);
    // An existing slot must still exist; this path must never recreate a slot.
    // Never advance the pointer until both snapshots are usable.
    let back = if allocate {
        None
    } else {
        if !dir.is_dir() {
            return Err("unknown account slot".into());
        }
        read_store(&dir)?
    };
    save_store(&dir_of(base, &cur), store)?;
    if allocate {
        std::fs::create_dir_all(base.join("accounts")).map_err(|e| e.to_string())?;
        // create_dir, not create_dir_all: an unexpected conflicting slot
        // must not be silently reused.
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    }
    if let Err(error) = set_active(base, &target) {
        if allocate {
            // Remove only our new empty directory; never delete any content.
            let _ = std::fs::remove_dir(&dir);
        }
        return Err(error);
    }
    Ok(Switched { slot: target, store: back })
}

#[tauri::command]
pub fn account_switch(app: AppHandle, slot: String, store: String) -> Result<Switched, String> {
    let _guard = account_io();
    let base = base_of(&app)?;
    let st = app.state::<std::sync::Mutex<crate::state::AppState>>();
    let mut state = st.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let result = switch_at(&base, slot, &store)?;
    // The old process may remain alive briefly before relaunch. No new
    // download or stale result may commit after the active account changes.
    state.media_download_epoch = state.media_download_epoch.wrapping_add(1);
    state.media_download_suspended = true;
    if let Some(t)=&state.transport{t.revoke_ephemeral();}
    crate::commands::cancel_media_streams();
    Ok(result)
}

/// At start, before the UI reads its storage: the webview's localStorage
/// says whose it is (`owner`, a slot). If that isn't the account the app
/// started in — the page kept writing after a switch handed its copy over,
/// or the phone's WebView never flushed the swap before the relaunch — this
/// storage still is `owner`'s: it's saved as theirs (`store`), and the
/// active account's copy comes back. Otherwise nothing changes.
#[tauri::command]
pub fn account_boot(app: AppHandle, owner: Option<String>, store: String) -> Result<Switched, String> {
    let _guard = account_io();
    let base = base_of(&app)?;
    boot_at(&base, owner, &store)
}

fn boot_at(base: &Path, owner: Option<String>, store: &str) -> Result<Switched, String> {
    let cur = active(base);
    match owner {
        Some(o) if o != cur => {
            // A stale or unknown owner must never be adopted as the active account.
            if !valid_slot(&o) || !dir_of(base, &o).is_dir() {
                return Err("Unknown account storage owner".into());
            }
            let next = read_store(&dir_of(base, &cur))?.unwrap_or_else(|| "{}".into());
            save_store(&dir_of(base, &o), store)?;
            Ok(Switched { store: Some(next), slot: cur })
        }
        _ => Ok(Switched { slot: cur, store: None }),
    }
}

/// Drop an account slot that never finished signing in (an "Add account"
/// that was abandoned). Signed-in accounts are removed by logging out first.
#[tauri::command]
pub fn account_forget(app: AppHandle, slot: String) -> Result<(), String> {
    let _guard = account_io();
    let base = base_of(&app)?;
    if slot.is_empty() || !valid_slot(&slot) || slot == active(&base) {
        return Err("this account can't be removed".into());
    }
    let dir = dir_of(&base, &slot);
    if read_json(dir.join("account.json"))["registered"].as_bool().unwrap_or(false) {
        return Err("log out of this account first".into());
    }
    // Logged out, but the keys are still that account's: removing them is
    // losing it (without two-step verification nothing else signs in).
    if let Some(u) = kept_name(&dir) {
        return Err(format!("kept-keys:{u}"));
    }
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

/// Start the app over (the account switch takes effect).
#[tauri::command]
pub fn app_relaunch(app: AppHandle) {
    // Nothing of this account may be lost on the way (history is written
    // every 3 s otherwise).
    crate::history::flush_app(&app);
    #[cfg(target_os = "android")]
    {
        let _ = app;
        crate::relay_host::android::relaunch();
    }
    #[cfg(not(target_os = "android"))]
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_switch_round_trip_keeps_webstores_in_their_slots() {
        let base = std::env::temp_dir().join(format!("aqua-switch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("accounts/b")).unwrap();
        std::fs::write(base.join(STORE), r#"{"owner":"A-before"}"#).unwrap();
        std::fs::write(base.join("vault.sqlite"), b"A vault sentinel").unwrap();
        std::fs::write(base.join("history.sqlite"), b"A history sentinel").unwrap();
        std::fs::write(base.join("accounts/b").join(STORE), r#"{"owner":"B"}"#).unwrap();
        std::fs::write(base.join("accounts/b/vault.sqlite"), b"B vault sentinel").unwrap();
        std::fs::write(base.join("accounts/b/history.sqlite"), b"B history sentinel").unwrap();

        // A → B saves A's final page state, then returns B's isolated copy.
        let b = switch_at(&base, "b".into(), r#"{"owner":"A-final"}"#).unwrap();
        assert_eq!(b.slot, "b");
        assert_eq!(b.store.as_deref(), Some(r#"{"owner":"B"}"#));
        assert_eq!(active(&base), "b");
        assert_eq!(std::fs::read_to_string(base.join(STORE)).unwrap(), r#"{"owner":"A-final"}"#);

        // B → A likewise saves B and restores A; neither account's store leaks.
        let a = switch_at(&base, String::new(), r#"{"owner":"B-final"}"#).unwrap();
        assert_eq!(a.slot, "");
        assert_eq!(a.store.as_deref(), Some(r#"{"owner":"A-final"}"#));
        assert_eq!(active(&base), "");
        assert_eq!(std::fs::read_to_string(base.join("accounts/b").join(STORE)).unwrap(), r#"{"owner":"B-final"}"#);
        assert_eq!(std::fs::read(base.join("vault.sqlite")).unwrap(), b"A vault sentinel");
        assert_eq!(std::fs::read(base.join("history.sqlite")).unwrap(), b"A history sentinel");
        assert_eq!(std::fs::read(base.join("accounts/b/vault.sqlite")).unwrap(), b"B vault sentinel");
        assert_eq!(std::fs::read(base.join("accounts/b/history.sqlite")).unwrap(), b"B history sentinel");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn direct_account_switch_cannot_create_slots_or_bypass_cap() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        std::fs::write(base.join(STORE), r#"{"draft":"A"}"#).unwrap();
        // Even below the limit only "new" may make a fresh slot.
        assert!(switch_at(base, "a999".into(), "{}").is_err());
        assert!(!base.join("accounts/a999").exists());
        assert_eq!(active(base), "");
        assert_eq!(std::fs::read_to_string(base.join(STORE)).unwrap(), r#"{"draft":"A"}"#);
        std::fs::write(base.join("account.json"), r#"{"registered":true}"#).unwrap();
        let a1 = switch_at(base, "new".into(), "{}").unwrap();
        assert_eq!(a1.slot, "a1");
        std::fs::write(base.join("accounts/a1/account.json"), r#"{"registered":true}"#).unwrap();
        let a2 = switch_at(base, "new".into(), "{}").unwrap();
        assert_eq!(a2.slot, "a2");
        std::fs::write(base.join("accounts/a2/account.json"), r#"{"registered":true}"#).unwrap();
        assert_eq!(slots(base).len(), MAX_ACCOUNTS);
        assert!(matches!(switch_at(base, "new".into(), "{}"), Err(e) if e.contains("max-accounts")));
        assert!(switch_at(base, "a999".into(), "{}").is_err());
        assert!(!base.join("accounts/a999").exists());
        assert_eq!(active(base), "a2");
        // A switch to an existing slot at the limit still works.
        assert_eq!(switch_at(base, "a1".into(), "{}").unwrap().slot, "a1");
        assert_eq!(slots(base).len(), MAX_ACCOUNTS);
    }

    #[test]
    fn new_slot_allocation_is_rolled_back_on_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        std::fs::write(base.join(STORE), r#"{"draft":"A"}"#).unwrap();
        assert!(switch_at(base, "new".into(), r#"{"draft":123}"#).is_err());
        assert_eq!(slots(base).len(), 1);
        assert_eq!(std::fs::read_to_string(base.join(STORE)).unwrap(), r#"{"draft":"A"}"#);
        std::fs::remove_file(base.join(STORE)).unwrap();
        std::fs::create_dir(base.join(STORE)).unwrap();
        assert!(switch_at(base, "new".into(), "{}").is_err());
        assert!(!base.join("accounts/a1").exists());
        assert_eq!(active(base), "");
        std::fs::remove_dir(base.join(STORE)).unwrap();
        // Simulate a deterministic atomic pointer rename error.
        std::fs::create_dir(base.join(POINTER)).unwrap();
        assert!(switch_at(base, "new".into(), "{}").is_err());
        assert!(!base.join("accounts/a1").exists());
        assert_eq!(slots(base).len(), 1);
        assert_eq!(active(base), "");
    }

    #[test]
    fn failed_switch_never_advances_pointer_or_discards_snapshot() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        std::fs::create_dir_all(base.join("accounts/b")).unwrap();
        std::fs::write(base.join(STORE), r#"{"draft":"A"}"#).unwrap();
        std::fs::write(base.join("accounts/b").join(STORE), "not json").unwrap();
        assert!(switch_at(base, "b".into(), r#"{"draft":"A-new"}"#).is_err());
        assert_eq!(active(base), "");
        assert_eq!(std::fs::read_to_string(base.join(STORE)).unwrap(), r#"{"draft":"A"}"#);
        std::fs::write(base.join("accounts/b").join(STORE), "{}").unwrap();
        assert!(switch_at(base, "b".into(), r#"{"draft":123}"#).is_err());
        assert_eq!(active(base), "");
        std::fs::remove_file(base.join(STORE)).unwrap();
        std::fs::create_dir(base.join(STORE)).unwrap(); // deterministic write/rename failure
        assert!(switch_at(base, "b".into(), "{}").is_err());
        assert_eq!(active(base), "");
    }

    #[test]
    fn boot_rejects_unknown_owner_and_preserves_existing_snapshots_on_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        std::fs::create_dir_all(base.join("accounts/b")).unwrap();
        std::fs::write(base.join(STORE), r#"{"draft":"A"}"#).unwrap();
        std::fs::write(base.join("accounts/b").join(STORE), r#"{"draft":"B"}"#).unwrap();
        set_active(base, "b").unwrap();
        assert!(boot_at(base, Some("missing".into()), r#"{"draft":"foreign"}"#).is_err());
        assert!(boot_at(base, Some("".into()), "[]").is_err());
        assert_eq!(std::fs::read_to_string(base.join(STORE)).unwrap(), r#"{"draft":"A"}"#);
        let b = boot_at(base, Some("".into()), r#"{"draft":"A-late"}"#).unwrap();
        assert_eq!(b.store.as_deref(), Some(r#"{"draft":"B"}"#));
        assert_eq!(std::fs::read_to_string(base.join(STORE)).unwrap(), r#"{"draft":"A-late"}"#);
    }

    #[test]
    fn slots_and_pointer() {
        let base = std::env::temp_dir().join(format!("aqua-acc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        assert_eq!(resolve(&base), base);
        // A pointer to a missing slot falls back to the first account.
        set_active(&base, "a1").unwrap();
        assert_eq!(resolve(&base), base);
        std::fs::create_dir_all(base.join("accounts/a1")).unwrap();
        assert_eq!(resolve(&base), base.join("accounts/a1"));
        assert_eq!(slots(&base), vec![String::new(), "a1".to_string()]);
        // Nothing outside accounts/ can be named.
        assert!(!valid_slot("../x"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
