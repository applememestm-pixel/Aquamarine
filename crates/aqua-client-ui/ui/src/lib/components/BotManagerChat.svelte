<script lang="ts">
  import { untrack } from "svelte";
  import { api, type BotAccount, type BotSummary } from "../tauri";
  import { info } from "../stores";
  import { locked } from "../lock";
  import { tr } from "../i18n";
  import { icons } from "../icons";
  import { copyText } from "../clipboard";
  import { showToast } from "./Toast.svelte";
  import { botMakerFor } from "./BotMaker.svelte";
  import { onBack } from "../back";

  // Not a chat with a relay username. This is a local protected system tool.
  // Tokens are not written to chat history, localStorage, or list row data.
  const account = $derived<BotAccount|null>($info?.registered && !$locked && $info.username && $info.data_dir && $info.server_url
    ? {username:$info.username,data_dir:$info.data_dir,server_url:$info.server_url}:null);
  const owner = $derived(account ? JSON.stringify([account.username,account.data_dir,account.server_url,$info?.uid]) : "");
  let dialog = $state<HTMLDialogElement>();
  let opened=$state(false), loading=$state(false), busy=$state(false), ready=$state(false);
  let bots=$state<BotSummary[]>([]), selected=$state(""), createOpen=$state(false);
  let username=$state(""), display=$state(""), token=$state(""), error=$state(""), note=$state("");
  let decision=$state<"rotate"|"delete"|null>(null);
  let generation=0;
  const currentBot=$derived(bots.find(b=>b.username===selected));
  const cleanName=$derived(username.trim().toLowerCase().replace(/^@/,""));
  const canCreate=$derived(ready && /^[a-z0-9_.]{3,32}$/.test(cleanName) && !bots.some(x=>x.username===cleanName) && !busy && !!$info?.connected);
  function isCurrent(key:string,run:number){return opened && key===owner && run===generation && !!account && !!$info?.connected;}
  function clearState(){
    bots=[]; selected=""; token=""; username=""; display=""; decision=null; note=""; error=""; createOpen=false; ready=false; loading=false; busy=false;
  }
  function close(){
    generation++; opened=false; clearState(); dialog?.close();
  }
  $effect(()=>{const key=owner,connected=!!$info?.connected;untrack(()=>{if(!key||!connected){if(opened)close();else clearState();}else if(opened)close();});});
  $effect(()=>{if(opened)return onBack(()=>{if(decision){decision=null;return;}if(selected){selected="";token="";return;}close();});});
  $effect(()=>{if(!opened||!token)return;const clear=()=>{if(document.visibilityState==="hidden")token="";};const timer=setTimeout(()=>token="",30_000);document.addEventListener("visibilitychange",clear);return()=>{clearTimeout(timer);document.removeEventListener("visibilitychange",clear);};});

  function safeError(e:unknown):string{
    const x=String(e);
    const reasons:Record<string,string>={
      "bot manager needs a relay update":"This relay needs an update for safe bot creation and token reset.",
      "username unavailable":"Username unavailable",
      "bot not found":"Bot not found",
      "bot updated but token could not be saved; reset it again":"Bot updated, but its token could not be saved. Reset the token again.",
      "could not load owned bots":"Could not load owned bots",
      "account changed":"Account changed",
    };
    for(const [key,value] of Object.entries(reasons))if(x.includes(key))return tr(value);
    return tr("Bot operation failed");
  }
  async function refresh(){
    const scope=account,key=owner,run=generation;
    if(!scope||!opened||!$info?.connected)return;
    loading=true;ready=false;error="";
    try{
      const value=await api.botManagerList(scope);
      if(!isCurrent(key,run))return;
      if(!Array.isArray(value))throw Error("could not load owned bots");
      // Even a malformed relay response cannot manufacture action rows.
      bots=value.filter(x=>typeof x?.username==="string"&&/^[a-z0-9_.]{3,32}$/.test(x.username)&&typeof x.display_name==="string")
        .map(x=>({username:x.username,display_name:x.display_name,hint:typeof x.hint==="string"?x.hint.slice(-4):"",token_available:x.token_available===true}));
      ready=true;
      if(selected&&!bots.some(x=>x.username===selected)){selected="";token="";}
    }catch(e){if(isCurrent(key,run)){bots=[];selected="";token="";error=safeError(e);}}
    finally{if(isCurrent(key,run))loading=false;}
  }
  function open(){
    if(!account||!$info?.connected)return;
    generation++;clearState();opened=true;dialog?.showModal();void refresh();
  }
  function select(bot:BotSummary){if(!busy&&ready){selected=bot.username;token="";note="";error="";decision=null;}}
  function all(){if(busy)return;selected="";token="";error="";decision=null;}
  async function create(){
    const scope=account,key=owner,run=generation;
    if(!scope||!canCreate)return;busy=true;error="";note="";
    try{
      const name=cleanName;
      await api.botManagerRegister(scope,name,display.trim()||name,"create");
      if(!isCurrent(key,run))return;
      username="";display="";createOpen=false;note=tr("Bot created");
      selected=name;token="";await refresh();
    }catch(e){if(isCurrent(key,run))error=safeError(e);}
    finally{if(isCurrent(key,run))busy=false;}
  }
  async function reveal(){
    const scope=account,key=owner,run=generation,bot=currentBot;
    if(!scope||!bot||!ready||busy)return;
    if(token){token="";return;}
    busy=true;error="";
    try{const actual=await api.botManagerToken(scope,bot.username);if(!isCurrent(key,run)||selected!==bot.username)return;
      if(typeof actual==="string"&&actual.startsWith("aqbot_"))token=actual;
      else error=tr("The server keeps only a fingerprint of the token, and this device doesn't have it. Reset the token to get a new one.");
    }catch(e){if(isCurrent(key,run))error=safeError(e);}
    finally{if(isCurrent(key,run))busy=false;}
  }
  async function copy(){
    if(!token||!currentBot||!opened||$locked)return;
    const key=owner,run=generation;
    const ok=await copyText(token);
    if(isCurrent(key,run))showToast(tr(ok?"Token copied":"Copy blocked"));
  }
  async function accept(){
    const scope=account,key=owner,run=generation,bot=currentBot,op=decision;
    if(!scope||!bot||!ready||!op||busy)return;
    decision=null; token=""; busy=true;error="";note="";
    try{
      if(op==="rotate")await api.botManagerRegister(scope,bot.username,"","rotate");
      else await api.botManagerDelete(scope,bot.username);
      if(!isCurrent(key,run))return;
      if(op==="delete"){selected="";note=tr("Bot deleted");}
      else note=tr("New token issued");
      await refresh();
    }catch(e){if(isCurrent(key,run))error=safeError(e);}
    finally{if(isCurrent(key,run))busy=false;}
  }
  function constructor(){
    const bot=currentBot;
    if(!bot||!ready||busy||!account)return;
    close();botMakerFor.set(bot.username);
  }
</script>

{#if account}
  <button class="bot-system-row" data-system="bot-manager" disabled={!$info?.connected} onclick={open}>
    <span class="system-avatar" aria-hidden="true"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="7" width="16" height="13" rx="4"/><path d="M12 3v4M1.5 12v4m21-4v4M9 16h6"/><circle cx="9" cy="11.5" r="1" fill="currentColor"/><circle cx="15" cy="11.5" r="1" fill="currentColor"/></svg></span>
    <span class="system-title"><strong>{tr("Bot Manager")} <small>{tr("System")}</small></strong><span>{tr("Create and manage your bots")}</span></span>
  </button>
{/if}
<dialog class="manager" bind:this={dialog} oncancel={(e)=>{e.preventDefault();if(decision)decision=null;else if(selected)all();else close();}} onclose={()=>{if(opened)close();}} aria-label={tr("Bot Manager")} data-own-back>
  {#if opened && account}
    <header inert={!!decision}><button class="back" onclick={()=>selected?all():close()} aria-label={tr("Back")}>{@html icons.back}</button><span class="header-title"><b>{tr("Bot Manager")}</b><small>{tr("System")}</small></span><button class="back" onclick={close} aria-label={tr("Close")}>×</button></header>
    <main inert={!!decision}>
      <div class="intro"><b>{tr("Bot Manager")}</b><p>{tr("Private system tool for this account. It is not a bot conversation, and tokens are never posted to chats.")}</p></div>
      {#if note}<p class="notice" role="status">{note}</p>{/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      {#if loading}<p role="status">{tr("Loading…")}</p>{/if}
      {#if !ready&&!loading}<button class="action" onclick={refresh} disabled={busy}>{tr("Retry")}</button>{/if}
      {#if ready && !currentBot}
        <div class="panel"><div class="panel-head"><b>{tr("Your bots")}</b><button class="primary" disabled={busy} onclick={()=>createOpen=!createOpen}>{tr(createOpen?"Cancel":"New bot")}</button></div>
          {#if createOpen}
            <form onsubmit={(e)=>{e.preventDefault();void create();}}>
              <label>{tr("Username")}<input type="text" placeholder="my_bot" bind:value={username} maxlength="33" autocomplete="off" spellcheck="false" /></label>
              <label>{tr("Display name")}<input type="text" bind:value={display} maxlength="64" autocomplete="off" /></label>
              {#if bots.some(x=>x.username===cleanName)}<p class="error">{tr("This bot already exists. Open it to reset its token.")}</p>{/if}
              <button class="primary" type="submit" disabled={!canCreate}>{tr("Create")}</button>
            </form>
          {/if}
          {#if bots.length===0}<p class="empty">{tr("No bots yet. A bot is an account driven by a program over HTTP — create one and you get its token.")}</p>{/if}
          {#each bots as b (b.username)}
            <button class="owned-row" disabled={busy} onclick={()=>select(b)}>
              <span class="bot-avatar">{(b.display_name||b.username).slice(0,1).toUpperCase()}</span>
              <span class="owned-name"><b>{b.display_name||b.username}</b><small>@{b.username}</small></span>
              <span aria-hidden="true">›</span>
            </button>
          {/each}
        </div>
      {:else if ready && currentBot}
        <div class="panel"><div class="hero"><span class="bot-avatar big">{(currentBot.display_name||currentBot.username).slice(0,1).toUpperCase()}</span><div class="owned-name"><b>{currentBot.display_name||currentBot.username}</b><small>@{currentBot.username}</small></div></div></div>
        <div class="panel"><b>{tr("Token")}</b><p>{tr("The key of the bot's program. Keep it secret: whoever has it controls the bot.")}</p>
          {#if token}<output class="secret">{token}</output>{:else}<div class="masked">••••••••••••{currentBot.hint}</div>{/if}
          <div class="row">
            {#if currentBot.token_available || token}<button class="action" onclick={reveal} disabled={busy}>{tr(token?"Hide":"Show")}</button>{/if}
            {#if token}<button class="action" onclick={copy} disabled={busy}>{tr("Copy")}</button>{/if}
            <button class="action" onclick={()=>{token="";decision="rotate";}} disabled={busy}>{tr("Reset token")}</button>
          </div>
          {#if !currentBot.token_available}<p>{tr("The server keeps only a fingerprint of the token, and this device doesn't have it. Reset the token to get a new one.")}</p>{/if}
        </div>
        <div class="panel"><b>{tr("Bot constructor")}</b><p>{tr("No code: write its greeting, commands, answers to words and buttons — this server answers for the bot.")}</p><button class="primary" onclick={constructor} disabled={busy}>{tr("Open the constructor")}</button></div>
        <div class="panel"><button class="danger" onclick={()=>{token="";decision="delete";}} disabled={busy}>{tr("Delete bot")}</button></div>
      {/if}
    </main>
    {#if decision&&currentBot}
      <div class="confirm-veil"><div class="confirm" role="alertdialog" aria-modal="true" aria-label={tr("Confirm")}><b>{tr(decision==="rotate"?"Reset the token of @{u}?":"Delete @{u}?",{u:currentBot.username})}</b>
        <p>{tr(decision==="rotate"?"The old token stops working at once — programs using it must get the new one.":"The bot disappears from the directory and its token stops working. The username becomes free.")}</p>
        <div class="row"><button class="action" onclick={()=>decision=null}>{tr("Cancel")}</button><button class="danger" onclick={accept} disabled={busy}>{tr("Confirm")}</button></div>
      </div></div>
    {/if}
  {/if}
</dialog>
<style>
  .bot-system-row{width:100%;display:flex;align-items:center;gap:12px;padding:9px 14px;background:transparent;color:inherit;border:none;text-align:left;cursor:pointer}
  .bot-system-row:hover{background:color-mix(in srgb,currentColor 6%,transparent)}.bot-system-row:disabled{opacity:.45;cursor:default}
  .system-avatar{flex:0 0 42px;width:42px;height:42px;border-radius:var(--ava-r,50%);display:grid;place-items:center;color:var(--accent);background:var(--accent-soft)}
  .system-avatar svg{width:27px;height:27px}.system-title{display:grid;gap:3px;min-width:0}.system-title strong{font-size:14px}.system-title span,small{font-size:12px;color:var(--fg-muted)}.system-title small{margin-left:4px}
  .manager{box-sizing:border-box;width:min(640px,96vw);height:min(780px,92vh);max-width:100%;max-height:100%;padding:0;border:1px solid var(--border);border-radius:calc(16px * var(--rk,1));background:var(--bg-shell);color:var(--fg);overflow:hidden;position:fixed;margin:auto;font:inherit}
  .manager::backdrop{background:#0008;backdrop-filter:blur(3px)}.manager[open]{display:flex;flex-direction:column}
  header{display:flex;align-items:center;gap:12px;padding:12px 14px;border-bottom:1px solid var(--border);background:var(--bg-surface);flex-shrink:0}
  .header-title{display:grid;gap:2px;flex:1}.back{display:grid;place-items:center;min-width:38px;min-height:38px;border:0;background:transparent;color:var(--fg);cursor:pointer;font:inherit;font-size:22px;border-radius:9px}.back :global(svg){width:22px;height:22px}
  main{padding:16px;display:flex;flex-direction:column;gap:12px;overflow:auto;min-height:0;flex:1;overscroll-behavior:contain}
  .intro,.panel{background:var(--bg-surface);border:1px solid var(--border);border-radius:calc(14px * var(--rk,1));padding:14px;display:flex;flex-direction:column;gap:10px;min-width:0}
  .intro{border-color:color-mix(in srgb,var(--accent) 28%,var(--border));background:color-mix(in srgb,var(--bg-surface) 86%,var(--accent-soft))}
  p{margin:0;font-size:13px;line-height:1.45;color:var(--fg-muted);overflow-wrap:anywhere}.panel-head,.row{display:flex;gap:8px;align-items:center;flex-wrap:wrap}.panel-head b{flex:1}.primary,.action,.danger{font:600 13px var(--font-ui,inherit);border:1px solid var(--border);border-radius:calc(10px * var(--rk,1));padding:10px 14px;min-height:40px;cursor:pointer;background:var(--bg-input);color:var(--fg)}.primary{background:var(--accent-soft);color:var(--accent);border-color:color-mix(in srgb,var(--accent) 35%,var(--border))}.danger{color:#e96b75;background:color-mix(in srgb,#e96b75 9%,var(--bg-input))}button:disabled{opacity:.46;cursor:default}
  form{display:grid;gap:10px;padding:8px 0}label{display:grid;gap:5px;font-size:13px;color:var(--fg-muted)}input{min-width:0;box-sizing:border-box;padding:10px 12px;border:1px solid var(--border);border-radius:calc(10px * var(--rk,1));background:var(--bg-input);color:var(--fg);font:inherit}
  .owned-row{display:flex;align-items:center;gap:10px;padding:8px 0;width:100%;text-align:start;border:0;border-top:1px solid var(--border);background:transparent;color:var(--fg);font:inherit;cursor:pointer}.owned-name{display:grid;gap:4px;min-width:0;flex:1;overflow-wrap:anywhere}.bot-avatar{flex:0 0 40px;height:40px;display:grid;place-items:center;border-radius:var(--ava-r,50%);background:var(--accent-soft);color:var(--accent);font-weight:700}.bot-avatar.big{flex-basis:56px;height:56px;font-size:21px}.hero{display:flex;gap:12px;align-items:center}
  .masked,.secret{padding:11px;background:var(--bg-input);border:1px solid var(--border);border-radius:10px;overflow-wrap:anywhere;font-family:monospace;color:var(--fg);min-width:0}
  .notice{color:var(--accent)}.error{color:#e96b75}.confirm-veil{position:absolute;inset:0;background:#0008;display:grid;place-items:center;padding:16px}.confirm{width:min(100%,410px);box-sizing:border-box;display:grid;gap:12px;padding:16px;background:var(--bg-surface);border:1px solid var(--border);border-radius:14px}
  @media(max-width:720px){.manager{margin:0;inset:0;width:100%;height:100%;border:0;border-radius:0;padding-top:var(--sat,env(safe-area-inset-top,0px));padding-bottom:var(--sab,env(safe-area-inset-bottom,0px))}main{padding:12px}.system-avatar{flex-basis:42px}}
</style>
