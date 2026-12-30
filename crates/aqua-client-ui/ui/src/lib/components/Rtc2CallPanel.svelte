<script lang="ts">
  import {onMount} from "svelte";
  import {rtc2Call,rtc2Action,watchRtc2,rtc2Choice,chooseRtc2Audio} from "../rtc2Call";
  import {t} from "../i18n";
  onMount(()=>{let stop:(()=>void)|undefined;let gone=false;watchRtc2().then(u=>{if(gone)u();else stop=u;}).catch(()=>{});return()=>{gone=true;stop?.()}});
</script>
{#if $rtc2Choice}
<div class="rtc-overlay" role="dialog" aria-label="Audio mode">
 <div class="rtc-card">
  <strong>@{$rtc2Choice.peer}</strong>
  <span>{$t("Audio call")}</span>
  <div class="actions mode-actions">
    <button class="accept" disabled={!$rtc2Choice.available} onclick={()=>chooseRtc2Audio("rtc2")}>RTC2 · Linux / Android</button>
    {#if !$rtc2Choice.known}<button onclick={()=>chooseRtc2Audio("legacy")}>{$t("Compatible audio call")}</button>{:else}<small>{$t("This peer has confirmed RTC2. Legacy audio is unavailable.")}</small>{/if}
    <button class="end" onclick={()=>chooseRtc2Audio("cancel")}>{$t("Cancel")}</button>
  </div>
 </div>
</div>
{/if}
{#if $rtc2Call}
<div class="rtc-overlay" role="dialog" aria-label="Audio call">
 <div class="rtc-card">
  <div class="avatar">{$rtc2Call.peer.slice(0,1).toUpperCase()}</div>
  <strong>@{$rtc2Call.peer}</strong>
  <span class="status">
    {#if $rtc2Call.state==="ringing"}{$t("Incoming call")}
    {:else if $rtc2Call.state==="connected"}{$t("Audio call")}
    {:else if $rtc2Call.state==="negotiating"}{$t("Calling…")}
    {:else}{$t("Connecting…")}{/if}
  </span>
  <div class="actions">
    {#if $rtc2Call.state==="ringing"}
      <button class="accept" onclick={()=>rtc2Action("accept")}>{$t("Accept")}</button>
      <button class="end" onclick={()=>rtc2Action("decline")}>{$t("Decline")}</button>
    {:else}
      {#if $rtc2Call.state==="connected"}<button onclick={()=>rtc2Action("mute",!$rtc2Call?.muted)}>{$rtc2Call.muted?$t("Unmute"):$t("Mute")}</button>{/if}
      <button class="end" onclick={()=>rtc2Action("hangup")}>{$t("Hang up")}</button>
    {/if}
  </div>
  <small>{$t("Experimental RTC2 audio call")}</small>
 </div>
</div>
{/if}
<style>
.rtc-overlay{position:fixed;inset:0;z-index:10000;background:#0008;display:grid;place-items:center;backdrop-filter:blur(8px)}
.rtc-card{display:flex;flex-direction:column;gap:14px;align-items:center;min-width:280px;max-width:90vw;padding:26px 30px;border-radius:var(--radius,20px);background:var(--surface,#161a23);color:var(--text,#f4f6fa);box-shadow:0 16px 60px #0007}
.avatar{font-size:36px;width:80px;height:80px;display:grid;place-items:center;border-radius:50%;background:var(--accent,#278d8e);color:white}
.status,small{opacity:.7}.actions{display:flex;gap:10px}
button{font:inherit;color:inherit;border:0;border-radius:var(--radius,20px);padding:10px 18px;background:#ffffff20;cursor:pointer}
.accept{background:#187e61;color:white}.end{background:#a83b4d;color:white}
.mode-actions{flex-direction:column;width:100%}.mode-actions button:disabled{opacity:.5}
</style>
