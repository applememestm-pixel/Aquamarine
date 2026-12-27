<script lang="ts">
  import { t } from "../i18n";
  import { formatMediaTime, seekTargetOnRing } from "../videoSeek";
  import { activeCircle, mountCircle, type CircleIdentity } from "../circleSession";
  import CircleRingVisual from "./CircleRingVisual.svelte";
  import Transcript from "./Transcript.svelte";
  import { circleTouchBoundary } from "../circleGesture";
  let { src, chatId, messageId, allowFloat, outgoing = false, transcript = null }: CircleIdentity & { outgoing?: boolean; transcript?: string | null } = $props();
  let video = $state<HTMLVideoElement>();
  let toggle = () => {};
  function attach(host: HTMLElement, identity: CircleIdentity) {
    let mounted = mountCircle(host, identity);
    video = mounted.video;
    toggle = mounted.toggle;
    let current = identity;
    return {
      update(next: CircleIdentity) {
        if (next.src !== current.src || next.chatId !== current.chatId || next.messageId !== current.messageId) {
          mounted.destroy(); mounted = mountCircle(host, next); video = mounted.video; toggle = mounted.toggle;
        } else mounted.update(next);
        current = next;
      },
      destroy() { mounted.destroy(); }
    };
  }
  let ring: SVGSVGElement;
  let current = $state(0);
  let duration = $state(0);
  let buffered = $state(0);
  let dragging = $state(false);
  let buffering = $state(false);
  let playing = $state(false);
  let muted = $state(true);
  let resumeAfterDrag = false;
  let activePointer: number | null = null;

  function sync() {
    if (!video) return;
    current = Number.isFinite(video.currentTime) ? Math.max(0, video.currentTime) : 0;
    duration = Number.isFinite(video.duration) ? Math.max(0, video.duration) : 0;
    try {
      buffered = video.buffered.length ? video.buffered.end(video.buffered.length - 1) : 0;
    } catch { buffered = 0; }
    buffering = !video.paused && video.readyState < HTMLMediaElement.HAVE_FUTURE_DATA && current < duration;
    playing = !video.paused && !video.ended;
    muted = video.muted;
  }

  $effect(() => {
    const el = video;
    if (!el) return;
    const update = () => sync();
    const waiting = () => { buffering = true; sync(); };
    const ready = () => { buffering = false; sync(); };
    for (const name of ["timeupdate", "loadedmetadata", "durationchange", "seeking", "seeked", "progress", "play", "pause", "ended", "volumechange"]) {
      el.addEventListener(name, update);
    }
    el.addEventListener("waiting", waiting);
    el.addEventListener("stalled", waiting);
    el.addEventListener("canplay", ready);
    el.addEventListener("canplaythrough", ready);
    sync();
    return () => {
      for (const name of ["timeupdate", "loadedmetadata", "durationchange", "seeking", "seeked", "progress", "play", "pause", "ended", "volumechange"]) {
        el.removeEventListener(name, update);
      }
      el.removeEventListener("waiting", waiting);
      el.removeEventListener("stalled", waiting);
      el.removeEventListener("canplay", ready);
      el.removeEventListener("canplaythrough", ready);
    };
  });

  function fmt(seconds: number) {
    return formatMediaTime(seconds);
  }

  function seekAt(clientX: number, clientY: number) {
    if (!video || !ring || duration <= 0) return;
    const rect = ring.getBoundingClientRect();
    const target = seekTargetOnRing(clientX, clientY, rect.left, rect.top, rect.width, rect.height, duration);
    if (target === null) return;
    try {
      video.currentTime = target;
      current = target;
    } catch { /* metadata or seekable range is not ready yet */ }
  }

  function stopBubble(event: PointerEvent) {
    event.preventDefault();
    event.stopPropagation();
  }

  function startSeek(event: PointerEvent) {
    stopBubble(event);
    if (!video || duration <= 0 || !event.isPrimary || (event.pointerType === "mouse" && event.button !== 0)) return;
    activePointer = event.pointerId;
    dragging = true;
    resumeAfterDrag = !video.paused && !video.ended;
    if (resumeAfterDrag) video.pause();
    try { ring.setPointerCapture(event.pointerId); } catch { /* detached during a message update */ }
    seekAt(event.clientX, event.clientY);
  }

  function moveSeek(event: PointerEvent) {
    stopBubble(event);
    if (dragging && event.pointerId === activePointer) seekAt(event.clientX, event.clientY);
  }

  function finishSeek(event: PointerEvent) {
    stopBubble(event);
    if (!dragging || event.pointerId !== activePointer) return;
    dragging = false;
    activePointer = null;
    if (resumeAfterDrag && video && !video.ended) void video.play().catch(() => {});
    resumeAfterDrag = false;
  }

  function keySeek(event: KeyboardEvent) {
    if (!video || duration <= 0) return;
    const step = event.shiftKey ? 10 : 5;
    let target: number | undefined;
    if (event.key === "ArrowLeft" || event.key === "ArrowDown") target = current - step;
    else if (event.key === "ArrowRight" || event.key === "ArrowUp") target = current + step;
    else if (event.key === "Home") target = 0;
    else if (event.key === "End") target = duration;
    if (target === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    const wasPlaying = !video.paused && !video.ended;
    video.currentTime = Math.max(0, Math.min(duration, target));
    if (wasPlaying) void video.play().catch(() => {});
  }

  const playedPercent = $derived(duration > 0 ? Math.min(100, current / duration * 100) : 0);
  const bufferedPercent = $derived(duration > 0 ? Math.min(100, buffered / duration * 100) : 0);
  const engaged = $derived(video !== undefined && $activeCircle === video);
</script>

{#snippet muteControl()}
  <button class="circle-mute" type="button" aria-label={$t(muted ? "Turn sound on" : "Mute")}
    aria-pressed={!muted} onclick={(event) => { event.stopPropagation(); if (video) { video.muted = !video.muted; muted = video.muted; } }}>
    {#if muted}<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 9v6h4l5 4V5L8 9H4zm12-.5 5 7m0-7-5 7" /></svg>
    {:else}<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 9v6h4l5 4V5L8 9H4zm12-1a6 6 0 0 1 0 8m2-11a10 10 0 0 1 0 14" /></svg>{/if}
  </button>
{/snippet}

<div class="circle-player" class:expanded={engaged} class:outgoing>
  <div class="circle-visual" class:playing data-circle-gesture use:circleTouchBoundary>
    <div class="circle-video-host" use:attach={{ src, chatId, messageId, allowFloat }}></div>
    <button class="circle-toggle" type="button" aria-label={$t(playing ? "Pause" : "Play")}
      aria-pressed={playing} onclick={(event) => { event.stopPropagation(); toggle(); }}>
      {#if playing}<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 5h4v14H7zm6 0h4v14h-4z" /></svg>
      {:else}<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 5v14l11-7z" /></svg>{/if}
    </button>
    <svg class="circle-ring" bind:this={ring} viewBox="0 0 240 240" role="slider" tabindex="0"
      aria-label={$t("Seek")} aria-valuemin="0" aria-valuemax={duration} aria-valuenow={current}
      aria-valuetext={`${fmt(current)} / ${fmt(duration)}`}
      onpointerdown={startSeek} onpointermove={moveSeek} onpointerup={finishSeek} onpointercancel={finishSeek} onkeydown={keySeek}
      oncontextmenu={(event) => { event.preventDefault(); event.stopPropagation(); }}>
      <circle class="ring-hit" cx="120" cy="120" r="114" />
      <CircleRingVisual played={playedPercent} buffered={bufferedPercent} bright={engaged && !playing} {dragging} />
    </svg>
    <span class="circle-time" aria-live="off">{fmt(current)} <span>/</span> {fmt(duration)}</span>
    {#if buffering}<span class="circle-buffer-indicator" aria-label={$t("Loading")}></span>{/if}
  </div>
  <Transcript src={src} id={messageId} shared={transcript} compact rail leading={muteControl} />
</div>

<style>
  .circle-player {
    --circle-controls-col:2; --circle-visual-col:1; --circle-text-align:start;
    --circle-action-bg:color-mix(in srgb,var(--fg) 12%,var(--bg-shell));
    --circle-action-fg:var(--fg-muted); --circle-action-radius:calc(12px * var(--rk,1));
    width:276px; max-width:100%; min-width:0; display:grid;
    grid-template-columns:minmax(0,1fr) 36px; column-gap:8px;
    transition:width 190ms cubic-bezier(.2,.8,.2,1);
  }
  .circle-player.expanded { width:344px; }
  .circle-player.outgoing {
    --circle-controls-col:1; --circle-visual-col:2; --circle-text-align:end;
    grid-template-columns:36px minmax(0,1fr);
  }
  .circle-visual { position:relative; width:100%; aspect-ratio:1; grid-column:var(--circle-visual-col); grid-row:1; }
  .circle-video-host { position:absolute; inset:8px; }
  .circle-video-host :global(.circle-vid) { width:100%; height:100%; border-radius:50%; object-fit:cover; background:#000; box-shadow:0 10px 24px -6px rgba(0,0,0,.35); }
  .circle-toggle { position:absolute; z-index:4; display:grid; place-items:center; border:1px solid #ffffff55; color:#fff; background:#071016b8; cursor:pointer; backdrop-filter:blur(8px); left:50%; top:50%; width:44px; height:44px; transform:translate(-50%,-50%); border-radius:50%; opacity:.93; }
  .circle-mute {
    display:grid; place-items:center; cursor:pointer; width:36px; height:36px; min-width:36px;
    padding:0; border:none; border-radius:var(--circle-action-radius);
    background:var(--circle-action-bg); color:var(--circle-action-fg);
  }
  .circle-toggle svg { width:20px; height:20px; fill:currentColor; }
  .circle-mute svg { width:17px; height:17px; fill:none; stroke:currentColor; stroke-width:1.8; stroke-linecap:round; stroke-linejoin:round; }
  .circle-toggle:focus-visible,.circle-mute:focus-visible { outline:2px solid var(--accent); outline-offset:2px; }
  @media (hover:hover) { .circle-toggle:hover { background:color-mix(in srgb,var(--accent) 45%,#071016); } }
  @media (prefers-reduced-motion:reduce) { .circle-toggle { backdrop-filter:none; } }
  .circle-ring { pointer-events:none; position:absolute; inset:0; width:100%; height:100%; overflow:visible; touch-action:none; user-select:none; outline:none; z-index:2; }
  .ring-hit { fill:none; stroke:rgba(0,0,0,.001); stroke-width:36; pointer-events:stroke; }
  .circle-ring:focus-visible { --circle-track-opacity:.28; --circle-buffer-opacity:.24; --circle-played-opacity:.94; --circle-head-opacity:1; }
  .circle-time { position:absolute; z-index:3; left:50%; bottom:14px; transform:translateX(-50%); padding:4px 8px; border:1px solid #ffffff30; border-radius:999px; color:#fff; background:#000b; box-shadow:0 2px 8px #0005; white-space:nowrap; font-size:11px; line-height:1; font-variant-numeric:tabular-nums; pointer-events:none; }
  .circle-time span { opacity:.65; }
  .circle-buffer-indicator { position:absolute; z-index:3; top:20px; right:20px; width:8px; height:8px; border-radius:50%; background:var(--accent); animation:circle-pulse .8s ease-in-out infinite alternate; pointer-events:none; }
  @keyframes circle-pulse { to { opacity:.3; } }
  @media (max-width:720px) { .circle-player { width:min(276px,calc(68vw + 44px)); } .circle-player.expanded { width:min(344px,calc(80vw + 44px)); } }
  @media (prefers-reduced-motion:reduce) { .circle-buffer-indicator,.circle-player { animation:none; transition:none; } }
</style>
