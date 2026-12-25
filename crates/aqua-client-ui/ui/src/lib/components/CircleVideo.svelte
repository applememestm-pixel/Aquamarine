<script lang="ts">
  import type { Action } from "svelte/action";
  import { t } from "../i18n";
  import { formatMediaTime, seekTargetAt } from "../videoSeek";

  let { src, observe, onTap, onEnded }: {
    src: string;
    observe: Action<HTMLVideoElement, string>;
    onTap: (video: HTMLVideoElement) => void;
    onEnded: (video: HTMLVideoElement) => void;
  } = $props();

  let video: HTMLVideoElement;
  let track: HTMLDivElement;
  let current = $state(0);
  let duration = $state(0);
  let buffered = $state(0);
  let dragging = $state(false);
  let buffering = $state(false);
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
  }

  $effect(() => {
    if (!video) return;
    const update = () => sync();
    const waiting = () => { buffering = true; sync(); };
    const ready = () => { buffering = false; sync(); };
    for (const name of ["timeupdate", "loadedmetadata", "durationchange", "seeking", "seeked", "progress", "play", "pause", "ended"]) {
      video.addEventListener(name, update);
    }
    video.addEventListener("waiting", waiting);
    video.addEventListener("stalled", waiting);
    video.addEventListener("canplay", ready);
    video.addEventListener("canplaythrough", ready);
    sync();
    return () => {
      for (const name of ["timeupdate", "loadedmetadata", "durationchange", "seeking", "seeked", "progress", "play", "pause", "ended"]) {
        video.removeEventListener(name, update);
      }
      video.removeEventListener("waiting", waiting);
      video.removeEventListener("stalled", waiting);
      video.removeEventListener("canplay", ready);
      video.removeEventListener("canplaythrough", ready);
    };
  });

  function fmt(seconds: number) {
    return formatMediaTime(seconds);
  }

  function seekAt(clientX: number) {
    if (!video || !track || duration <= 0) return;
    const rect = track.getBoundingClientRect();
    const target = seekTargetAt(clientX, rect.left, rect.width, duration);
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
    try { track.setPointerCapture(event.pointerId); } catch { /* detached during a message update */ }
    seekAt(event.clientX);
  }

  function moveSeek(event: PointerEvent) {
    stopBubble(event);
    if (dragging && event.pointerId === activePointer) seekAt(event.clientX);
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
</script>

<div class="circle-player">
  <!-- svelte-ignore a11y_media_has_caption -->
  <video class="circle-vid" use:observe={src} bind:this={video} loop playsinline preload="metadata" muted
    onclick={() => onTap(video)} onended={() => onEnded(video)} title={$t("Tap: play with sound / pause")}></video>
  <div class="circle-seek" class:buffering aria-label={$t("Seek")}>
    <span class="circle-time" aria-live="off">{fmt(current)} <span>/</span> {fmt(duration)}</span>
    <div class="circle-track" bind:this={track} role="slider" tabindex="0" aria-label={$t("Seek")}
      aria-valuemin="0" aria-valuemax={duration} aria-valuenow={current} aria-valuetext={`${fmt(current)} / ${fmt(duration)}`}
      title={`${$t("Seek")} · ${fmt(current)} / ${fmt(duration)}`}
      onpointerdown={startSeek} onpointermove={moveSeek} onpointerup={finishSeek} onpointercancel={finishSeek} onkeydown={keySeek}>
      <span class="circle-buffered" style:width={`${bufferedPercent}%`}></span>
      <span class="circle-played" style:width={`${playedPercent}%`}></span>
      <span class="circle-thumb" style:left={`${playedPercent}%`}></span>
    </div>
    {#if buffering}<span class="circle-buffer-indicator" aria-label={$t("Loading")}></span>{/if}
  </div>
</div>

<style>
  .circle-player { width:220px; display:flex; flex-direction:column; gap:7px; }
  .circle-vid { width:220px; height:220px; border-radius:50%; object-fit:cover; background:#000; box-shadow:0 0 0 3px color-mix(in srgb,var(--accent) 20%,transparent),0 10px 24px -6px rgba(0,0,0,.5); }
  .circle-vid:global(.live) { box-shadow:0 0 0 3px var(--accent); }
  .circle-seek { position:relative; width:100%; box-sizing:border-box; display:grid; grid-template-columns:auto minmax(30px,1fr) auto; align-items:center; gap:7px; padding:5px 8px; border:1px solid color-mix(in srgb,var(--border-strong) 72%,transparent); border-radius:999px; color:var(--fg); background:color-mix(in srgb,var(--bg-surface) 92%,transparent); box-shadow:0 2px 8px #0003; font-variant-numeric:tabular-nums; }
  .circle-time { white-space:nowrap; font-size:10px; line-height:1; }
  .circle-time span { color:var(--fg-muted); }
  .circle-track { position:relative; height:20px; min-width:30px; display:flex; align-items:center; cursor:pointer; touch-action:none; user-select:none; outline:none; }
  .circle-track::before { content:""; position:absolute; inset-block-start:8px; inset-inline:0; height:4px; border-radius:4px; background:var(--bg-hover); }
  .circle-track:focus-visible::before { outline:2px solid var(--accent); outline-offset:3px; }
  .circle-buffered,.circle-played { position:absolute; inset-inline-start:0; inset-block-start:8px; height:4px; border-radius:4px; pointer-events:none; }
  .circle-buffered { background:color-mix(in srgb,var(--fg-muted) 58%,var(--bg-hover)); }
  .circle-played { background:var(--accent); }
  .circle-thumb { position:absolute; top:5px; width:10px; height:10px; margin-left:-5px; border-radius:50%; background:var(--accent); box-shadow:0 0 0 2px var(--bg-surface); pointer-events:none; }
  .circle-buffer-indicator { width:7px; height:7px; border-radius:50%; background:var(--accent); animation:circle-pulse .8s ease-in-out infinite alternate; }
  @keyframes circle-pulse { to { opacity:.3; } }
  @media (max-width:720px) { .circle-player { width:min(220px,68vw); } .circle-vid { width:100%; height:auto; aspect-ratio:1; } }
  @media (prefers-reduced-motion:reduce) { .circle-buffer-indicator { animation:none; } }
</style>
