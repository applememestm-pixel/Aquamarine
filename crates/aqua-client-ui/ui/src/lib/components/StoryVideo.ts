import { startRecorder, VIDEO_TYPES, extFor } from "../recorder";
import { api } from "../tauri";

// Render a story into a temporary file. This never invokes the chat sender.
export async function renderStoryVideo(video: HTMLVideoElement, start: number, end: number,
    mute: boolean, rotation: number, filter: string, stamp: string) {
  const canvas = document.createElement("canvas");
  const scale = Math.min(1, 1280 / Math.max(video.videoWidth, video.videoHeight));
  const width = Math.max(2, Math.round(video.videoWidth * scale / 2) * 2);
  const height = Math.max(2, Math.round(video.videoHeight * scale / 2) * 2);
  canvas.width = rotation % 180 ? height : width;
  canvas.height = rotation % 180 ? width : height;
  const g = canvas.getContext("2d");
  if (!g || (filter !== "none" && !("filter" in g))) throw new Error("Video effects unavailable");
  const stream = canvas.captureStream(30);
  let source: MediaStream | undefined;
  let recorder: MediaRecorder | undefined;
  let raf = 0;
  let timer = 0;
  let file = "";
  let writes = Promise.resolve();
  let writeError: unknown;
  const draw = () => {
    g.save();
    g.filter = filter;
    g.translate(canvas.width / 2, canvas.height / 2);
    g.rotate(rotation * Math.PI / 180);
    g.drawImage(video, -width / 2, -height / 2, width, height);
    g.restore();
    if (stamp) {
      g.font = Math.round(Math.min(width,height) * .22) + "px sans-serif";
      g.textAlign = "center";
      g.textBaseline = "middle";
      g.fillText(stamp, canvas.width / 2, canvas.height / 2);
    }
  };
  try {
    if (!mute) {
      const player = video as HTMLVideoElement & { captureStream?: () => MediaStream };
      if (!player.captureStream) throw new Error("Audio export unavailable. Try mute.");
      source = player.captureStream();
      for (const track of source.getAudioTracks()) stream.addTrack(track);
    }
    video.currentTime = start;
    if (video.seeking) await new Promise<void>((resolve,reject) => {
      timer = window.setTimeout(() => reject(new Error("Video seek timeout")), 8000);
      video.addEventListener("seeked", () => { clearTimeout(timer); resolve(); }, {once:true});
    });
    draw();
    const recording = startRecorder(stream, VIDEO_TYPES, blob => {
      writes = writes.then(async () => {
        if (writeError) return;
        file = await api.tempAppend(new Uint8Array(await blob.arrayBuffer()), file ? {path:file}
          : {name: "story-" + Date.now() + "." + extFor(blob.type, "webm")});
      }).catch(e => { writeError = e; });
    }, 1000, 4_000_000);
    recorder = recording.recorder;
    await new Promise<void>((resolve,reject) => {
      const r = recording.recorder;
      r.onerror = () => reject(new Error("Video recording failed"));
      r.onstop = () => resolve();
      timer = window.setTimeout(() => reject(new Error("Video export timeout")), (end - start) * 1500 + 10000);
      const frame = () => {
        if (video.currentTime >= end || video.ended) {
          video.pause();
          if (r.state !== "inactive") r.stop();
          return;
        }
        if (video.error || writeError || document.hidden) { reject(writeError || new Error("Video export interrupted")); return; }
        try { draw(); } catch (e) { reject(e); return; }
        raf = requestAnimationFrame(frame);
      };
      video.play().then(frame, reject);
    });
    await writes;
    if (writeError || !file) throw writeError || new Error("Video export failed");
    return file;
  } finally {
    clearTimeout(timer);
    cancelAnimationFrame(raf);
    video.pause();
    if (recorder && recorder.state !== "inactive") recorder.stop();
    stream.getTracks().forEach(t => t.stop());
    source?.getTracks().forEach(t => t.stop());
  }
}
