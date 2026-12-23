<script lang="ts">
  import { onBack } from "../back";
  import { t, tr } from "../i18n";
  import { api } from "../tauri";
  import { icons } from "../icons";
  import { fmtDuration, streamSrc } from "../media";
  import { closeVideoEditor, videoEditorState } from "../panels/photoEditor";
  import { IS_ANDROID } from "../platform";
  import { loadActiveMessages } from "../stores";
  import { showToast } from "./Toast.svelte";

  let video: HTMLVideoElement | undefined = $state();
  let caption = $state("");
  let start = $state(0);
  let end = $state(0);
  let duration = $state(0);
  let playhead = $state(0);
  let tone = $state(0);
  let stamp = $state("");
  const filters = ["none", "contrast(1.1) saturate(1.4)", "grayscale(1)", "sepia(.5)"];
  let playing = $state(false);
  let mute = $state(false);
  let rotation = $state(0);
  let processing = $state(false);
  let failed = $state(false);
  let stageWidth = $state(0);
  let stageHeight = $state(0);
  let videoWidth = $state(0);
  let videoHeight = $state(0);
  const fit = $derived(videoWidth && videoHeight
    ? Math.min(stageWidth / (rotation % 180 ? videoHeight : videoWidth),
      stageHeight / (rotation % 180 ? videoWidth : videoHeight), 1)
    : 0);

  $effect(() => {
    const request = $videoEditorState;
    if (!request) return;
    tone = 0; stamp = "";
    caption = request.caption;
    start = end = duration = playhead = rotation = videoWidth = videoHeight = 0;
    mute = playing = processing = failed = false;
    return onBack(cancel);
  });

  function filmstrip(canvas: HTMLCanvasElement, source: string) {
    const sample = document.createElement("video");
    sample.muted = true;
    sample.preload = "metadata";
    sample.playsInline = true;
    const stream = streamSrc(sample, source);
    const ctx = canvas.getContext("2d");
    const frames = 7;
    let index = 0;
    function nextFrame() {
      if (index >= frames || !Number.isFinite(sample.duration) || !sample.duration) return;
      sample.currentTime = (index + 0.5) * sample.duration / frames;
    }
    function drawFrame() {
      if (!ctx || !sample.videoWidth || !sample.videoHeight) return;
      const tile = canvas.width / frames;
      const scale = Math.max(tile / sample.videoWidth, canvas.height / sample.videoHeight);
      const width = sample.videoWidth * scale, height = sample.videoHeight * scale;
      ctx.save();
      ctx.beginPath();
      ctx.rect(index * tile, 0, tile, canvas.height);
      ctx.clip();
      ctx.drawImage(sample, index * tile + (tile - width) / 2, (canvas.height - height) / 2, width, height);
      ctx.restore();
      index++;
      nextFrame();
    }
    sample.addEventListener("loadedmetadata", nextFrame);
    sample.addEventListener("seeked", drawFrame);
    return { destroy() {
      sample.removeEventListener("loadedmetadata", nextFrame);
      sample.removeEventListener("seeked", drawFrame);
      stream.destroy();
      sample.removeAttribute("src");
      sample.load();
    } };
  }

  function readDuration() {
    if (!video || !Number.isFinite(video.duration) || !video.duration) return;
    duration = end = video.duration;
    videoWidth = video.videoWidth;
    videoHeight = video.videoHeight;
  }

  function tickPlayback() {
    if (!video || processing) return;
    if (video.currentTime >= end && !video.paused) {
      video.pause();
      video.currentTime = start;
    }
    playhead = video.currentTime;
  }

  function seek(time: number) {
    if (!video) return;
    video.pause();
    video.currentTime = time;
    playhead = time;
  }

  function bound(side: "start" | "end", value: number) {
    const minimum = Math.min(duration, 0.2);
    if (side === "start") {
      start = Math.max(0, Math.min(value, end - minimum));
      seek(start);
    } else {
      end = Math.min(duration, Math.max(value, start + minimum));
      seek(end);
    }
  }

  async function togglePlayback() {
    if (!video) return;
    if (video.paused) {
      if (video.currentTime < start || video.currentTime >= end) video.currentTime = start;
      try { await video.play(); } catch (error) { showToast(String(error)); }
    } else video.pause();
  }

  function reset() {
    start = 0;
    end = duration;
    mute = false;
    tone = 0; stamp = ""; rotation = 0;
    seek(0);
  }

  function cancel() {
    if (!processing) closeVideoEditor();
  }

  async function send() {
    const request = $videoEditorState;
    if (!request || processing || !duration || failed) return;
    video?.pause();
    processing = true;
    try {
      if (request.deliver && video) {
        let path = request.path;
        if (start || end !== duration || mute || rotation || tone || stamp) {
          const {renderStoryVideo} = await import("./StoryVideo");
          path = await renderStoryVideo(video, start, end, mute, rotation, filters[tone], stamp);
        }
        request.deliver(path, caption.trim());
        closeVideoEditor(true);
        return;
      }
      if (request.deliver) throw new Error("Video unavailable");
      const text = caption.trim() || undefined;
      if (start === 0 && end === duration && !mute && !rotation) {
        await api.attachFile(request.peerId, request.path, text);
      } else {
        await api.sendEditedVideo(request.peerId, request.path, Math.round(start * 1000),
          end === duration ? null : Math.round(end * 1000), mute, rotation, text);
      }
      closeVideoEditor(true);
      void loadActiveMessages();
    } catch (error) {
      showToast(`${tr("Send failed")}: ${error}`);
      processing = false;
    }
  }
</script>

{#if $videoEditorState}
  <div class="video-editor" class:story={!!$videoEditorState.deliver} data-own-back role="dialog" aria-modal="true" aria-label={$t("Edit video")} tabindex="-1"
    onkeydown={(event) => { if (event.key === "Escape") { event.stopPropagation(); cancel(); } }}>
    <header>
      <button onclick={cancel} disabled={processing} aria-label={$t("Back")}>{@html icons.back}</button>
      <h2>{$t("Edit video")}</h2>
      <button onclick={reset} disabled={processing || !duration}>{$t("Reset")}</button>
    </header>
    <div class="preview" bind:clientWidth={stageWidth} bind:clientHeight={stageHeight}>
      <!-- svelte-ignore a11y_media_has_caption -->
      <video bind:this={video} use:streamSrc={$videoEditorState.url} playsinline preload="metadata" muted={mute}
        style:width={fit ? `${videoWidth * fit}px` : undefined} style:height={fit ? `${videoHeight * fit}px` : undefined}
        style:filter={filters[tone]} style:transform={`rotate(${rotation}deg)`}
        onloadedmetadata={readDuration} ontimeupdate={tickPlayback} onplay={() => (playing = true)}
        onpause={() => (playing = false)} onerror={() => (failed = true)}></video>
      {#if stamp}<span class="overlay" style:font-size={Math.min(videoWidth, videoHeight) * fit * .22 + "px"}>{stamp}</span>{/if}
      {#if failed}<p role="alert">{$t("Could not open video")}</p>
      {:else if !duration}<p role="status">{$t("Loading…")}</p>{/if}
    </div>

    <footer>
      {#if $videoEditorState.deliver}
        <div class="effects">
          <button disabled={processing} aria-pressed={tone !== 0} onclick={() => tone = (tone + 1) % filters.length}>{$t("Filters")} · {tone + 1}</button>
          {#each ["❤️", "🔥", "🌟", "😊", "🎉", "🌸"] as icon}
            <button disabled={processing} aria-pressed={stamp === icon} onclick={() => stamp = stamp === icon ? "" : icon}>{icon}</button>
          {/each}
        </div>
      {/if}
      <div class="clip-tools">
        <button onclick={togglePlayback} disabled={!duration || processing} aria-label={$t(playing ? "Pause" : "Play")}>
          <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            {#if playing}<path d="M7 5h4v14H7zm6 0h4v14h-4z"/>{:else}<path d="M8 5v14l11-7z"/>{/if}
          </svg>
        </button>
        <span>{fmtDuration(playhead) || "0:00"} / {fmtDuration(duration)}</span>
        <button aria-pressed={mute} onclick={() => (mute = !mute)} disabled={processing}>{$t(mute ? "Unmute" : "Mute")}</button>
        <button onclick={() => (rotation = (rotation + 90) % 360)} disabled={processing}>{$t("Rotate")}</button>
      </div>
      <div class="timeline" style:--from={duration ? `${start / duration * 100}%` : "0%"}
        style:--to={duration ? `${end / duration * 100}%` : "100%"}>
        {#if duration}<canvas use:filmstrip={$videoEditorState.url} width="336" height="48" aria-hidden="true"></canvas>{/if}
        <input type="range" min="0" max={duration || 1} step="0.01" value={start} disabled={!duration || processing}
          aria-label={$t("Clip start")} oninput={(event) => bound("start", Number(event.currentTarget.value))} />
        <input type="range" min="0" max={duration || 1} step="0.01" value={end} disabled={!duration || processing}
          aria-label={$t("Clip end")} oninput={(event) => bound("end", Number(event.currentTarget.value))} />
      </div>
      <div class="times"><span>{fmtDuration(start) || "0:00"} – {fmtDuration(end)}</span><span>{fmtDuration(end - start)}</span></div>
      {#if IS_ANDROID && !$videoEditorState.deliver && start > 0}<small>{$t("On Android the cut starts at the next keyframe.")}</small>{/if}
      <div class="caption-row">
        <input maxlength={$videoEditorState.deliver ? 200 : undefined} bind:value={caption} placeholder={$t("Add a caption…")} aria-label={$t("Add a caption…")} disabled={processing} />
        <button class="send" onclick={send} disabled={!duration || processing || failed} aria-label={$t($videoEditorState.deliver ? "Done" : "Send")}>
          {#if processing}{$t("Processing…")}{:else if $videoEditorState.deliver}{$t("Done")}{:else}{@html icons.send}{/if}
        </button>
      </div>
    </footer>
  </div>
{/if}

<style>
  .video-editor { position: fixed; inset: var(--tb-h, 0px) 0 0; z-index: 211; display: flex; flex-direction: column; background: #15181b; color: #f4f5f6;
    padding: var(--sat, env(safe-area-inset-top, 0px)) 0 var(--sab, env(safe-area-inset-bottom, 0px)); outline: none; }
  header, footer { background: #1c2024; }
  header, .clip-tools, .caption-row { display: flex; align-items: center; gap: 8px; }
  header { padding: 4px 10px; }
  h2 { flex: 1; margin: 0; font-size: 16px; font-weight: 650; }
  .preview { display: grid; place-items: center; flex: 1; min-height: 0; position: relative; overflow: hidden; background: #0b0e10; }
  video { display: block; max-width: 100%; max-height: 100%; object-fit: contain; }
  .preview p { position: absolute; }
  footer { width: min(100%, 620px); box-sizing: border-box; margin-inline: auto; padding: 8px 14px 12px; }
  button { display: grid; place-items: center; min-width: 44px; min-height: 40px; padding: 0 7px; border: 0; border-radius: 10px;
    background: transparent; color: inherit; font: inherit; cursor: pointer; }
  button[aria-pressed="true"] { color: var(--accent); background: var(--accent-soft); }
  button:disabled { opacity: .45; cursor: default; }
  button :global(svg) { width: 21px; height: 21px; }
  .clip-tools span { flex: 1; font-variant-numeric: tabular-nums; font-size: 13px; }
  .timeline { position: relative; height: 48px; border-radius: 9px; background: #343a42; margin: 4px 9px 0; }
  .timeline canvas { position: absolute; inset: 0; width: 100%; height: 100%; border-radius: inherit; opacity: .7; }
  .timeline::before { z-index: 1; pointer-events: none; content: ""; position: absolute; inset: 0 calc(100% - var(--to)) 0 var(--from); border: 2px solid var(--accent); border-radius: 8px; background: var(--accent-soft); }
  .timeline input { z-index: 2; position: absolute; inset: 0; width: calc(100% + 18px); margin: 0 -9px; appearance: none; pointer-events: none; background: transparent; }
  .timeline input::-webkit-slider-thumb { appearance: none; width: 18px; height: 48px; background: var(--accent); border-radius: 5px; pointer-events: auto; cursor: ew-resize; }
  .timeline input::-moz-range-thumb { width: 18px; height: 46px; background: var(--accent); border: 0; border-radius: 5px; pointer-events: auto; cursor: ew-resize; }
  .times { display: flex; justify-content: space-between; color: #c6cbd0; font: 12px/1.6 var(--font-mono, monospace); }
  small { display: block; color: #d1d5da; font-size: 12px; }
  .caption-row { margin-top: 9px; }
  .caption-row input { flex: 1; min-width: 0; border: 1px solid #454a52; border-radius: 12px; padding: 10px 12px; background: #292e34; color: inherit; font: inherit; }
  .caption-row .send { background: var(--accent); color: #12171b; }

  .clip-tools button:not(:first-child) { background: transparent; color: var(--accent); font-size: 13px; padding-inline: 6px; }
  .clip-tools button[aria-pressed=true] { background: var(--accent-soft); }
  .caption-row input { background: transparent; border: none; border-radius: 0; border-bottom: 1px solid #454a52; }
  .clip-tools { gap: 4px; flex-wrap: wrap; }
  .clip-tools span { white-space: nowrap; }
  @media (max-height: 480px) { footer { max-height: 44dvh; overflow-y: auto; } }
  .video-editor.story { z-index: 10098; }
  .effects { display:flex; overflow-x:auto; gap:4px; }
  .effects button { white-space:nowrap; flex:none; }
  .overlay { position:absolute; pointer-events:none; line-height:1; }
</style>
