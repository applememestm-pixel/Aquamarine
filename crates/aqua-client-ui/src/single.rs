//! One window per data folder (desktop). Starting Aquamarine again — a
//! second click on the icon, autostart plus a manual start — used to open
//! a second copy on the same vault: two windows, two connections, and
//! messages shown in one of them only. Now the first copy holds a loopback
//! port derived from its data folder; a second start finds it taken, asks
//! the first copy to come to the front and quits. (AQUA_DATA_DIR still
//! gives a separate client: another folder, another port.)

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

use tauri::{AppHandle, Manager};

const HELLO: &[u8] = b"aquamarine:show\n";
const PROFILE: &[u8] = b"aquamarine:profile\n";
fn read_request(input: impl Read) -> Option<Option<String>> {
    let mut r = BufReader::new(input.take(1024));
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    if line.as_bytes() == HELLO { return Some(None); }
    if line.as_bytes() != PROFILE { return None; }
    line.clear();
    r.read_line(&mut line).ok()?;
    let uri = line.strip_suffix('\n')?;
    crate::profile_links::canonical_profile_uri(uri)?;
    Some(Some(uri.to_owned()))
}
fn forward(addr: SocketAddrV4, uri: Option<&str>) -> bool {
    let Ok(mut c) = TcpStream::connect_timeout(&addr.into(), Duration::from_millis(800)) else { return false };
    let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
    let sent = if let Some(uri) = uri { c.write_all(PROFILE).and_then(|_| c.write_all(uri.as_bytes())).and_then(|_|c.write_all(b"\n")) } else { c.write_all(HELLO) };
    if sent.is_err() { return false; }
    let mut buf = [0u8; 3];
    c.read_exact(&mut buf).is_ok() && &buf == b"ok\n"
}

fn port_of(dir: &Path) -> u16 {
    // FNV-1a of the path → 40000..=59999.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in dir.to_string_lossy().to_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    40000 + (h % 20000) as u16
}

/// `true`: this is the only copy (keep going). `false`: another copy was
/// asked to show itself — quit.
pub fn claim(app: &AppHandle, dir: &Path) -> bool {
    let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port_of(dir));
    let uri = std::env::args_os().skip(1).filter_map(|a| a.into_string().ok())
        .find(|a| crate::profile_links::canonical_profile_uri(a).is_some());
    match TcpListener::bind(addr) {
        Ok(l) => {
            if let Some(uri) = uri.as_deref() { crate::profile_links::enqueue(uri); }
            let app = app.clone();
            std::thread::spawn(move || {
                for c in l.incoming() {
                    let Ok(mut c) = c else { continue };
                    let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
                    let Some(request) = read_request(&mut c) else { continue };
                    if let Some(uri) = request { if !crate::profile_links::enqueue(&uri) { continue; } }
                    let _ = c.write_all(b"ok\n");
                    let app2 = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        if let Some(w) = app2.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    });
                }
            });
            true
        }
        Err(_) => {
            // First try the profile handoff. An older instance won't understand it;
            // fall back to the existing show handshake, never open a second vault.
            if uri.as_deref().is_some_and(|u| forward(addr, Some(u))) || forward(addr, None) {
                tracing::info!("Aquamarine is already running — brought it to the front");
                false
            } else { true }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn actual_loopback_handoff_framing() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST,0)).unwrap();
        let addr=match listener.local_addr().unwrap(){std::net::SocketAddr::V4(v)=>v,_=>unreachable!()};
        let t=std::thread::spawn(move||{let (mut c,_)=listener.accept().unwrap();let request=read_request(&mut c).unwrap().unwrap();assert_eq!(request,"aqua://profile?u=alice_42&i=1234567890");c.write_all(b"ok\n").unwrap();});
        assert!(forward(addr,Some("aqua://profile?u=alice_42&i=1234567890")));
        t.join().unwrap();
        assert!(read_request(&b"aquamarine:profile\naqua://profile?u=bad&i=not-a-uid\n"[..]).is_none());
        assert_eq!(read_request(HELLO),Some(None));
    }
}
