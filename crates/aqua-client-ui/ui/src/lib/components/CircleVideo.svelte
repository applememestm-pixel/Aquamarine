<script lang="ts">
  import type { Action } from "svelte/action";
  import { t } from "../i18n";
  import { formatMediaTime, seekTargetOnRing } from "../videoSeek";

  let { src, observe, onTap, onEnded }: {
    src: string;
    observe: Action<HTMLVideoElement, string>;
    onTap: (video: HTMLVideoElement) => void;
    onEnded: (video: HTMLVideoElement) => void;
  } = $props();

  let video: HTMLVideoElement;
  let ring: SVGSVGElement;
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
  const thumbAngle = $derived(playedPercent / 100 * Math.PI * 2 - Math.PI / 2);
  const thumbX = $derived(120 + 114 * Math.cos(thumbAngle));
  const thumbY = $derived(120 + 114 * Math.sin(thumbAngle));
</script>

<div class="circle-player">
  <div class="circle-visual">
    <!-- svelte-ignore a11y_media_has_caption -->
    <video class="circle-vid" use:observe={src} bind:this={video} loop playsinline preload="metadata" muted
      onclick={() => onTap(video)} onended={() => onEnded(video)} title={$t("Tap: play with sound / pause")}></video>
    <svg class="circle-ring" bind:this={ring} viewBox="0 0 240 240" role="slider" tabindex="0"
      aria-label={$t("Seek")} aria-valuemin="0" aria-valuemax={duration} aria-valuenow={current}
      aria-valuetext={`${fmt(current)} / ${fmt(duration)}`}
      onpointerdown={startSeek} onpointermove={moveSeek} onpointerup={finishSeek} onpointercancel={finishSeek} onkeydown={keySeek}>
      <circle class="ring-hit" cx="120" cy="120" r="114" />
      <circle class="ring-track" cx="120" cy="120" r="114" pathLength="1000" />
      <circle class="ring-buffered" cx="120" cy="120" r="114" pathLength="1000" style:stroke-dashoffset={1000 - bufferedPercent * 10} />
      <circle class="ring-played" class:dragging cx="120" cy="120" r="114" pathLength="1000" style:stroke-dashoffset={1000 - playedPercent * 10} />
      <circle class="ring-thumb" cx={thumbX} cy={thumbY} r="4.5" />
    </svg>
    <span class="circle-time" aria-live="off">{fmt(current)} <span>/</span> {fmt(duration)}</span>
    {#if buffering}<span class="circle-buffer-indicator" aria-label={$t("Loading")}></span>{/if}
  </div>
</div>

<style>
  .circle-player { width:232px; display:flex; flex-direction:column; }
  .circle-visual { position:relative; width:100%; aspect-ratio:1; flex:none; }
  .circle-vid { position:absolute; inset:8px; width:calc(100% - 16px); height:calc(100% - 16px); border-radius:50%; object-fit:cover; background:#000; box-shadow:0 0 0 3px color-mix(in srgb,var(--accent) 20%,transparent),0 10px 24px -6px rgba(0,0,0,.5); }
  .circle-vid:global(.live) { box-shadow:0 0 0 3px var(--accent); }
  .circle-ring { position:absolute; inset:0; width:100%; height:100%; overflow:visible; touch-action:none; user-select:none; outline:none; z-index:2; }
  .ring-hit { fill:none; stroke:rgba(0,0,0,.001); stroke-width:30; pointer-events:stroke; }
  .ring-track,.ring-buffered,.ring-played { fill:none; stroke-width:3.5; transform:rotate(-90deg); transform-origin:120px 120px; pointer-events:none; }
  .ring-track { stroke:color-mix(in srgb,var(--fg) 32%,transparent); }
  .ring-buffered,.ring-played { stroke-dasharray:1000; }
  .ring-buffered { stroke:color-mix(in srgb,var(--fg) 64%,transparent); stroke-linecap:round; }
  .ring-played { stroke:var(--accent); stroke-linecap:round; transition:stroke-dashoffset 90ms linear; }
  .ring-played.dragging { stroke-width:5; }
  .ring-thumb { fill:var(--accent); stroke:var(--bg-surface); stroke-width:2; pointer-events:none; }
  .circle-ring:focus-visible .ring-track { stroke:var(--accent); stroke-width:5; }
  .circle-time { position:absolute; z-index:3; left:50%; bottom:14px; transform:translateX(-50%); padding:4px 8px; border:1px solid #ffffff30; border-radius:999px; color:#fff; background:#000b; box-shadow:0 2px 8px #0005; white-space:nowrap; font-size:11px; line-height:1; font-variant-numeric:tabular-nums; pointer-events:none; }
  .circle-time span { opacity:.65; }
  .circle-buffer-indicator { position:absolute; z-index:3; top:20px; right:20px; width:8px; height:8px; border-radius:50%; background:var(--accent); animation:circle-pulse .8s ease-in-out infinite alternate; pointer-events:none; }
  @keyframes circle-pulse { to { opacity:.3; } }
  @media (max-width:720px) { .circle-player { width:min(232px,72vw); } }
  @media (prefers-reduced-motion:reduce) { .ring-played,.circle-buffer-indicator { animation:none; transition:none; } }
</style>
