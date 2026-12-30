//! Linux desktop launcher icon updates. Only known Aquamarine desktop IDs whose
//! Exec resolves to this executable (or the enclosing AppImage) may be edited.
use std::{fs, io::Write, path::{Path, PathBuf}, sync::atomic::{AtomicU64, Ordering}};
const IDS: &[&str] = &["aquamarine.desktop", "Aquamarine.desktop", "app.aquamarine.desktop.desktop", "app.aquamarine.desktop"];
const ORIGINAL: &str = "X-Aquamarine-OriginalIcon=";
static NEXT: AtomicU64 = AtomicU64::new(0);

fn read_regular(path: &Path) -> Result<String, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > 64 * 1024 { return Err("not a regular desktop entry".into()); }
    fs::read_to_string(path).map_err(|e| e.to_string())
}
fn child_dir(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let p = parent.join(name);
    match fs::symlink_metadata(&p) {
        Ok(m) if m.is_dir() => (),
        Ok(_) => return Err("launcher directory is not a real directory".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => fs::create_dir(&p).map_err(|e|e.to_string())?,
        Err(e) => return Err(e.to_string()),
    }
    Ok(p)
}
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("invalid launcher path")?;
    let old_mode = match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Some(m.permissions()),
        Ok(_) => return Err("refusing non-regular launcher target".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    let mut next = None;
    for _ in 0..16 {
        let temp = parent.join(format!(".aqua-icon-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        match fs::OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(f) => { next = Some((temp, f)); break; }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    let (tmp, mut f) = next.ok_or("cannot create launcher temp file")?;
    let result = (|| -> std::io::Result<()> {
        f.write_all(bytes)?;
        if let Some(mode) = old_mode { f.set_permissions(mode)?; }
        f.sync_all()?; drop(f); fs::rename(&tmp, path)?; Ok(())
    })();
    if result.is_err() { let _ = fs::remove_file(&tmp); }
    result.map_err(|e| e.to_string())
}
fn command_token(s: &str) -> Option<String> {
    let mut out = String::new(); let mut quoted = false; let mut escape = false;
    for c in s.trim_start().chars() {
        if escape { out.push(c); escape = false; continue; }
        if c == '\\' { escape = true; continue; }
        if c == '"' { quoted = !quoted; continue; }
        if c.is_whitespace() && !quoted { break; }
        if matches!(c, '\n'|'\r'|'\0'|'%') { return None; }
        out.push(c);
    }
    if out.is_empty() || quoted || escape { None } else { Some(out) }
}
fn matches_exe(exec: &str, allowed: &[PathBuf], path_dirs: &[PathBuf]) -> bool {
    let Some(token) = command_token(exec) else { return false; };
    let p = Path::new(&token);
    let resolved = if p.is_absolute() { fs::canonicalize(p).ok() }
        else if p.components().count() == 1 { path_dirs.iter().filter(|d| d.is_absolute()).find_map(|d| fs::canonicalize(d.join(p)).ok()) }
        else { None };
    resolved.is_some_and(|p| allowed.iter().any(|a| *a == p))
}
fn text(line: &str) -> &str { line.trim_end_matches(['\r','\n']) }
fn entry_bounds(lines: &[&str]) -> Option<(usize,usize)> {
    let start = lines.iter().position(|l| text(l) == "[Desktop Entry]")?+1;
    let end = lines[start..].iter().position(|l| text(l).starts_with('[')).map_or(lines.len(), |n| start+n);
    Some((start,end))
}
fn read_field<'a>(lines: &'a [&'a str], prefix: &str) -> Option<(usize,&'a str)> {
    let (start,end) = entry_bounds(lines)?;
    let mut values = lines[start..end].iter().enumerate().filter_map(|(i,l)| text(l).strip_prefix(prefix).map(|v|(start+i,v)));
    let first=values.next()?; if values.next().is_some() { None } else { Some(first) }
}
fn get_entry(raw: &str, allowed: &[PathBuf], path_dirs: &[PathBuf]) -> bool {
    let lines=raw.split_inclusive('\n').collect::<Vec<_>>();
    let Some((_,name))=read_field(&lines,"Name=") else{return false;};
    let Some((_,typ))=read_field(&lines,"Type=") else{return false;};
    let Some((_,exec))=read_field(&lines,"Exec=") else{return false;};
    typ=="Application" && (name=="Aquamarine" || name.starts_with("Aquamarine QA")) && matches_exe(exec,allowed,path_dirs)
}
fn changed_icon(raw: &str, new: Option<&str>, managed_prefix: &str) -> Result<Option<String>,String> {
    let lines=raw.split_inclusive('\n').collect::<Vec<_>>();
    let (start,end)=entry_bounds(&lines).ok_or("missing Desktop Entry")?;
    let icons=lines[start..end].iter().filter(|l|text(l).starts_with("Icon=")).count();
    let markers=lines[start..end].iter().filter(|l|text(l).starts_with(ORIGINAL)).count();
    if icons!=1 || markers>1 { return Err("ambiguous launcher Icon metadata".into()); }
    let (i,current)=read_field(&lines,"Icon=").ok_or("missing Icon")?;
    let prior=read_field(&lines,ORIGINAL);
    // Only restore values saved by us, and only when the active value is one
    // of our managed paths. A user who edited Icon manually retains control.
    if new.is_none() && (prior.is_none() || !current.starts_with(managed_prefix)) { return Ok(None); }
    if let Some(n)=new { if n==current && prior.is_some() { return Ok(None); } }
    let original=prior.filter(|_|current.starts_with(managed_prefix)).map(|(_,v)|v).unwrap_or(current);
    let value=new.unwrap_or(original);
    let mut out=String::with_capacity(raw.len()+256);
    let newline=if lines[i].ends_with("\r\n") {"\r\n"} else {"\n"};
    for (idx,line) in lines.iter().enumerate() {
        if idx==i {
            out.push_str("Icon="); out.push_str(value);
            if line.ends_with('\n') || new.is_some() { out.push_str(newline); }
            if new.is_some() { out.push_str(ORIGINAL); out.push_str(original); out.push_str(newline); }
        } else if prior.is_some_and(|(p,_)| p==idx) { continue; }
        else { out.push_str(line); }
    }
    if out==raw { Ok(None) } else { Ok(Some(out)) }
}
/// `png` and its content hash are validated by the native caller. Returns the
/// number of actual matching launcher entries, not merely a successful write.
pub fn apply(data_home: &Path, data_dirs: &[PathBuf], allowed: &[PathBuf], paths: &[PathBuf], png: Option<(&[u8],&str)>) -> Result<usize,String> {
    if !data_home.is_absolute() || allowed.is_empty() { return Err("no trusted launcher identity".into()); }
    fs::create_dir_all(data_home).map_err(|e| e.to_string())?;
    let data_home=fs::canonicalize(data_home).map_err(|e|e.to_string())?;
    let apps=child_dir(&data_home,"applications")?;
    let icons=child_dir(&child_dir(&data_home,"icons")?,"aquamarine-app-icons")?;
    let icon_dir=icons.to_str().ok_or("non-UTF8 icon directory")?;
    if icon_dir.contains(['\n','\r','\\']) { return Err("invalid icon directory".into()); }
    let prefix=format!("{icon_dir}/");
    let mut entries=Vec::new();
    for id in IDS {
        let dest=apps.join(id);
        let existing=fs::symlink_metadata(&dest);
        let source=if existing.is_ok() { Some(dest.clone()) }
            else if existing.as_ref().err().is_some_and(|e|e.kind()==std::io::ErrorKind::NotFound) {
                data_dirs.iter().filter(|d|d.is_absolute()).map(|d|d.join("applications").join(id)).find(|p| fs::symlink_metadata(p).is_ok())
            } else {None};
        if let Some(p)=source {
            if let Ok(raw)=read_regular(&p) { if get_entry(&raw,allowed,paths) { entries.push((dest,raw)); } }
        }
    }
    if entries.is_empty() { return Ok(0); }
    let new=if let Some((bytes,hash))=png {
        if hash.len()!=64 || !hash.bytes().all(|c|c.is_ascii_hexdigit()) {return Err("invalid icon identity".into());}
        let path=icons.join(format!("{hash}.png"));
        if fs::symlink_metadata(&path).is_ok() && !fs::symlink_metadata(&path).map_err(|e|e.to_string())?.is_file() {return Err("non-regular icon path".into());}
        if fs::read(&path).ok().as_deref()!=Some(bytes) {atomic_write(&path,bytes)?;}
        Some(path.to_str().ok_or("non-UTF8 icon path")?.to_string())
    } else {None};
    let count=entries.len();
    for (dest,raw) in entries { if let Some(out)=changed_icon(&raw,new.as_deref(),&prefix)? {atomic_write(&dest,out.as_bytes())?;} }
    Ok(count)
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn isolated_xdg_restore_and_skip_unrelated() {
        let root=std::env::temp_dir().join(format!("aqua-icon-test-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir_all(root.join("data/applications")).unwrap(); fs::create_dir_all(root.join("system/applications")).unwrap();
        let exe=root.join("Aquamarine AppImage"); fs::write(&exe,b"fixture").unwrap(); let exe=fs::canonicalize(exe).unwrap();
        let raw=format!("[Desktop Entry]\nType=Application\nName=Aquamarine\nExec=\"{}\" %u\nIcon=old-icon\nTerminal=false\n[Desktop Action Other]\nIcon=unrelated-action\nExec=do-not-touch\n",exe.display());
        let file=root.join("data/applications/aquamarine.desktop"); fs::write(&file,&raw).unwrap();
        let bad=root.join("data/applications/Aquamarine.desktop"); fs::write(&bad,"[Desktop Entry]\nType=Application\nName=Aquamarine\nExec=/bin/sh\nIcon=keep\n").unwrap();
        let symlink=root.join("data/applications/app.aquamarine.desktop"); std::os::unix::fs::symlink(&file,&symlink).unwrap();
        fs::write(root.join("system/applications/app.aquamarine.desktop.desktop"),&raw).unwrap();
        let sys=vec![root.join("system")];let allowed=vec![exe];let data=root.join("data");
        let hash1="a".repeat(64);let hash2="b".repeat(64);
        assert_eq!(apply(&data,&sys,&allowed,&[],Some((b"first",&hash1))).unwrap(),2);
        let first=fs::read_to_string(&file).unwrap();assert!(first.contains(&format!("{hash1}.png")));assert!(first.contains("X-Aquamarine-OriginalIcon=old-icon"));assert!(first.contains("Icon=unrelated-action"));
        assert_eq!(apply(&data,&sys,&allowed,&[],Some((b"second",&hash2))).unwrap(),2);
        let second=fs::read_to_string(&file).unwrap();assert!(second.contains(&format!("{hash2}.png")));assert!(!second.contains(&hash1));
        assert_eq!(apply(&data,&sys,&allowed,&[],None).unwrap(),2);assert_eq!(fs::read_to_string(&file).unwrap(),raw);assert!(fs::read_to_string(&bad).unwrap().contains("Icon=keep"));assert!(fs::symlink_metadata(&symlink).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(root.join("system/applications/app.aquamarine.desktop.desktop")).unwrap(),raw);
        let edited=first.replace(&format!("{}/icons/aquamarine-app-icons/{hash1}.png",data.display()),"manually-edited");fs::write(&file,&edited).unwrap();assert_eq!(apply(&data,&sys,&allowed,&[],None).unwrap(),2);assert_eq!(fs::read_to_string(&file).unwrap(),edited);
        let _=fs::remove_dir_all(root);
    }
}
