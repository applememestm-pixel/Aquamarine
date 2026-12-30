import { writable, get } from "svelte/store";
import {invoke} from "@tauri-apps/api/core";
import {listen} from "@tauri-apps/api/event";
import {allowed} from "./privacy";
import {showToast} from "./components/Toast.svelte";
import {callState} from "./components/CallModal.svelte";
import {info} from "./stores";
import type {InitInfo} from "./types";
import {groupCall} from "./groupCall";
import {startAndroidRtc2} from "./rtc2Android";
import {tr} from "./i18n";
export type RTC2State={peer:string;state:"negotiating"|"ringing"|"connecting"|"connected"|"ended";incoming:boolean;duration:number;reason?:string;muted:boolean};
export const rtc2Call=writable<RTC2State|null>(null);
let latest:RTC2State|null=null;
type Owner={key:string;revision:number;expected:(string|null|undefined)[];username:string};
type Choice={peer:string;owner:Owner;token:string;known:boolean;available:boolean;legacy:()=>void};
type NativeChoice={token:string;known:boolean;enabled:boolean;available:boolean};
export const rtc2Choice=writable<Choice|null>(null);
function accountFields(i:InitInfo|null){return [i?.username,i?.data_dir,i?.server_url,i?.uid]}
let revision=0,lastKey="",requestSerial=0;
info.subscribe(i=>{const key=JSON.stringify([accountFields(i),!!i?.connected]);if(key!==lastKey){lastKey=key;revision++;requestSerial++;rtc2Choice.set(null)}});
function currentOwner():Owner|null{
 const i=get(info);if(!i?.connected||!i.username||!i.data_dir||!i.server_url||!i.uid)return null;
 return {key:lastKey,revision,expected:accountFields(i),username:i.username};
}
function stillOwner(owner:Owner){return owner.key===lastKey&&owner.revision===revision&&!!get(info)?.connected}
async function useLegacy(c:Choice){
 if(!stillOwner(c.owner)||latest||legacyBusy()||c.known)return;
 const ok=await invoke<boolean>("rtc2_android_legacy_choice",{peer:c.peer,token:c.token}).catch(()=>false);
 if(ok&&stillOwner(c.owner)&&!latest&&!legacyBusy())c.legacy();
}
export async function requestAndroidAudioMode(peer:string,legacy:()=>void){
 if(latest||legacyBusy())return;
 const owner=currentOwner();if(!owner)return;
 const request=++requestSerial;rtc2Choice.set(null);
 const c=await invoke<NativeChoice>("rtc2_android_choice",{peer,expected:owner.expected}).catch(()=>null);
 if(!c||request!==requestSerial||!stillOwner(owner)||latest||legacyBusy())return;
 const choice={peer,owner,token:c.token,known:c.known,available:c.available,legacy};
 if(!c.enabled&&!c.known){await useLegacy(choice);return}
 rtc2Choice.set(choice);
}
export async function chooseRtc2Audio(mode:"rtc2"|"legacy"|"cancel"){
 const c=get(rtc2Choice);requestSerial++;rtc2Choice.set(null);
 if(!c||mode==="cancel"||!stillOwner(c.owner)||latest||legacyBusy())return;
 if(mode==="rtc2"){if(c.available)await startRtc2Call(c.peer,false,c.owner,c.token);return}
 await useLegacy(c);
}
const legacyBusy=()=>!["idle","ended"].includes(get(callState).kind)||!!get(groupCall);
export async function startRtc2Call(peer:string,video:boolean,owner?:Owner,expectedScope?:string){
  if(latest||legacyBusy())return;
  if(video||!await invoke<boolean>("rtc2_available").catch(()=>false)){showToast(tr("Calls are unavailable in this web engine (WebRTC is missing). Use Aquamarine on a supported device."),6000);return}
  if(owner&&!stillOwner(owner))return;
  try{await invoke("rtc2_action",{op:"start",peer,expectedAccount:owner?.username??null,expectedScope:expectedScope??null})}catch(e){showToast(String(e))}
}
export async function rtc2Action(op:string,value?:boolean){
  if(!latest)return;
  if(op==="accept"&&legacyBusy()){op="decline"}
  try{await invoke("rtc2_action",{op,peer:latest.peer,value:value??null})}catch(e){showToast(String(e))}
}
export async function watchRtc2(){
  const unlisten=await listen<RTC2State>("aqua://rtc2_state",async({payload:s})=>{
    if(s.state==="ringing"&&(!allowed("calls",s.peer)||legacyBusy())){
      await invoke("rtc2_action",{op:"decline",peer:s.peer}).catch(()=>{});
      return;
    }
    if(s.state==="ended"){
      // Native RTC2 history is recorded under the account-scoped lock.
      // The local Calls-tab index is deliberately not updated asynchronously.
      if(s.reason==="peer-unsupported-or-offline")showToast(tr("The other device is offline or has not confirmed RTC2 support. No call downgrade was attempted."),6000);
      else if(s.reason==="runtime-unavailable"||s.reason==="broker-failed"||s.reason==="ice-unavailable")showToast(tr("The Linux audio companion could not start or connect."),6000);
      latest=null;rtc2Call.set(null);return;
    }
    rtc2Choice.set(null);latest=s;rtc2Call.set(s)
  });
  const stop=startAndroidRtc2(legacyBusy,notify=>{
    const a=callState.subscribe(notify),b=groupCall.subscribe(notify);return ()=>{a();b()};
  });return ()=>{stop();unlisten()};
}
