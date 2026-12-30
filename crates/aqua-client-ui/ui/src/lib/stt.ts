// Voice-to-text on the device (stt.rs / crates/aqua-stt).
//
// The WebView decodes the recording (whatever it can play: opus in webm/ogg,
// aac in mp4, the sound of a circle), resamples it to 16 kHz mono and hands
// the samples to Rust. Before the first transcript the model has to be
// downloaded once — always after the person agreed (askModel).
import { writable, get } from "svelte/store";
import { api } from "./tauri";
import { tr } from "./i18n";
import { info } from "./stores";
import { tinyStatus,tinyRecognize,TINYASR_REV,type SpeechProgress } from "./tinyAsr";
import { IS_ANDROID,IS_DESKTOP } from "./platform";
import { settings } from "./theme";

export function defaultSpeechLanguage(_ui?: string): "auto" { return "auto"; }
export type SpeechModel = "tinyasr" | "gigaam" | "server";
export function selectedSpeechModel(value = get(settings).sttModel): SpeechModel {
  return value === "gigaam" || value === "server" ? value : "tinyasr";
}
export async function speechStatus(value = get(settings).sttModel) {
  const model=selectedSpeechModel(value);
  if(model === "tinyasr") {
    const ready=await tinyStatus();
    // Move only old Whisper/default state after the new verified provider exists.
    if(ready && get(settings).sttModel===value && (value===undefined||value==="whisper"))settings.update(s=>({...s,sttModel:"tinyasr"}));
    return {supported:IS_ANDROID||(IS_DESKTOP&&/linux/i.test(navigator.userAgent)),ready,legacy:false,size:41900000,downloading:false};
  }
  return api.sttStatus(model);
}
import { askConfirm } from "./components/Confirm.svelte";

/** Download progress (0…1) while the model is being fetched, else null. */
export const sttProgress = writable<number | null>(null);

let unlisten: Promise<() => void> | null = null;
function follow() {
  unlisten ??= api.onSttProgress((p) => { if (p.total > 0) sttProgress.set(p.done / p.total); });
}

const mb = (n: number) => `${Math.round(n / 1048576)} MB`;

let asking: Promise<boolean> | null = null;
/** True when the model is here (downloaded now if the person agreed). */
export async function ensureModel(model = selectedSpeechModel()): Promise<boolean> {
  if(model==="tinyasr") {if(await tinyStatus())return true;throw new Error(tr("Install the separate TinyASR local speech provider signed by Aquamarine."));}
  const st = await api.sttStatus(model);
  if (!st.supported) throw new Error(tr("Voice-to-text isn't available on this device yet."));
  if (st.ready) return true;
  if (st.downloading || get(sttProgress) != null) return waitDownload(model);
  asking ??= askConfirm({
    title: tr("Download the speech recognition model?"),
    text: tr("To turn voice into text, Aquamarine needs a recognition model on this device ({size}, once). It runs right here: transcripts then work without the internet — over Bluetooth and Wi-Fi too — and no server, ours included, ever hears your voice messages. You can delete it in Settings → Data and storage.", { size: mb(st.size) }),
    ok: tr("Download"),
  }).finally(() => { asking = null; });
  if (!(await asking)) return false;
  await downloadModel(model);
  return true;
}

export async function downloadModel(model = selectedSpeechModel()): Promise<void> {
  if(model !== "gigaam") throw new Error(tr("Install the separate TinyASR local speech provider signed by Aquamarine."));
  follow();
  sttProgress.set(0);
  try { await api.sttDownload(model); }
  finally { sttProgress.set(null); }
}

async function waitDownload(model?: string): Promise<boolean> {
  follow();
  for (;;) {
    await new Promise((r) => setTimeout(r, 700));
    const st = await api.sttStatus(model);
    if (!st.downloading) { sttProgress.set(null); return st.ready; }
  }
}

/** 16 kHz mono s16le of any recording the WebView can decode. */
export async function decode16k(data: ArrayBuffer, maxSeconds = Infinity): Promise<Uint8Array> {
  const Ctx = window.AudioContext ?? (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
  const ctx = new Ctx();
  let buf: AudioBuffer;
  try { buf = await ctx.decodeAudioData(data); }
  catch { throw new Error(tr("This recording's sound can't be read here.")); }
  finally { void ctx.close(); }
  if (buf.duration > maxSeconds) throw new Error(tr("This recording is too long for the selected speech model."));
  const len = Math.max(1, Math.ceil(buf.duration * 16000));
  const off = new OfflineAudioContext(1, len, 16000);
  const src = off.createBufferSource();
  src.buffer = buf; // several channels are mixed down to one
  src.connect(off.destination);
  src.start();
  const pcm = (await off.startRendering()).getChannelData(0);
  const out = new Int16Array(pcm.length);
  for (let i = 0; i < pcm.length; i++) out[i] = Math.max(-32768, Math.min(32767, Math.round(pcm[i] * 32767)));
  return new Uint8Array(out.buffer);
}

// Transcripts are kept on this device only (never synced): by message.
const KEY = "aqua.transcripts.v2"; // Old texts are retained separately, never mistaken for a new model result.
const MAX = 1500;
function load(): Record<string, string> { try { return JSON.parse(localStorage.getItem(KEY) || "{}"); } catch { return {}; } }
function transcriptKey(id: string) {
  const choice = get(settings);
  const model=selectedSpeechModel(choice.sttModel);
  return `${model}:${model==="tinyasr"?TINYASR_REV:"v3-ctc/1"}:${choice.sttLanguage??"auto"}:${id}`;
}
export function cachedTranscript(id: string): string | null { return load()[transcriptKey(id)] ?? null; }
function remember(id: string, text: string) {
  try {
    const m = load();
    delete m[id];
    m[id] = text;
    const keys = Object.keys(m);
    for (const k of keys.slice(0, Math.max(0, keys.length - MAX))) delete m[k];
    localStorage.setItem(KEY, JSON.stringify(m));
  } catch { /* full or blocked: just not kept */ }
}

/** A circle explicitly approved in the review UI: only the already installed
 *  model, no download, no server fallback and no transcript cache. */
export async function transcribeCircleLocal(blob: Blob, stillOwned: () => boolean,onProgress?:(p:SpeechProgress)=>void,signal?:AbortSignal): Promise<string | null> {
  const model=selectedSpeechModel();const {sttLanguage}=get(settings);
  if(model === "server" || !stillOwned()) return null;
  const status=await speechStatus(model);
  if(!status.supported||!status.ready||!stillOwned())return null;
  const pcm=await decode16k(await blob.arrayBuffer(),60.5);
  if(!stillOwned()||signal?.aborted)return null;
  const language=sttLanguage??"auto";
  let incomplete=false;
  const text=model==="tinyasr"?await tinyRecognize(pcm,language,p=>{if(stillOwned()){incomplete ||= p.stage==="incomplete";onProgress?.(p)}},signal):await api.sttTranscribe(pcm,null,"gigaam");
  if(stillOwned()&&!signal?.aborted&&incomplete)throw new Error(tr("Incomplete transcript — not attached. Recognize again."));
  return stillOwned()&&!signal?.aborted ? Array.from(text.trim()).slice(0,4096).join("")||null : null;
}
/** On-device decoding. Only the final second-pass text is persisted. */
export async function transcribe(src:string|Blob,id:string|null,onProgress?:(p:SpeechProgress)=>void,signal?:AbortSignal,force=false):Promise<string|null>{
  if(id&&!force){const c=cachedTranscript(id);if(c!=null)return c;}
  const model=selectedSpeechModel();const key=id?transcriptKey(id):null;
  const owner=JSON.stringify([get(info)?.username,get(info)?.data_dir]);const own=()=>!signal?.aborted&&owner===JSON.stringify([get(info)?.username,get(info)?.data_dir]);
  const input=async()=>{if(typeof src!=="string")return src.arrayBuffer();const r=await fetch(src,{signal});if(!r.ok)throw new Error(String(r.status));return r.arrayBuffer();};
  if(model==="server"){
    const paid=await import("./paid");await paid.refreshProcessing();if(!get(paid.processing).speech)throw new Error(tr("Voice-to-text isn't available on this device yet."));
    if(!(await paid.consentToProcessing())||!own())return null;
    const result=(await paid.processSpeech(await decode16k(await input(),600))).trim();if(!own())return null;if(key)remember(key,result);return result;
  }
  if(!(await ensureModel(model))||!own())return null;
  const pcm=await decode16k(await input(),600);if(!own())return null;
  const language=get(settings).sttLanguage??"auto";
  let incomplete=false;
  const result=(model==="tinyasr"?await tinyRecognize(pcm,language,p=>{if(own()){incomplete ||= p.stage==="incomplete";onProgress?.(p)}},signal):await api.sttTranscribe(pcm,null,"gigaam")).trim();
  if(!own())return null;
  if(incomplete){
    if(!onProgress)throw new Error(tr("Incomplete transcript — not saved. Recognize again."));
    return result; // caller shows an explicit incomplete label; never cache
  }
  if(key)remember(key,result);return result;
}
