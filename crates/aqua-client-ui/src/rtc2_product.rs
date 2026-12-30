//! Optional scoped audio-only RTC2 controller. No user-facing generic
//! signal or executable IPC. Native E2EE remains the only signaling path.
use serde_json::{json,Value};
use tauri::{AppHandle,Manager,Emitter};
use std::sync::Mutex;
#[cfg(any(target_os="linux",target_os="android"))]
mod controller{
use super::*;
use crate::{rtc2::{Conversation,Frame,Event,now},rtc_scope::CallScope,state::AppState,multidev::base_user};
use std::{io::{BufRead,BufReader,Write},process::{Child,Command,Stdio},sync::mpsc::{sync_channel,SyncSender,Receiver,TryRecvError},time::{Duration,Instant},path::PathBuf};
use tauri::path::BaseDirectory;
#[cfg(target_os="linux")]
struct Broker{child:Option<Child>,tx:SyncSender<Value>,rx:Receiver<Value>}
#[cfg(target_os="linux")]
impl Broker{
 fn launch(app:&AppHandle)->Result<Self,String>{
    let (script,node,chrome)=runtime(app).ok_or("RTC2 runtime unavailable")?;
    let mut c=Command::new(node).arg(script).arg(chrome)
      .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
      .env_remove("NODE_OPTIONS").env_remove("NODE_PATH")
      // Host browser and Node must not inherit bundled AppImage GTK/GStreamer
      // libraries/plugins: keep host audio routing and ABI intact.
      .env_remove("LD_LIBRARY_PATH").env_remove("LD_PRELOAD").env_remove("GTK_PATH")
      .env_remove("GIO_EXTRA_MODULES").env_remove("GST_PLUGIN_PATH").env_remove("GST_PLUGIN_SYSTEM_PATH")
      .env_remove("GSETTINGS_SCHEMA_DIR").env_remove("GI_TYPELIB_PATH")
      .env_remove("APPDIR").env_remove("APPIMAGE").spawn().map_err(|e|e.to_string())?;
    let mut stdin=c.stdin.take().ok_or("stdin unavailable")?;
    let stdout=c.stdout.take().ok_or("stdout unavailable")?;
    let (tx,write_rx)=sync_channel::<Value>(32);
    std::thread::spawn(move||{while let Ok(v)=write_rx.recv(){if writeln!(stdin,"{}",v).is_err()||stdin.flush().is_err(){break}}});
    let (read_tx,rx)=sync_channel::<Value>(64);
    std::thread::spawn(move||{for line in BufReader::new(stdout).lines(){let Ok(line)=line else{break};if line.len()>70_000{break}
      let Ok(v)=serde_json::from_str(&line) else{break};if read_tx.try_send(v).is_err(){break}}});
    Ok(Self{child:Some(c),tx,rx})
 }
 fn send(&self,v:Value)->Result<(),String>{self.tx.try_send(v).map_err(|_|"broker not responding".into())}
}
#[cfg(target_os="linux")]
impl Drop for Broker{
 fn drop(&mut self){
    let _=self.send(json!({"op":"end"}));
    if let Some(mut c)=self.child.take(){std::thread::spawn(move||{
      let e=Instant::now()+Duration::from_secs(3);
      while Instant::now()<e{if c.try_wait().ok().flatten().is_some(){return}std::thread::sleep(Duration::from_millis(50))}
      let _=c.kill();let _=c.wait();
    });}
 }
}
struct Active{peer:String,addr:String,scope:CallScope,call:Conversation,phase:&'static str,broker:Option<Broker>,offer:Option<Value>,pending:Vec<Value>,since:Instant,connected:Option<Instant>,incoming:bool,muted:bool,actual:bool,ice_result:Option<Receiver<Result<Value,String>>>}
static ACTIVE:Mutex<Option<Active>>=Mutex::new(None);
#[cfg(target_os="linux")]
fn system_executable(candidates:&[&str])->Option<PathBuf>{
 use std::os::unix::fs::MetadataExt;
 for path in candidates {
  let Ok(p)=std::fs::canonicalize(path) else{continue};
  let Ok(m)=std::fs::metadata(&p) else{continue};
  if !m.is_file()||m.uid()!=0||m.mode()&0o022!=0||m.mode()&0o111==0{continue}
  if !p.ancestors().skip(1).all(|d|std::fs::metadata(d).is_ok_and(|m|m.is_dir()&&m.uid()==0&&m.mode()&0o022==0)){continue}
  return Some(p)
 }
 None
}
#[cfg(target_os="linux")]
fn runtime(app:&AppHandle)->Option<(PathBuf,PathBuf,PathBuf)>{
 if std::env::var("AQUA_RTC2_EXPERIMENTAL").as_deref()!=Ok("1"){return None}
 let script=app.path().resolve("rtc2/broker.cjs",BaseDirectory::Resource).ok()?;
 if !script.is_file()||!script.parent()?.join("voice.html").is_file()||!script.parent()?.join("playwright-core/package.json").is_file(){return None}
 let node=system_executable(&["/usr/bin/node","/usr/bin/nodejs","/usr/local/bin/node"])?;
 let chrome=system_executable(&["/usr/bin/chromium","/usr/bin/chromium-browser","/usr/lib64/chromium-browser/chromium-browser","/usr/lib/chromium/chromium","/opt/google/chrome/chrome"])?;
 Some((script,node,chrome))
}
fn begin_ice(s:&AppState,a:&mut Active)->Result<(),String>{
 let (transport,permit)=a.scope.ice_request(s)?;
 let (tx,rx)=sync_channel(1);a.ice_result=Some(rx);a.phase="ice-config";
 tauri::async_runtime::spawn(async move{
  let result=transport.rtc2_ice(&permit).await.and_then(|v|crate::rtc2_ice::normalize(transport.server_url(),v));
  if permit.valid(){let _=tx.try_send(result);}
 });
 Ok(())
}
#[cfg(target_os="linux")]
pub(super) fn available(app:&AppHandle)->bool{runtime(app).is_some()}
#[cfg(target_os="android")]
static RENDERER_SEEN:Mutex<Option<Instant>>=Mutex::new(None);
#[cfg(target_os="android")]
pub(super) fn available(_app:&AppHandle)->bool{
    option_env!("AQUA_RTC2_ANDROID_EXPERIMENTAL")==Some("1") &&
        RENDERER_SEEN.lock().ok().and_then(|x|*x).is_some_and(|t|t.elapsed()<Duration::from_secs(3))
}
#[cfg(target_os="android")]
struct Broker{token:String,commands:Mutex<Vec<Value>>,events:SyncSender<Value>,rx:Receiver<Value>}
#[cfg(target_os="android")]
impl Broker{
 fn launch(app:&AppHandle)->Result<Self,String>{
    if !available(app){return Err("RTC2 renderer unavailable".into())}
    use rand::{RngCore,rngs::OsRng};
    let mut bytes=[0_u8;32];OsRng.fill_bytes(&mut bytes);
    let (events,rx)=sync_channel(64);
    events.try_send(json!({"event":"ready"})).map_err(|_|"renderer queue")?;
    Ok(Self{token:hex::encode(bytes),commands:Mutex::new(vec![]),events,rx})
 }
 fn send(&self,v:Value)->Result<(),String>{
    let mut q=self.commands.lock().map_err(|_|"renderer queue lock")?;
    if q.len()>=32{return Err("renderer queue full".into())}
    q.push(v);Ok(())
 }
}
#[cfg(target_os="android")]
pub(super) fn exchange(window:&tauri::WebviewWindow,token:Option<String>,events:Vec<Value>,capable:bool)->Result<Value,String>{
    if window.label()!="main"||option_env!("AQUA_RTC2_ANDROID_EXPERIMENTAL")!=Some("1"){return Err("RTC2 disabled".into())}
    if events.len()>32{return Err("too many events".into())}
    let app=window.app_handle();
    *RENDERER_SEEN.lock().map_err(|_|"renderer lock")?=capable.then(Instant::now);
    let st=app.state::<Mutex<AppState>>();
    let s=st.lock().map_err(|_|"state lock")?;
    let g=ACTIVE.lock().map_err(|_|"call lock")?;
    let Some(a)=g.as_ref() else{return Ok(json!({"token":null,"commands":[]}))};
    if !capable||a.scope.validate(&s).is_err(){return Ok(json!({"token":null,"commands":[]}))}
    let Some(b)=a.broker.as_ref() else{return Ok(json!({"token":null,"commands":[]}))};
    if token.as_deref()==Some(&b.token){
       if !events.is_empty() && a.phase!="media" {return Err("ICE configuration not active".into())}
       for e in events{
          if e.to_string().len()>70_000{return Err("oversized event".into())}
          let o=e.as_object().ok_or("bad event")?;
          let valid=match e["event"].as_str(){
             Some("signal")=>o.len()==2&&crate::rtc_scope::validate_signal(&e["signal"].to_string()).is_ok()&&matches!(e["signal"]["type"].as_str(),Some("offer"|"answer"|"ice")),
             Some("state")=>o.len()==2&&matches!(e["state"].as_str(),Some("connected"|"failed"|"closed")),
             Some("ended")=>o.len()==1,
             _=>false
          };
          if !valid{return Err("bad event content".into())}
          b.events.try_send(e).map_err(|_|"event queue full")?;
       }
    }else if token.is_some()||!events.is_empty(){return Ok(json!({"token":null,"commands":[]}))}
    let mut q=b.commands.lock().map_err(|_|"renderer queue lock")?;
    Ok(json!({"token":b.token,"commands":std::mem::take(&mut *q)}))
}

#[cfg(target_os="android")]
static CHOICE:Mutex<Option<crate::rtc_choice::Ticket<aqua_client_core::Transport>>>=Mutex::new(None);
#[cfg(target_os="android")]
fn choice_binding(s:&AppState)->Result<crate::rtc_choice::Binding<aqua_client_core::Transport>,String>{
 use crate::rtc_choice::{Identity,Binding};
 let t=s.transport.as_ref().filter(|t|t.is_alive()).ok_or("not connected")?;
 let username=s.username.clone().filter(|v|!v.is_empty()).ok_or("account unavailable")?;
 let relay=s.server_url.clone().filter(|v|!v.is_empty()).ok_or("relay unavailable")?;
 let uid=t.uid().to_string();
 if !s.registered||s.media_download_suspended||crate::applock::is_locked()||uid.is_empty(){return Err("account unavailable".into())}
 // The displayed account's server and live transport must agree; never
 // authorize a choice while a different relay is being attached.
 if relay.trim_end_matches('/')!=t.server_url().trim_end_matches('/'){return Err("relay changed".into())}
 Ok(Binding{identity:Identity{username,directory:s.data_dir.clone(),relay,uid,account_epoch:s.media_download_epoch,lock_epoch:crate::applock::call_generation()},transport:std::sync::Arc::downgrade(t)})
}
#[cfg(target_os="android")]
pub(super) fn choose(app:&AppHandle,peer:&str,expected:&Value)->Result<Value,String>{
 use rand::{RngCore,rngs::OsRng};
 let st=app.state::<Mutex<AppState>>();let s=st.lock().map_err(|_|"state lock")?;
 let bind=choice_binding(&s)?;let i=&bind.identity;
 // These are already part of InitInfo. Do not return private paths or relay
 // details in the ticket; compare the renderer's currently presented account.
 if expected!=&json!([i.username,i.directory.display().to_string(),i.relay,i.uid]){return Err("account changed".into())}
 if s.prefs.blocked.contains(peer){return Err("blocked peer".into())}
 let known=known_peers(&s)?.contains(peer);
 let enabled=option_env!("AQUA_RTC2_ANDROID_EXPERIMENTAL")==Some("1");
 let mut bytes=[0u8;32];OsRng.fill_bytes(&mut bytes);let token=hex::encode(bytes);
 *CHOICE.lock().map_err(|_|"choice lock")?=Some(crate::rtc_choice::Ticket::new(token.clone(),peer.into(),bind));
 Ok(json!({"token":token,"known":known,"enabled":enabled,"available":enabled&&available(app)}))
}
#[cfg(target_os="android")]
fn consume_choice(s:&AppState,peer:&str,token:Option<&str>)->Result<(),String>{
 let bind=choice_binding(s)?;
 let mut slot=CHOICE.lock().map_err(|_|"choice lock")?;
 if !crate::rtc_choice::Ticket::consume(&mut slot,token.ok_or("choice required")?,peer,&bind){return Err("account or call choice changed".into())}
 Ok(())
}
#[cfg(target_os="android")]
pub(super) fn legacy_choice(app:&AppHandle,peer:&str,token:&str)->Result<bool,String>{
 let st=app.state::<Mutex<AppState>>();let s=st.lock().map_err(|_|"state lock")?;
 consume_choice(&s,peer,Some(token))?;
 if s.prefs.blocked.contains(peer)||known_peers(&s)?.contains(peer){return Err("legacy audio unavailable".into())}
 Ok(true)
}
#[cfg(target_os="android")]
fn known_peers(s:&AppState)->Result<std::collections::BTreeSet<String>,String>{
 let path=s.data_dir.join("rtc2-known-peers.json");
 match std::fs::read(path){
   Ok(bytes)=>serde_json::from_slice(&bytes).map_err(|_|"invalid capability record".into()),
   Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(Default::default()),
   Err(e)=>Err(e.to_string())
 }
}
#[cfg(target_os="android")]
fn remember(s:&AppState,peer:&str)->Result<(),String>{
 let mut peers=known_peers(s)?;
 if peers.insert(peer.to_string()){
   let bytes=serde_json::to_vec(&peers).map_err(|e|e.to_string())?;
   crate::fsx::write_atomic(&s.data_dir.join("rtc2-known-peers.json"),&bytes).map_err(|e|e.to_string())?;
 }
 Ok(())
}
#[cfg(target_os="android")]
pub(super) fn known(app:&AppHandle,peer:&str)->Result<bool,String>{
 let st=app.state::<Mutex<AppState>>();let s=st.lock().map_err(|_|"state lock")?;
 if !s.registered||crate::applock::is_locked(){return Err("account unavailable".into())}
 Ok(known_peers(&s)?.contains(peer))
}
fn emit(app:&AppHandle,a:&Active,state:&str,reason:Option<&str>){
 let elapsed=a.connected.map(|i|i.elapsed().as_secs()).unwrap_or(0);
 let _=app.emit("aqua://rtc2_state",json!({"peer":a.peer,"state":state,"incoming":a.incoming,"duration":elapsed,"reason":reason,"muted":a.muted}));
}
fn terminal(app:&AppHandle,s:&mut AppState,a:&mut Active,reason:&str,send:bool){
 // Record exactly once in the current native account under AppState lock,
 // before invalidation. Never send an asynchronous unscoped UI note_call.
 if a.actual&&a.scope.validate(s).is_ok(){
    let duration=a.connected.map(|i|i.elapsed().as_secs()).unwrap_or(0);
    let status=if a.connected.is_some(){"completed"}else if reason.contains("reject"){"rejected"}else if reason.contains("failed")||reason.contains("unavailable"){"failed"}else{"missed"};
    crate::commands::note_call_locked(s,&a.peer,if a.incoming{"in"}else{"out"},status,duration,false);
    a.actual=false;
    let _=app.emit("aqua://chats_updated",());
 }
 if send {
   let t=if a.phase=="ringing"{"reject"}else{"hangup"};
   if let Ok(f)=a.call.outgoing(json!({"type":t}),now()){if a.scope.send_terminal(s,&f).is_err(){a.scope.cancel();}}else{a.scope.cancel();}
   // Terminal send is best effort and scoped; do not revoke its permit
   // immediately, otherwise writer could discard it before transmission.
 }else{a.scope.cancel();}
 a.call.cancel();a.broker.take();emit(app,a,"ended",Some(reason));
}
pub(super) fn stop(app:&AppHandle){
 if let Ok(mut g)=ACTIVE.lock(){if let Some(mut a)=g.take(){a.scope.cancel();a.call.cancel();a.broker.take();emit(app,&a,"ended",Some("app-exit"));}}
}
pub(super) fn receive(app:&AppHandle,addr:&str,body:&str)->bool{
 if !serde_json::from_str::<Value>(body).ok().is_some_and(|v|v["type"]=="rtc2"){return false}
 if !available(app){return true}
 let st=app.state::<Mutex<AppState>>();
 let Ok(mut s)=st.lock() else{return true};
 let peer=base_user(addr);
 if s.prefs.blocked.contains(peer){return true}
 let Ok(f)=Frame::parse(body,now()) else{return true};
 let Ok(mut g)=ACTIVE.lock() else{return true};
 if f.is_probe(){
   if g.is_some(){return true}
   let Ok(scope)=CallScope::acquire(&s,peer,addr) else{return true};
   let Ok((call,reply))=Conversation::respond(&f,now()) else{return true};
   if scope.send_rtc2(&mut s,&reply).is_ok(){
      *g=Some(Active{peer:peer.into(),addr:addr.into(),scope,call,phase:"await-offer",broker:None,offer:None,pending:vec![],since:Instant::now(),connected:None,incoming:true,muted:false,actual:false,ice_result:None});}
 }else if let Some(a)=g.as_mut(){
   if a.addr!=addr||a.scope.validate(&s).is_err(){return true}
   match a.call.receive(&f,now()){
      Ok(Event::Ready)=>{
        #[cfg(target_os="android")]
        if remember(&s,&a.peer).is_err(){terminal(app,&mut s,a,"capability-store-failed",false);*g=None;return true}
        match Broker::launch(app){Ok(b)=>{a.broker=Some(b);a.phase="broker-start"},Err(_)=>{terminal(app,&mut s,a,"runtime-unavailable",false);*g=None}}}
      Ok(Event::Ring)=>{
        #[cfg(target_os="android")]
        if remember(&s,&a.peer).is_err(){terminal(app,&mut s,a,"capability-store-failed",false);*g=None;return true}
        a.offer=f.signal();a.actual=true;a.phase="ringing";a.since=Instant::now();emit(app,a,"ringing",None);}
      Ok(Event::Ice|Event::Answer)=>{
        if let Some(sig)=f.signal(){
          if a.phase=="media"{if let Some(b)=&a.broker{if b.send(json!({"op":"remote","signal":sig})).is_err(){terminal(app,&mut s,a,"broker-failed",false);*g=None;}}}
          else if a.pending.len()<64{a.pending.push(sig)}
        }
      }
      Ok(Event::End)=>{let reason=if f.signal().is_some_and(|s|s["type"]=="reject"){"remote-reject"}else{"remote-hangup"};terminal(app,&mut s,a,reason,false);*g=None;}
      Err(_)=>{}
   }
 }
 true
}
pub(super) fn action(app:&AppHandle,op:&str,peer:Option<String>,value:Option<bool>,expected_account:Option<String>,expected_scope:Option<String>)->Result<Value,String>{
 if !available(app){return Err("RTC2 runtime unavailable".into())}
 let st=app.state::<Mutex<AppState>>();
 let mut s=st.lock().map_err(|_|"state lock")?;
 let mut g=ACTIVE.lock().map_err(|_|"call lock")?;
 if op=="start"{
   #[cfg(target_os="android")] if expected_account.as_ref()!=s.username.as_ref()||expected_account.is_none(){return Err("account changed".into())}
   #[cfg(target_os="linux")]let _=(expected_account,expected_scope.clone());
   if g.is_some(){return Err("call already active".into())}
   let peer=peer.ok_or("peer required")?;
   #[cfg(target_os="android")]consume_choice(&s,&peer,expected_scope.as_deref())?;
   if s.prefs.blocked.contains(&peer){return Err("blocked peer".into())}
   // Deliberately primary existing E2EE session only; no cross-device
   // replacement or new session on behalf of the broker.
   let scope=CallScope::acquire(&s,&peer,&peer)?;
   let (call,probe)=Conversation::start(now());scope.send_rtc2(&mut s,&probe)?;
   let a=Active{addr:peer.clone(),peer,scope,call,phase:"probing",broker:None,offer:None,pending:vec![],since:Instant::now(),connected:None,incoming:false,muted:false,actual:false,ice_result:None};
   emit(app,&a,"negotiating",None);*g=Some(a);return Ok(json!(true))
 }
 let a=g.as_mut().ok_or("no active call")?;
 a.scope.validate(&s)?;
 if peer.as_deref().is_some_and(|p|p!=a.peer){return Err("wrong peer".into())}
 match op{
  "accept" if a.phase=="ringing"=>{let broker=Broker::launch(app)?;a.call.accept(now()).map_err(str::to_string)?;a.broker=Some(broker);a.phase="broker-start";emit(app,a,"connecting",None);}
  "decline" if a.phase=="ringing"=>{terminal(app,&mut s,a,"rejected-local",true);*g=None;}
  "hangup"=>{terminal(app,&mut s,a,"local-hangup",true);*g=None;}
  "mute"=>{let v=value.ok_or("mute value required")?;a.broker.as_ref().ok_or("broker inactive")?.send(json!({"op":"mute","value":v}))?;a.muted=v;emit(app,a,if a.connected.is_some(){"connected"}else{"connecting"},None)}
  _=>return Err("bad operation or phase".into())
 }
 Ok(json!(true))
}
pub(super) fn tick(app:&AppHandle){
 let st=app.state::<Mutex<AppState>>();
 let Ok(mut s)=st.lock() else{return};
 let Ok(mut g)=ACTIVE.lock() else{return};
 let Some(a)=g.as_mut() else{return};
 if !available(app)||a.scope.validate(&s).is_err()||!a.call.live_at(now()){
   terminal(app,&mut s,a,"session-expired",false);*g=None;return;
 }
 if (a.phase=="probing"||a.phase=="await-offer")&&a.since.elapsed()>Duration::from_secs(18){
   terminal(app,&mut s,a,"peer-unsupported-or-offline",false);*g=None;return;
 }
 if a.connected.is_none()&&a.since.elapsed()>Duration::from_secs(45){
   terminal(app,&mut s,a,"no-answer",true);*g=None;return;
 }
 let mut failed=false;
 if a.phase=="ice-config"{
  let result=a.ice_result.as_ref().map(|rx|rx.try_recv());
  match result{
   Some(Ok(Ok(ice)))=>{
    a.ice_result.take();
    if a.scope.validate(&s).is_err(){failed=true}else if let Some(b)=a.broker.as_ref(){
     let cmd=if a.incoming{json!({"op":"accept","signal":a.offer.take(),"ice":ice})}else{json!({"op":"outgoing","ice":ice})};
     if b.send(cmd).is_err(){failed=true}else{for sig in a.pending.drain(..){if b.send(json!({"op":"remote","signal":sig})).is_err(){failed=true;break}}}
     if !failed{a.phase="media";emit(app,a,"connecting",None)}
    }else{failed=true}
   },
   Some(Err(TryRecvError::Empty))=>{},
   _=>failed=true
  }
  if failed{terminal(app,&mut s,a,"ice-unavailable",true);*g=None;return}
 }
 let mut received=Vec::new();
 if let Some(b)=a.broker.as_ref(){for _ in 0..32{match b.rx.try_recv(){Ok(v)=>received.push(v),Err(TryRecvError::Empty)=>break,Err(TryRecvError::Disconnected)=>{failed=true;break}}}}
 for v in received{
    match v["event"].as_str(){
      Some("ready") if a.phase=="broker-start"=>{
        if begin_ice(&s,a).is_err(){failed=true;break}
      },
      Some("signal")=>{match a.call.outgoing(v["signal"].clone(),now()){Ok(f)=>{if a.scope.send_rtc2(&mut s,&f).is_err(){failed=true;break}if v["signal"]["type"]=="offer"{a.actual=true}},Err(_)=>{failed=true;break}}},
      Some("state") if v["state"]=="connected"=>{if a.connected.is_none(){a.connected=Some(Instant::now());emit(app,a,"connected",None)}},
      Some("state") if v["state"]=="failed"||v["state"]=="closed"=>{failed=true;break},
      Some("ended")=>{failed=true;break},
      _=>{}
    }
 }
 if failed{terminal(app,&mut s,a,"broker-failed",true);*g=None}
}
}
#[tauri::command]
pub fn rtc2_available(app:AppHandle)->bool{
 #[cfg(any(target_os="linux",target_os="android"))]{controller::available(&app)}
 #[cfg(not(any(target_os="linux",target_os="android")))]{let _=app;false}
}
#[tauri::command]
pub fn rtc2_action(app:AppHandle,op:String,peer:Option<String>,value:Option<bool>,expected_account:Option<String>,expected_scope:Option<String>)->Result<Value,String>{
 #[cfg(any(target_os="linux",target_os="android"))]{controller::action(&app,&op,peer,value,expected_account,expected_scope)}
 #[cfg(not(any(target_os="linux",target_os="android")))]{let _=(app,op,peer,value,expected_account,expected_scope);Err("unsupported platform".into())}
}
pub fn receive(app:&AppHandle,addr:&str,body:&str)->bool{
 #[cfg(any(target_os="linux",target_os="android"))]{controller::receive(app,addr,body)}
 #[cfg(not(any(target_os="linux",target_os="android")))]{let _=(app,addr,body);false}
}
pub fn start(app:AppHandle){
 #[cfg(any(target_os="linux",target_os="android"))]
 {#[cfg(target_os="linux")] if !controller::available(&app){return}
 #[cfg(target_os="android")] if !rtc2_android_enabled(){return}
 tauri::async_runtime::spawn(async move{let mut i=tokio::time::interval(std::time::Duration::from_millis(100)); loop{i.tick().await;controller::tick(&app);}});}
 #[cfg(not(any(target_os="linux",target_os="android")))]let _=app;
}
pub fn stop(app:&AppHandle){
 #[cfg(any(target_os="linux",target_os="android"))]controller::stop(app);
 #[cfg(not(any(target_os="linux",target_os="android")))]let _=app;
}

#[tauri::command]
pub fn rtc2_android_exchange(window:tauri::WebviewWindow,token:Option<String>,events:Vec<Value>,capable:bool)->Result<Value,String>{
 #[cfg(target_os="android")]{controller::exchange(&window,token,events,capable)}
 #[cfg(not(target_os="android"))]{let _=(window,token,events,capable);Err("unsupported platform".into())}
}
#[tauri::command]
pub fn rtc2_peer_known(app:AppHandle,peer:String)->Result<bool,String>{
 #[cfg(target_os="android")]{controller::known(&app,&peer)}
 #[cfg(not(target_os="android"))]{let _=(app,peer);Ok(false)}
}
#[tauri::command]
pub fn rtc2_android_enabled()->bool{
 cfg!(target_os="android") && option_env!("AQUA_RTC2_ANDROID_EXPERIMENTAL")==Some("1")
}

#[tauri::command]
pub fn rtc2_android_choice(app:AppHandle,peer:String,expected:Value)->Result<Value,String>{
 #[cfg(target_os="android")]{controller::choose(&app,&peer,&expected)}
 #[cfg(not(target_os="android"))]{let _=(app,peer,expected);Err("unsupported platform".into())}
}
#[tauri::command]
pub fn rtc2_android_legacy_choice(app:AppHandle,peer:String,token:String)->Result<bool,String>{
 #[cfg(target_os="android")]{controller::legacy_choice(&app,&peer,&token)}
 #[cfg(not(target_os="android"))]{let _=(app,peer,token);Err("unsupported platform".into())}
}
