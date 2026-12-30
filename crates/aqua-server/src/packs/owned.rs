//! User-owned public sticker packs, separate from administrator uploads.
//! Owner metadata is never in the public manifest or file list. The registered
//! account's private stable owner key is used across signed-in devices and primary rotation.
use super::*;
use axum::extract::Path as AxumPath;
use base64::Engine;
use image::{AnimationDecoder, ImageDecoder, ImageFormat, Limits};
use std::{
    fs,
    io::{Cursor, Write},
    sync::OnceLock,
};

pub const BODY_LIMIT: usize = 24 * 1024 * 1024;
const PACK_BYTES: usize = 16 * 1024 * 1024;
const PER_ACCOUNT_PACKS: usize = 8;
const GLOBAL_PACKS: usize = 512;
const MAX_DIM: u32 = 512;
const MAX_FRAMES: usize = 120;
const MAX_FRAME_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_PACK_PIXELS: u64 = 128 * 1024 * 1024;
const OWNER_FILE: &str = ".owner.json";
type ApiError = (StatusCode, String);
fn bad(s: &str) -> ApiError {
    (StatusCode::BAD_REQUEST, s.to_owned())
}
fn missing() -> ApiError {
    (StatusCode::NOT_FOUND, "no such owned pack".into())
}
fn io_error(_: std::io::Error) -> ApiError {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "pack storage failed".into(),
    )
}
fn conflict() -> ApiError {
    (
        StatusCode::CONFLICT,
        "pack revision changed; reload before editing".into(),
    )
}
fn validation_slot() -> Option<tokio::sync::OwnedSemaphorePermit> {
    static SLOTS: OnceLock<std::sync::Arc<tokio::sync::Semaphore>> = OnceLock::new();
    SLOTS
        .get_or_init(|| std::sync::Arc::new(tokio::sync::Semaphore::new(2)))
        .clone()
        .try_acquire_owned()
        .ok()
}
fn owner_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[derive(Serialize, Deserialize)]
struct Owner {
    identity: String,
}
#[derive(Deserialize)]
struct FileInput {
    format: String,
    data: String,
    emoji: String,
}
#[derive(Deserialize)]
pub struct Publish {
    title: String,
    kind: String,
    files: Vec<FileInput>,
    #[serde(default)]
    expected_rev: Option<u64>,
}
#[derive(Deserialize)]
pub struct Revision {
    expected_rev: u64,
}
struct ValidFile {
    ext: &'static str,
    emoji: String,
    bytes: Vec<u8>,
}
struct ValidPack {
    title: String,
    kind: String,
    files: Vec<ValidFile>,
    expected_rev: Option<u64>,
}

fn account(state: &AppState, dh: &[u8; 32]) -> Result<String, ApiError> {
    state.directory.publication_owner(dh).map_err(|_| {
        (
            StatusCode::FORBIDDEN,
            "registered personal account required".into(),
        )
    })
}

fn valid_name(name: &str) -> bool {
    name.len() == 34
        && name.starts_with("u_")
        && name[2..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn owner_dir(root: &Path, name: &str) -> Option<PathBuf> {
    if !valid_name(name) {
        return None;
    }
    let d = root.join(name);
    fs::symlink_metadata(&d)
        .ok()
        .filter(|m| m.file_type().is_dir())
        .map(|_| d)
}
fn get_owner(dir: &Path) -> Option<String> {
    serde_json::from_slice::<Owner>(&fs::read(dir.join(OWNER_FILE)).ok()?)
        .ok()
        .map(|o| o.identity)
}
pub(super) fn is_owned(name: &str) -> bool {
    owner_dir(Path::new(PACKS_DIR), name)
        .and_then(|d| get_owner(&d))
        .is_some()
}
fn manifest_at(dir: &Path) -> Option<Manifest> {
    serde_json::from_slice(&fs::read(dir.join("manifest.json")).ok()?).ok()
}
fn my_pack(root: &Path, name: &str, owner: &str) -> Result<(PathBuf, Manifest), ApiError> {
    let dir = owner_dir(root, name).ok_or_else(missing)?;
    if get_owner(&dir).as_deref() != Some(owner) {
        return Err(missing());
    }
    let m = manifest_at(&dir)
        .filter(|m| m.local && m.name == name)
        .ok_or_else(missing)?;
    Ok((dir, m))
}
fn list_at(root: &Path, owner: &str) -> Vec<Manifest> {
    let mut rows: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            my_pack(root, &name, owner).ok().map(|(_, m)| m)
        })
        .collect();
    rows.sort_by(|a, b| a.title.cmp(&b.title));
    rows
}
fn quotas(root: &Path, owner: &str) -> (usize, usize) {
    let mut mine = 0;
    let mut total = 0;
    for e in fs::read_dir(root).into_iter().flatten().flatten() {
        let Ok(name) = e.file_name().into_string() else {
            continue;
        };
        let Some(dir) = owner_dir(root, &name) else {
            continue;
        };
        if let Some(o) = get_owner(&dir) {
            total += 1;
            if o == owner {
                mine += 1
            }
        }
    }
    (mine, total)
}
fn limits() -> Limits {
    let mut l = Limits::default();
    l.max_image_width = Some(MAX_DIM);
    l.max_image_height = Some(MAX_DIM);
    l.max_alloc = Some(16 * 1024 * 1024);
    l
}
fn dimensions<D: ImageDecoder>(d: &D) -> Result<u64, ApiError> {
    let (w, h) = d.dimensions();
    if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM {
        Err(bad("images must be 1–512 pixels per side"))
    } else {
        Ok(u64::from(w) * u64::from(h))
    }
}
// Re-encode decoded pixels: published files do not retain arbitrary source metadata,
// trailing data, camera EXIF or local path comments. Local originals are unchanged.
fn static_pixels<D: ImageDecoder>(
    d: D,
    fmt: ImageFormat,
    pixels: u64,
) -> Result<(Vec<u8>, u64), ApiError> {
    let img = image::DynamicImage::from_decoder(d).map_err(|_| bad("invalid image pixels"))?;
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, fmt)
        .map_err(|_| bad("image encode failed"))?;
    Ok((out.into_inner(), pixels))
}
fn decoded(bytes: &[u8], ext: &str) -> Result<(Vec<u8>, u64), ApiError> {
    let fmt = match ext {
        "png" => ImageFormat::Png,
        "webp" => ImageFormat::WebP,
        "gif" => ImageFormat::Gif,
        _ => {
            return Err(bad(
                "publication supports PNG, WebP and GIF; TGS/WebM are not supported yet",
            ))
        }
    };
    if image::guess_format(bytes).ok() != Some(fmt) {
        return Err(bad("file content does not match declared format"));
    }
    aqua_core::sticker_publication::preflight(bytes, ext).map_err(bad)?;
    let c = Cursor::new(bytes);
    match fmt {
        ImageFormat::Png => {
            let mut d = image::codecs::png::PngDecoder::new(c).map_err(|_| bad("invalid PNG"))?;
            let pixels = dimensions(&d)?;
            d.set_limits(limits())
                .map_err(|_| bad("PNG exceeds limits"))?;
            if d.is_apng().map_err(|_| bad("invalid PNG"))? {
                return Err(bad("animated PNG is not supported; use GIF"));
            }
            static_pixels(d, fmt, pixels)
        }
        ImageFormat::WebP => {
            let mut d =
                image::codecs::webp::WebPDecoder::new(c).map_err(|_| bad("invalid WebP"))?;
            let pixels = dimensions(&d)?;
            d.set_limits(limits())
                .map_err(|_| bad("WebP exceeds limits"))?;
            if d.has_animation() {
                return Err(bad(
                    "animated WebP is not supported for publication yet; use GIF",
                ));
            }
            static_pixels(d, fmt, pixels)
        }
        ImageFormat::Gif => {
            let mut d = image::codecs::gif::GifDecoder::new(c).map_err(|_| bad("invalid GIF"))?;
            dimensions(&d)?;
            d.set_limits(limits())
                .map_err(|_| bad("GIF exceeds limits"))?;
            let mut out = Vec::new();
            let (mut count, mut pixels) = (0usize, 0u64);
            {
                let mut enc = image::codecs::gif::GifEncoder::new(&mut out);
                enc.set_repeat(image::codecs::gif::Repeat::Infinite)
                    .map_err(|_| bad("GIF encode failed"))?;
                for frame in d.into_frames() {
                    let f = frame.map_err(|_| bad("invalid animation"))?;
                    count += 1;
                    let (w, h) = f.buffer().dimensions();
                    pixels += u64::from(w) * u64::from(h);
                    if w == 0
                        || h == 0
                        || w > MAX_DIM
                        || h > MAX_DIM
                        || count > MAX_FRAMES
                        || pixels > MAX_FRAME_PIXELS
                    {
                        return Err(bad("animation exceeds 512px / 120 frames / pixel budget"));
                    }
                    enc.encode_frame(f).map_err(|_| bad("GIF encode failed"))?;
                }
            }
            if count == 0 {
                return Err(bad("empty animation"));
            }
            Ok((out, pixels))
        }
        _ => Err(bad("unsupported format")),
    }
}

fn validate(b: Publish) -> Result<ValidPack, ApiError> {
    let title = b.title.trim();
    if title.is_empty() || title.chars().count() > 64 || title.chars().any(char::is_control) {
        return Err(bad("pack title must be 1–64 characters"));
    }
    let cap = match b.kind.as_str() {
        "regular" => 120,
        "custom_emoji" => 200,
        _ => return Err(bad("unknown pack type")),
    };
    if b.files.is_empty() || b.files.len() > cap {
        return Err(bad("pack must contain 1–120 stickers or 1–200 emoji"));
    }
    let mut total = 0usize;
    let mut pixels = 0u64;
    let mut encoded_total = 0usize;
    let mut files = Vec::with_capacity(b.files.len());
    for f in b.files {
        let ext =
            match f.format.as_str() {
                "png" => "png",
                "webp" => "webp",
                "gif" => "gif",
                _ => return Err(bad(
                    "publication supports PNG, WebP and GIF; other formats are not supported yet",
                )),
            };
        if f.data.len() > ((MAX_FILE + 2) / 3) * 4 {
            return Err(bad("each file up to 2 MB"));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(f.data.as_bytes())
            .map_err(|_| bad("bad file data"))?;
        total = total
            .checked_add(bytes.len())
            .ok_or_else(|| bad("pack too large"))?;
        if bytes.is_empty() || bytes.len() > MAX_FILE || total > PACK_BYTES {
            return Err(bad("each file up to 2 MB; pack up to 16 MB"));
        }
        let (bytes, pixel_count) = decoded(&bytes, ext)?;
        pixels += pixel_count;
        encoded_total += bytes.len();
        if bytes.len() > MAX_FILE || encoded_total > PACK_BYTES || pixels > MAX_PACK_PIXELS {
            return Err(bad("decoded pack exceeds publication size or pixel budget"));
        }
        let emoji = f.emoji.trim();
        if emoji.chars().count() > 16 || emoji.chars().any(char::is_control) {
            return Err(bad("invalid emoji"));
        }
        files.push(ValidFile {
            ext,
            emoji: if emoji.is_empty() {
                "🙂".into()
            } else {
                emoji.into()
            },
            bytes,
        });
    }
    Ok(ValidPack {
        title: title.into(),
        kind: b.kind,
        files,
        expected_rev: b.expected_rev,
    })
}
fn durable_write(path: &Path, bytes: &[u8]) -> Result<(), ApiError> {
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(io_error)?;
    f.write_all(bytes).map_err(io_error)?;
    f.sync_all().map_err(io_error)
}
fn replace_at(
    dir: &Path,
    name: &str,
    old: Option<&Manifest>,
    p: ValidPack,
) -> Result<Manifest, ApiError> {
    let rev = old.map_or(1, |m| m.rev.saturating_add(1));
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let mut created = Vec::new();
    let mut files = Vec::new();
    let result = (|| {
        for (i, f) in p.files.into_iter().enumerate() {
            let file = format!("{nonce}_{i}.{}", f.ext);
            let path = dir.join(&file);
            created.push(path.clone());
            durable_write(&path, &f.bytes)?;
            files.push(PackFile {
                mime: mime_of(&file).into(),
                file,
                emoji: f.emoji,
                id: String::new(),
            });
        }
        let m = Manifest {
            name: name.into(),
            title: p.title,
            kind: p.kind,
            files,
            updated: now_secs(),
            rev,
            local: true,
            adult: false,
            teen: false,
            scan: None,
        };
        let temp = dir.join(format!(".manifest-{nonce}"));
        created.push(temp.clone());
        durable_write(
            &temp,
            &serde_json::to_vec(&m).map_err(|_| bad("invalid manifest"))?,
        )?;
        fs::rename(temp, dir.join("manifest.json")).map_err(io_error)?;
        Ok(m)
    })();
    if result.is_err() {
        for p in created {
            let _ = fs::remove_file(p);
        }
    } else if let Some(old) = old {
        for f in &old.files {
            if Path::new(&f.file).file_name().and_then(|s| s.to_str()) == Some(f.file.as_str()) {
                let _ = fs::remove_file(dir.join(&f.file));
            }
        }
    }
    result
}
fn create_at(root: &Path, owner: &str, p: ValidPack) -> Result<Manifest, ApiError> {
    if p.expected_rev.is_some() {
        return Err(bad("new pack has no revision"));
    }
    let (mine, total) = quotas(root, owner);
    if mine >= PER_ACCOUNT_PACKS || total >= GLOBAL_PACKS {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            "published pack quota reached".into(),
        ));
    }
    fs::create_dir_all(root).map_err(io_error)?;
    let name = format!("u_{}", uuid::Uuid::new_v4().simple());
    let dir = root.join(&name);
    if dir.exists() {
        return Err((StatusCode::CONFLICT, "pack ID already exists".into()));
    }
    let stage = root
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!(".aqua-publish-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&stage).map_err(io_error)?;
    let result = (|| {
        durable_write(
            &stage.join(OWNER_FILE),
            &serde_json::to_vec(&Owner {
                identity: owner.into(),
            })
            .map_err(|_| bad("invalid owner"))?,
        )?;
        let m = replace_at(&stage, &name, None, p)?;
        fs::rename(&stage, &dir).map_err(io_error)?;
        Ok(m)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}
fn update_at(root: &Path, owner: &str, name: &str, p: ValidPack) -> Result<Manifest, ApiError> {
    let (dir, old) = my_pack(root, name, owner)?;
    if p.expected_rev != Some(old.rev) {
        return Err(conflict());
    }
    if p.kind != old.kind {
        return Err(bad("cannot change the type of a published pack"));
    }
    replace_at(&dir, name, Some(&old), p)
}
fn delete_at(root: &Path, owner: &str, name: &str, rev: u64) -> Result<(), ApiError> {
    let (dir, old) = my_pack(root, name, owner)?;
    if rev != old.rev {
        return Err(conflict());
    }
    let tomb = root
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!(".aqua-unpublished-{}", uuid::Uuid::new_v4()));
    fs::rename(dir, &tomb).map_err(io_error)?;
    if let Err(e) = fs::remove_dir_all(&tomb) {
        tracing::warn!(error=%e,"unpublished pack cleanup deferred");
    }
    Ok(())
}

pub async fn list_owned(
    State(state): State<AppState>,
    Caller(dh): Caller,
) -> Result<Json<Vec<Manifest>>, ApiError> {
    let owner = account(&state, &dh)?;
    Ok(Json(list_at(Path::new(PACKS_DIR), &owner)))
}
pub async fn publish(
    State(state): State<AppState>,
    Caller(dh): Caller,
    Json(b): Json<Publish>,
) -> Result<Json<Manifest>, ApiError> {
    let owner = account(&state, &dh)?;
    let permit = validation_slot().ok_or((
        StatusCode::TOO_MANY_REQUESTS,
        "publication validation busy; retry later".into(),
    ))?;
    let p = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        validate(b)
    })
    .await
    .map_err(|_| bad("validation failed"))??;
    let _guard = owner_lock().lock().await;
    if account(&state, &dh)? != owner {
        return Err((StatusCode::FORBIDDEN, "account changed".into()));
    }
    let m = create_at(Path::new(PACKS_DIR), &owner, p)?;
    spawn_scan(&m.name);
    Ok(Json(m))
}
pub async fn replace(
    State(state): State<AppState>,
    Caller(dh): Caller,
    AxumPath(name): AxumPath<String>,
    Json(b): Json<Publish>,
) -> Result<Json<Manifest>, ApiError> {
    let owner = account(&state, &dh)?;
    my_pack(Path::new(PACKS_DIR), &name, &owner)?;
    let permit = validation_slot().ok_or((
        StatusCode::TOO_MANY_REQUESTS,
        "publication validation busy; retry later".into(),
    ))?;
    let p = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        validate(b)
    })
    .await
    .map_err(|_| bad("validation failed"))??;
    let _owner = owner_lock().lock().await;
    let lock = pack_lock(&name);
    let _guard = lock.lock().await;
    if account(&state, &dh)? != owner {
        return Err((StatusCode::FORBIDDEN, "account changed".into()));
    }
    let r = Rules::load();
    if r.is_banned(&name) || r.removed.get(&name).is_some_and(|f| !f.is_empty()) {
        return Err((
            StatusCode::FORBIDDEN,
            "pack restricted by moderation".into(),
        ));
    }
    let m = update_at(Path::new(PACKS_DIR), &owner, &name, p)?;
    spawn_scan(&m.name);
    Ok(Json(m))
}
pub async fn unpublish(
    State(state): State<AppState>,
    Caller(dh): Caller,
    AxumPath(name): AxumPath<String>,
    Json(b): Json<Revision>,
) -> Result<StatusCode, ApiError> {
    let owner = account(&state, &dh)?;
    my_pack(Path::new(PACKS_DIR), &name, &owner)?;
    let _owner = owner_lock().lock().await;
    let lock = pack_lock(&name);
    let _guard = lock.lock().await;
    if account(&state, &dh)? != owner {
        return Err((StatusCode::FORBIDDEN, "account changed".into()));
    }
    delete_at(Path::new(PACKS_DIR), &owner, &name, b.expected_rev)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aqua_core::sticker_publication::{preflight_gif, preflight_png, preflight_webp};
    fn png() -> Vec<u8> {
        let mut b = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2)
            .write_to(&mut b, ImageFormat::Png)
            .unwrap();
        b.into_inner()
    }
    fn body(rev: Option<u64>) -> Publish {
        Publish {
            title: "fixture".into(),
            kind: "regular".into(),
            files: vec![FileInput {
                format: "png".into(),
                data: base64::engine::general_purpose::STANDARD.encode(png()),
                emoji: "🙂".into(),
            }],
            expected_rev: rev,
        }
    }
    #[test]
    fn ownership_revision_and_unpublish() {
        let root = std::env::temp_dir().join(format!("aqua-owned-packs-{}", uuid::Uuid::new_v4()));
        let m = create_at(&root, "owner-a", validate(body(None)).unwrap()).unwrap();
        assert_eq!(list_at(&root, "owner-b").len(), 0);
        assert_eq!(
            my_pack(&root, &m.name, "owner-b").unwrap_err().0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            update_at(&root, "owner-a", &m.name, validate(body(Some(0))).unwrap())
                .unwrap_err()
                .0,
            StatusCode::CONFLICT
        );
        let n = update_at(&root, "owner-a", &m.name, validate(body(Some(1))).unwrap()).unwrap();
        assert_eq!(n.rev, 2);
        assert_ne!(n.files[0].file, m.files[0].file);
        assert!(!root.join(&n.name).join(&m.files[0].file).exists());
        assert!(!serde_json::to_string(&n).unwrap().contains("owner-a"));
        assert_eq!(
            delete_at(&root, "owner-b", &m.name, 2).unwrap_err().0,
            StatusCode::NOT_FOUND
        );
        delete_at(&root, "owner-a", &m.name, 2).unwrap();
        assert!(!root.join(&m.name).exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn media_rejects_spoof_invalid_and_oversize() {
        let mut p = body(None);
        p.files[0].format = "gif".into();
        assert!(validate(p).is_err());
        let mut p = body(None);
        p.files[0].data = base64::engine::general_purpose::STANDARD.encode(b"not-an-image");
        assert!(validate(p).is_err());
        let mut p = body(None);
        p.files[0].format = "tgs".into();
        assert!(validate(p).is_err());
        let mut big = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(513, 1)
            .write_to(&mut big, ImageFormat::Png)
            .unwrap();
        assert!(decoded(&big.into_inner(), "png").is_err());
        assert!(decoded(&png(), "png").is_ok());
    }
    #[test]
    fn malformed_and_oversized_headers_are_rejected_before_decode() {
        let mut b = png();
        b[16..20].copy_from_slice(&513u32.to_be_bytes());
        assert!(preflight_png(&b).is_err());
        assert!(preflight_png(&png()[..24]).is_err());
        let mut gif = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2)
            .write_to(&mut gif, ImageFormat::Gif)
            .unwrap();
        let gif = gif.into_inner();
        assert!(decoded(&gif, "gif").is_ok());
        assert!(decoded(&gif[..gif.len() - 1], "gif").is_err());
        let mut big = gif.clone();
        big[6..8].copy_from_slice(&513u16.to_le_bytes());
        assert!(preflight_gif(&big).is_err());
        let mut webp = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2)
            .write_to(&mut webp, ImageFormat::WebP)
            .unwrap();
        let webp = webp.into_inner();
        assert!(decoded(&webp, "webp").is_ok());
        assert!(decoded(&webp[..webp.len() - 1], "webp").is_err());
        let mut bad_webp = webp.clone();
        bad_webp[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(preflight_webp(&bad_webp).is_err());
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn actual_owned_pack_router_owner_revision_and_public_import() {
        use aqua_core::keys::IdentityKeyPair;
        use axum::{
            body::{to_bytes, Body},
            http::Request,
        };
        use tower::ServiceExt;
        async fn call(
            r: axum::Router,
            method: &str,
            path: &str,
            token: Option<&str>,
            body: serde_json::Value,
        ) -> (StatusCode, Vec<u8>) {
            let mut b = Request::builder()
                .method(method)
                .uri(path)
                .header("x-aqua-version", "2.0.0")
                .header("content-type", "application/json");
            if let Some(token) = token {
                b = b.header("authorization", format!("Bearer {token}"));
            }
            let resp = r
                .oneshot(b.body(Body::from(body.to_string())).unwrap())
                .await
                .unwrap();
            (
                resp.status(),
                to_bytes(resp.into_body(), 4 * 1024 * 1024)
                    .await
                    .unwrap()
                    .to_vec(),
            )
        }
        fn request(rev: Option<u64>) -> serde_json::Value {
            let mut b = serde_json::json!({"title":"Synthetic publication fixture","kind":"regular","files":[{"format":"png","emoji":"🙂","data":base64::engine::general_purpose::STANDARD.encode(png())}]});
            if let Some(r) = rev {
                b["expected_rev"] = serde_json::json!(r);
            }
            b
        }
        let tmp = tempfile::tempdir().unwrap();
        let mut state = AppState::isolated(tmp.path().join("blobs"), None);
        let d = crate::directory::Directory::open_path(
            tmp.path().join("fixture.sqlite").to_str().unwrap(),
        )
        .unwrap();
        let keys = [
            IdentityKeyPair::generate(),
            IdentityKeyPair::generate(),
            IdentityKeyPair::generate(),
            IdentityKeyPair::generate(),
        ];
        let dh: Vec<[u8; 32]> = keys.iter().map(|k| *k.public().dh_pub.as_bytes()).collect();
        for (k, dh) in keys.iter().zip(&dh) {
            d.bind_identity_sign(dh, k.public().sign_pub.as_bytes())
                .unwrap();
        }
        d.register_plain("stickerowner", &dh[0], "fixture-password", "")
            .unwrap();
        d.add_device("stickerowner", &dh[1], "other device")
            .unwrap();
        d.register_plain("stickerother", &dh[2], "fixture-password", "")
            .unwrap();
        state.directory = std::sync::Arc::new(d);
        let tokens: Vec<_> = dh.iter().map(|x| state.auth.mint_token(*x).0).collect();
        let r = crate::app(state.clone());
        assert_eq!(
            call(
                r.clone(),
                "POST",
                "/v1/me/sticker-packs",
                Some(&tokens[3]),
                request(None)
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        let (status, b) = call(
            r.clone(),
            "POST",
            "/v1/me/sticker-packs",
            Some(&tokens[0]),
            request(None),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
        let m: Manifest = serde_json::from_slice(&b).unwrap();
        let owned_url = format!("/v1/me/sticker-packs/{}", m.name);
        let public_url = format!("/v1/packs/{}", m.name);
        // Non-owner can fetch the public link and image, never the private owner record or mutate it.
        let (status, b) = call(
            r.clone(),
            "GET",
            &public_url,
            Some(&tokens[2]),
            serde_json::Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let public: Manifest = serde_json::from_slice(&b).unwrap();
        assert_eq!(public.name, m.name);
        assert!(!String::from_utf8_lossy(&b).contains("identity"));
        let (status, image) = call(
            r.clone(),
            "GET",
            &format!("{public_url}/{}", public.files[0].file),
            None,
            serde_json::Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(decoded(&image, "png").is_ok());
        assert_eq!(
            call(
                r.clone(),
                "GET",
                &format!("{public_url}/{OWNER_FILE}"),
                None,
                serde_json::Value::Null
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call(
                r.clone(),
                "PUT",
                &owned_url,
                Some(&tokens[2]),
                request(Some(1))
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call(
                r.clone(),
                "DELETE",
                &owned_url,
                Some(&tokens[2]),
                serde_json::json!({"expected_rev":1})
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call(
                r.clone(),
                "PUT",
                &owned_url,
                Some(&tokens[0]),
                request(Some(0))
            )
            .await
            .0,
            StatusCode::CONFLICT
        );
        let mut invalid = request(Some(1));
        invalid["files"][0]["data"] = serde_json::json!("not base64");
        assert_eq!(
            call(r.clone(), "PUT", &owned_url, Some(&tokens[0]), invalid)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
        let now = load_manifest(&m.name).unwrap();
        assert_eq!(now.rev, m.rev);
        assert_eq!(now.files[0].file, m.files[0].file);
        // The secondary device and a promoted primary retain the same private owner key.
        let (status, b) = call(
            r.clone(),
            "PUT",
            &owned_url,
            Some(&tokens[1]),
            request(Some(1)),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
        let n: Manifest = serde_json::from_slice(&b).unwrap();
        assert_eq!(n.rev, 2);
        assert_ne!(n.files[0].file, m.files[0].file);
        assert_eq!(
            call(
                r.clone(),
                "GET",
                &format!("{public_url}/{}", m.files[0].file),
                None,
                serde_json::Value::Null
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
        assert!(state
            .directory
            .remove_device(
                "stickerowner",
                &crate::directory::device_id(&dh[0]),
                Some(&dh[1])
            )
            .unwrap());
        assert_eq!(
            call(
                r.clone(),
                "DELETE",
                &owned_url,
                Some(&tokens[0]),
                serde_json::json!({"expected_rev":2})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            call(
                r.clone(),
                "DELETE",
                &owned_url,
                Some(&tokens[1]),
                serde_json::json!({"expected_rev":2})
            )
            .await
            .0,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            call(r.clone(), "GET", &public_url, None, serde_json::Value::Null)
                .await
                .0,
            StatusCode::NOT_FOUND
        );
        assert!(!pack_dir(&m.name).exists());
    }
    #[test]
    fn private_owner_key_survives_rotation_but_not_account_recreation() {
        use aqua_core::keys::IdentityKeyPair;
        let tmp = tempfile::tempdir().unwrap();
        let d = crate::directory::Directory::open_path(
            tmp.path().join("owner.sqlite").to_str().unwrap(),
        )
        .unwrap();
        let keys = [
            IdentityKeyPair::generate(),
            IdentityKeyPair::generate(),
            IdentityKeyPair::generate(),
        ];
        let dh: Vec<[u8; 32]> = keys.iter().map(|x| *x.public().dh_pub.as_bytes()).collect();
        for (k, x) in keys.iter().zip(&dh) {
            d.bind_identity_sign(x, k.public().sign_pub.as_bytes())
                .unwrap();
        }
        d.register_plain("stableowner", &dh[0], "fixture-password", "")
            .unwrap();
        d.add_device("stableowner", &dh[1], "secondary").unwrap();
        let key = d.publication_owner(&dh[0]).unwrap();
        assert_eq!(d.publication_owner(&dh[1]).unwrap(), key);
        assert!(d
            .remove_device(
                "stableowner",
                &crate::directory::device_id(&dh[0]),
                Some(&dh[1])
            )
            .unwrap());
        assert!(d.publication_owner(&dh[0]).is_err());
        assert_eq!(d.publication_owner(&dh[1]).unwrap(), key);
        assert!(d.delete_person("stableowner"));
        assert!(d.publication_owner(&dh[1]).is_err());
        d.register_plain("stableowner", &dh[2], "fixture-password", "")
            .unwrap();
        assert_ne!(d.publication_owner(&dh[2]).unwrap(), key);
    }
}
