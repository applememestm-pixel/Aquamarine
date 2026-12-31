<script lang="ts">
  import { t } from "../i18n";
  import { icons } from "../icons";
  import { onBack } from "../back";
  import { keepOnScreen } from "../actions";
  import { systemManager, managerPreferences, placement, setManagerPlacement, type SystemManager } from "../systemManagers";
  let {kind, account, compact = false, connected=true}: {kind:SystemManager;account:string;compact?:boolean;connected?:boolean}=$props();
  const label=$derived(kind==="bots"?"Bot Manager":"Aquamarine Stickers");
  const mode=$derived(placement($managerPreferences,account,kind));
  let menu=$state<{x:number;y:number}|null>(null);
  let held=false, timer:ReturnType<typeof setTimeout>|undefined, origin:{x:number;y:number}|null=null;
  function cancel(){clearTimeout(timer);timer=undefined;origin=null;}
  function down(e:PointerEvent){if(e.pointerType!=="touch"||e.button!==0)return;held=false;origin={x:e.clientX,y:e.clientY};timer=setTimeout(()=>{if(origin){menu=origin;held=true;}},490);}
  function move(e:PointerEvent){if(origin&&Math.hypot(e.clientX-origin.x,e.clientY-origin.y)>10)cancel();}
  function openMenu(e:MouseEvent){e.preventDefault();cancel();menu={x:e.clientX,y:e.clientY};}
  function choose(value:"normal"|"pinned"|"hidden"){setManagerPlacement(account,kind,value);menu=null;}
  $effect(()=>{if(menu)return onBack(()=>menu=null);});
  $effect(()=>()=>cancel());
</script>
<div class="manager-row" class:active={$systemManager===kind} class:compact>
  <button class="entry" data-testid={kind==="stickers"?"sticker-manager-entry":"bot-manager-entry"} data-system={kind==="bots"?"bot-manager":"sticker-manager"}
    aria-label={$t(label)} title={compact?$t(label):undefined} onclick={()=>{if(held){held=false;return;}if(connected)systemManager.set(kind);}}
    oncontextmenu={openMenu} onpointerdown={down} onpointermove={move} onpointerup={cancel} onpointercancel={cancel} onpointerleave={cancel}>
    <span class="avatar" aria-hidden="true">{#if kind==="bots"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="7" width="16" height="13" rx="4"/><path d="M12 3v4M1.5 12v4m21-4v4M9 16h6"/><circle cx="9" cy="11.5" r="1" fill="currentColor"/><circle cx="15" cy="11.5" r="1" fill="currentColor"/></svg>{:else}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13h-5a2 2 0 0 0-2 2v5H7a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3h10a3 3 0 0 1 3 3v6Zm-7 7 7-7"/><path d="M8 9h.01M14 9h.01M8 13c1 1 2 1.5 3 1.5"/></svg>{/if}</span>
    {#if !compact}<span class="name"><b>{$t(label)}</b><small>{$t(kind==="bots"?"Create and manage your bots":"Create and manage sticker and emoji packs")}</small></span>{#if mode==="pinned"}<span class="pin" aria-label={$t("Pinned")}>{@html icons.pin}</span>{/if}{/if}
  </button>
  {#if !compact}<button class="more" aria-label={$t("More")} title={$t("More")} onclick={openMenu}>⋮</button>{/if}
</div>
{#if menu}
  <button class="scrim" aria-label={$t("Close")} onclick={()=>menu=null}></button>
  <div class="options" role="menu" style:left={menu.x+"px"} style:top={menu.y+"px"} use:keepOnScreen>
    <button role="menuitem" onclick={()=>choose(mode==="pinned"?"normal":"pinned")}>{$t(mode==="pinned"?"Unpin":"Pin to top")}</button>
    <button role="menuitem" onclick={()=>choose(mode==="hidden"?"normal":"hidden")}>{$t(mode==="hidden"?"Show in chat list":"Hide from chat list")}</button>
  </div>
{/if}
<style>
  .manager-row{display:flex;align-items:center;min-width:0;flex:none;color:var(--fg);position:relative}
  .manager-row:hover,.manager-row.active{background:var(--bg-hover,color-mix(in srgb,currentColor 6%,transparent))}
  button{font:inherit;color:inherit;border:0;background:transparent;cursor:pointer}
  .entry{flex:1;min-width:0;display:flex;align-items:center;gap:12px;padding:9px 4px 9px 14px;text-align:start}
  .avatar{flex:none;width:44px;height:44px;border-radius:var(--ava-r,50%);display:grid;place-items:center;color:var(--accent);background:var(--accent-soft)}
  svg{width:27px;height:27px}.name{display:grid;gap:3px;min-width:0;flex:1}.name b,.name small{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.name b{font-size:14px}.name small{font-size:12px;color:var(--fg-muted)}
  .more{font-size:23px;min-width:34px;min-height:44px}.pin :global(svg){width:15px;height:15px;color:var(--fg-muted)}
  .compact .entry{justify-content:center;padding:9px 0}
  .scrim{position:fixed;inset:0;z-index:10000}
  .options{position:fixed;z-index:10001;display:grid;min-width:175px;max-width:calc(100vw - 20px);padding:4px;border:1px solid var(--border);border-radius:12px;background:var(--bg-surface);box-shadow:0 4px 20px #0006}
  .options button{text-align:start;padding:12px;min-height:42px;border-radius:7px}.options button:hover{background:var(--accent-soft)}
</style>
