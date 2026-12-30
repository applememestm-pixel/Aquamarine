/**
 * QR codes: what goes inside them and how to read them back.
 *
 *  - a person: `aqua:@name` (+ `?s=<server>` when known), like Telegram's
 *    profile QR — scanning opens a chat with them;
 *  - a key check: `aqua:key:<name>:<code>`, like Signal's safety number —
 *    scanning theirs compares it with the code on this device;
 *  - a server: `aqua:srv?u=<address>` (a plain http(s) address works too) —
 *    scanning adds it to Settings → Network & proxy;
 *  - an invitation to an invite-only server: `aqua:join?s=<address>&c=<code>`
 *    (the server's admin panel makes them) — scanning picks that server for
 *    signing up and passes the code along.
 */
import qrcode from "qrcode-generator";
import { looksLikeProfileLink, parseProfileLink } from "./profileLink";

export type QrPayload =
  | { kind: "user"; username: string; server: string; relayKey?: string; uid?: string }
  | { kind: "key"; username: string; code: string }
  | { kind: "server"; url: string }
  | { kind: "join"; url: string; code: string };

export function userQr(username: string, server = ""): string {
  return `aqua:@${username}` + (server ? `?s=${encodeURIComponent(server)}` : "");
}
export function serverQr(url: string): string {
  return `aqua:srv?u=${encodeURIComponent(url)}`;
}
export function keyQr(username: string, code: string): string {
  return `aqua:key:${username}:${code.replace(/\s+/g, "")}`;
}

export function parseQr(text: string): QrPayload | null {
  const t = (text ?? "").trim();
  if (looksLikeProfileLink(t)) { const target = parseProfileLink(t); return target ? { kind: "user", server: "", ...target } : null; }
  const decode = (s: string) => { try { return decodeURIComponent(s); } catch { return null; } };
  // Accept both the current query encoding and older hand-built payloads.
  let m = /^aqua:@([a-z0-9_.]{3,32})(?:\?s=([^&\s]+))?$/i.exec(t);
  if (m) { const server = m[2] ? decode(m[2]) : ""; return server === null ? null : { kind: "user", username: m[1].toLowerCase(), server }; }
  m = /^aqua:key:([a-z0-9_.]{3,32}):([0-9a-z]+)$/i.exec(t);
  if (m) return { kind: "key", username: m[1].toLowerCase(), code: m[2] };
  const validUrl = (url: string | null): url is string => !!url && /^https?:\/\/[^\s]+$/i.test(url);
  if (/^aqua:srv\?/i.test(t)) {
    try { const p = new URLSearchParams(t.slice(t.indexOf("?") + 1)); const url = p.get("u") ?? p.get("url"); if (validUrl(url)) return { kind: "server", url }; } catch { /* malformed payload */ }
  }
  if (/^aqua:join\?/i.test(t)) {
    try { const p = new URLSearchParams(t.slice(t.indexOf("?") + 1)); const url = p.get("s") ?? p.get("url"); const code = p.get("c") ?? p.get("code");
      if (validUrl(url) && code && /^[0-9a-f]{8,64}$/i.test(code)) return { kind: "join", url, code: code.toLowerCase() }; } catch { /* malformed payload */ }
  }
  // Early builds emitted a bare server URL; continue to accept it.
  if (validUrl(t)) return { kind: "server", url: t };
  return null;
}

/** The modules of a QR code (true = dark). Error correction "Q" when an
 *  avatar covers the middle; long codes (meet nearby) use "L" and, when the
 *  text allows, the denser alphanumeric mode — fewer, bigger squares that a
 *  phone camera reads from a screen. */
export function qrMatrix(text: string, ecc: "L" | "M" | "Q" | "H" = "Q"): boolean[][] {
  const q = qrcode(0, ecc);
  q.addData(text, /^[0-9A-Z $%*+\-./:]+$/.test(text) ? "Alphanumeric" : "Byte");
  q.make();
  const n = q.getModuleCount();
  return Array.from({ length: n }, (_, r) => Array.from({ length: n }, (_, c) => q.isDark(r, c)));
}

/** Read a QR code from a video frame: the browser's detector when there is
 *  one (Android), else a small decoder in JavaScript (desktop). */
let detector: { detect: (s: CanvasImageSource) => Promise<{ rawValue: string }[]> } | null | undefined;
export async function readQr(video: HTMLVideoElement, canvas: HTMLCanvasElement): Promise<string | null> {
  if (!video.videoWidth) return null;
  if (detector === undefined) {
    const BD = (globalThis as unknown as { BarcodeDetector?: new (o: { formats: string[] }) => typeof detector }).BarcodeDetector;
    try { detector = BD ? new BD({ formats: ["qr_code"] }) : null; } catch { detector = null; }
  }
  if (detector) {
    try { const r = await detector.detect(video); if (r[0]?.rawValue) return r[0].rawValue; return null; } catch { detector = null; }
  }
  const w = Math.min(640, video.videoWidth), h = Math.round(video.videoHeight * (w / video.videoWidth));
  canvas.width = w; canvas.height = h;
  const g = canvas.getContext("2d", { willReadFrequently: true });
  if (!g) return null;
  g.drawImage(video, 0, 0, w, h);
  const { default: jsQR } = await import("jsqr");
  const img = g.getImageData(0, 0, w, h);
  return jsQR(img.data, w, h, { inversionAttempts: "attemptBoth" })?.data ?? null;
}

/** Decode QR from a user-selected image, including formats without camera access. */
export async function readQrImage(file: Blob): Promise<string | null> {
  if (typeof createImageBitmap !== "function") throw new Error("Image QR scanning is not supported here");
  const bitmap = await createImageBitmap(file);
  try {
    const scale = Math.min(1, 1600 / Math.max(bitmap.width, bitmap.height));
    const w = Math.max(1, Math.round(bitmap.width * scale)), h = Math.max(1, Math.round(bitmap.height * scale));
    const canvas = document.createElement("canvas"); canvas.width = w; canvas.height = h;
    const g = canvas.getContext("2d", { willReadFrequently: true });
    if (!g) return null;
    g.drawImage(bitmap, 0, 0, w, h);
    const { default: jsQR } = await import("jsqr");
    const img = g.getImageData(0, 0, w, h);
    return jsQR(img.data, w, h, { inversionAttempts: "attemptBoth" })?.data ?? null;
  } finally { bitmap.close(); }
}

// ---- An invitation scanned before signing up: used by the sign-up form ----
const INV_KEY = "aqua.joinInvite.v1";
export function saveInvite(url: string, code: string) {
  try { localStorage.setItem(INV_KEY, JSON.stringify({ url: url.replace(/\/+$/, ""), code })); } catch { /* ignore */ }
}
/** The invitation code for this server, if one was scanned. */
export function inviteFor(url: string): string {
  try {
    const v = JSON.parse(localStorage.getItem(INV_KEY) || "null") as { url: string; code: string } | null;
    return v && v.url === url.replace(/\/+$/, "") ? v.code : "";
  } catch { return ""; }
}
