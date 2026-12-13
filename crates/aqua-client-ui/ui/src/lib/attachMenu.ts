/**
 * The 📎 menu: which actions sit in it right away (in their order), which
 * wait under "More", which are hidden, bots added to it, and whether phones
 * show the actions as a floating bar. Settings → Behaviour → Attach menu.
 */
import { writable } from "svelte/store";

export const attachColorKey = (id: AttachId) => `--attach-${id}`;

export type AttachId = "camera" | "media" | "file" | "poll" | "event" | "sealed" | "article" | "document" | "board" | "checklist" | "bluetooth" | "music";

/** No "Camera": on phones the sheet has a live camera tile, on computers
 *  it's not what people attach (owner's call: the menu was too long). */
export const ATTACH_ITEMS: { id: AttachId; label: string }[] = [
  { id: "media", label: "Photo or video" },
  { id: "file", label: "File" },
  { id: "poll", label: "Poll" },
  { id: "event", label: "Event" },
  { id: "checklist", label: "Checklist" },
  { id: "sealed", label: "Sealed message" },
  { id: "article", label: "Article" },
  { id: "document", label: "Document" },
  { id: "board", label: "Board" },
  { id: "bluetooth", label: "Bluetooth" },
  { id: "music", label: "Music" },
];

/** Shown right away; the rest go under "More". */
const DEFAULT: AttachId[] = ["media", "file", "poll", "music"];
/** Hidden unless turned on in Settings (rarely needed). */
const HIDDEN: AttachId[] = ["bluetooth"];
const KEY = "aqua.attachMenu.v1";
const isId = (x: unknown): x is AttachId => ATTACH_ITEMS.some((i) => i.id === x);

function stored<T>(key: string, fallback: T, check: (v: unknown) => T | null) {
  let v = fallback;
  try { const raw = localStorage.getItem(key); if (raw != null) v = check(JSON.parse(raw)) ?? fallback; } catch { /* storage blocked */ }
  const s = writable<T>(v);
  s.subscribe((x) => { try { localStorage.setItem(key, JSON.stringify(x)); } catch { /* ignore */ } });
  return s;
}

/** Right away, in this order. */
export const attachFront = stored<AttachId[]>(KEY, [...DEFAULT], (v) => (Array.isArray(v) ? v.filter(isId) : null));
/** Not shown at all, not even under "More". */
export const attachHidden = stored<AttachId[]>("aqua.attachHidden.v1", [...HIDDEN], (v) => (Array.isArray(v) ? v.filter(isId) : null));
// 1.20.1-4: the shorter menu for everyone who kept the old default.
try {
  if (localStorage.getItem("aqua.attachMenu.trim") !== "1") {
    localStorage.setItem("aqua.attachMenu.trim", "1");
    attachFront.update((l) => (l.join() === "media,file,poll,event" ? [...DEFAULT] : l.filter((x) => x !== "camera")));
    attachHidden.update((l) => (l.length ? l : [...HIDDEN]));
  }
} catch { /* storage blocked */ }

/** Phones: the actions as a floating bar under the gallery (off: inside the sheet). */
export const attachDock = stored<boolean>("aqua.attachDock.v1", true, (v) => (typeof v === "boolean" ? v : null));

export const attachFullscreen = stored<boolean>("aqua.attachFullscreen.v1", true, (v) => (typeof v === "boolean" ? v : null));

/** A bot's mini app in the 📎 menu (Telegram's attachment-menu bots). */
export interface AttachBot { bot: string; title: string; url: string }
export const attachBots = stored<AttachBot[]>("aqua.attachBots.v1", [], (v) =>
  Array.isArray(v) ? (v as AttachBot[]).filter((b) => typeof b?.bot === "string" && typeof b?.url === "string" && /^https:\/\//.test(b.url)) : null);

export function toggleAttachFront(id: AttachId) {
  attachFront.update((l) => (l.includes(id) ? l.filter((x) => x !== id) : [...l, id]));
  attachHidden.update((l) => l.filter((x) => x !== id));
}
export function toggleAttachHidden(id: AttachId) {
  attachHidden.update((l) => (l.includes(id) ? l.filter((x) => x !== id) : [...l, id]));
  attachFront.update((l) => l.filter((x) => x !== id));
}
/** Move a front action one place left (-1) or right (+1). */
export function moveAttach(id: AttachId, dir: -1 | 1) {
  attachFront.update((l) => {
    const i = l.indexOf(id), j = i + dir;
    if (i < 0 || j < 0 || j >= l.length) return l;
    const n = [...l];
    [n[i], n[j]] = [n[j], n[i]];
    return n;
  });
}
export function toggleAttachBot(b: AttachBot) {
  attachBots.update((l) => (l.some((x) => x.bot === b.bot) ? l.filter((x) => x.bot !== b.bot) : [...l, b]));
}
export function resetAttachMenu() { attachFront.set([...DEFAULT]); attachHidden.set([...HIDDEN]); attachDock.set(true); attachFullscreen.set(true); }
