import { get } from "svelte/store";
import { info } from "./stores";
import { OWNER, registerAccountFlush } from "./accountStorage";
import { localPathOf } from "./media";
import { loadPosition, savePosition, forgetPositions } from "./mediaPositionStore";
export function forgetChatMediaPositions(chat:string){
 const scope=mediaAccountScope();if(!scope||!chat)return;
 forgetPositions(localStorage,scope,key=>{
  try{let p=JSON.parse(key);if(p[0]==="article")p=JSON.parse(p[1]);return p[0]==="message"&&p[1]===chat;}catch{return false}
 });
}
export type ResumeKey = string | false | undefined;
export function mediaAccountScope(): string {
  const i=get(info);
  if (!i?.registered || !i.username || !i.server_url) return "";
  let owner="";try{owner=localStorage.getItem(OWNER)??""}catch{}
  if (!owner && !i.data_dir) return "";
  const base=JSON.stringify([owner,i.data_dir??"",i.server_url,i.username]);
  let uid=i.uid??"";
  try {
    const cached=JSON.parse(localStorage.getItem("aqua.media.scope.v1")??"null");
    if(uid){if(cached?.base!==base||cached?.uid!==uid)localStorage.setItem("aqua.media.scope.v1",JSON.stringify({base,uid}));}
    else if(cached?.base===base&&typeof cached?.uid==="string")uid=cached.uid;
  }catch{}
  return JSON.stringify([base,uid]);
}
export const articleMediaPositionKey=(prefix:string|false|undefined,cid:string):string|false=>prefix&&cid?JSON.stringify(["article",prefix,cid]):false;
export const messagePositionKey=(chat:string,id:string):string=>JSON.stringify(["message",chat,id]);
export function mediaPositionKey(src:string,key:ResumeKey):string {
  if (key===false) return "";
  if (key) return key;
  if (/^nd:(server|own):[^?&#]{1,512}$/.test(src)) return src;
  const path=localPathOf(src);
  return path && path.length<=2048 ? JSON.stringify(["file",path]) : "";
}
interface Options { allowWrite?:()=>boolean; }
interface Session { flush:()=>void; restore:()=>void; forget:()=>void; destroy:()=>void }
const active=new Set<{media:HTMLMediaElement,flush:()=>void}>();
export function pauseAllSeekableMedia() {for (const x of [...active]) {x.flush();x.media.pause();}}
/** Bind to one exact source generation. Metadata preload never overwrites a
 * watched position; completed media restarts from zero. Active seek/playing
 * saves periodically, immediately on pause/seeked, and before account snapshot. */
export function attachMediaPosition(media:HTMLMediaElement,key:string,scope:string,opts:Options={}):Session {
  let restored=false,restoring=false,touched=false,last=0,dead=false;
  const permitted=()=>!dead&&!!scope&&!!key&&scope===mediaAccountScope()&&(opts.allowWrite?.()??true);
  function restore(){
    if(restored||!permitted()||!Number.isFinite(media.duration)||media.duration<=0||media.readyState<1)return;
    restored=true;
    const t=loadPosition(localStorage,scope,key,media.duration);
    if(t>0&&Math.abs(media.currentTime-t)>.05){
      restoring=true;try{media.currentTime=t}catch{restoring=false}
    }
  }
  function save(force=false,ended=false){
    if(!permitted()||restoring||(!touched&&!ended)||!Number.isFinite(media.duration)||media.duration<=0)return;
    if(!force&&Date.now()-last<2000)return;
    last=Date.now();savePosition(localStorage,scope,key,media.currentTime,media.duration,ended);
  }
  const onTime=()=>{restore();if(!media.paused&&!restoring)touched=true;save()};
  const onPlay=()=>{restore();touched=true;};
  const onSeek=()=>{if(restoring){restoring=false;return}restore();if(!restoring&&restored){touched=true;save(true)}};
  const onPause=()=>save(true),onEnd=()=>{if(touched)save(true,true)};
  const events:[string,EventListener][]=[["loadedmetadata",restore],["durationchange",restore],["progress",restore],["play",onPlay],["timeupdate",onTime],["seeked",onSeek],["pause",onPause],["ended",onEnd]];
  for(const [n,fn] of events)media.addEventListener(n,fn);
  const flush=()=>save(true); const row={media,flush};active.add(row);
  const unreg=registerAccountFlush(flush);
  window.addEventListener("pagehide",flush);
  restore();
  const forget=()=>{if(scope&&key&&scope===mediaAccountScope())savePosition(localStorage,scope,key,0,1,true)};
  return {flush,restore,forget,destroy(){if(dead)return;flush();media.pause();dead=true;active.delete(row);unreg();window.removeEventListener("pagehide",flush);for(const [n,fn] of events)media.removeEventListener(n,fn)}};
}
