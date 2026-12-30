/** Local-only protocol to separately installed TinyASR. No audio leaves device. */
import { IS_ANDROID, IS_DESKTOP } from "./platform";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
export const TINYASR_REV = "39021c5/api10/beam4/commits-v1";
export type SpeechLanguage = "auto"|"ru"|"en"|"uk";
export type SpeechProgress = { text:string; stage:"partial"|"refining"|"incomplete" };
type Event = {type:string;text:string;language?:string;elapsed_ms?:number;incomplete?:boolean};
type Ack = {kind:"ack";rid:string;ok:boolean;ready?:boolean;accepted?:boolean;error?:string};
type Bridge = {postMessage:(msg:string)=>void;onmessage:((message:{data:string})=>void)|null};
type JobEvent = {id:string;event:Event};
let bridge:Bridge|undefined;
let sequence=0;
const pending = new Map<string,(a:Ack)=>void>();
const handlers=new Map<string,(e:Event)=>void>();
function getBridge(){
 const b=(window as unknown as {AquaTinyAsr?:Bridge}).AquaTinyAsr;
 if(b&&bridge!==b){bridge=b;b.onmessage=(m)=>{try{const r=JSON.parse(m.data);if(r.kind==="ack"&&typeof r.rid==="string")pending.get(r.rid)?.(r);else if(r.kind==="event"&&typeof r.id==="string")handlers.get(r.id)?.(r.event)}catch{/* malformed reply */}}}
 return b;
}
function ask(message:Record<string,unknown>,ms=12000):Promise<Ack>{
 const b=getBridge();if(!b)return Promise.reject(new Error("Local speech companion unavailable"));const rid=`r${++sequence}`;
 return new Promise((resolve,reject)=>{const t=setTimeout(()=>{pending.delete(rid);reject(new Error("TinyASR timed out"))},ms);pending.set(rid,a=>{clearTimeout(t);pending.delete(rid);a.ok?resolve(a):reject(new Error(a.error||"TinyASR request rejected"))});try{b.postMessage(JSON.stringify({...message,rid}))}catch(e){clearTimeout(t);pending.delete(rid);reject(e)}})
}
export async function tinyStatus():Promise<boolean>{try{if(IS_ANDROID)return !!(await ask({op:"status"})).ready;if(IS_DESKTOP)return await invoke<boolean>("tinyasr_status");return false}catch{return false}}
const delay=(ms:number)=>new Promise<void>(r=>setTimeout(r,ms));
function b64(bytes:Uint8Array){let s="";for(let i=0;i<bytes.length;i+=8192)s+=String.fromCharCode(...bytes.subarray(i,i+8192));return btoa(s)}
export async function tinyRecognize(pcm:Uint8Array,language:SpeechLanguage,onProgress?:(p:SpeechProgress)=>void,signal?:AbortSignal):Promise<string>{
 if(pcm.length<2||pcm.length%2||pcm.length>19200000)throw new Error("Invalid or too long 16 kHz PCM (limit ten minutes)");
 if(signal?.aborted)throw new Error("cancelled");
 const id=crypto.randomUUID();let resultResolve!:(v:string)=>void,resultReject!:(e:Error)=>void;
 const result=new Promise<string>((r,j)=>{resultResolve=r;resultReject=j});void result.catch(()=>{});
 let done=false,committed="",unlisten:(()=>void)|undefined;
 const handle=(e:Event)=>{if(done||signal?.aborted||!e||typeof e.text!=="string")return;
   // Only cumulative committed/replaced words count as stable. A partial is
   // an uncommitted hypothesis and must never become a saved transcript.
   if(e.type==="commit"||e.type==="replace")committed=e.text.trim();
   if(e.type==="final"){
     done=true;
     if(e.incomplete===true||(!e.text.trim()&&committed)){
       if(!onProgress){resultReject(new Error("TinyASR incomplete transcript"));return;}
       onProgress({text:committed,stage:"incomplete"});resultResolve(committed);
     }else resultResolve(e.text);
   }else if(e.type==="error"){done=true;resultReject(new Error(e.text))}else if(["partial","commit","replace","second_pass","refining"].includes(e.type))onProgress?.({text:e.text,stage:e.type==="refining"||e.type==="second_pass"?"refining":"partial"});};
 const cancel=()=>{if(done)return;done=true;resultReject(new Error("cancelled"));if(IS_ANDROID)void ask({op:"cancel",id}).catch(()=>{});else void invoke("tinyasr_cancel",{id}).catch(()=>{});};
 signal?.addEventListener("abort",cancel,{once:true});const timeout=setTimeout(cancel,300000);
 try{
   if(IS_ANDROID){handlers.set(id,handle);await ask({op:"start",id,language,bytes:pcm.length});
     for(let at=0;at<pcm.length;at+=32768){let accepted=false;const chunk=b64(pcm.subarray(at,at+32768));while(!accepted){if(done||signal?.aborted)return await result;accepted=!!(await ask({op:"chunk",id,pcm:chunk})).accepted;if(!accepted)await delay(20)}}
     let accepted=false;while(!accepted){if(done||signal?.aborted)return await result;accepted=!!(await ask({op:"finish",id})).accepted;if(!accepted)await delay(20)}
   }else if(IS_DESKTOP){unlisten=await listen<JobEvent>("aqua://tinyasr-event",m=>{if(m.payload.id===id)handle(m.payload.event)});void invoke("tinyasr_transcribe",{id,pcm:Array.from(pcm),language}).catch(e=>{if(!done){done=true;resultReject(new Error(String(e)))}})}
   else throw new Error("TinyASR provider unavailable on this device");
   return await result;
 }catch(e){if(!done)cancel();throw e}finally{clearTimeout(timeout);signal?.removeEventListener("abort",cancel);handlers.delete(id);unlisten?.()}
}
