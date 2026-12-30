//! A tiny loopback HTTP server for playing local video / audio.
//!
//! Why: Tauri's asset protocol answers a request without a `Range` header by
//! reading the *whole* file into memory and handing it to the webview, and
//! on Linux WebKitGTK feeds custom-scheme responses through the UI thread.
//! A multi-hundred-MB video then freezes the window. Over plain HTTP the
//! webview's media stack streams with real range requests in its own
//! network process.
//!
//! Safety: bound to 127.0.0.1 only; every file gets an unguessable random
//! token (128 bit) and only registered files are served — nothing else on
//! disk is reachable, by other local programs or by web pages.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use rand::RngCore;
use tiny_http::{Header, Method, Response, Server, StatusCode};

/// A remote stream fetched at request time (music from Navidrome, see
/// music.rs): called with the request's `Range`, answers status, headers
/// and a body read chunk by chunk — nothing is written to disk.
pub struct Remote {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub len: Option<usize>,
    pub body: Box<dyn Read + Send>,
}
pub type RemoteFn = std::sync::Arc<dyn Fn(Option<String>) -> Result<Remote, String> + Send + Sync>;

struct State {
    port: u16,
    remote: Mutex<HashMap<String, RemoteFn>>,
    remote_keys: Mutex<HashMap<String, String>>,
    by_token: Mutex<HashMap<String, PathBuf>>,
    by_path: Mutex<HashMap<PathBuf, String>>,
}

static STATE: OnceLock<Result<State, String>> = OnceLock::new();

fn state() -> Result<&'static State, String> {
    STATE
        .get_or_init(|| {
            let server = Server::http("127.0.0.1:0").map_err(|e| format!("media server: {e}"))?;
            let port = server.server_addr().to_ip().map(|a| a.port()).ok_or("media server: no port")?;
            // A few workers so a seek doesn't wait for another stream.
            let server = std::sync::Arc::new(server);
            for _ in 0..4 {
                let srv = server.clone();
                std::thread::Builder::new()
                    .name("aqua-media-http".into())
                    .spawn(move || {
                        for req in srv.incoming_requests() {
                            serve(req);
                        }
                    })
                    .map_err(|e| e.to_string())?;
            }
            Ok(State {
                port,
                remote: Mutex::new(HashMap::new()),
                remote_keys: Mutex::new(HashMap::new()),
                by_token: Mutex::new(HashMap::new()),
                by_path: Mutex::new(HashMap::new()),
            })
        })
        .as_ref()
        .map_err(|e| e.clone())
}

pub fn mime_of(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "weba" => "audio/webm",
        _ => return None,
    })
}

/// URL that streams `path` (a video / audio file) over loopback HTTP.
pub fn url_for(path: &Path) -> Result<String, String> {
    if mime_of(path).is_none() {
        return Err("not a video or audio file".into());
    }
    let path = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
    if !path.is_file() {
        return Err("not a file".into());
    }
    let st = state()?;
    let token = {
        let mut by_path = st.by_path.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(t) = by_path.get(&path) {
            t.clone()
        } else {
            let mut b = [0u8; 16];
            rand::rngs::OsRng.fill_bytes(&mut b);
            let t = hex::encode(b);
            by_path.insert(path.clone(), t.clone());
            st.by_token.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(t.clone(), path.clone());
            t
        }
    };
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("bin");
    Ok(format!("http://127.0.0.1:{}/m/{token}.{ext}", st.port))
}

/// Loopback URL for a remote stream; the same `key` gets the same URL (so
/// the webview's cache and the player's position survive re-renders).
pub fn remote_url(key: &str, ext: &str, f: RemoteFn) -> Result<String, String> {
    let st = state()?;
    let mut keys = st.remote_keys.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let token = match keys.get(key) {
        Some(t) => t.clone(),
        None => {
            let mut b = [0u8; 16];
            rand::rngs::OsRng.fill_bytes(&mut b);
            let t = hex::encode(b);
            keys.insert(key.to_string(), t.clone());
            t
        }
    };
    st.remote.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(token.clone(), f);
    let ext: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).take(5).collect();
    Ok(format!("http://127.0.0.1:{}/r/{token}.{}", st.port, if ext.is_empty() { "bin" } else { &ext }))
}

/// The stream under `key` is gone (it failed): its URL answers 404 from now on.
pub fn unregister_remote(key: &str) {
    let Some(st) = STATE.get().and_then(|s| s.as_ref().ok()) else { return };
    let token = st.remote_keys.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(key);
    if let Some(t) = token {
        st.remote.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&t);
    }
}

/// Progressive streams may leave a completed URL alive; revoke all of them
/// on account transition, without touching unrelated music providers.
pub fn unregister_streams() {
    let Some(st) = STATE.get().and_then(|s| s.as_ref().ok()) else { return };
    let mut keys = st.remote_keys.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut remote = st.remote.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    keys.retain(|key, token| {
        if key.starts_with("stream:") { remote.remove(token); false } else { true }
    });
}

fn serve_remote(req: tiny_http::Request, token: &str) {
    let f = STATE.get().and_then(|s| s.as_ref().ok()).and_then(|s| s.remote.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).ok()?.get(token).cloned());
    let Some(f) = f else {
        let _ = req.respond(Response::empty(StatusCode(404)));
        return;
    };
    let range = req.headers().iter().find(|h| h.field.equiv("Range")).map(|h| h.value.as_str().to_string());
    match f(range) {
        Ok(r) => {
            let head = *req.method() == Method::Head;
            let body: Box<dyn Read + Send> = if head { Box::new(std::io::empty()) } else { r.body };
            let mut resp = Response::new(StatusCode(r.status), vec![], body, r.len, None)
                .with_header(header("Access-Control-Allow-Origin", "*"));
            for (k, v) in &r.headers {
                if let Ok(h) = Header::from_bytes(k.as_bytes(), v.as_bytes()) {
                    resp = resp.with_header(h);
                }
            }
            let _ = req.respond(resp);
        }
        Err(e) => {
            let _ = req.respond(Response::from_string(e).with_status_code(StatusCode(502)).with_header(header("Access-Control-Allow-Origin", "*")));
        }
    }
}

/// `AQUA_MEDIA_LOG=1` (set by tools/aquamarine.sh): log every media request.
fn media_log() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("AQUA_MEDIA_LOG").is_some_and(|v| v == "1"))
}

fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).expect("valid header")
}

fn serve(req: tiny_http::Request) {
    let respond_err = |req: tiny_http::Request, code: u16| {
        let _ = req.respond(Response::empty(StatusCode(code)).with_header(header("Access-Control-Allow-Origin", "*")));
    };
    if !matches!(req.method(), Method::Get | Method::Head) {
        return respond_err(req, 405);
    }
    // /r/<32 hex>.<ext>: a remote stream (music).
    if let Some(r) = req.url().strip_prefix("/r/") {
        let token = r.split('.').next().unwrap_or("").to_string();
        if token.len() == 32 && token.chars().all(|c| c.is_ascii_hexdigit()) {
            // Its own thread: a stream waiting for bytes from the relay held one
            // of the four workers, and with a few videos in a chat every other
            // request queued unanswered (a player stuck at 0:00, no error).
            // At most 32 at once (seeks while it downloads each wait for their bytes).
            static OPEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            if OPEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= 32 {
                OPEN.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                return respond_err(req, 503);
            }
            let spawned = std::thread::Builder::new().name("aqua-media-r".into()).spawn(move || {
                serve_remote(req, &token);
                OPEN.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            });
            if spawned.is_err() { OPEN.fetch_sub(1, std::sync::atomic::Ordering::SeqCst); }
            return;
        }
        return respond_err(req, 404);
    }
    // /m/<32 hex>.<ext>
    let token = req.url().strip_prefix("/m/").and_then(|r| r.split('.').next()).unwrap_or("").to_string();
    if token.len() != 32 || !token.chars().all(|c| c.is_ascii_hexdigit()) {
        return respond_err(req, 404);
    }
    let path = match STATE.get().and_then(|s| s.as_ref().ok()).and_then(|s| s.by_token.lock().or_else(|e| Ok::<_, ()>(e.into_inner())).ok()?.get(&token).cloned()) {
        Some(p) => p,
        None => return respond_err(req, 404),
    };
    let mut file = match File::open(&path) {
        Ok(f) => f,
        Err(_) => return respond_err(req, 404),
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mime = mime_of(&path).unwrap_or("application/octet-stream");

    // Range: bytes=start-end | bytes=start- | bytes=-suffix
    let range = req
        .headers()
        .iter()
        .find(|h| h.field.equiv("Range"))
        .and_then(|h| parse_range(h.value.as_str(), len));
    let head = *req.method() == Method::Head;
    if media_log() {
        let r = req.headers().iter().find(|h| h.field.equiv("Range")).map(|h| h.value.as_str().to_string()).unwrap_or_default();
        eprintln!("[aqua-media] {} {}… range={r:?} len={len} -> {}", req.method(), &token[..8],
            path.file_name().and_then(|n| n.to_str()).unwrap_or("?"));
    }
    let common = |r: Response<Box<dyn Read + Send>>| {
        r.with_header(header("Content-Type", mime))
            .with_header(header("Accept-Ranges", "bytes"))
            .with_header(header("Access-Control-Allow-Origin", "*"))
            .with_header(header("Cache-Control", "no-store"))
    };
    match range {
        Some((start, end)) => {
            if file.seek(SeekFrom::Start(start)).is_err() {
                return respond_err(req, 416);
            }
            let n = end - start + 1;
            let body: Box<dyn Read + Send> = if head { Box::new(std::io::empty()) } else { Box::new(file.take(n)) };
            let resp = common(Response::new(StatusCode(206), vec![], body, Some(n as usize), None))
                .with_header(header("Content-Range", &format!("bytes {start}-{end}/{len}")));
            let _ = req.respond(resp);
        }
        None if req.headers().iter().any(|h| h.field.equiv("Range")) => {
            let _ = req.respond(
                Response::empty(StatusCode(416))
                    .with_header(header("Content-Range", &format!("bytes */{len}")))
                    .with_header(header("Access-Control-Allow-Origin", "*")),
            );
        }
        None => {
            let body: Box<dyn Read + Send> = if head { Box::new(std::io::empty()) } else { Box::new(file) };
            let _ = req.respond(common(Response::new(StatusCode(200), vec![], body, Some(len as usize), None)));
        }
    }
}

/// `bytes=a-b` → inclusive (start, end), clamped to the file.
pub fn parse_range(v: &str, len: u64) -> Option<(u64, u64)> {
    if len == 0 {
        return None;
    }
    let spec = v.trim().strip_prefix("bytes=")?.split(',').next()?.trim();
    let (a, b) = spec.split_once('-')?;
    let (start, end) = match (a.trim(), b.trim()) {
        ("", suf) => {
            let n: u64 = suf.parse().ok()?;
            if n == 0 { return None; }
            (len.saturating_sub(n), len - 1)
        }
        (s, "") => (s.parse().ok()?, len - 1),
        (s, e) => (s.parse().ok()?, e.parse::<u64>().ok()?.min(len - 1)),
    };
    (start <= end && start < len).then_some((start, end))
}

/// Streaming URL for a local video / audio file (picked by the user, a chat
/// attachment, or something in the app's caches). Async so it never runs on
/// the GTK main thread (sync Tauri commands do).
#[tauri::command]
pub async fn media_stream_url(path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || url_for(&PathBuf::from(path))).await.map_err(|e| e.to_string())?
}

type SharedState = Mutex<crate::state::AppState>;

/// Re-encode a local audio / video file WebKit can't play ("FormatError":
/// an unusual codec or container) into something it always can: Opus in
/// Ogg for audio, VP9 + Opus in WebM for video. Results are cached under
/// `<data>/transcoded/`, keyed by the file's path, size and mtime.
#[tauri::command]
pub async fn transcode_media(
    state: tauri::State<'_, SharedState>,
    path: String,
) -> Result<String, String> {
    let src = PathBuf::from(&path).canonicalize().map_err(|e| format!("{path}: {e}"))?;
    let mime = mime_of(&src).ok_or("not a video or audio file")?;
    let video = mime.starts_with("video/");
    let md = std::fs::metadata(&src).map_err(|e| e.to_string())?;
    let stamp = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    let key = {
        use sha2::Digest;
        let mut h = sha2::Sha256::new();
        h.update(src.to_string_lossy().as_bytes());
        h.update(md.len().to_le_bytes());
        h.update(stamp.to_le_bytes());
        hex::encode(&h.finalize()[..12])
    };
    let dir = { state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.join("transcoded") };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(format!("{key}.{}", if video { "webm" } else { "ogg" }));
    if out.is_file() && std::fs::metadata(&out).map(|m| m.len() > 0).unwrap_or(false) {
        return Ok(out.to_string_lossy().into_owned());
    }
    let tmp = dir.join(format!("{key}.part.{}", if video { "webm" } else { "ogg" }));
    let mut cmd = tokio::process::Command::new("ffmpeg");
    cmd.args(["-v", "error", "-nostdin", "-y", "-i"]).arg(&src);
    if video {
        cmd.args(["-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-row-mt", "1", "-b:v", "0", "-crf", "33",
                  "-c:a", "libopus", "-b:a", "128k"]);
    } else {
        cmd.args(["-vn", "-map_metadata", "0", "-c:a", "libopus", "-b:a", "160k"]);
    }
    cmd.arg(&tmp).stdin(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    let res = tokio::time::timeout(std::time::Duration::from_secs(if video { 1800 } else { 300 }), cmd.output()).await;
    match res {
        Ok(Ok(o)) if o.status.success() => {
            std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
            Ok(out.to_string_lossy().into_owned())
        }
        Ok(Ok(o)) => {
            let _ = std::fs::remove_file(&tmp);
            Err(format!("ffmpeg: {}", String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("failed")))
        }
        Ok(Err(_)) => Err("ffmpeg is not installed (sudo pacman -S ffmpeg)".into()),
        Err(_) => {
            let _ = std::fs::remove_file(&tmp);
            Err("converting took too long".into())
        }
    }
}

#[derive(serde::Serialize, Default)]
pub struct MediaProbe {
    /// `data:image/jpeg;base64,…`, longest side ≤ 480 px.
    pub poster: Option<String>,
    pub duration: Option<f64>,
    /// Bytes on disk, and whether that is over the attachment limit.
    pub size: u64,
    pub too_big: bool,
}

/// Run a tool from PATH with a time limit; stdout on success.
async fn run_tool(bin: &str, args: &[&std::ffi::OsStr], secs: u64) -> Option<Vec<u8>> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = tokio::time::timeout(std::time::Duration::from_secs(secs), cmd.output()).await.ok()?.ok()?;
    out.status.success().then_some(out.stdout)
}

/// Poster frame + duration of a local video (duration only for audio),
/// worked out by ffprobe / ffmpeg in a separate process.
///
/// Why not in the webview: on Linux, WebKitGTK decodes through GStreamer,
/// and with some GPU drivers (NVIDIA hardware decoders) grabbing a video
/// frame into a canvas hangs the whole web process — the app froze right
/// after a video was added to an article. Everything is best effort: no
/// ffmpeg installed → no poster, the UI shows a placeholder.
#[tauri::command]
pub async fn probe_media(path: String, kind: String) -> Result<MediaProbe, String> {
    use base64::Engine;
    use std::ffi::OsStr;
    let p = PathBuf::from(&path);
    if mime_of(&p).is_none() || !p.is_file() {
        return Err("not a video or audio file".into());
    }
    let mut r = MediaProbe::default();
    r.size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
    r.too_big = r.size > aqua_core::MAX_FILE_SIZE;
    if r.too_big || kind == "size" {
        return Ok(r); // just the size check / refused anyway — no poster
    }
    let o = |s: &'static str| OsStr::new(s);
    if let Some(out) = run_tool(
        "ffprobe",
        &[o("-v"), o("error"), o("-show_entries"), o("format=duration"), o("-of"), o("default=nw=1:nk=1"), p.as_os_str()],
        15,
    )
    .await
    {
        r.duration = String::from_utf8_lossy(&out).trim().parse::<f64>().ok().filter(|d| d.is_finite() && *d > 0.0);
    }
    if kind == "video" {
        let at = format!("{:.2}", r.duration.map(|d| (d / 3.0).min(1.0)).unwrap_or(0.0));
        let scale = "scale='if(gt(iw,ih),min(480,iw),-2)':'if(gt(iw,ih),-2,min(480,ih))'";
        let args: Vec<&OsStr> = vec![
            o("-v"), o("error"), o("-nostdin"), o("-ss"), OsStr::new(&at), o("-i"), p.as_os_str(),
            o("-frames:v"), o("1"), o("-vf"), OsStr::new(scale), o("-q:v"), o("5"),
            o("-f"), o("image2pipe"), o("-vcodec"), o("mjpeg"), o("-"),
        ];
        if let Some(jpg) = run_tool("ffmpeg", &args, 20).await.filter(|b| b.len() > 100 && b.len() < 300_000) {
            r.poster = Some(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpg)));
        }
    }
    Ok(r)
}

#[derive(serde::Serialize, Default)]
pub struct MediaSupport {
    /// Packages whose absence makes WebKitGTK *hang* on any <audio>/<video>
    /// (no `autoaudiosink` → NULL sink → the web process locks up). Media
    /// playback is refused while this is non-empty.
    pub blocking: Vec<String>,
    /// Packages needed for common formats (H.264 / AAC); playback just fails.
    pub recommended: Vec<String>,
}

/// Which GStreamer pieces WebKitGTK needs are missing (Linux). Checked by
/// plugin file, without loading GStreamer. Unknown layout → reports nothing.
#[tauri::command]
pub async fn media_support() -> MediaSupport {
    #[cfg(target_os = "linux")]
    {
        let mut dirs: Vec<PathBuf> = Vec::new();
        for var in ["GST_PLUGIN_SYSTEM_PATH_1_0", "GST_PLUGIN_SYSTEM_PATH", "GST_PLUGIN_PATH_1_0", "GST_PLUGIN_PATH"] {
            if let Some(v) = std::env::var_os(var) {
                dirs.extend(std::env::split_paths(&v));
            }
        }
        if std::env::var_os("GST_PLUGIN_SYSTEM_PATH_1_0").is_none() && std::env::var_os("GST_PLUGIN_SYSTEM_PATH").is_none() {
            for d in ["/usr/lib/gstreamer-1.0", "/usr/lib64/gstreamer-1.0", "/usr/lib/x86_64-linux-gnu/gstreamer-1.0",
                      "/usr/lib/aarch64-linux-gnu/gstreamer-1.0", "/usr/local/lib/gstreamer-1.0"] {
                dirs.push(PathBuf::from(d));
            }
        }
        let dirs: Vec<PathBuf> = dirs.into_iter().filter(|d| d.is_dir()).collect();
        let mut r = MediaSupport::default();
        if dirs.is_empty() {
            return r;
        }
        let has = |lib: &str| dirs.iter().any(|d| d.join(lib).exists());
        if !has("libgstautodetect.so") || !has("libgstisomp4.so") {
            r.blocking.push("gst-plugins-good".into());
        }
        if !has("libgstlibav.so") {
            r.recommended.push("gst-libav".into());
        }
        r
    }
    #[cfg(not(target_os = "linux"))]
    {
        MediaSupport::default()
    }
}

/// Linux: keep WebKitGTK's GStreamer away from GPU video decoders.
///
/// NVIDIA's nvcodec / VA-API decoders hand out GPU memory that WebKitGTK
/// (with the DMA-BUF renderer off, as our launcher sets on NVIDIA) has to
/// copy back on the web process's main thread — playing or seeking a video
/// could lock the window up. Software decoding (gst-libav) is plenty for
/// chat videos. Set `AQUA_HW_VIDEO=1` to keep hardware decoding, or your own
/// `GST_PLUGIN_FEATURE_RANK` to override.
#[cfg(target_os = "linux")]
pub fn prefer_software_video_decoding() {
    if std::env::var_os("AQUA_HW_VIDEO").is_some_and(|v| v == "1") {
        return;
    }
    const HW: &[&str] = &[
        "nvh264dec", "nvh265dec", "nvvp8dec", "nvvp9dec", "nvav1dec", "nvmpeg2videodec", "nvmpeg4videodec",
        "nvmpegvideodec", "nvjpegdec", "nvh264sldec", "nvh265sldec", "nvvp8sldec", "nvvp9sldec", "nvav1sldec",
        "vah264dec", "vah265dec", "vavp8dec", "vavp9dec", "vaav1dec", "vampeg2dec", "vajpegdec",
        "vaapih264dec", "vaapih265dec", "vaapivp8dec", "vaapivp9dec", "vaapiav1dec", "vaapimpeg2dec",
        "vaapijpegdec", "vaapidecodebin", "v4l2slh264dec", "v4l2slh265dec", "v4l2slvp8dec", "v4l2slvp9dec",
    ];
    let mine = HW.iter().map(|f| format!("{f}:NONE")).collect::<Vec<_>>().join(",");
    let val = match std::env::var("GST_PLUGIN_FEATURE_RANK") {
        Ok(user) if !user.trim().is_empty() => format!("{mine},{user}"), // the user's entries win (applied last)
        _ => mine,
    };
    std::env::set_var("GST_PLUGIN_FEATURE_RANK", val);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=900-5000", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=1000-", 1000), None);
        assert_eq!(parse_range("bytes=5-2", 1000), None);
        assert_eq!(parse_range("items=0-1", 1000), None);
    }

    #[test]
    fn serves_registered_files_with_ranges_only() {
        let dir = std::env::temp_dir().join(format!("aqua-ms-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("clip.mp4");
        std::fs::File::create(&f).unwrap().write_all(&(0u8..=255).cycle().take(5000).collect::<Vec<u8>>()).unwrap();
        let url = url_for(&f).unwrap();
        assert!(url.starts_with("http://127.0.0.1:"));
        assert_eq!(url, url_for(&f).unwrap(), "same file → same URL");

        let get = |u: &str, range: Option<&str>| -> (u16, Vec<u8>, String) {
            let rest = u.strip_prefix("http://").unwrap();
            let (host, path) = rest.split_once('/').unwrap();
            let mut s = std::net::TcpStream::connect(host).unwrap();
            let r = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
            write!(s, "GET /{path} HTTP/1.1\r\nHost: {host}\r\n{r}Connection: close\r\n\r\n").unwrap();
            let mut buf = Vec::new();
            s.read_to_end(&mut buf).unwrap();
            let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            let head = String::from_utf8_lossy(&buf[..split]).to_string();
            let code: u16 = head.split_whitespace().nth(1).unwrap().parse().unwrap();
            (code, buf[split + 4..].to_vec(), head)
        };
        let (c, body, head) = get(&url, Some("bytes=10-19"));
        assert_eq!(c, 206);
        assert_eq!(body, (10u8..20).collect::<Vec<u8>>());
        assert!(head.contains("bytes 10-19/5000"), "{head}");
        let (c, body, _) = get(&url, None);
        assert_eq!(c, 200);
        assert_eq!(body.len(), 5000);
        // Unknown token / other paths are not served.
        let port = url.split(':').nth(2).unwrap().split('/').next().unwrap();
        let (c, _, _) = get(&format!("http://127.0.0.1:{port}/m/00000000000000000000000000000000.mp4"), None);
        assert_eq!(c, 404);
        let (c, _, _) = get(&format!("http://127.0.0.1:{port}/etc/passwd"), None);
        assert_eq!(c, 404);
        assert!(url_for(&dir.join("notes.txt")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probes_with_ffmpeg_when_available() {
        let dir = std::env::temp_dir().join(format!("aqua-probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("clip.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=25", "-t", "4", "-pix_fmt", "yuv420p"])
            .arg(&f)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !made {
            eprintln!("ffmpeg not installed - skipping");
            return;
        }
        let rt = tokio::runtime::Runtime::new().unwrap();
        let r = rt.block_on(probe_media(f.display().to_string(), "video".into())).unwrap();
        assert!((r.duration.unwrap() - 4.0).abs() < 0.2, "{:?}", r.duration);
        let poster = r.poster.expect("poster");
        assert!(poster.starts_with("data:image/jpeg;base64,/9j/"));
        assert!(poster.len() < 400_000);
        assert!(rt.block_on(probe_media(dir.join("x.txt").display().to_string(), "video".into())).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
