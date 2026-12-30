//! Memory-only inbound profile links. A link is never an instruction to connect,
//! register, add a contact or send a message. The UI asks before directory lookup.
use std::sync::{Mutex, OnceLock};
static PENDING: OnceLock<Mutex<Option<String>>> = OnceLock::new();

pub fn canonical_profile_uri(raw: &str) -> Option<String> {
    if raw.len() > 512 || raw.bytes().any(|b| b.is_ascii_control() || b == b' ') { return None; }
    let u = reqwest::Url::parse(raw).ok()?;
    if u.scheme() == "aqua" && u.host_str() == Some("message") { return canonical_message_uri(&u); }
    if u.scheme() != "aqua" || u.host_str() != Some("profile") || u.port().is_some()
        || !u.username().is_empty() || u.password().is_some() || u.fragment().is_some()
        || !matches!(u.path(), "" | "/") { return None; }
    let (mut name, mut relay, mut uid) = (None, None, None);
    for (k, v) in u.query_pairs() {
        let v = v.into_owned();
        match k.as_ref() {
            "u" if name.is_none() && (3..=32).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.') => name = Some(v.to_ascii_lowercase()),
            "r" if relay.is_none() && v.len() == 64 && v.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) => relay = Some(v),
            "i" if uid.is_none() && v.len() == 10 && v.bytes().all(|b| b.is_ascii_digit()) => uid = Some(v),
            _ => return None,
        }
    }
    let name = name?;
    if relay.is_none() && uid.is_none() { return None; }
    let mut fragment = Vec::new();
    if let Some(r) = relay { fragment.push(format!("r={r}")); }
    if let Some(i) = uid { fragment.push(format!("i={i}")); }
    Some(format!("https://aquamarinemessenger.pw/profile.html?u={name}#{}", fragment.join("&")))
}
fn canonical_message_uri(u: &reqwest::Url) -> Option<String> {
    if u.port().is_some() || !u.username().is_empty() || u.password().is_some() || u.fragment().is_some() || !matches!(u.path(), "" | "/") { return None; }
    let mut fields = std::collections::BTreeMap::new();
    for (k,v) in u.query_pairs() {
        let key=k.as_ref();
        if !matches!(key, "v"|"r"|"c"|"m"|"a") || (if key=="v" { v!="1" } else { v.len()!=64 || !v.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)) }) || fields.insert(k.into_owned(),v.into_owned()).is_some(){return None;}
    }
    if !["v","r","c","m"].iter().all(|k|fields.contains_key(*k)){return None;}
    let scope=["v","r","c","m","a"].iter().filter_map(|k|fields.get(*k).map(|v|format!("{k}={v}"))).collect::<Vec<_>>().join("&");
    Some(format!("https://aquamarinemessenger.pw/message.html#{scope}"))
}
pub fn enqueue(raw: &str) -> bool {
    let Some(canonical) = canonical_profile_uri(raw) else { return false; };
    let mut p = PENDING.get_or_init(|| Mutex::new(None)).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *p = Some(canonical);
    true
}
#[tauri::command]
pub fn take_profile_link() -> Option<String> {
    if crate::applock::is_locked() { return None; }
    PENDING.get_or_init(|| Mutex::new(None)).lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn only_exact_message_references() {
        let h="a".repeat(64); let q=format!("v=1&r={h}&c={h}&m={h}");
        assert_eq!(canonical_profile_uri(&format!("aqua://message?{q}")),Some(format!("https://aquamarinemessenger.pw/message.html#{q}")));
        for bad in [format!("aqua://message?{q}&x=1"),format!("aqua://message?{q}&m={h}"),format!("aqua://message/x?{q}"),format!("aqua://message?{q}&a=bad"),format!("aqua://message?{q}#x"),format!("https://aquamarinemessenger.pw/message.html#{q}")] {assert!(canonical_profile_uri(&bad).is_none());}
    }
    #[test] fn only_exact_profile_references() {
        let x = "aqua://profile?u=Alice_42&i=1234567890";
        assert_eq!(canonical_profile_uri(x).as_deref(),Some("https://aquamarinemessenger.pw/profile.html?u=alice_42#i=1234567890"));
        for x in ["aqua://profile?u=alice_42", "aqua://profile?u=alice_42&i=1234567890&i=1234567890", "aqua://profile?u=alice_42&s=http://127.0.0.1&i=1234567890", "aqua://evil?u=alice_42&i=1234567890", "aqua://profile:123?u=alice_42&i=1234567890", "aqua://profile/x?u=alice_42&i=1234567890", "https://aquamarinemessenger.pw/profile.html?u=alice_42&i=1234567890", "aqua://profile?u=%3Cscript%3E&i=1234567890"] { assert_eq!(canonical_profile_uri(x),None,"{}",x); }
    }
}
