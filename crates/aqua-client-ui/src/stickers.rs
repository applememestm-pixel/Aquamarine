//! Sticker packs: the @Stickers bot, built into the picker.
//!
//! Packs made here (a folder under `<data>/stickers/` whose `pack.json`
//! has no Telegram `name`) can be created as sticker or emoji packs, get
//! stickers added and removed, reordered, re-tagged with another emoji
//! (the emoji is the file-name prefix, "😀_name.webp"), and a pack icon.
//! Copies of Telegram packs are read-only: every command here refuses
//! them. Instead they are kept in sync with the relay's copy, which in
//! turn follows the pack on Telegram (`sync_telegram_pack`,
//! `check_pack_updates`).

use std::path::{Path, PathBuf};
use std::sync::Mutex as StdMutex;

use futures_util::StreamExt;
use serde::Serialize;
use tauri::State;

use crate::media::{self, is_telegram_pack, read_pack_json, write_pack_json};
use crate::state::AppState;

fn root(state: &State<'_, StdMutex<AppState>>) -> Result<PathBuf, String> {
    Ok(crate::accounts::shared_root(&state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir).join("stickers"))
}

fn bad_title(t: &str) -> bool {
    t.is_empty() || t.len() > 64 || t.starts_with('.') || t.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
}

/// The folder of one of our own packs.
fn own_pack(state: &State<'_, StdMutex<AppState>>, title: &str) -> Result<PathBuf, String> {
    let root = root(state)?;
    let t = title.trim();
    if bad_title(t) {
        return Err("bad pack name".into());
    }
    let dir = root.join(t);
    if !dir.is_dir() || !media::path_is_within(&root, &dir) {
        return Err("no such pack".into());
    }
    if is_telegram_pack(&dir) {
        return Err("packs from Telegram can't be changed".into());
    }
    Ok(dir)
}

/// Pack folder + file name of a sticker in one of our own packs.
fn own_sticker(state: &State<'_, StdMutex<AppState>>, path: &str) -> Result<(PathBuf, String), String> {
    let root = root(state)?;
    let p = PathBuf::from(path);
    if !p.is_file() || !media::path_is_within(&root, &p) {
        return Err("no such sticker".into());
    }
    let dir = p.parent().ok_or("no such sticker")?.to_path_buf();
    if dir.parent().map(|d| d.canonicalize().ok()) != Some(root.canonicalize().ok()) {
        return Err("no such sticker".into());
    }
    if is_telegram_pack(&dir) {
        return Err("packs from Telegram can't be changed".into());
    }
    let file = p.file_name().and_then(|n| n.to_str()).ok_or("bad name")?.to_string();
    Ok((dir, file))
}

/// Media files of a pack in display order.
fn ordered_files(dir: &Path) -> Vec<String> {
    let title = dir.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    media::scan(dir.parent().and_then(|p| p.parent()).unwrap_or(dir))
        .packs
        .into_iter()
        .find(|p| p.title == title)
        .map(|p| p.items.iter().filter_map(|i| Path::new(&i.path).file_name().and_then(|n| n.to_str()).map(str::to_string)).collect())
        .unwrap_or_default()
}

fn set_order(dir: &Path, order: Vec<String>) -> Result<(), String> {
    let mut m = read_pack_json(dir);
    m.insert("order".into(), serde_json::json!(order));
    write_pack_json(dir, &m)
}

/// New pack: "sticker" or "emoji". Returns its title.
#[tauri::command]
pub fn create_sticker_pack(state: State<'_, StdMutex<AppState>>, title: String, kind: String) -> Result<String, String> {
    let t = title.trim().to_string();
    if bad_title(&t) {
        return Err("pack name: 1–64 characters, no / \\ : * ? \" < > |".into());
    }
    let dir = root(&state)?.join(&t);
    if dir.exists() {
        return Err("a pack with this name already exists".into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut m = serde_json::Map::new();
    m.insert("type".into(), serde_json::json!(if kind == "emoji" { "custom_emoji" } else { "regular" }));
    m.insert("own".into(), serde_json::json!(true));
    write_pack_json(&dir, &m)?;
    Ok(t)
}

/// Copy files into one of our packs (appended at the end). Returns paths.
#[tauri::command]
pub fn pack_add_files(state: State<'_, StdMutex<AppState>>, title: String, paths: Vec<String>) -> Result<Vec<String>, String> {
    let dir = own_pack(&state, &title)?;
    let mut order = ordered_files(&dir);
    let mut added = Vec::new();
    for p in paths {
        let src = Path::new(&p);
        let Some(name) = src.file_name().and_then(|n| n.to_str()) else { continue };
        if !media::classify(name).1 || !src.is_file() || std::fs::metadata(src).map(|m| m.len() > media::ADD_LIMIT).unwrap_or(true) {
            continue;
        }
        let out = media::unique_path(&dir, &media::sanitize_name(name));
        if std::fs::copy(src, &out).is_ok() {
            if let Some(f) = out.file_name().and_then(|n| n.to_str()) {
                order.push(f.to_string());
            }
            added.push(out.display().to_string());
        }
    }
    set_order(&dir, order)?;
    Ok(added)
}

/// Put a sticker (saved by the editor into a pack) at the end of the order.
pub fn note_added(dir: &Path, file: &str) {
    if is_telegram_pack(dir) {
        return;
    }
    let mut order = ordered_files(dir);
    order.retain(|f| f != file);
    order.push(file.to_string());
    let _ = set_order(dir, order);
}

#[tauri::command]
pub fn pack_set_order(state: State<'_, StdMutex<AppState>>, title: String, files: Vec<String>) -> Result<(), String> {
    let dir = own_pack(&state, &title)?;
    let have = ordered_files(&dir);
    // Only names that exist; anything missing keeps its place at the end.
    let mut order: Vec<String> = files.into_iter().filter(|f| have.contains(f)).collect();
    for f in have {
        if !order.contains(&f) {
            order.push(f);
        }
    }
    set_order(&dir, order)
}

#[tauri::command]
pub fn pack_set_icon(state: State<'_, StdMutex<AppState>>, title: String, file: Option<String>) -> Result<(), String> {
    let dir = own_pack(&state, &title)?;
    let mut m = read_pack_json(&dir);
    match file {
        Some(f) if dir.join(&f).is_file() && !f.contains(['/', '\\']) => { m.insert("icon".into(), serde_json::json!(f)); }
        _ => { m.remove("icon"); }
    }
    write_pack_json(&dir, &m)
}

/// Change a sticker's emoji (its file-name prefix). Returns the new path.
#[tauri::command]
pub fn sticker_set_emoji(state: State<'_, StdMutex<AppState>>, path: String, emoji: String) -> Result<String, String> {
    let (dir, file) = own_sticker(&state, &path)?;
    let e: String = emoji.trim().chars().filter(|c| !c.is_whitespace() && !matches!(c, '_' | '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')).take(8).collect();
    if e.is_empty() || !e.bytes().any(|b| b >= 0x80) {
        return Err("pick an emoji".into());
    }
    let (_, rest) = media::parse_emoji_prefix(&file);
    let new_name = format!("{e}_{rest}");
    if new_name == file {
        return Ok(path);
    }
    let dest = media::unique_path(&dir, &new_name);
    let new_file = dest.file_name().and_then(|n| n.to_str()).unwrap_or(&new_name).to_string();
    let order: Vec<String> = ordered_files(&dir).into_iter().map(|f| if f == file { new_file.clone() } else { f }).collect();
    std::fs::rename(dir.join(&file), &dest).map_err(|e| e.to_string())?;
    let mut m = read_pack_json(&dir);
    if m.get("icon").and_then(|v| v.as_str()) == Some(file.as_str()) {
        m.insert("icon".into(), serde_json::json!(new_file));
    }
    m.insert("order".into(), serde_json::json!(order));
    write_pack_json(&dir, &m)?;
    Ok(dest.display().to_string())
}

#[tauri::command]
pub fn sticker_delete(state: State<'_, StdMutex<AppState>>, path: String) -> Result<(), String> {
    let (dir, file) = own_sticker(&state, &path)?;
    std::fs::remove_file(dir.join(&file)).map_err(|e| e.to_string())?;
    let mut m = read_pack_json(&dir);
    if let Some(o) = m.get("order").and_then(|v| v.as_array()).cloned() {
        m.insert("order".into(), serde_json::Value::Array(o.into_iter().filter(|v| v.as_str() != Some(file.as_str())).collect()));
    }
    if m.get("icon").and_then(|v| v.as_str()) == Some(file.as_str()) {
        m.remove("icon");
    }
    write_pack_json(&dir, &m)
}

// ---------------------------------------------------------------- Telegram

#[derive(Serialize, Default)]
pub struct SyncReport {
    pub title: String,
    pub changed: bool,
    pub added: usize,
    pub removed: usize,
}

/// Bring a local copy in line with the relay's manifest: download what's
/// missing (16 at a time), drop what's gone, save Telegram's order.
pub async fn apply_manifest(t: &aqua_client_core::Transport, dir: &Path, m: &serde_json::Value) -> Result<SyncReport, String> {
    let name = m["name"].as_str().unwrap_or_default().to_string();
    let files: Vec<String> = m["files"].as_array().cloned().unwrap_or_default().iter()
        .filter_map(|f| f["file"].as_str())
        .filter(|f| !f.contains(['/', '\\']) && !f.starts_with('.') && f != &"pack.json")
        .map(str::to_string)
        .collect();
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let missing: Vec<String> = files.iter().filter(|f| !dir.join(f).exists()).cloned().collect();
    let added = futures_util::stream::iter(missing)
        .map(|file| {
            let (out, name) = (dir.join(&file), name.clone());
            async move {
                let bytes = t.pack_file(&name, &file).await.ok()?;
                // Write next to it first: a half-written sticker never shows.
                let tmp = out.with_extension("part");
                std::fs::write(&tmp, bytes).ok()?;
                std::fs::rename(&tmp, &out).ok()
            }
        })
        .buffer_unordered(16)
        .filter_map(|x| async move { x })
        .count()
        .await;
    let mut removed = 0;
    if !files.is_empty() {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if media::classify(&n).1 && !files.contains(&n) && std::fs::remove_file(e.path()).is_ok() {
                    removed += 1;
                }
            }
        }
    }
    let mut meta = read_pack_json(dir);
    let old_rev = meta.get("rev").and_then(|v| v.as_u64());
    let rev = m["rev"].as_u64().unwrap_or(0);
    meta.insert("name".into(), serde_json::json!(name));
    meta.insert("title".into(), serde_json::json!(m["title"].as_str().unwrap_or(&name)));
    meta.insert("type".into(), serde_json::json!(m["type"].as_str().unwrap_or("regular")));
    meta.insert("order".into(), serde_json::json!(files));
    meta.insert("rev".into(), serde_json::json!(rev));
    write_pack_json(dir, &meta)?;
    Ok(SyncReport {
        title: dir.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string(),
        changed: added > 0 || removed > 0 || old_rev != Some(rev),
        added,
        removed,
    })
}

fn transport_and_root(state: &State<'_, StdMutex<AppState>>) -> Result<(std::sync::Arc<aqua_client_core::Transport>, PathBuf), String> {
    let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    Ok((s.transport.clone().ok_or("not connected")?, crate::accounts::shared_root(&s.data_dir).join("stickers")))
}

/// "Update" on a Telegram pack: the relay re-checks it on Telegram now.
#[tauri::command]
pub async fn sync_telegram_pack(state: State<'_, StdMutex<AppState>>, title: String) -> Result<SyncReport, String> {
    let (t, root) = transport_and_root(&state)?;
    let dir = root.join(title.trim());
    if bad_title(title.trim()) || !dir.is_dir() {
        return Err("no such pack".into());
    }
    let meta=read_pack_json(&dir);if meta.get("public_relay").is_some(){return Err("Update a public personal pack by pasting its public link in Aquamarine Stickers.".into());}
    let name = meta.get("name").and_then(|v| v.as_str()).map(str::to_string).ok_or("not a Telegram pack")?;
    let m = match t.refresh_pack(&name).await {
        Ok(m) => m,
        // Older relay without /refresh: take what it has.
        Err(_) => t.pack_manifest(&name).await.map_err(|e| e.to_string())?.ok_or("the server doesn't have this pack")?,
    };
    apply_manifest(&t, &dir, &m).await
}

/// Background check of every Telegram pack (the relay refreshes its copy
/// from Telegram when it's a few hours old). Returns the packs that changed.
#[tauri::command]
pub async fn check_pack_updates(state: State<'_, StdMutex<AppState>>) -> Result<Vec<SyncReport>, String> {
    let (t, root) = transport_and_root(&state)?;
    let dirs: Vec<(PathBuf, String, Option<u64>)> = std::fs::read_dir(&root)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|d| {
            let m = read_pack_json(&d);
            let name = m.get("name")?.as_str()?.to_string();
            if m.get("public_relay").is_some(){return None;}
            let rev = m.get("rev").and_then(|v| v.as_u64());
            (!name.is_empty()).then_some((d, name, rev))
        })
        .collect();
    let t = &t;
    let out: Vec<SyncReport> = futures_util::stream::iter(dirs)
        .map(|(dir, name, rev)| async move {
            let m = t.pack_manifest(&name).await.ok().flatten()?;
            let new_rev = m["rev"].as_u64();
            if new_rev.is_some() && new_rev == rev {
                return None;
            }
            apply_manifest(t, &dir, &m).await.ok().filter(|r| r.changed)
        })
        .buffer_unordered(4)
        .filter_map(|x| async move { x })
        .collect()
        .await;
    Ok(out)
}

// ---------- Personal pack publication (new relay, authenticated owner) ----------
#[derive(serde::Deserialize)]
pub struct StickerExpectedAccount { username:String, data_dir:String, server_url:String }
pub(crate) struct StickerScope { pub(crate) transport:std::sync::Arc<aqua_client_core::Transport>, pub(crate) root:PathBuf, directory:PathBuf, username:String, epoch:u64, lock_epoch:u64 }
impl StickerScope {
 pub(crate) fn acquire(s:&AppState,expected:&StickerExpectedAccount)->Result<Self,String>{
  let t=s.transport.as_ref().filter(|t|t.is_alive()).ok_or("not connected")?.clone();let username=s.username.clone().filter(|u|!u.is_empty()).ok_or("registered account required")?;
  if !s.registered||s.media_download_suspended||crate::applock::is_locked()||username!=expected.username||s.data_dir!=PathBuf::from(&expected.data_dir)||t.server_url().trim_end_matches('/')!=expected.server_url.trim_end_matches('/') {return Err("account unavailable or changed".into());}
  Ok(Self{transport:t,root:crate::accounts::shared_root(&s.data_dir).join("stickers"),directory:s.data_dir.clone(),username,epoch:s.media_download_epoch,lock_epoch:crate::applock::call_generation()})
 }
 pub(crate) fn validate(&self,s:&AppState)->Result<(),String>{if !s.registered||s.media_download_suspended||crate::applock::is_locked()||s.username.as_deref()!=Some(self.username.as_str())||s.data_dir!=self.directory||s.media_download_epoch!=self.epoch||crate::applock::call_generation()!=self.lock_epoch||!s.transport.as_ref().is_some_and(|t|t.is_alive()&&std::sync::Arc::ptr_eq(t,&self.transport)){return Err("account changed; reopen sticker manager".into());}Ok(())}
}
fn publication_error(e: aqua_client_core::TransportError) -> String {
    match e { aqua_client_core::TransportError::Server { status: 404, .. } => "Personal pack publication is not available on this relay. Update the relay or use local packs.".into(), aqua_client_core::TransportError::Server { body, .. } if !body.is_empty() => body, e => e.to_string() }
}
fn add_share_url(t: &aqua_client_core::Transport, mut m: serde_json::Value) -> Result<serde_json::Value, String> {
    let name=m["name"].as_str().ok_or("invalid publication manifest")?;
    let url=t.owned_pack_link(name).map_err(publication_error)?;
    m["share_url"]=serde_json::Value::String(url); Ok(m)
}
#[tauri::command]
pub async fn list_owned_sticker_packs(state: State<'_, StdMutex<AppState>>, account:StickerExpectedAccount) -> Result<Vec<serde_json::Value>, String> {
    let scope={let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);StickerScope::acquire(&s,&account)?};let rows=scope.transport.owned_packs().await.map_err(publication_error)?;{let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);scope.validate(&s)?;}rows.into_iter().map(|m|add_share_url(&scope.transport,m)).collect()
}
#[tauri::command]
pub async fn publish_owned_sticker_pack(state: State<'_, StdMutex<AppState>>, title: String, target: Option<String>, expected_rev: Option<u64>, account:StickerExpectedAccount) -> Result<serde_json::Value, String> {
    use base64::Engine;
    if target.is_some() != expected_rev.is_some() { return Err("publication revision required".into()); }
    let scope={let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);StickerScope::acquire(&s,&account)?};let root=&scope.root;let t=&scope.transport;
    if bad_title(&title) {return Err("bad pack name".into());}
    let dir=root.join(&title);if !dir.is_dir()||!media::path_is_within(&root,&dir)||is_telegram_pack(&dir){return Err("no such editable local pack".into());}
    let pack=media::scan(root.parent().ok_or("pack root unavailable")?).packs.into_iter().find(|p|p.title==title&&p.editable&&p.source.is_none()).ok_or("no such editable local pack")?;
    let cap=if pack.kind=="emoji" {200} else {120};if pack.items.is_empty()||pack.items.len()>cap {return Err("pack must contain 1–120 stickers or 1–200 emoji".into());}
    let mut files=Vec::with_capacity(pack.items.len());let mut total=0usize;
    for item in pack.items {
        let file=PathBuf::from(&item.path);
        if file.parent().and_then(|p|p.canonicalize().ok())!=dir.canonicalize().ok() || !media::path_is_within(&dir,&file) || !std::fs::symlink_metadata(&file).map_err(|e|e.to_string())?.file_type().is_file() {return Err("invalid local sticker file".into());}
        let ext=file.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(),"png"|"webp"|"gif") {return Err("Publication supports PNG, static WebP and GIF. TGS, WebM, JPEG and other files remain local.".into());}
        let size=std::fs::metadata(&file).map_err(|e|e.to_string())?.len();if size==0||size>2*1024*1024 {return Err("each file up to 2 MB".into());}
        let bytes=std::fs::read(&file).map_err(|e|e.to_string())?;total=total.checked_add(bytes.len()).ok_or("pack too large")?;if bytes.is_empty()||bytes.len()>2*1024*1024||total>16*1024*1024{return Err("pack up to 16 MB".into());}
        aqua_core::sticker_publication::preflight(&bytes,&ext).map_err(str::to_string)?;
        // Never send a local filename/path; only format, declared emoji and bytes.
        files.push(serde_json::json!({"format":ext,"data":base64::engine::general_purpose::STANDARD.encode(bytes),"emoji":item.emoji.unwrap_or_default()}));
    }
    let mut b=serde_json::json!({"title":title,"kind":if pack.kind=="emoji"{"custom_emoji"}else{"regular"},"files":files});if let Some(rev)=expected_rev{b["expected_rev"]=serde_json::json!(rev);}
    {let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);scope.validate(&s)?;}
    let m=t.publish_owned_pack(target.as_deref(),&b).await.map_err(publication_error)?;
    {let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);scope.validate(&s)?;}
    add_share_url(t,m)
}
#[tauri::command]
pub async fn unpublish_owned_sticker_pack(state: State<'_, StdMutex<AppState>>, name:String, expected_rev:u64, account:StickerExpectedAccount) -> Result<(),String>{let scope={let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);StickerScope::acquire(&s,&account)?};scope.transport.unpublish_owned_pack(&name,expected_rev).await.map_err(publication_error)?;let s=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);scope.validate(&s)}

// Atomic import of personal public packs. Unlike the legacy Telegram downloader,
// never choose an existing authored folder by title or commit a partial download.
fn public_import_destination(root:&Path,name:&str,title:&str,relay:&str)->Result<(PathBuf,bool),String>{
    if !aqua_client_core::Transport::valid_owned_pack_name(name){return Err("invalid public pack ID".into());}
    let mut found=Vec::new();for e in std::fs::read_dir(root).into_iter().flatten().flatten(){let d=e.path();if !e.file_type().map(|t|t.is_dir()).unwrap_or(false)||!media::path_is_within(root,&d){continue;}let m=read_pack_json(&d);if m.get("name").and_then(|v|v.as_str())==Some(name)&&m.get("public_relay").and_then(|v|v.as_str())==Some(relay){found.push(d);}}
    if found.len()>1{return Err("multiple installed copies; resolve them before updating".into());}if let Some(d)=found.pop(){return Ok((d,true));}
    let base=root.join(aqua_client_core::sanitize_pack_folder(title));let dest=if base.exists(){let label=aqua_client_core::sanitize_pack_folder(title).chars().take(32).collect::<String>();root.join(format!("{label} (public {})",&name[2..10]))}else{base};if dest.exists(){return Err("local pack folder already exists; no changes made".into());}Ok((dest,false))
}
#[derive(Clone)]
pub(crate) struct PublicImportFile{file:String,format:String,emoji:String}
pub(crate) fn public_manifest_files(m:&serde_json::Value,name:&str)->Result<(String,String,u64,Vec<PublicImportFile>),String>{
    if m["name"].as_str()!=Some(name)||m["local"].as_bool()!=Some(true){return Err("invalid public pack manifest".into());}let title=m["title"].as_str().filter(|s|!s.trim().is_empty()&&s.chars().count()<=64&&!s.chars().any(char::is_control)).ok_or("invalid pack title")?.to_string();let kind=m["type"].as_str().ok_or("invalid pack type")?;let cap=match kind{"regular"=>120,"custom_emoji"=>200,_=>return Err("invalid pack type".into())};let rev=m["rev"].as_u64().filter(|r|*r>0).ok_or("invalid pack revision")?;
    let list=m["files"].as_array().filter(|a|!a.is_empty()&&a.len()<=cap).ok_or("invalid pack file count")?;let mut seen=std::collections::HashSet::new();let mut files=Vec::new();for f in list{let file=f["file"].as_str().ok_or("invalid file name")?;let (stem,ext)=file.rsplit_once('.').ok_or("invalid file name")?;let(nonce,index)=stem.split_once('_').ok_or("invalid file name")?;if nonce.len()!=32||!nonce.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))||index.is_empty()||index.len()>3||!index.bytes().all(|b|b.is_ascii_digit())||!seen.insert(file){return Err("duplicate or invalid public file name".into());}
       let mime=match ext{"png"=>"image/png","webp"=>"image/webp","gif"=>"image/gif",_=>return Err("unsupported public file type".into())};if f["mime"].as_str()!=Some(mime){return Err("public file MIME mismatch".into());}let emoji=f["emoji"].as_str().filter(|v|v.chars().count()<=16&&!v.chars().any(char::is_control)).ok_or("invalid sticker emoji")?;files.push(PublicImportFile{file:file.into(),format:ext.into(),emoji:emoji.into()});}
    Ok((title,kind.into(),rev,files))
}
fn rename_into_reserved(stage:&Path,dest:&Path)->Result<(),String>{
    // Reserve exclusively; Unix/Android rename replaces only our empty directory.
    // If a platform cannot replace an empty directory, fail safely, never unlink
    // an existing authored directory to force an overwrite.
    std::fs::create_dir(dest).map_err(|e|e.to_string())?;
    match std::fs::rename(stage,dest){Ok(())=>Ok(()),Err(e)=>{let _=std::fs::remove_dir(dest);Err(e.to_string())}}
}
pub(crate) async fn install_owned_public_pack(state:&State<'_,StdMutex<AppState>>,scope:&StickerScope,name:&str,m:&serde_json::Value)->Result<aqua_client_core::ImportReport,String>{
    static IMPORT:std::sync::OnceLock<tokio::sync::Mutex<()>>=std::sync::OnceLock::new();let _guard=IMPORT.get_or_init(||tokio::sync::Mutex::new(())).lock().await;
    let(title,kind,rev,files)=public_manifest_files(m,name)?;let t=&scope.transport;let relay=t.server_url().trim_end_matches('/');let root=&scope.root;std::fs::create_dir_all(root).map_err(|e|e.to_string())?;
    let(dest,existing)=public_import_destination(root,name,&title,relay)?;
    if existing&&read_pack_json(&dest).get("rev").and_then(|v|v.as_u64()).is_some_and(|current|current>rev){return Err("public pack revision is older than the installed copy".into());}
    if existing&&read_pack_json(&dest).get("rev").and_then(|v|v.as_u64())==Some(rev){let mut total=0usize;let complete=files.iter().all(|f|{let path=dest.join(&f.file);if !std::fs::symlink_metadata(&path).map(|m|m.file_type().is_file()&&m.len()<=2*1024*1024).unwrap_or(false){return false;}let Ok(b)=std::fs::read(path)else{return false};total=total.saturating_add(b.len());total<=16*1024*1024&&aqua_core::sticker_publication::preflight(&b,&f.format).is_ok()});if complete{let account=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);scope.validate(&account)?;return Ok(aqua_client_core::ImportReport{pack_name:name.into(),pack_title:title,dir:dest.display().to_string(),imported:files.len(),renderable:files.len(),animated:0,video:0,total:files.len()});}}
    let parent=root.parent().ok_or("invalid sticker root")?;let stage=parent.join(format!(".public-import-{name}-{rev}"));std::fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let result=async{
        let mut total=0usize;let mut emojis=std::collections::BTreeMap::new();
        for f in &files{let bytes=t.owned_pack_file_bounded(name,&f.file).await.map_err(|e|e.to_string())?;total=total.checked_add(bytes.len()).ok_or("pack too large")?;if total>16*1024*1024{return Err("public pack exceeds 16 MB".into());}aqua_core::sticker_publication::preflight(&bytes,&f.format).map_err(str::to_string)?;std::fs::write(stage.join(&f.file),bytes).map_err(|e|e.to_string())?;emojis.insert(f.file.clone(),f.emoji.clone());}
        let meta=serde_json::json!({"name":name,"title":title,"type":kind,"rev":rev,"order":files.iter().map(|f|f.file.clone()).collect::<Vec<_>>(),"emojis":emojis,"public_relay":relay});write_pack_json(&stage,meta.as_object().ok_or("invalid metadata")?)?;
        // Scope and destination are rechecked after the entire download, while
        // holding the native account lock for the local atomic commit.
        let account=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);scope.validate(&account)?;let(current,was_existing)=public_import_destination(root,name,&title,relay)?;if current!=dest||was_existing!=existing{return Err("local pack changed; retry import".into());}
        if existing{let previous=read_pack_json(&dest).get("rev").and_then(|v|v.as_u64()).unwrap_or(0);if previous>rev{return Err("public pack revision is older than the installed copy".into());}let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();let backup=parent.join(format!(".public-pack-backup-{name}-{previous}-{stamp}"));if backup.exists(){return Err("previous imported pack backup exists; no changes made".into());}std::fs::rename(&dest,&backup).map_err(|e|e.to_string())?;if let Err(e)=rename_into_reserved(&stage,&dest){if !dest.exists(){let _=std::fs::rename(&backup,&dest);}return Err(e);} }else{rename_into_reserved(&stage,&dest)?;}
        drop(account);Ok(aqua_client_core::ImportReport{pack_name:name.into(),pack_title:title,dir:dest.display().to_string(),imported:files.len(),renderable:files.len(),animated:0,video:0,total:files.len()})
    }.await;
    if result.is_err()&&stage.is_dir(){let _=std::fs::remove_dir_all(stage);}result
}

#[cfg(test)]
mod public_import_tests {
 use super::*;
 #[test] fn authored_collision_never_overwritten(){let root=std::env::temp_dir().join(format!("aqua-public-import-{}",std::process::id()));let _=std::fs::create_dir(&root);let local=root.join("Fixture");std::fs::create_dir(&local).unwrap();std::fs::write(local.join("own.png"),b"original").unwrap();let name=format!("u_{}","a".repeat(32));let(dest,existing)=public_import_destination(&root,&name,"Fixture","https://relay.invalid").unwrap();assert!(!existing&&dest!=local);assert_eq!(std::fs::read(local.join("own.png")).unwrap(),b"original");std::fs::remove_dir_all(root).unwrap();}
 #[test] fn manifest_rejects_duplicate_and_traversal(){let name=format!("u_{}","a".repeat(32));let file=format!("{}_0.png","b".repeat(32));let mut m=serde_json::json!({"name":name,"title":"Fixture","type":"regular","rev":1,"local":true,"files":[{"file":file,"mime":"image/png","emoji":"🙂"}]});assert!(public_manifest_files(&m,&name).is_ok());let f=m["files"][0].clone();m["files"].as_array_mut().unwrap().push(f);assert!(public_manifest_files(&m,&name).is_err());m["files"]=serde_json::json!([{"file":"../private.png","mime":"image/png","emoji":"🙂"}]);assert!(public_manifest_files(&m,&name).is_err());}
}

// ---------- Pack preview (tap a sticker in a chat) -------------------------------

/// What tapping a sticker shows: its whole pack.
#[derive(Debug, Serialize)]
pub struct PackPreview {
    /// The reference that came with the sticker (`tg:<name>` / `own:<folder>`).
    #[serde(rename = "ref")]
    pub pack_ref: String,
    pub title: String,
    /// "sticker" | "emoji"
    pub kind: String,
    /// Already in my library (then `local` has the items).
    pub installed: bool,
    pub local: Option<media::StickerPack>,
    /// A Telegram pack not added yet: the relay's manifest
    /// (`{name, title, type, files: [{file, emoji, mime}]}`).
    pub server: Option<serde_json::Value>,
}

#[tauri::command]
pub async fn pack_preview(state: State<'_, StdMutex<AppState>>, pack_ref: String) -> Result<PackPreview, String> {
    let (data_dir, transport) = {
        let s = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (s.data_dir.clone(), s.transport.clone())
    };
    let (kind_ref, name) = pack_ref.split_once(':').ok_or("bad pack reference")?;
    let (kind_ref, name) = (kind_ref.to_string(), name.to_string());
    let name = name.as_str();
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return Err("bad pack reference".into());
    }
    let lib = media::scan(&data_dir);
    let local = lib.packs.into_iter().find(|p| match kind_ref.as_str() {
        "tg" => p.source.as_deref() == Some(name),
        _ => p.items.first().and_then(|i| Path::new(&i.path).parent().and_then(|d| d.file_name()).map(|f| f == name)).unwrap_or(false),
    });
    if let Some(p) = local {
        return Ok(PackPreview { pack_ref, title: p.title.clone(), kind: p.kind.clone(), installed: true, local: Some(p), server: None });
    }
    if kind_ref == "tg" {
        let t = transport.ok_or("not connected")?;
        let m = match t.pack_manifest(name).await.map_err(|e| e.to_string())? {
            Some(m) => m,
            // The relay hasn't fetched it yet: ask it to (its own bot token).
            None => t.import_pack(name).await.map_err(|e| match e {
                aqua_client_core::TransportError::Server { body, .. } if !body.is_empty() => body,
                e => e.to_string(),
            })?,
        };
        let title = m["title"].as_str().unwrap_or(name).to_string();
        let kind = if m["type"].as_str() == Some("custom_emoji") { "emoji" } else { "sticker" }.to_string();
        return Ok(PackPreview { pack_ref, title, kind, installed: false, local: None, server: Some(m) });
    }
    Ok(PackPreview { pack_ref, title: name.to_string(), kind: "sticker".into(), installed: false, local: None, server: None })
}
