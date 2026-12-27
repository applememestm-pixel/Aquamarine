<script lang="ts">
  import { onMount, tick } from "svelte";
  import { get } from "svelte/store";
  import { t } from "../i18n";
  import { activeId, activeTab, info, selectChat } from "../stores";
  import { locked } from "../lock";
  import { groupMap } from "../groups";
  import { noShare } from "../noShare";
  import { chatLocks } from "../chatLocks";
  import { floatingCircle, setCircleContext, setCircleFloatHost, stopCircle, toggleCircle, resumeSelectedCircleWithSound } from "../circleSession";
  import { callState } from "./CallModal.svelte";
  import { groupCall } from "../groupCall";
  import { playerPaused } from "../player";
  import { settingsOpen } from "../panels/settings";
  import CircleRingVisual from "./CircleRingVisual.svelte";
  import { formatMediaTime, seekTargetOnRing } from "../videoSeek";
  import { circleTouchBoundary } from "../circleGesture";
  let host: HTMLDivElement;
  let routeTick = $state(0);
  let paused = $state(true);
  let current = $state(0);
  let duration = $state(0);
  let dragging = $state(false);
  let ring = $state<SVGSVGElement>();
  let seekPointer: number | null = null;
  let seekVideo: HTMLVideoElement | null = null;
  let resumeAfterSeek = false;
  let played = $state(0);
  let buffered = $state(0);
  let returning = false;
  onMount(() => {
    setCircleFloatHost(host);
    const observer = new MutationObserver(() => routeTick++);
    observer.observe(document.body, { attributes: true, attributeFilter: ["class"] });
    const resize = () => routeTick++;
    window.addEventListener("resize", resize);
    const bridge = window as Window & { __aquaCircleVolumeKey?: () => boolean };
    const onVolumeKey = () => {
      const call = get(callState).kind;
      if (get(locked) || get(settingsOpen) || (call !== "idle" && call !== "ended") ||
          get(groupCall) || !get(playerPaused)) return false;
      return resumeSelectedCircleWithSound();
    };
    bridge.__aquaCircleVolumeKey = onVolumeKey;
    return () => {
      observer.disconnect(); window.removeEventListener("resize", resize);
      if (bridge.__aquaCircleVolumeKey === onVolumeKey) delete bridge.__aquaCircleVolumeKey;
      stopCircle(); setCircleFloatHost(null);
    };
  });
  $effect(() => {
    void routeTick;
    const profile = $info;
    const key = profile?.registered && profile.username ? JSON.stringify([profile.server_url, profile.username, profile.data_dir]) : "";
    const mobile = window.matchMedia("(max-width:720px)").matches;
    const showing = $activeTab === "chats" && (!mobile || (document.body.classList.contains("chat-open") && !document.body.classList.contains("chat-exiting")));
    setCircleContext(key, showing ? $activeId : "", !!key && !$locked);
  });
  $effect(() => {
    const note = $floatingCircle;
    if (!note) return;
    const group = $groupMap[note.chatId];
    if ($noShare.has(note.chatId) || $chatLocks[note.chatId] || group?.settings.protected_content || group?.settings.ttl) stopCircle();
  });
  $effect(() => {
    const video = $floatingCircle?.video;
    if (!video) return;
    const sync = () => {
      paused = video.paused || video.ended;
      duration = Number.isFinite(video.duration) && video.duration > 0 ? video.duration : 0;
      current = Number.isFinite(video.currentTime) ? Math.max(0, video.currentTime) : 0;
      played = duration ? current / duration * 100 : 0;
      try { buffered = duration && video.buffered.length ? video.buffered.end(video.buffered.length - 1) / duration * 100 : 0; }
      catch { buffered = 0; }
    };
    const events = ["timeupdate", "loadedmetadata", "durationchange", "progress", "seeking", "seeked", "play", "pause", "ended"];
    sync();
    for (const event of events) video.addEventListener(event, sync);
    return () => {
      for (const event of events) video.removeEventListener(event, sync);
      if (seekVideo === video) { dragging = false; seekPointer = null; seekVideo = null; resumeAfterSeek = false; }
    };
  });
  function seekAt(e: PointerEvent) {
    if (!seekVideo || seekVideo !== $floatingCircle?.video || !ring || duration <= 0) return;
    const rect = ring.getBoundingClientRect();
    const target = seekTargetOnRing(e.clientX, e.clientY, rect.left, rect.top, rect.width, rect.height, duration);
    if (target === null) return;
    try {
      seekVideo.currentTime = target;
      current = target;
      played = target / duration * 100;
    } catch { /* metadata or seekable range is not ready */ }
  }
  function startSeek(e: PointerEvent) {
    e.preventDefault(); e.stopPropagation();
    const video = $floatingCircle?.video;
    if (!video || !ring || duration <= 0 || !e.isPrimary || (e.pointerType === "mouse" && e.button !== 0)) return;
    seekPointer = e.pointerId; seekVideo = video; dragging = true;
    resumeAfterSeek = !video.paused && !video.ended;
    if (resumeAfterSeek) video.pause();
    try { ring.setPointerCapture(e.pointerId); } catch { /* floating session already closed */ }
    seekAt(e);
  }
  function moveSeek(e: PointerEvent) {
    e.preventDefault(); e.stopPropagation();
    if (dragging && e.pointerId === seekPointer) seekAt(e);
  }
  function finishSeek(e: PointerEvent) {
    e.preventDefault(); e.stopPropagation();
    if (!dragging || e.pointerId !== seekPointer) return;
    dragging = false; seekPointer = null;
    const video = seekVideo; seekVideo = null;
    if (resumeAfterSeek && video && video === $floatingCircle?.video && !video.ended) void video.play().catch(() => {});
    resumeAfterSeek = false;
  }
  function keySeek(e: KeyboardEvent) {
    const video = $floatingCircle?.video;
    if (!video || duration <= 0) return;
    const step = e.shiftKey ? 10 : 5;
    let target: number | undefined;
    if (e.key === "ArrowLeft" || e.key === "ArrowDown") target = current - step;
    else if (e.key === "ArrowRight" || e.key === "ArrowUp") target = current + step;
    else if (e.key === "Home") target = 0;
    else if (e.key === "End") target = duration;
    if (target === undefined) return;
    e.preventDefault(); e.stopPropagation();
    const wasPlaying = !video.paused && !video.ended;
    video.currentTime = Math.max(0, Math.min(duration, target));
    if (wasPlaying) void video.play().catch(() => {});
  }
  let pos = $state<{x:number;y:number}|null>(null);
  let gesture: {id:number;x:number;y:number;left:number;top:number;t:number;drag:boolean}|null=null;
  let skipClick=false;
  const clamp=(v:number,max:number)=>Math.max(6,Math.min(v,max-138));
  function down(e:PointerEvent) {
    if (!e.isPrimary || e.button!==0) return;
    e.stopPropagation();
    const el=e.currentTarget as HTMLButtonElement, r=el.getBoundingClientRect();
    skipClick=false;
    gesture={id:e.pointerId,x:e.clientX,y:e.clientY,left:r.left,top:r.top,t:e.timeStamp,drag:false};
    try { el.setPointerCapture(e.pointerId); } catch { /* detached session */ }
  }
  function move(e:PointerEvent) {
    const g=gesture;if(!g || g.id!==e.pointerId)return;
    e.stopPropagation();
    const dx=e.clientX-g.x,dy=e.clientY-g.y;
    if(!g.drag && Math.hypot(dx,dy)<7)return;
    g.drag=true;pos={x:clamp(g.left+dx,innerWidth),y:clamp(g.top+dy,innerHeight)};
  }
  function up(e:PointerEvent) {
    const g=gesture;if(!g || g.id!==e.pointerId)return;
    e.stopPropagation();
    move(e);gesture=null;skipClick=g.drag;
    const dx=e.clientX-g.x,dy=e.clientY-g.y;
    const ax=Math.abs(dx), ay=Math.abs(dy), elapsed=Math.max(1,e.timeStamp-g.t);
    const horizontal=ax>1.35*ay && (dx<0 ? g.left+dx < -12 : g.left+132+dx > innerWidth+12);
    const vertical=ay>1.35*ax && (dy<0 ? g.top+dy < -12 : g.top+132+dy > innerHeight+12);
    if(g.drag && Math.max(ax,ay)>56 && Math.max(ax,ay)/elapsed>.48 && (horizontal||vertical)) {
      stopCircle();pos=null;
    }
  }
  function layout(){if(pos)pos={x:clamp(pos.x,innerWidth),y:clamp(pos.y,innerHeight)};}
  function toggleBody(e: MouseEvent) {
    if (skipClick && e.detail !== 0) { skipClick=false; return; }
    skipClick=false;
    if ($floatingCircle) toggleCircle($floatingCircle.video);
  }
  function escapeClose(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    e.preventDefault(); e.stopPropagation(); stopCircle(); pos=null;
  }
  async function returnToChat() {
    const note = $floatingCircle;
    if (!note || returning) return;
    returning = true;
    try {
      activeTab.set("chats");
      await selectChat(note.chatId);
      await tick();
      window.dispatchEvent(new CustomEvent("aqua:circle-jump", { detail: { chatId: note.chatId, messageId: note.messageId } }));
    } finally { returning = false; }
  }
</script>

<svelte:window onresize={layout} />
<div style:left={pos ? pos.x+"px" : undefined} style:top={pos ? pos.y+"px" : undefined} class="floating-circle" class:visible={!!$floatingCircle} aria-hidden={!$floatingCircle} data-circle-gesture use:circleTouchBoundary
  oncontextmenu={(event) => { event.preventDefault(); event.stopPropagation(); }}>
  <button class="floating-toggle" type="button" onpointerdown={down} onpointermove={move} onpointerup={up}
    onpointercancel={()=>{gesture=null;skipClick=true;}} onclick={toggleBody} onkeydown={escapeClose}
    aria-label={$t(paused ? "Play" : "Pause")} aria-pressed={!paused} tabindex={$floatingCircle ? 0 : -1}>
    <div class="video-host" bind:this={host}></div>
    {#if $floatingCircle && paused}
      <span class="paused-glyph" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M8 5v14l11-7z" /></svg></span>
    {/if}
  </button>
  {#if $floatingCircle}
    <svg class="floating-ring" bind:this={ring} viewBox="0 0 240 240" role="slider" tabindex="0"
      aria-label={$t("Seek")} aria-valuemin="0" aria-valuemax={duration} aria-valuenow={current}
      aria-valuetext={`${formatMediaTime(current)} / ${formatMediaTime(duration)}`}
      onpointerdown={startSeek} onpointermove={moveSeek} onpointerup={finishSeek} onpointercancel={finishSeek} onkeydown={(e)=>{if(e.key==="Escape")escapeClose(e);else keySeek(e);}}>
      <circle class="ring-hit" cx="120" cy="120" r="114" />
      <CircleRingVisual {played} {buffered} bright={paused} {dragging} headRadius={6.7} />
    </svg>
    <button type="button" class="return" aria-label={$t("Open chat")} title={$t("Open chat")} onclick={returnToChat} onkeydown={escapeClose}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 17 17 7m-8 0h8v8M5 8v11h11" /></svg>
    </button>
  {/if}
</div>

<style>
  .floating-circle { position:fixed; right:calc(16px + env(safe-area-inset-right,0px)); bottom:calc(86px + env(safe-area-inset-bottom,0px)); z-index:110; width:132px; height:132px; display:none; }
  .floating-circle.visible { display:block; animation:appear 170ms cubic-bezier(.2,.8,.2,1); }
  .floating-toggle { touch-action:none; user-select:none; position:relative; width:100%; height:100%; padding:0; border:4px solid transparent; background:var(--bg-shell); border-radius:50%; overflow:hidden; box-shadow:0 8px 25px #0006; cursor:pointer; }
  .paused-glyph { position:absolute; left:50%;top:50%;transform:translate(-50%,-50%); width:32px;height:32px; border-radius:50%; background:#071016b8; color:white; display:grid; place-items:center; pointer-events:none; }
  .paused-glyph svg { width:18px;height:18px; fill:currentColor; }
  .video-host { width:100%; height:100%; pointer-events:none; }
  .video-host :global(.circle-vid) { width:100%; height:100%; display:block; object-fit:cover; background:#000; }
  .floating-ring { position:absolute; inset:0; width:100%; height:100%; pointer-events:none; overflow:visible; touch-action:none; user-select:none; outline:none; }
  .ring-hit { fill:none; stroke:rgba(0,0,0,.001); stroke-width:36; pointer-events:stroke; }
  .floating-ring:focus-visible { --circle-track-opacity:.28; --circle-buffer-opacity:.24; --circle-played-opacity:.94; --circle-head-opacity:1; }
  .return { position:absolute; top:-3px; right:-3px; width:32px; height:32px; border-radius:50%; border:2px solid var(--bg-shell); background:var(--bg-surface); color:var(--fg-muted); display:grid; place-items:center; padding:0; box-shadow:0 3px 10px #0004; cursor:pointer; }
  .return svg { width:17px;height:17px; fill:none; stroke:currentColor; stroke-width:1.8; stroke-linecap:round; stroke-linejoin:round; }
  .return:focus-visible,.floating-toggle:focus-visible { outline:2px solid var(--accent); outline-offset:2px; }
  @keyframes appear { from { opacity:0; transform:scale(.84); } }
  @media(prefers-reduced-motion:reduce) { .floating-circle.visible { animation:none; } }
</style>
