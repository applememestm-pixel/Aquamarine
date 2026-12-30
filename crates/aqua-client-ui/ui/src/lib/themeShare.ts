/**
 * Share your whole look as one file (`<name>.aquatheme`, JSON): theme or
 * custom colours with transparency, wallpaper, font, chat sizes, autoplay
 * switches and the message sound (custom sound files travel inside).
 * Like Telegram themes — send it in a chat, the other side taps "Apply".
 */
import { get } from "svelte/store";
import { save, open } from "@tauri-apps/plugin-dialog";
import { api } from "./tauri";
import { settings, shownMode, type Settings } from "./theme";
import { customSounds, refreshSounds } from "./sounds";
import { streamUrl } from "./media";

export const THEME_EXT = "aquatheme";
const SHARED_KEYS = [
  "mode", "palette", "density", "fontScale", "wallpaper", "wallpaperCustom", "customColors",
  "customFontName", "customFontData", "themePreset", "alphas", "stickerSize", "mediaMaxWidth",
  "bubbleRadius", "autoplayGifs", "autoplayStickers", "autoplayVideos", "messageSound", "soundVolume",
] as const satisfies readonly (keyof Settings)[];

export interface ThemeFile {
  format: "aquamarine-theme";
  version: 1;
  name: string;
  createdAt: string;
  settings: Partial<Settings>;
  /** Custom sound files used by the theme (base64). */
  sounds?: { name: string; data: string }[];
}

function toB64(bytes: Uint8Array): string {
  let bin = "";
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(bin);
}
function fromB64(s: string): Uint8Array {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export async function buildThemeFile(name: string): Promise<ThemeFile> {
  const s = get(settings);
  const picked: Partial<Settings> = {};
  for (const k of SHARED_KEYS) if (s[k] !== undefined) (picked as Record<string, unknown>)[k] = s[k];
  const file: ThemeFile = { format: "aquamarine-theme", version: 1, name: name.trim() || "My theme", createdAt: new Date().toISOString(), settings: picked };
  if (s.messageSound?.startsWith("file:")) {
    await refreshSounds();
    const f = get(customSounds).find((x) => x.id === s.messageSound.slice(5));
    if (f) {
      try {
        const buf = new Uint8Array(await (await fetch(await streamUrl(f.path))).arrayBuffer());
        file.sounds = [{ name: f.id, data: toB64(buf) }];
      } catch { /* share without the sound */ }
    }
  }
  return file;
}

const fileName = (name: string) => `${(name.trim() || "theme").replace(/[\\/:*?"<>|]+/g, "_")}.${THEME_EXT}`;

/** Save dialog → file on disk. Returns the path, or null if cancelled. */
export async function exportThemeToFile(name: string): Promise<string | null> {
  const path = await save({ title: "Save theme", defaultPath: fileName(name), filters: [{ name: "Aquamarine theme", extensions: [THEME_EXT] }] });
  if (!path) return null;
  await api.writeThemeFile(path, JSON.stringify(await buildThemeFile(name), null, 1));
  return path;
}

/** Send the theme into a chat as a file. */
export async function sendThemeToChat(peerId: string, name: string): Promise<void> {
  const bytes = new TextEncoder().encode(JSON.stringify(await buildThemeFile(name)));
  await api.attachBytes(peerId, fileName(name), "application/json", Array.from(bytes));
}

function validate(raw: unknown): ThemeFile {
  const f = raw as ThemeFile;
  if (!f || f.format !== "aquamarine-theme" || typeof f.settings !== "object") throw new Error("not an Aquamarine theme file");
  const clean: Partial<Settings> = {};
  for (const k of SHARED_KEYS) {
    const v = (f.settings as Record<string, unknown>)[k];
    if (v !== undefined) (clean as Record<string, unknown>)[k] = v;
  }
  // Wallpaper / font must stay data: URLs or CSS gradients (no remote fetches).
  if (typeof clean.wallpaperCustom === "string" && /url\(\s*["']?(?!data:)/i.test(clean.wallpaperCustom)) delete clean.wallpaperCustom;
  if (typeof clean.customFontData === "string" && !clean.customFontData.startsWith("data:")) delete clean.customFontData;
  return { ...f, settings: clean };
}

/** Apply a theme from its JSON text. Returns the theme's name. */
export async function applyThemeText(text: string): Promise<string> {
  const f = validate(JSON.parse(text));
  for (const snd of f.sounds ?? []) {
    try { await api.saveSound(snd.name, Array.from(fromB64(snd.data))); } catch { /* skip */ }
  }
  if (f.sounds?.length) await refreshSounds();
  settings.update((s) => ({ ...s, ...f.settings }));
  return f.name;
}

async function applyAceTheme(bytes: Uint8Array<ArrayBuffer>): Promise<string> {
  const ace = await import("@applememestm-pixel/ace");
  const theme = await ace.importAcePackage(new Blob([bytes]));
  const tokens = ace.resolveAce({ version: 1, tokens: theme.tokens });
  const mode = ace.acePresets.find((preset) => preset.id === tokens.palette)?.mode ?? shownMode(get(settings));
  const palette = { ...ace.defaultColors(mode, tokens.palette), ...theme.colors?.[mode] };
  const customColors = {
    "--bg-shell": palette.bg, "--bg-list": palette.bar, "--bg-rail": palette.bar,
    "--bg-input": palette.surface, "--bg-bubble-in": palette.raised,
    "--bg-surface": palette.surface, "--bg-surface-2": palette.raised,
    "--border": palette.line, "--border-strong": palette.lineStrong, "--bg-active": palette.active,
    "--fg": palette.text, "--fg-muted": palette.muted, "--fg-dim": palette.muted,
    "--accent": palette.accent, "--accent-2": palette.secondary,
  };
  const changes: Partial<Settings> = {
    mode, themePreset: undefined, customColors,
    density: tokens.density === "compact" ? "compact" : "comfortable",
    avatarRadius: tokens.avatarShape === "rounded" ? 23 : 50,
    fontScale: tokens.textSize === "large" ? 1.15 : 1,
    corners: tokens.corners === "square" ? 0.35 : tokens.corners === "rounded" ? 1.6 : 1,
    wallpaper: "none", wallpaperPath: undefined, wallpaperCustom: undefined,
    customFontName: undefined, customFontData: undefined,
  };
  if (typeof theme.layout?.radius === "number") changes.corners = theme.layout.radius / 16;
  if (theme.font) {
    const tag = new TextDecoder().decode(theme.font.subarray(0, 4));
    const mime = tag === "wOF2" ? "woff2" : tag === "wOFF" ? "woff" : tag === "OTTO" ? "otf" : "ttf";
    const source = `url(data:font/${mime};base64,${toB64(theme.font)})`;
    await new FontFace("AceThemeImport", source).load();
    changes.customFontName = theme.name;
    changes.customFontData = source.slice(4, -1);
  }
  if (theme.background) {
    const image = await createImageBitmap(new Blob([theme.background], { type: "image/png" }));
    image.close();
    changes.wallpaperPath = await api.saveWallpaper("ace-wallpaper.png", Array.from(theme.background));
    changes.wallpaper = "custom";
  }
  settings.update((current) => ({ ...current, ...changes }));
  return theme.name;
}

export async function applyThemeFromPath(path: string): Promise<string> {
  const bytes = new Uint8Array(await api.readThemeFile(path));
  if (bytes[0] === 0x50 && bytes[1] === 0x4b) return applyAceTheme(bytes);
  return applyThemeText(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
}

/** Open dialog → apply. Returns the name, or null if cancelled. */
export async function pickAndApplyTheme(): Promise<string | null> {
  const res = await open({ multiple: false, directory: false, title: "Open theme", filters: [{ name: "Aquamarine / ACE", extensions: [THEME_EXT, "aqtheme", "json"] }] });
  const path = Array.isArray(res) ? res[0] : res;
  if (!path) return null;
  return applyThemeFromPath(path);
}
