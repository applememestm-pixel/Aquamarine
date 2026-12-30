<script module lang="ts">
  import { writable } from "svelte/store";
  import { resolveCapturePaths } from "../captureSeries";
  import type { CollageCount } from "../storyCollage";
  interface Ask { storyLayout?: { count: CollageCount | null }; series?: string[]; limit?: number; resolve: (path: string | null) => void; gallery: boolean }
  const pending = writable<Ask | null>(null);
  /**
   * The camera in the app (Telegram / AyuGram): tap the shutter for a
   * photo, hold it for a video. Resolves with the saved file's path (it
   * then goes through the usual send sheet: caption, compress, edit), or
   * null when closed.
   */
  export async function captureSession(limit = 10, gallery = false): Promise<string[]> {
    const series: string[] = [];
    const result = await new Promise<string | null>((resolve) => pending.set({resolve, gallery, series, limit}));
    return resolveCapturePaths(result, series);
  }
  export async function captureStorySession(): Promise<{paths: string[]; collageCount: CollageCount | null}> {
    const series: string[] = [];
    const storyLayout: {count: CollageCount | null} = {count:null};
    const result = await new Promise<string | null>((resolve) => pending.set({resolve, gallery:true, series, limit:10, storyLayout}));
    return {paths:resolveCapturePaths(result, series), collageCount:storyLayout.count};
  }
  export function openCamera(opts: { gallery?: boolean } = {}): Promise<string | null> {
    return new Promise((resolve) => pending.set({ resolve, gallery: !!opts.gallery }));
  }
</script>

<script lang="ts">
  import { t, tr } from "../i18n";
  import { api } from "../tauri";
  import { onBack } from "../back";
  import { startRecorder, VIDEO_TYPES, extFor } from "../recorder";
  import { IS_MOBILE } from "../platform";
  import { showToast } from "./Toast.svelte";
  import { appendCapturedPhoto } from "../captureSeries";

  let video = $state<HTMLVideoElement | null>(null);
  let stream: MediaStream | null = null;
  let facing = $state<"user" | "environment">(IS_MOBILE ? "environment" : "user");
  let err = $state("");
  let recording = $state(false);
  let secs = $state(0);
  let busy = $state(false);
  let sequence = $state(false);
  let storyCount = $state<CollageCount | null>(null);
  function setStoryLayout(count: CollageCount | null) {
    const session = $pending;
    if (!session?.storyLayout || taken || busy || recording) return;
    storyCount = count; session.storyLayout.count = count;
    session.limit = count ?? 10; sequence = count !== null;
  }
  let taken = $state(0);
  let flash = $state(false);
  let recorder: MediaRecorder | null = null;
  let chunks: Blob[] = [];
  let tick: ReturnType<typeof setInterval> | null = null;
  let holdT: ReturnType<typeof setTimeout> | null = null;
  let held = false;
  const MAX = 300;
  // ---- Dual camera (Telegram): the other camera in a small window ----
  let dual = $state(false);
  let video2 = $state<HTMLVideoElement | null>(null);
  let stream2: MediaStream | null = null;
  /** The small window's place (share of the screen, its top-left corner). */
  let pip = $state({ x: 0.04, y: 0.12 });
  let pipDrag: { id: number; dx: number; dy: number } | null = null;
  let mixer: { canvas: HTMLCanvasElement; raf: number } | null = null;

  /** Bumped by every start / stop: a camera that finishes opening after the
   *  window closed or the side was switched again is closed at once (it
   *  stayed on, the light too, until the app was killed). */
  let gen = 0;
  const drop = (s: MediaStream) => s.getTracks().forEach((x) => x.stop());
  async function start() {
    stop();
    const my = gen;
    err = "";
    try {
      // Full HD asked as a minimum of 720 lines too: some Android WebViews
      // otherwise hand out 176×144 / 320×240 (the "144p" story), and without
      // the microphone the second try used to ask for no size at all.
      // 30 fps at most: a 60 fps camera doubled the encoder's work for nothing.
      const vid: MediaTrackConstraints = { facingMode: { ideal: facing }, width: { ideal: 1920 }, height: { ideal: 1080 }, frameRate: { ideal: 30, max: 30 } };
      stream = await navigator.mediaDevices.getUserMedia({ video: vid, audio: true })
        .catch(() => navigator.mediaDevices.getUserMedia({ video: vid, audio: false }))
        .catch(() => navigator.mediaDevices.getUserMedia({ video: { facingMode: { ideal: facing } }, audio: false }));
      if (my !== gen) { drop(stream); return; }
      const tr0 = stream.getVideoTracks()[0];
      const st = tr0?.getSettings?.();
      if (tr0 && st && Math.min(st.width ?? 0, st.height ?? 0) < 720) {
        await tr0.applyConstraints({ width: { min: 1280, ideal: 1920 }, height: { min: 720, ideal: 1080 } }).catch(() => {});
      }
      if (video) { video.srcObject = stream; video.muted = true; void video.play().catch(() => {}); }
      // A black preview with the camera "in use" (some WebViews): no frames
      // after a moment — ask again with plain constraints.
      const mine = stream;
      setTimeout(async () => {
        if (stream !== mine || my !== gen || !video || video.videoWidth) return;
        try {
          // Only the main camera: the small second one keeps running.
          mine.getTracks().forEach((x) => x.stop());
          stream = null;
          const again = await navigator.mediaDevices.getUserMedia({ video: { facingMode: facing }, audio: true })
            .catch(() => navigator.mediaDevices.getUserMedia({ video: true, audio: false }));
          if (my !== gen) { drop(again); return; }
          stream = again;
          if (video) { video.srcObject = stream; void video.play().catch(() => {}); }
        } catch { /* the error above stays */ }
      }, 1500);
      if (dual) void startSecond();
    } catch (e) {
      const name = (e as DOMException)?.name;
      err = name === "NotAllowedError" ? tr("No access to the camera — allow it in the system settings")
        : name === "NotFoundError" ? tr("No camera found")
        : `${tr("Camera failed")}: ${e instanceof Error ? e.message : e}`;
    }
  }
  function stop() {
    gen++;
    stream?.getTracks().forEach((x) => x.stop());
    stream = null;
    stopSecond();
  }
  function stopSecond() {
    stream2?.getTracks().forEach((x) => x.stop());
    stream2 = null;
  }
  async function startSecond() {
    stopSecond();
    const my = gen;
    try {
      const s2 = await navigator.mediaDevices.getUserMedia({ video: { facingMode: { exact: facing === "user" ? "environment" : "user" }, width: { ideal: 720 }, height: { ideal: 720 } }, audio: false });
      if (my !== gen || !dual) { drop(s2); return; }
      stream2?.getTracks().forEach((x) => x.stop());
      stream2 = s2;
      if (video2) { video2.srcObject = stream2; video2.muted = true; void video2.play().catch(() => {}); }
    } catch {
      dual = false;
      showToast(tr("This device can't use both cameras at once"));
    }
  }
  function toggleDual() {
    dual = !dual;
    if (dual) void startSecond(); else stopSecond();
  }
  $effect(() => { if (video2 && stream2 && video2.srcObject !== stream2) { video2.srcObject = stream2; void video2.play().catch(() => {}); } });
  function pipDown(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const r = el.getBoundingClientRect();
    pipDrag = { id: e.pointerId, dx: e.clientX - r.left, dy: e.clientY - r.top };
    e.stopPropagation();
  }
  function pipMove(e: PointerEvent) {
    if (!pipDrag || e.pointerId !== pipDrag.id) return;
    const el = e.currentTarget as HTMLElement;
    pip = { x: Math.max(0, Math.min(1 - el.offsetWidth / innerWidth, (e.clientX - pipDrag.dx) / innerWidth)), y: Math.max(0, Math.min(1 - el.offsetHeight / innerHeight, (e.clientY - pipDrag.dy) / innerHeight)) };
  }
  function pipUp() { pipDrag = null; }
  /** Draw the screen as seen: the main camera filling it, the small one where it sits. */
  function compose(g: CanvasRenderingContext2D, w: number, h: number) {
    if (!video) return;
    const vw = video.videoWidth, vh = video.videoHeight;
    const k = Math.max(w / vw, h / vh);
    g.save();
    if (facing === "user") { g.translate(w, 0); g.scale(-1, 1); }
    g.drawImage(video, (w - vw * k) / 2, (h - vh * k) / 2, vw * k, vh * k);
    g.restore();
    if (dual && video2 && video2.videoWidth) {
      const pw = Math.round(w * 0.32), ph = Math.round(pw * 4 / 3);
      const px = Math.round(pip.x * w), py = Math.round(pip.y * h);
      const sw = video2.videoWidth, sh = video2.videoHeight, kk = Math.max(pw / sw, ph / sh);
      g.save();
      const rr = pw * 0.12;
      g.beginPath(); g.roundRect(px, py, pw, ph, rr); g.clip();
      if (facing !== "user") { g.translate(px * 2 + pw, 0); g.scale(-1, 1); }
      g.drawImage(video2, px + (pw - sw * kk) / 2, py + (ph - sh * kk) / 2, sw * kk, sh * kk);
      g.restore();
      g.lineWidth = Math.max(2, w / 220); g.strokeStyle = "rgba(255,255,255,.9)";
      g.beginPath(); g.roundRect(px, py, pw, ph, rr); g.stroke();
    }
  }
  $effect(() => {
    if (!$pending) return;
    void facing;
    if (video) void start();
    return () => stop();
  });
  $effect(() => { if ($pending) return onBack(() => finish(null)); });

  function finish(path: string | null) {
    const a = $pending;
    if (mixer) { cancelAnimationFrame(mixer.raf); mixer = null; }
    if (tick) { clearInterval(tick); tick = null; }
    if (holdT) { clearTimeout(holdT); holdT = null; }
    if (recording) { recording = false; try { recorder!.onstop = null; recorder?.stop(); } catch { /* gone */ } }
    stop();
    busy = false;
    secs = 0;
    taken = 0; sequence = false; storyCount = null;
    pending.set(null);
    a?.resolve(path);
  }
  const stamp = () => new Date().toISOString().replace(/[:.]/g, "-");

  async function photo() {
    const session = $pending;
    if (!session || !video || !video.videoWidth || busy) return;
    busy = true;
    flash = true;
    setTimeout(() => (flash = false), 180);
    const c = document.createElement("canvas");
    const g = c.getContext("2d")!;
    if (dual) {
      // Both cameras: the photo is the screen as it looks (portrait, the small window in place).
      const sc = 1920 / Math.max(innerWidth, innerHeight);
      c.width = Math.round(innerWidth * sc); c.height = Math.round(innerHeight * sc);
      compose(g, c.width, c.height);
    } else {
      c.width = video.videoWidth;
      c.height = video.videoHeight;
      // The front camera is shown mirrored; the photo is taken as people see you.
      g.drawImage(video, 0, 0);
    }
    const blob = await new Promise<Blob | null>((r) => c.toBlob(r, "image/jpeg", 0.92));
    if ($pending !== session) return;
    if (!blob) { busy = false; return; }
    try {
      const path = await api.saveTempFile(`photo-${stamp()}-${taken}.jpg`, Array.from(new Uint8Array(await blob.arrayBuffer())));
      if (session !== $pending) return;
      if (!sequence || !session.series) { finish(path); return; }
      const added = appendCapturedPhoto(session.series, path, session.limit ?? 10);
      session.series.splice(0, session.series.length, ...added.paths);
      taken = added.paths.length;
      busy = false;
      if (added.complete) finish(path);
    } catch (e) { err = String(e); busy = false; }
  }
  function record() {
    if (!stream) return;
    chunks = [];
    // Pieces go to disk as they come (tempAppend, raw bytes): no 40 MB cap,
    // no whole clip turned into a JSON array at the end (that froze the app).
    let file: string | null = null;
    let failed = false;
    let mime = "";
    let chain: Promise<void> = Promise.resolve();
    const onData = (b: Blob) => {
      chain = chain.then(async () => {
        if (failed) { chunks.push(b); return; }
        try {
          const bytes = new Uint8Array(await b.arrayBuffer());
          file = await api.tempAppend(bytes, file ? { path: file } : { name: `video-${stamp()}.${extFor(mime || b.type, "webm")}` });
        } catch {
          // This WebView can't send raw bytes: keep them, save at the end.
          failed = true;
          chunks.push(b);
        }
      });
    };
    try {
      let src = stream;
      if (dual) {
        // Both cameras: record a canvas drawn every frame, with the main stream's sound.
        const c = document.createElement("canvas");
        const w = 720, h = Math.round(720 * innerHeight / innerWidth / 2) * 2;
        c.width = w; c.height = h;
        const g = c.getContext("2d")!;
        const draw = () => { compose(g, w, h); if (mixer) mixer.raf = requestAnimationFrame(draw); };
        mixer = { canvas: c, raf: requestAnimationFrame(draw) };
        const cs = (c as HTMLCanvasElement & { captureStream: (fps: number) => MediaStream }).captureStream(30);
        stream.getAudioTracks().forEach((t0) => cs.addTrack(t0));
        src = cs;
      }
      const st = startRecorder(src, VIDEO_TYPES, onData, 1000, 5_000_000);
      recorder = st.recorder;
      mime = st.mime;
      recorder.onstop = async () => {
        if (mixer) { cancelAnimationFrame(mixer.raf); mixer = null; }
        busy = true;
        await chain;
        try {
          if (!failed && file) { finish(file); return; }
          const blob = new Blob(chunks, { type: mime || "video/webm" });
          if (!blob.size && !file) { recording = false; busy = false; return; }
          finish(await api.saveTempFile(`video-${stamp()}.${extFor(blob.type, "webm")}`, Array.from(new Uint8Array(await blob.arrayBuffer()))));
        } catch (e) { err = String(e); busy = false; }
      };
      recording = true;
      secs = 0;
      tick = setInterval(() => { secs += 1; if (secs >= MAX) stopRec(); }, 1000);
    } catch (e) { err = e instanceof Error ? e.message : String(e); }
  }
  function stopRec() {
    if (tick) { clearInterval(tick); tick = null; }
    recording = false;
    try { recorder?.stop(); } catch { /* gone */ }
  }
  function down(e: PointerEvent) {
    if (e.button !== 0 || busy) return;
    if (recording) { stopRec(); return; } // a tap while recording (locked) stops it
    held = false;
    if (sequence) return;
    holdT = setTimeout(() => { held = true; record(); }, 300);
  }
  function up() {
    if (holdT) { clearTimeout(holdT); holdT = null; }
    if (held) { held = false; if (recording) stopRec(); return; }
    if (!recording) void photo();
  }
  const fmt = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;

  // ---- The gallery (stories): bottom-left of the camera, like a phone's
  // camera app; a tap opens the grid with albums, like the chat's sheet ----
  type GalItem = { uri: string; mime: string; video: boolean; duration: number; thumb: string };
  type GalAlbum = { id: string; name: string; count: number; cover: string };
  let galOpen = $state(false);
  let galState = $state<"idle" | "ok" | "denied" | "none">("idle");
  let galItems = $state<GalItem[]>([]);
  let galAlbums = $state<GalAlbum[]>([]);
  let galAlbum = $state("");
  let galMenu = $state(false);
  /** The newest photo, on the gallery button. */
  let galThumb = $state("");
  const galName = (id: string) => (id === "" ? tr("All media") : id === "*video" ? tr("All videos") : galAlbums.find((a) => a.id === id)?.name || tr("Album"));
  let galAsked = 0;
  async function galLoad(limit = 120) {
    const mine = ++galAsked;
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const r = await invoke<{ granted: boolean; items: GalItem[] }>("gallery_recent", { limit, bucket: galAlbum });
      // An older album's answer arriving late doesn't overwrite the new one.
      if (mine !== galAsked) return;
      galState = r.granted ? "ok" : "denied";
      galItems = r.items ?? [];
      if (!galAlbum && galItems[0]?.thumb) galThumb = galItems[0].thumb;
    } catch { galState = "none"; galItems = []; }
  }
  $effect(() => { if ($pending?.gallery) { galThumb = ""; galAlbum = ""; galItems = []; void galLoad(1); } });
  async function galShow() {
    if (recording || busy) return;
    // No phone gallery here (desktop): the system picker.
    if (galState === "none") return void galSystem();
    galOpen = true;
    galMenu = false;
    void galLoad();
    try { const { invoke } = await import("@tauri-apps/api/core"); galAlbums = (await invoke<{ albums: GalAlbum[] }>("gallery_albums")).albums ?? []; } catch { galAlbums = []; }
  }
  async function galAsk() {
    try { const { invoke } = await import("@tauri-apps/api/core"); await invoke("gallery_ask"); } catch { /* not here */ }
    for (const ms of [800, 1800, 3500]) { await new Promise((r) => setTimeout(r, ms)); await galLoad(); if (galState === "ok") break; }
  }
  function galPickAlbum(id: string) {
    galMenu = false;
    if (id === galAlbum) return;
    galAlbum = id;
    galItems = [];
    void galLoad();
  }
  async function galSystem() {
    try {
      const { openFileDialog } = await import("../dialog");
      const r = await openFileDialog({ multiple: false, directory: false, title: tr("Add a story"),
        filters: [{ name: tr("Photo or video"), extensions: ["jpg", "jpeg", "png", "webp", "gif", "mp4", "webm", "mov", "m4v"] }] });
      const path = Array.isArray(r) ? (r[0] ?? null) : (r as string | null);
      if (path) { galOpen = false; finish(String(path)); }
    } catch { /* closed */ }
  }
  $effect(() => { if (galOpen) return onBack(() => { if (galMenu) galMenu = false; else galOpen = false; }); });
  $effect(() => { if (!$pending) galOpen = false; });
</script>

{#if $pending}
  <div class="cam" data-phone-full data-own-back role="dialog" aria-modal="true" aria-label={$t("Camera")}>
    <!-- svelte-ignore a11y_media_has_caption -->
    <video bind:this={video} class:mirror={facing === "user"} playsinline autoplay muted></video>
    {#if dual}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="pip" style:left="{pip.x * 100}%" style:top="{pip.y * 100}%" onpointerdown={pipDown} onpointermove={pipMove} onpointerup={pipUp} onpointercancel={pipUp}>
        <!-- svelte-ignore a11y_media_has_caption -->
        <video bind:this={video2} class:mirror={facing !== "user"} playsinline autoplay muted></video>
      </div>
    {/if}
    {#if flash}<div class="flash"></div>{/if}
    <div class="top">
      <button class="ic" data-x data-keep-x onclick={() => finish(null)} aria-label={$t("Close")}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M6 6l12 12M18 6 6 18"/></svg>
      </button>
      {#if recording}<span class="rec"><i></i>{fmt(secs)}</span>{/if}
      <span class="right">
      {#if $pending.storyLayout && !taken && !recording}
        <span class="story-layout" role="group" aria-label={$t("Story layout")}>
          <button class:on={storyCount === null} aria-pressed={storyCount === null} disabled={busy} onclick={() => setStoryLayout(null)}>{$t("Separate")}</button>
          {#each [2, 3, 4] as count}
            <button class:on={storyCount === count} aria-pressed={storyCount === count} disabled={busy} aria-label={`${$t("Collage")} ${count}`} onclick={() => setStoryLayout(count as CollageCount)}>{count}</button>
          {/each}
        </span>
      {/if}
      {#if $pending.series && ($pending.limit ?? 0) > 1 && !recording && (!storyCount || taken > 0)}
        <button class="series" disabled={busy} aria-pressed={sequence} onclick={() => {
          if (taken) finish($pending?.series?.[0] ?? null); else sequence = !sequence;
        }}>{taken ? $t("Done") + " · " + taken : navigator.language.startsWith("ru") ? "Серия" : "Multi-shot"}</button>
      {/if}
      {#if IS_MOBILE}
        <button class="ic" class:on={dual} disabled={recording} onclick={toggleDual} aria-pressed={dual} aria-label={$t("Both cameras")} title={$t("Both cameras")}>
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2.5" y="5" width="13" height="14" rx="2.5"/><rect x="12" y="9" width="9.5" height="10" rx="2.2" fill="currentColor" fill-opacity=".25"/><circle cx="9" cy="10.5" r="2.2"/></svg>
        </button>
      {/if}
      </span>
    </div>
    {#if err}<div class="err">{err}</div>{/if}
    <div class="bottom">
      <span class="hint">{sequence ? (navigator.language.startsWith("ru") ? "Снимайте по одному кадру" : "Tap for each photo") : $t(recording ? "Release or tap to stop" : "Tap for a photo, hold for a video")}</span>
      <!-- As in a phone's camera: the gallery on one side, the shutter, switching cameras on the other. -->
      <div class="row">
        <span class="side">
          {#if $pending.gallery && !sequence}
            <button class="gal-btn" disabled={recording} onclick={galShow} aria-label={$t("Gallery")} title={$t("Gallery")}>
              {#if galThumb}<img src={galThumb} alt="" />{:else}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="3"/><circle cx="9" cy="10" r="2"/><path d="M21 16l-5-5-9 9"/></svg>{/if}
            </button>
          {/if}
        </span>
        <button class="shutter" class:recording disabled={!!err || busy} aria-label={$t("Take a photo")}
          onpointerdown={down} onpointerup={up} onpointercancel={up} oncontextmenu={(e) => e.preventDefault()}><i></i></button>
        <span class="side">
          <button class="ic flip" disabled={recording} onclick={() => (facing = facing === "user" ? "environment" : "user")} aria-label={$t("Switch camera")} title={$t("Switch camera")}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 15.5-6.2L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-15.5 6.2L3 16"/><path d="M3 21v-5h5"/></svg>
          </button>
        </span>
      </div>
    </div>
    {#if galOpen}
      <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
      <div class="g-scrim" onclick={() => (galOpen = false)}></div>
      <div class="g-sheet" role="dialog" aria-label={$t("Gallery")}>
        <div class="g-bar">
          <button class="g-close" onclick={() => (galOpen = false)} aria-label={$t("Close")}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M6 6l12 12M18 6 6 18"/></svg>
          </button>
          <button class="g-album" class:open={galMenu} disabled={galAlbums.length < 2} onclick={() => (galMenu = !galMenu)}>
            <span>{galName(galAlbum)}</span>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>
          </button>
        </div>
        {#if galMenu}
          <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
          <div class="g-veil" onclick={() => (galMenu = false)}></div>
          <div class="g-albums" role="listbox" aria-label={$t("Albums")}>
            {#each galAlbums as a (a.id)}
              <button class="g-alb" class:on={a.id === galAlbum} role="option" aria-selected={a.id === galAlbum} onclick={() => galPickAlbum(a.id)}>
                <span class="g-alb-cover">{#if a.cover}<img src={a.cover} alt="" />{/if}</span>
                <span class="g-alb-name">{galName(a.id)}</span>
                <span class="g-alb-n">{a.count}</span>
              </button>
            {/each}
          </div>
        {/if}
        <div class="g-grid">
          <button class="g-tile g-pick" onclick={galSystem}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>
            <span>{$t("Files")}</span>
          </button>
          {#if galState === "denied"}
            <button class="g-tile g-pick g-allow" onclick={galAsk}><span>{$t("Allow access to photos")}</span></button>
          {/if}
          {#each galItems as g (g.uri)}
            <button class="g-tile" onclick={() => { galOpen = false; finish(g.uri); }}>
              {#if g.thumb}<img src={g.thumb} alt="" loading="lazy" decoding="async" />{/if}
              {#if g.video}<span class="g-dur">{fmt(Math.round((g.duration || 0) / 1000))}</span>{/if}
            </button>
          {/each}
        </div>
      </div>
    {/if}
  </div>
{/if}

<style>
  .cam { position: fixed; inset: 0; z-index: 10095; background: #000; color: #fff; display: flex; flex-direction: column; justify-content: space-between; touch-action: none; user-select: none; }
  /* Telegram: the camera slides up smoothly from the sheet instead of
     popping in black while the sensor starts. */
  .cam { animation: cam-in .34s cubic-bezier(.22,1,.36,1); }
  @keyframes cam-in { from { transform: translateY(40%) scale(.96); opacity: 0; border-radius: calc(24px * var(--rk, 1)); } }
  @media (prefers-reduced-motion: reduce) { .cam { animation: none; } }
  video { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; background: #000; }
  :global(html:not(.phone)) video { object-fit: contain; }
  video.mirror { transform: scaleX(-1); }
  .flash { position: absolute; inset: 0; background: #fff; opacity: .7; pointer-events: none; animation: fl .18s ease-out forwards; }
  @keyframes fl { to { opacity: 0; } }
  .top { position: relative; display: flex; align-items: center; justify-content: space-between; padding: calc(12px + var(--sat, env(safe-area-inset-top, 0px))) 14px 12px;
    background: linear-gradient(rgba(0,0,0,.45), transparent); }
  .ic { width: 42px; height: 42px; border-radius: 50%; border: none; display: grid; place-items: center; color: #fff; background: rgba(0,0,0,.35); cursor: pointer; }
  .ic:disabled { opacity: .35; }
  .ic.on { background: #fff; color: #000; }
  .right { display: flex; gap: 6px; align-items:center; }
  .story-layout { display:flex; gap:3px; padding:3px; border-radius:18px; background:rgba(0,0,0,.5); }
  .story-layout button { border:0; border-radius:14px; color:#fff; background:transparent; font:inherit; font-size:12px; padding:7px 8px; }
  .story-layout button.on { background:#fff; color:#222; }
  .pip { position: absolute; z-index: 2; width: 32%; aspect-ratio: 3 / 4; border-radius: calc(16px * var(--rk, 1)); overflow: hidden; border: 2px solid rgba(255,255,255,.9);
    box-shadow: 0 10px 30px -10px rgba(0,0,0,.7); touch-action: none; cursor: grab; animation: pip-in .25s cubic-bezier(.2,1.1,.3,1); }
  .pip video { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  @keyframes pip-in { from { transform: scale(.6); opacity: 0; } }
  .ic svg { width: 22px; height: 22px; }
  .rec { display: flex; align-items: center; gap: 7px; font: 700 15px var(--font-ui, inherit); font-variant-numeric: tabular-nums; padding: 5px 12px; border-radius: calc(14px * var(--rk, 1)); background: rgba(0,0,0,.45); }
  .rec i { width: 9px; height: 9px; border-radius: 50%; background: #ff3b30; animation: blink 1s steps(2) infinite; }
  @keyframes blink { 50% { opacity: 0; } }
  .err { position: relative; margin: 0 20px; padding: 12px 14px; border-radius: calc(12px * var(--rk, 1)); background: rgba(0,0,0,.6); font-size: 14px; text-align: center; }
  .bottom { position: relative; display: flex; flex-direction: column; align-items: center; gap: 14px; padding: 20px 0 calc(28px + var(--sab, env(safe-area-inset-bottom, 0px)));
    background: linear-gradient(transparent, rgba(0,0,0,.5)); }
  .hint { font-size: 13px; opacity: .85; text-shadow: 0 1px 3px rgba(0,0,0,.6); }
  .shutter { width: 76px; height: 76px; border-radius: 50%; border: 4px solid #fff; background: transparent; padding: 0; display: grid; place-items: center; cursor: pointer; transition: transform .15s ease; }
  .shutter i { width: 60px; height: 60px; border-radius: 50%; background: #fff; transition: all .2s cubic-bezier(.2,.9,.3,1.2); }
  .shutter:active { transform: scale(.94); }
  .shutter.recording { transform: scale(1.12); border-color: rgba(255,255,255,.7); }
  .shutter.recording i { width: 30px; height: 30px; border-radius: calc(8px * var(--rk, 1)); background: #ff3b30; }
  .shutter:disabled { opacity: .45; }
  .row { display: flex; align-items: center; justify-content: space-between; width: 100%; padding: 0 34px; box-sizing: border-box; }
  .side { width: 52px; height: 52px; display: grid; place-items: center; }
  .ic.flip { width: 48px; height: 48px; }
  .ic.flip svg { width: 24px; height: 24px; }
  .gal-btn { width: 50px; height: 50px; padding: 0; border: 2px solid rgba(255,255,255,.9); border-radius: calc(12px * var(--rk, 1)); overflow: hidden; background: rgba(0,0,0,.35); color: #fff; display: grid; place-items: center; cursor: pointer; }
  .gal-btn img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .gal-btn svg { width: 24px; height: 24px; }
  .gal-btn:disabled { opacity: .35; }
  /* The gallery: the chat's attach sheet (ChatWindow .ap-*), in the theme's colours. */
  .g-scrim { position: absolute; inset: 0; z-index: 5; background: rgba(0,0,0,.35); animation: g-fade .25s ease; }
  @keyframes g-fade { from { opacity: 0; } }
  .g-sheet { position: absolute; left: 0; right: 0; bottom: 0; z-index: 6; height: calc(100dvh - 28px - var(--sat, env(safe-area-inset-top, 0px)));
    display: flex; flex-direction: column; background: var(--bg-surface); color: var(--fg); border-radius: calc(26px * var(--rk, 1)) calc(26px * var(--rk, 1)) 0 0;
    border-top: 1px solid var(--border); animation: g-up .32s cubic-bezier(.22,1,.36,1); touch-action: pan-y; }
  @keyframes g-up { from { transform: translateY(100%); } }
  .g-bar { display: flex; align-items: center; gap: 6px; padding: 10px 12px 8px 8px; min-height: 44px; flex-shrink: 0; }
  .g-close { width: 40px; height: 40px; border-radius: 50%; border: none; background: transparent; color: var(--fg-muted); display: grid; place-items: center; }
  .g-close svg { width: 20px; height: 20px; }
  .g-album { display: inline-flex; align-items: center; gap: 6px; border: none; background: transparent; color: var(--fg); font: 700 18px var(--font-ui, inherit); padding: 6px 10px; border-radius: calc(14px * var(--rk, 1)); min-width: 0; }
  .g-album span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .g-album svg { width: 18px; height: 18px; color: var(--fg-muted); transition: transform .25s cubic-bezier(.22,1,.36,1); }
  .g-album.open svg { transform: rotate(180deg); }
  .g-album:disabled { opacity: 1; }
  .g-album:disabled svg { display: none; }
  .g-veil { position: absolute; inset: 0; z-index: 3; }
  .g-albums { position: absolute; z-index: 4; top: 60px; left: 10px; width: min(330px, calc(100% - 20px)); max-height: min(60dvh, 480px); overflow-y: auto; padding: 6px;
    border-radius: calc(20px * var(--rk, 1)); border: 1px solid var(--border-strong); background: color-mix(in srgb, var(--bg-surface) 82%, transparent);
    backdrop-filter: blur(22px) saturate(1.5); -webkit-backdrop-filter: blur(22px) saturate(1.5); }
  .g-alb { display: flex; align-items: center; gap: 14px; width: 100%; padding: 7px 10px 7px 7px; border: none; border-radius: calc(14px * var(--rk, 1)); background: transparent; color: var(--fg); text-align: left; font: 500 16px var(--font-ui, inherit); }
  .g-alb.on, .g-alb:active { background: var(--accent-soft); }
  .g-alb-cover { width: 46px; height: 46px; border-radius: calc(10px * var(--rk, 1)); overflow: hidden; flex-shrink: 0; background: var(--bg-surface-2); }
  .g-alb-cover img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .g-alb-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .g-alb-n { color: var(--fg-dim); font-size: 14px; font-variant-numeric: tabular-nums; }
  .g-grid { flex: 1; min-height: 0; overflow-y: auto; overscroll-behavior: contain; display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); grid-auto-rows: max-content;
    gap: 3px; padding: 0 3px calc(12px + var(--sab, env(safe-area-inset-bottom, 0px))); align-content: start; }
  .g-tile { position: relative; aspect-ratio: 1 / 1; width: 100%; border: none; padding: 0; overflow: hidden; background: var(--bg-surface-2); color: var(--fg-muted); border-radius: calc(4px * var(--rk, 1)); cursor: pointer; }
  .g-tile img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; display: block; }
  .g-pick { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 6px; font-size: 13px; font-weight: 600; }
  .g-pick svg { width: 34px; height: 34px; }
  .g-allow { color: var(--accent); padding: 8px; text-align: center; }
  .g-dur { position: absolute; left: 6px; bottom: 6px; font-size: 11px; font-weight: 700; color: #fff; background: rgba(0,0,0,.5); padding: 1px 6px; border-radius: calc(8px * var(--rk, 1)); }
  .series { border:0; border-radius:22px; background:var(--bg-surface); color:var(--fg); padding:10px 14px; font:inherit; }
  .series[aria-pressed=true] { background:var(--accent); color:var(--bg-shell); }
</style>
