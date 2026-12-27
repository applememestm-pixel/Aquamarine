/** Locally bundled, redistributable artwork. Only tiny sample fonts are
 * requested while the chooser is visible. Full fonts are registered only
 * when chosen (or restoring this account's saved choice). */
import { writable, get } from "svelte/store";

export const EMOJI_FONT_SAMPLE = "😀 😂 😍 ❤️ 👍 🎉";
export const emojiFontPacks = [
  { id: "google", label: "Google · Noto", family: "Aqua Noto Emoji", preview: "Aqua Noto Emoji Preview" },
  { id: "twemoji", label: "Twemoji · Mozilla", family: "Aqua Twemoji", preview: "Aqua Twemoji Preview" },
] as const;
export type EmojiFontId = typeof emojiFontPacks[number]["id"];
const byId = new Map<string, typeof emojiFontPacks[number]>(emojiFontPacks.map(p => [p.id, p]));
export const emojiFonts: Record<string, string> = Object.fromEntries(emojiFontPacks.map(p => [p.id, `"${p.family}", "Noto Color Emoji", "Apple Color Emoji", "Segoe UI Emoji", sans-serif`]));
export const emojiPreviewStatus = writable<Record<string, "loading" | "ready" | "unavailable">>({});
export const emojiFontStatus = writable<{ pending: string; error: string }>({ pending: "", error: "" });
const loaded = new Map<string, Promise<void>>();

export function isEmojiFontPack(id: string): id is EmojiFontId { return byId.has(id); }
export function validEmojiStyle(id: string): boolean { return id === "system" || isEmojiFontPack(id) || (id.startsWith("pack:") && id.length > 5); }

function loadFont(id: string, preview: boolean): Promise<void> {
  const pack = byId.get(id);
  if (!pack) return Promise.reject(new Error("Unknown emoji font"));
  const suffix = preview ? "preview" : "full";
  const key = id + "-" + suffix;
  const previous = loaded.get(key);
  if (previous) return previous;
  const result = (async () => {
    if (typeof FontFace === "undefined" || !document.fonts) throw new Error("Emoji fonts unsupported");
    const family = preview ? pack.preview : pack.family;
    const face = new FontFace(family, `url("/emoji-fonts/${key}.ttf") format("truetype")`);
    await face.load();
    document.fonts.add(face);
    // Color-font support varies by embedded browser. Reject a genuinely blank
    // glyph instead of presenting a selectable but invisible picture.
    const canvas = document.createElement("canvas");
    canvas.width = 64; canvas.height = 64;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.font = `32px "${family}"`;
    ctx.textBaseline = "middle";
    ctx.fillText("😀", 3, 32);
    const rgba = ctx.getImageData(0,0,64,64).data;
    let colored = 0;
    for (let i = 0; i < rgba.length; i+=4) if (rgba[i+3]>128 && Math.max(rgba[i],rgba[i+1],rgba[i+2])-Math.min(rgba[i],rgba[i+1],rgba[i+2])>15) colored++;
    if (colored < 8) { document.fonts.delete(face); throw new Error("Emoji color font unsupported"); }
  })();
  loaded.set(key, result);
  void result.catch(() => { if (loaded.get(key) === result) loaded.delete(key); });
  return result;
}

export async function loadEmojiPreviews(): Promise<void> {
  await Promise.all(emojiFontPacks.map(async p => {
    if (get(emojiPreviewStatus)[p.id]) return;
    emojiPreviewStatus.update(s => ({ ...s, [p.id]: "loading" }));
    try { await loadFont(p.id, true); emojiPreviewStatus.update(s => ({ ...s, [p.id]: "ready" })); }
    catch { emojiPreviewStatus.update(s => ({ ...s, [p.id]: "unavailable" })); }
  }));
}
export function loadFullEmojiFont(id: EmojiFontId): Promise<void> { return loadFont(id, false); }
