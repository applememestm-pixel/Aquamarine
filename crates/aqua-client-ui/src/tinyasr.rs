//! Optional external GPL TinyASR provider, MIT/Apache Aqua adapter only.
//! Android uses signed companion IPC; Linux uses a standalone process installed
//! by the OS administrator, never an executable pulled from a user/chat path.
use tauri::{Emitter, Manager, State, WebviewWindow};
use std::sync::Mutex;
use crate::state::AppState;
#[cfg(target_os="linux")]
mod linux {
    use super::*;
    use std::{io::{BufRead,BufReader,Write},os::unix::fs::MetadataExt,path::{Path,PathBuf},process::{Child,Command,Stdio},sync::Arc};
    const BIN:&str="/usr/lib/cezeos-tinyasr/cezeos-tinyasr-provider";
    const MODELS:&str="/usr/share/cezeos-tinyasr/models";
    const FILES:[(&str,u64);4]=[("en-ru-uk.tzf",38257705),("silero_vad.onnx",2204103),("tinylid.bin",4443098),("tinypar.tpar",809036)];
    struct Active {id:String,owner:PathBuf,child:Arc<Mutex<Child>>}
    static ACTIVE:Mutex<Option<Active>>=Mutex::new(None);
    fn trusted(path:&Path,len:Option<u64>)->bool {std::fs::symlink_metadata(path).is_ok_and(|m|m.is_file()&&m.uid()==0&&m.mode()&0o022==0&&len.is_none_or(|n|n==m.len()))}
    pub fn ready()->bool {trusted(Path::new(BIN),None)&&FILES.iter().all(|(f,n)|trusted(&Path::new(MODELS).join(f),Some(*n)))}
    fn lock<T>(m:&Mutex<T>)->std::sync::MutexGuard<'_,T>{m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)}
    fn stop(child:&Arc<Mutex<Child>>){let _=lock(child).kill();}
    pub fn cancel(id:&str,owner:&Path) {if let Some(a)=lock(&ACTIVE).as_ref().filter(|a|a.id==id&&a.owner==owner){stop(&a.child)}}
    struct Cleanup {id:String,child:Arc<Mutex<Child>>}
    impl Drop for Cleanup{fn drop(&mut self){stop(&self.child);let _=lock(&self.child).wait();let mut a=lock(&ACTIVE);if a.as_ref().is_some_and(|a|a.id==self.id){*a=None;}}}
    pub fn run(window:WebviewWindow,id:String,pcm:Vec<u8>,language:String,owner:PathBuf)->Result<(),String>{
        if !ready(){return Err("Install the separate TinyASR local speech provider".into())}
        let mut a=lock(&ACTIVE);if a.is_some(){return Err("TinyASR busy".into())}
        let mut child=Command::new(BIN).args([MODELS,&language,"2","stream"]).env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e|e.to_string())?;
        let mut stdin=child.stdin.take().ok_or("No provider input")?;let stdout=child.stdout.take().ok_or("No provider output")?;
        let child=Arc::new(Mutex::new(child));*a=Some(Active{id:id.clone(),owner:owner.clone(),child:child.clone()});drop(a);
        let _cleanup=Cleanup{id:id.clone(),child:child.clone()};
        let writer=std::thread::spawn(move||{let _=stdin.write_all(&pcm);});
        let own=||window.try_state::<Mutex<AppState>>().is_some_and(|s|lock(&s).data_dir==owner);
        let mut saw_final=false;let mut result=Ok(());
        for line in BufReader::new(stdout).lines(){
            if !own(){result=Err("Account changed".into());break}
            let line=match line{Ok(s)=>s,Err(e)=>{result=Err(e.to_string());break}};if line.len()>1024*1024{result=Err("Oversized TinyASR event".into());break}
            let e:serde_json::Value=match serde_json::from_str(&line){Ok(v)=>v,Err(_)=>{result=Err("Malformed TinyASR response".into());break}};
            let t=e.get("type").and_then(|v|v.as_str()).unwrap_or("");
            if !matches!(t,"ready"|"partial"|"commit"|"replace"|"refining"|"second_pass"|"final"|"error"){continue}
            let text=e.get("text").and_then(|v|v.as_str()).unwrap_or("");if text.len()>256*1024{result=Err("Oversized transcript".into());break}
            let payload=serde_json::json!({"id":id,"event":{"type":t,"text":text,"language":e.get("language"),"elapsed_ms":e.get("elapsed_ms"),"incomplete":e.get("incomplete").and_then(|v|v.as_bool()).unwrap_or(false)}});
            if window.emit_to(window.label(),"aqua://tinyasr-event",payload).is_err(){result=Err("Transcript view closed".into());break}
            if t=="final"{saw_final=true;break} if t=="error"{result=Err(text.to_owned());break}
        }
        if !saw_final||result.is_err(){stop(&child)}let _=writer.join();if !saw_final&&result.is_ok(){result=Err("TinyASR ended without a final transcript".into())}result
    }
}
#[tauri::command] pub fn tinyasr_status()->bool{
    #[cfg(target_os="linux")] {linux::ready()}
    #[cfg(not(target_os="linux"))] {false}
}
#[tauri::command] pub fn tinyasr_cancel(state:State<'_,Mutex<AppState>>,id:String){
    #[cfg(target_os="linux")] {let owner=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.clone();linux::cancel(&id,&owner)}
    #[cfg(not(target_os="linux"))] let _=(state,id);
}
#[tauri::command] pub async fn tinyasr_transcribe(window:WebviewWindow,state:State<'_,Mutex<AppState>>,id:String,pcm:Vec<u8>,language:String)->Result<(),String>{
    if !matches!(language.as_str(),"auto"|"ru"|"en"|"uk")||id.is_empty()||id.len()>80||!id.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'-'||c==b'_'||c==b'.')||pcm.len()<2||pcm.len()%2!=0||pcm.len()>19_200_000{return Err("Invalid TinyASR request".into())}
    #[cfg(target_os="linux")] {let owner=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).data_dir.clone();tokio::task::spawn_blocking(move||linux::run(window,id,pcm,language,owner)).await.map_err(|e|e.to_string())?}
    #[cfg(not(target_os="linux"))] {let _=(window,state,id,pcm,language);Err("TinyASR provider unavailable on this platform".into())}
}
