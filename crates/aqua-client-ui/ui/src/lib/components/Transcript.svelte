<script lang="ts">
  /** "To text" under a voice message, a circle or an audio file: the
   *  transcript appears below it (made on this device — lib/stt.ts). */
  import { settings } from "../theme";
  import { onDestroy,type Snippet } from "svelte";
  import { t, tr } from "../i18n";
  import { transcribe, cachedTranscript, sttProgress } from "../stt";
  import { processing, refreshProcessing, consentToProcessing, processSpeech } from "../paid";
  import { decode16k } from "../stt";
  import { showToast } from "./Toast.svelte";

  let { src, id, compact = false, shared = null, rail = false, leading }: { src?: string | null; id: string; compact?: boolean; shared?: string | null; rail?: boolean; leading?: Snippet } = $props();

  let text = $state<string | null>(null);
  let open = $state(false);
  let busy = $state(false);
  let partial = $state<string|null>(null);
  let refining = $state(false);
  let incomplete = $state(false);
  let controller:AbortController|null=null;
  function cancel(){controller?.abort();controller=null;busy=false;partial=null;refining=false;}
  onDestroy(cancel);

  void refreshProcessing();
  $effect(() => {
    void $settings.sttModel; void $settings.sttLanguage;
    cancel();
    text = shared ?? cachedTranscript(id); incomplete = false;
    open = false;
  });

  async function server() {
    if (!src || shared || busy || !(await consentToProcessing())) return;
    if (!src || shared || busy) return;
    const run=new AbortController();controller=run;busy=true;incomplete=false;
    try {
      const response = await fetch(src,{signal:run.signal});
      if (!response.ok) throw new Error(String(response.status));
      const result = await processSpeech(await decode16k(await response.arrayBuffer(), 600));
      if(controller===run&&!run.signal.aborted){text=result;open=true;}
    } catch (e) {
      if(controller===run&&!run.signal.aborted)showToast(tr("Couldn't turn it into text: {e}", { e: String(e) }));
    } finally { if(controller===run){controller=null;busy=false;} }
  }

  async function go(force=false) {
    if(busy){cancel();return;}
    if(!force&&text!=null){open=!open;return;}
    if(!src)return;
    const run=new AbortController();controller=run;busy=true;incomplete=false;partial=null;refining=false;open=true;if(force)text=null;
    try{
      const r=await transcribe(src,id,p=>{if(controller===run&&!run.signal.aborted){partial=p.text;refining=p.stage==="refining";incomplete=p.stage==="incomplete";open=true}},run.signal,force);
      if(controller===run&&!run.signal.aborted&&r!=null){text=r;open=true;}
    }catch(e){if(controller===run&&!run.signal.aborted)showToast(tr("Couldn't turn it into text: {e}",{e:String((e as Error)?.message??e)}),4000);}
    finally{if(controller===run){controller=null;busy=false;partial=null;refining=false;}}
  }

</script>

<div class="tr" class:compact class:rail class:circle-tr={rail}>
  <div class="tr-controls">
    {#if leading}{@render leading()}{/if}
  <button type="button" class="tr-btn" class:on={open} onclick={() => void go()} disabled={!src && text == null}
    title={$t(text != null ? (open ? "Hide the text" : "Show the text") : "Turn into text")} aria-label={$t("Turn into text")}>
    {#if busy}
      <span class="spin" aria-label={$t("Recognizing on device…")}></span>
      {#if $sttProgress != null}<span class="pct">{Math.round($sttProgress * 100)}%</span>{/if}
    {:else}
      <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 7V5h11v2M9.5 5v14M7 19h5M14 13v-1.5h7V13M17.5 11.5V19M16 19h3"/></svg>
    {/if}
  </button>
  </div>
  {#if $processing.speech && src && !shared && $settings.sttModel !== "server"}
    <button type="button" class="tr-btn tr-server" onclick={server} disabled={busy}>{$t("Transcribe on server")}</button>
  {/if}
  {#if open && busy && partial!=null}
    <div class="tr-text provisional" aria-live="polite"><small>{refining?$t("Refining transcript…"):$t("Preliminary transcript…")}</small>{partial}</div>
  {:else if open && text!=null}
    <div class="tr-text" class:empty={!text} class:incomplete>{#if incomplete}<small>{$t("Incomplete transcript — not saved. Recognize again.")}</small>{/if}{text || $t("No speech recognized.")}</div>
    {#if src}<button class="tr-btn retry" onclick={()=>void go(true)}>{$t("Recognize again")}</button>{/if}
  {/if}
  {#if busy}<button class="tr-btn" onclick={cancel}>{$t("Cancel")}</button>{/if}
</div>

<style>
  .tr { width: 100%; min-width: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 6px; }
  .tr-btn {
    display: inline-flex; align-items: center; gap: 5px; height: 26px; min-width: 26px; padding: 0 6px;
    border: none; border-radius: calc(8px * var(--rk, 1)); cursor: pointer;
    background: var(--accent-soft); color: var(--accent);
  }
  .tr-btn.on { background: var(--accent); color: var(--bg-void); }
  .tr-btn:disabled { cursor: progress; }
  .pct { font-size: 11px; font-variant-numeric: tabular-nums; }
  .spin { width: 12px; height: 12px; border-radius: 50%; border: 2px solid currentColor; border-right-color: transparent; animation: sp 0.8s linear infinite; }
  @keyframes sp { to { transform: rotate(1turn); } }
  .tr-text { width: 100%; overflow-wrap: anywhere; font-size: 14px; line-height: 1.4; white-space: pre-wrap; word-break: break-word; user-select: text; color: var(--fg); max-width: 100%; }
  .provisional small {display:block;color:var(--fg-muted);font-size:11px;margin-bottom:3px;}
  .rail > .tr-btn {grid-column:1/-1;}
  .tr-text.empty { color: var(--fg-muted); font-style: italic; }
  .compact .tr-text { font-size: 13px; }
  .tr-controls { display:contents; }
  /* A round-video transcript and its sound button share one neutral side rail;
     expanded text remains a normal, full-width row below the video, not a narrow column. */
  .rail { display:contents; }
  .rail .tr-controls {
    grid-column:var(--circle-controls-col,2); grid-row:1; align-self:center;
    display:flex; flex-direction:column; align-items:center; gap:6px; width:36px;
  }
  .rail .tr-controls .tr-btn {
    display:grid; place-items:center; gap:1px; width:36px; height:36px; min-width:36px;
    padding:0; border:none; border-radius:var(--circle-action-radius,12px);
    background:var(--circle-action-bg); color:var(--circle-action-fg);
  }
  .rail .tr-controls .tr-btn.on { background:var(--circle-action-bg); color:var(--circle-action-fg); }
  .rail .tr-controls .tr-btn:focus-visible { outline:2px solid var(--accent); outline-offset:2px; }
  .rail .tr-controls .tr-btn svg { width:17px; height:17px; }
  .rail .tr-controls .tr-btn:disabled { grid-auto-flow:row; align-content:center; }
  .rail .tr-controls .pct { font-size:9px; line-height:1; }
  .rail .tr-text,.rail .tr-server { grid-column:1/-1; margin-top:6px; }
  .rail .tr-server { justify-self:var(--circle-text-align,start); }

  .tr-text.incomplete small { display:block; margin-bottom:4px; font-weight:600; color:var(--fg-muted); }
</style>
