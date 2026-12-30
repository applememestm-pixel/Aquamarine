/** A message reference is not an invitation or an access token. No message
 * content, peer names, public IDs, keys, or relay URL ever enter the link.
 * Use group post identities shared by protocol; older/local message IDs are
 * account-specific, deliberately not falsely presented as cross-user links. */
import { get } from "svelte/store";
import { tick } from "svelte";
import { activeId, activeMessages, activeTab, chats, info, search, selectChat } from "./stores";
import { locked } from "./lock";
import { chatLocks } from "./chatLocks";
import { noShare } from "./noShare";
import { requestIds } from "./privacy";
import { isBlocked } from "./ghost";
import { api } from "./tauri";
import { profileRelayKey, PROFILE_ORIGIN, validProfileUid } from "./profileLink";
import { profileAccountKey } from "./profileOpen";
import { roomsOf } from "./groupRules";
import { hasPerm, rolesOn } from "./roles";
import type { ChatMessage, ChatSummary, Group } from "./types";
import { tr } from "./i18n";
import { showToast } from "./components/Toast.svelte";

export const MESSAGE_PATH = "/message.html";
export interface MessageReference { relay: string; chat: string; anchor: string; account?: string }
export interface MessageJump { chatId: string; messageId: string; roomId?: string; owner: string; valid: () => boolean; done: (success: boolean) => void }
const hex = (s: string | null): s is string => !!s && /^[a-f0-9]{64}$/.test(s);
async function digest(domain: string, parts: string[]): Promise<string | null> {
  try { return Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(domain + "\0" + JSON.stringify(parts)))), b => b.toString(16).padStart(2,"0")).join(""); }
  catch { return null; }
}
export function looksLikeMessageLink(text: string): boolean {
  try { const u=new URL(text.trim()); return (u.hostname === new URL(PROFILE_ORIGIN).hostname && u.pathname === MESSAGE_PATH) || (u.protocol === "aqua:" && u.hostname === "message"); } catch { return false; }
}
export function parseMessageLink(text: string): MessageReference | null {
  if (typeof text!=="string" || text.length>512 || /[\x00-\x20\x7f]/.test(text)) return null;
  try {
    const u=new URL(text); if(u.username||u.password||u.port)return null;
    const web=u.origin===PROFILE_ORIGIN && u.pathname===MESSAGE_PATH && !u.search;
    const native=u.protocol==="aqua:" && u.hostname==="message" && (u.pathname===""||u.pathname==="/") && !u.hash;
    if(!web&&!native)return null;
    const q=web?new URLSearchParams(u.hash.slice(1)):u.searchParams;
    const v=q.get("v"),relay=q.get("r"),chat=q.get("c"),anchor=q.get("m"),account=q.get("a");
    if(v!=="1"||!hex(relay)||!hex(chat)||!hex(anchor)||(account!==null&&!hex(account))||[...q].length!==(account?5:4)||["v","r","c","m","a"].some(k=>q.getAll(k).length>1))return null;
    return {relay,chat,anchor,...(account?{account}:{})};
  }catch{return null;}
}
export function canonicalMessageLink(ref:MessageReference): string {
  const u=new URL(MESSAGE_PATH,PROFILE_ORIGIN);u.hash=new URLSearchParams({v:"1",r:ref.relay,c:ref.chat,m:ref.anchor,...(ref.account?{a:ref.account}:{})}).toString();return u.href;
}
const notShareable = new Set(["system","date_separator"]);
export function messageLinkable(m: ChatMessage): boolean {
  return !!m.id && !m.meta?.deleted && !notShareable.has(m.kind.type) && !(m.kind.type==="file" && (!!m.kind.content.view_seconds || ["once","once-seen"].includes((m.kind.content.category??"").toLowerCase()))) && !(m.kind.type==="text" && m.kind.content.text.startsWith("[cmt:v1]"));
}
const groupPost = (m:ChatMessage) => !!m.meta?.post_id && /^p-[a-f0-9]{1,48}$/i.test(m.meta.post_id);
const chatHash=(relay:string,id:string,account:string)=>digest("aqua-msg-chat-v1",[relay,id,account]);
const accountHash=(relay:string,uid:string)=>digest("aqua-msg-account-v1",[relay,uid]);
const anchorHash=(r:MessageReference,m:ChatMessage)=>digest("aqua-msg-anchor-v1",[r.chat,r.account?m.id:m.meta?.post_id??"",r.account?"":m.from]);
function groupAllowed(group: Group | undefined, username: string): group is Group {
  return !!group && group.members.some(x => x.username===username) && !(group.banned??[]).includes(username) && !group.settings.protected_content && !group.settings.ttl;
}
function allowedRoom(group: Group, username: string, m: ChatMessage): string | null | undefined {
  const all=roomsOf(group), text=all.filter(r=>r.kind==="text");
  if (!all.length) return m.meta?.room ? null : undefined;
  // Never map a denied/unknown room onto an accessible fallback.
  const room=m.meta?.room?text.find(r=>r.id===m.meta!.room):text[0];
  return room && (!rolesOn(group)||hasPerm(group,username,"view_room",room))?room.id:null;
}
let epoch=0,oldOwner=profileAccountKey();
info.subscribe(()=>{const key=profileAccountKey();if(key!==oldOwner){oldOwner=key;epoch++;}});
locked.subscribe(v=>{if(v)epoch++;});
function guard(){const owner=profileAccountKey(),start=epoch;return {owner,valid:()=>profileAccountKey()===owner&&epoch===start&&!get(locked)&&!!get(info)?.registered};}
function restricted(id:string):boolean{return !!get(chatLocks)[id]||get(noShare).has(id)||(!id.startsWith("grp_")&&!id.startsWith("__")&&(get(requestIds).has(id)||isBlocked(id)));}
const validChat=(c:ChatSummary)=>c.live&&(!c.id.startsWith("__")||c.id==="__saved__");
export async function createMessageLink(chat: ChatSummary, row: ChatMessage, group?: Group): Promise<string|null> {
  const g=guard(),i=get(info); if(!g.valid()||!i?.server_url||!i.username||!validChat(chat)||restricted(chat.id)||!messageLinkable(row))return null;
  try {
    if(chat.id.startsWith("grp_")){if(!groupAllowed(group,i.username)||allowedRoom(group,i.username,row)===null)return null;const fresh=(await api.listGroups()).find(x=>x.id===chat.id);if(!groupAllowed(fresh,i.username)||allowedRoom(fresh,i.username,row)===null)return null;}
    else if(await api.getChatTtl(chat.id)!==0)return null;
    if(!g.valid()||restricted(chat.id)||get(activeId)!==chat.id)return null;
    const relay=await profileRelayKey(i.server_url); if(!relay)return null;
    // New group messages share a post id across members; no account-derived scope.
    const shared=chat.id.startsWith("grp_")&&groupPost(row);
    const account=shared?"":validProfileUid(i.uid??"")?await accountHash(relay,i.uid!):null;
    if(account===null)return null;
    const c=await chatHash(relay,chat.id,account); if(!c)return null;
    const ref:MessageReference={relay,chat:c,anchor:"",...(account?{account}:{})};
    const anchor=await anchorHash(ref,row);if(!anchor||!g.valid()||restricted(chat.id)||get(activeId)!==chat.id||!get(activeMessages).some(m=>m.id===row.id&&messageLinkable(m)))return null;
    return canonicalMessageLink({...ref,anchor});
  }catch{return null;}
}
const unavailable=()=>{showToast(tr("This message is unavailable to the current account."));return false;};
let request=0;
export async function openMessageLink(ref:MessageReference):Promise<boolean>{
  const task=++request,g=guard(),i=get(info);const valid=()=>g.valid()&&request===task;
  if(!valid()||!i?.username||!i.server_url)return unavailable();
  try {
    const relay=await profileRelayKey(i.server_url);if(!valid()||relay!==ref.relay)return unavailable();
    if(ref.account&&(!validProfileUid(i.uid??"")||await accountHash(relay,i.uid!)!==ref.account))return unavailable();
    // Match only existing local conversations, not arbitrary directory/relay requests.
    const all=get(chats).filter(c=>validChat(c)&&!restricted(c.id)&&(ref.account||c.id.startsWith("grp_")));
    let match:ChatSummary|null=null;
    for(let n=0;n<all.length&&valid();n+=128){
      const chunk=all.slice(n,n+128), hashes=await Promise.all(chunk.map(c=>chatHash(relay,c.id,ref.account??"")));
      const candidates=chunk.filter((_,k)=>hashes[k]===ref.chat); if(candidates.length){if(match||candidates.length!==1)return unavailable();match=candidates[0];}
    }
    if(!match||!valid()||restricted(match.id))return unavailable();const id=match.id;
    let group:Group|undefined;
    if(id.startsWith("grp_")){group=(await api.listGroups()).find(x=>x.id===id);if(!groupAllowed(group,i.username))return unavailable();}
    else if(await api.getChatTtl(id)!==0)return unavailable();
    if(!valid()||restricted(id)||!get(chats).some(c=>c.id===id&&validChat(c)))return unavailable();
    // The normal local encrypted-history API, no request to a remote unknown account.
    const messages=await api.getMessages(id);let found:ChatMessage|null=null;
    for(let n=0;n<messages.length&&valid();n+=128){
      const batch=messages.slice(n,n+128).filter(m=>messageLinkable(m)&&(!!ref.account||groupPost(m)));
      const hashes=await Promise.all(batch.map(m=>anchorHash(ref,m)));
      for(let k=0;k<batch.length;k++)if(hashes[k]===ref.anchor){if(found)return unavailable();found=batch[k];}
    }
    if(!found||!valid()||restricted(id))return unavailable();
    let roomId:string|undefined;if(group){const r=allowedRoom(group,i.username,found);if(r===null)return unavailable();roomId=r;}
    // Recheck current authorization after history lookup and before navigation.
    if(group){const again=(await api.listGroups()).find(x=>x.id===id);if(!groupAllowed(again,i.username)||allowedRoom(again,i.username,found)!==roomId)return unavailable();}
    else if(await api.getChatTtl(id)!==0)return unavailable();
    if(!valid()||restricted(id)||!get(chats).some(c=>c.id===id&&validChat(c)))return unavailable();
    activeTab.set("chats");search.set("");await selectChat(id);await tick();
    if(!valid()||get(activeId)!==id||restricted(id))return false;
    // The viewer itself confirms it mounted and scrolled the exact row.
    const ok=await new Promise<boolean>(resolve=>{
      let settled=false;const done=(value:boolean)=>{if(settled)return;settled=true;clearTimeout(timer);resolve(value);};
      const timer=setTimeout(()=>done(false),2000);
      window.dispatchEvent(new CustomEvent<MessageJump>("aqua:message-link",{detail:{chatId:id,messageId:found!.id,roomId,owner:g.owner,valid:()=>!settled&&valid()&&!restricted(id)&&get(activeId)===id,done}}));
    });
    return ok||unavailable();
  }catch {return unavailable();}
}
