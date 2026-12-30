<script lang="ts">
  import { api } from "../tauri";
  import { info } from "../stores";
  import { locked } from "../lock";
  import { tr } from "../i18n";
    import { onMount, untrack } from "svelte";
  type Entry={id:string,device:string,created:number,expires:number,state:number};
  type Feed={kind:string,enabled:boolean,primary:boolean,entries:Entry[]};
  let feed=$state<Feed|null>(null), dialog=$state<HTMLDialogElement>(), opened=$state(false), busy=$state(false), error=$state(""), issued=$state("");
  let generation=0;
  let confirm=$state<{kind:"policy",enabled:boolean}|{kind:"device",entry:Entry,allow:boolean}|null>(null);
  let codeExpires=$state(0);
  let recoveryPhrase=$state("");
  const account=$derived($info?.registered&&!$locked?`${$info?.username||""}|${$info?.server_url||""}`:"");
  async function refresh(){const owner=account, gen=generation;if(!owner)return;try{const value=await api.supportFeed();if(owner!==account||gen!==generation)return;if(value?.kind==="aquamarine-system-support-v1"&&Array.isArray(value.entries)){feed=value;error="";}}catch(e){if(owner===account&&gen===generation&&opened)error=String(e);}}
  $effect(()=>{const owner=account;untrack(()=>{generation++;feed=null;issued="";confirm=null;recoveryPhrase="";error="";if(opened){opened=false;dialog?.close();}if(owner)void refresh();});});
  onMount(()=>{const t=setInterval(()=>{if(codeExpires&&Date.now()>=codeExpires*1000){issued="";codeExpires=0;}if(document.visibilityState==="visible"&&account)void refresh();},15000);return()=>clearInterval(t)});
  function open(){issued="";opened=true;dialog?.showModal();void refresh();}
  function close(){issued="";confirm=null;recoveryPhrase="";opened=false;dialog?.close();}
  function supportError(e:unknown){const m=String(e);const reasons=["Set up and save your password and 24-word recovery key first","The saved recovery key was not verified. Enter your own current 24 words","Device authorization is unavailable on federated or legacy open relays","Set up two-step verification first","Enter your saved 24-word recovery key"];const found=reasons.find(x=>m.includes(x));return found?tr(found):m;}
  function setPolicy(){if(feed&&!busy){recoveryPhrase="";confirm={kind:"policy",enabled:!feed.enabled};}}
  function decide(entry:Entry,allow:boolean){if(!busy)confirm={kind:"device",entry,allow};}
  async function accept(){const decision=confirm, owner=account, gen=generation;if(!decision||busy||!opened)return;const proof=recoveryPhrase;recoveryPhrase="";confirm=null;busy=true;issued="";try{if(decision.kind==="policy")await api.supportPolicy(decision.enabled,decision.enabled?proof:undefined);else {const r=await api.supportDecide(decision.entry.id,decision.allow);if(owner!==account||gen!==generation||!opened)return;if(decision.allow&&r.code){issued=r.code;codeExpires=r.expires;}}await refresh();}catch(e){if(owner===account&&gen===generation)error=supportError(e);}finally{busy=false;}}
</script>
{#if feed && account}
<button class="support-row" onclick={open}>
  <span class="shield" aria-hidden="true"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M12 3l8 3v6c0 5-8 9-8 9s-8-4-8-9V6l8-3z"/><path d="m8 12 3 3 5-6"/></svg></span>
  <span class="body"><strong>{tr("Aquamarine Support")} <small>{tr("System")}</small></strong><span>{tr("Device authorization and security")}</span></span>
  {#if feed.entries.some(e=>e.state===0)}<span class="badge">{feed.entries.filter(e=>e.state===0).length}</span>{/if}
</button>
{/if}
<dialog bind:this={dialog} oncancel={close} onclose={()=>{opened=false;issued="";confirm=null;recoveryPhrase="";}} aria-label={tr("Aquamarine Support")}>
  <header><button onclick={close} aria-label={tr("Back")}>←</button><strong>{tr("Aquamarine Support")}</strong><small>{tr("System")}</small></header>
  {#if feed && account}
  <main>
    <p>{tr("Verified system channel. This is not a normal account or bot. Codes are never requested by other users.")}</p>
    {#if feed.primary}<button disabled={busy} class="policy" onclick={setPolicy}>{feed.enabled?tr("Disable device authorization"):tr("Enable device authorization")}</button>{/if}
    {#if !feed.enabled}<p>{tr("Device authorization is disabled.")}</p>{/if}
    {#each feed.entries as e (e.id)}<article><b>{e.device||tr("New device")}</b><small>{new Date(e.created*1000).toLocaleString()}</small>{#if e.state===0}<p>{tr("New sign-in request")}</p><div><button disabled={busy} onclick={()=>decide(e,false)}>{tr("Deny")}</button><button disabled={busy} class="policy" onclick={()=>decide(e,true)}>{tr("Approve")}</button></div>{:else}<p>{e.state===1?tr("Approved — awaiting code"):e.state===2?tr("Device authorized"):tr("Denied")}</p>{/if}</article>{/each}
    {#if issued}<article class="code"><b>{tr("Authorization code")}</b><output>{issued}</output><small>{tr("Enter this only on your own new device. It expires and can be used once.")}</small></article>{/if}
    {#if confirm}<div class="confirm" role="alertdialog" aria-label={tr("Confirm")}><b>{confirm.kind==="policy"?tr(confirm.enabled?"Enable device authorization?":"Disable device authorization?"):tr(confirm.allow?"Approve this device?":"Deny this device?")}</b><p>{confirm.kind==="policy"?tr(confirm.enabled?"New devices must be approved in this secure system chat after the normal sign-in checks.":"New devices will no longer need approval in this chat."):tr("Approve only a sign-in you started yourself. Never share the code with anyone.")}</p>{#if confirm.kind==="device"}<b>{confirm.entry.device}</b>{:else if confirm.enabled}<p>{tr("Before enabling, save your account password and verify your 24-word recovery key. If necessary, create it in Settings → Privacy & Security first.")}</p><input type="password" bind:value={recoveryPhrase} autocomplete="off" spellcheck="false" aria-label={tr("Recovery key")} placeholder={tr("Your saved 24 words")} />{/if}<div><button onclick={()=>{confirm=null;recoveryPhrase=""}}>{tr("Cancel")}</button><button class="policy" disabled={confirm.kind==="policy"&&confirm.enabled&&recoveryPhrase.trim().split(/\s+/).length!==24} onclick={accept}>{tr("Confirm")}</button></div></div>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
  </main>{/if}
</dialog>
<style>
.support-row{width:100%;display:flex;align-items:center;gap:12px;padding:9px 14px;background:transparent;color:inherit;border:none;text-align:left;cursor:pointer}.support-row:hover{background:color-mix(in srgb,currentColor 6%,transparent)}.shield{flex:0 0 42px;width:42px;height:42px;border-radius:50%;display:grid;place-items:center;color:var(--accent,#69b7a0);background:color-mix(in srgb,var(--accent,#69b7a0) 12%,transparent)}svg{width:28px;height:28px}.body{display:grid;gap:4px;min-width:0}.body strong{font-size:14px}.body span,small{font-size:12px;opacity:.7}.badge{margin-left:auto;background:var(--accent,#69b7a0);color:#111;border-radius:12px;padding:3px 7px}dialog{border:1px solid color-mix(in srgb,currentColor 16%,transparent);border-radius:16px;background:var(--surface,#20242b);color:var(--text,#eee);width:min(520px,100%);height:min(680px,100%);max-width:100%;max-height:100%;padding:0}dialog::backdrop{background:#0008}header{display:flex;align-items:center;gap:12px;padding:12px 18px;border-bottom:1px solid #8883}main{padding:16px;display:grid;gap:12px;overflow:auto;max-height:calc(100% - 64px)}p{margin:0;color:inherit}article,.confirm{display:grid;gap:7px;background:color-mix(in srgb,currentColor 5%,transparent);padding:14px;border-radius:12px}button{border:0;border-radius:9px;background:color-mix(in srgb,currentColor 9%,transparent);color:inherit;padding:9px 12px;cursor:pointer;font:inherit}article div,.confirm div{display:flex;gap:8px}.policy{background:var(--accent,#69b7a0);color:#111}.confirm input{font:inherit;background:color-mix(in srgb,currentColor 5%,transparent);color:inherit;border:1px solid #8886;border-radius:8px;padding:10px;min-width:0}.code output{font-size:29px;letter-spacing:6px;font-variant-numeric:tabular-nums}.code{border:1px solid var(--accent,#69b7a0)}@media(max-width:560px){dialog{width:100%;height:100%;border:0;border-radius:0;margin:0;inset:0}}
</style>
