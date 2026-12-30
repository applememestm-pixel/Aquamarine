/**
 * Theme + per-user settings. Applied by writing CSS custom properties
 * (--accent, --accent-2, --bg-shell, …) on <html>, so every styled
 * element in the app re-colours live. All of it saved in localStorage
 * so the choice survives a restart.
 *
 * Inspired by the PipoHuy ThemeStore / AppSettings pair — Discord-like
 * presets with a dark default, two palette knobs and a density toggle.
 */

import { IS_MOBILE } from "./platform";
import { writable, get } from "svelte/store";
import { convertFileSrc } from "@tauri-apps/api/core";

export type Mode = "dark" | "light" | "auto";
export type Density = "comfortable" | "compact";

export interface Palette {
  /** Canonical slug of the preset ("aqua", "blurple", …). */
  id: string;
  /** Human-readable label for the picker. */
  name: string;
  /** Primary accent — buttons, verified dots, outgoing bubbles. */
  accent: string;
  /** Secondary accent — gradients, two-tone glow. */
  accent2: string;
  /** Soft tint of accent used for hover backgrounds + bubble lifts. */
  accentSoft: string;
  /** Thin halo colour applied as the box-shadow glow. */
  accentGlow: string;
}

/** Palette presets inspired by what felt right in PipoHuy + what reads
 *  as "ours". The first entry is the current default. */
export const PALETTES: Palette[] = [
  { id: "aqua",     name: "Aquamarine",   accent: "#00E5C7", accent2: "#7B5CFF", accentSoft: "rgba(0,229,199,0.14)",  accentGlow: "rgba(0,229,199,0.45)"  },
  { id: "blurple",  name: "Blurple",      accent: "#5865F2", accent2: "#9B6CFF", accentSoft: "rgba(88,101,242,0.15)", accentGlow: "rgba(88,101,242,0.5)"  },
  { id: "rose",     name: "Rose",         accent: "#FF7CAC", accent2: "#FFB067", accentSoft: "rgba(255,124,172,0.14)",accentGlow: "rgba(255,124,172,0.45)"},
  { id: "emerald",  name: "Emerald",      accent: "#2ECC71", accent2: "#1ABC9C", accentSoft: "rgba(46,204,113,0.14)", accentGlow: "rgba(46,204,113,0.45)" },
  { id: "sunset",   name: "Sunset",       accent: "#FF6B6B", accent2: "#FFD93D", accentSoft: "rgba(255,107,107,0.14)",accentGlow: "rgba(255,107,107,0.45)"},
  { id: "midnight", name: "Midnight",     accent: "#A788FF", accent2: "#3E8EFF", accentSoft: "rgba(167,136,255,0.14)",accentGlow: "rgba(167,136,255,0.5)" },
];

/** Pre-canned chat background wallpapers. "none" uses the room's
 *  natural dark gradient; the rest are soft CSS gradients evocative
 *  of Telegram-style patterns. "custom" lets the user drop in a
 *  data URL from a local image. */
export interface Wallpaper {
  id: string;
  name: string;
  /** Full CSS `background` value (gradients, image URLs, …). */
  css: string;
}

export const WALLPAPERS: Wallpaper[] = [
  { id: "none",      name: "Default",    css: "" },
  { id: "aurora",    name: "Aurora",     css: "radial-gradient(1200px 500px at 20% 10%, color-mix(in srgb, var(--accent) 14%, transparent), transparent 60%), radial-gradient(900px 420px at 85% 90%, color-mix(in srgb, var(--accent-2) 14%, transparent), transparent 60%), var(--bg-shell)" },
  { id: "sunrise",   name: "Sunrise",    css: "radial-gradient(1000px 500px at 15% 90%, rgba(255,124,172,0.17), transparent 60%), radial-gradient(900px 420px at 85% 10%, rgba(255,176,103,0.14), transparent 60%), #15121A" },
  { id: "ocean",     name: "Ocean",      css: "linear-gradient(135deg, #0a2a3a 0%, #0f1b2d 50%, #0a1420 100%)" },
  { id: "forest",    name: "Forest",     css: "radial-gradient(900px 500px at 20% 10%, rgba(46,204,113,0.14), transparent 60%), radial-gradient(900px 420px at 85% 90%, rgba(26,188,156,0.12), transparent 60%), #0D1715" },
  { id: "midnight",  name: "Midnight",   css: "linear-gradient(135deg, #0F0A26 0%, #1A1240 50%, #0A0820 100%)" },
  { id: "parchment", name: "Parchment",  css: "radial-gradient(1000px 500px at 50% 0%, #faf6ea, #f0e9d2 70%, #e9e0c0)" },
  { id: "sakura",    name: "Sakura",     css: "radial-gradient(900px 500px at 80% 0%, rgba(255,183,213,0.22), transparent 60%), radial-gradient(800px 420px at 10% 100%, rgba(255,140,190,0.16), transparent 60%), #1a1018" },
  { id: "lavender",  name: "Lavender",   css: "linear-gradient(160deg, #241c3a 0%, #2d2350 45%, #1b1630 100%)" },
  { id: "mint",      name: "Mint",       css: "radial-gradient(1000px 500px at 30% 0%, rgba(120,255,214,0.16), transparent 60%), linear-gradient(180deg, #0e1f1c, #0a1513)" },
  { id: "peach",     name: "Peach",      css: "linear-gradient(135deg, #ffe3d3 0%, #ffd1dc 50%, #f8e1ff 100%)" },
  { id: "arctic",    name: "Arctic",     css: "linear-gradient(180deg, #eaf4ff 0%, #d9ecff 60%, #cfe3f7 100%)" },
  { id: "sunset",    name: "Sunset",     css: "linear-gradient(180deg, #2b1238 0%, #6a1f4a 45%, #c2513a 80%, #f3a259 100%)" },
  { id: "deepsea",   name: "Deep sea",   css: "radial-gradient(1000px 600px at 50% 120%, rgba(0,180,255,0.18), transparent 60%), linear-gradient(180deg, #020b18, #04182e)" },
  { id: "grid",      name: "Neon grid",  css: "linear-gradient(rgba(0,229,199,0.07) 1px, transparent 1px) 0 0 / 32px 32px, linear-gradient(90deg, rgba(0,229,199,0.07) 1px, transparent 1px) 0 0 / 32px 32px, #070b12" },
  { id: "dots",      name: "Dots",       css: "radial-gradient(rgba(255,255,255,0.08) 1.2px, transparent 1.6px) 0 0 / 18px 18px, #0d1018" },
  { id: "diagonal",  name: "Lines",      css: "repeating-linear-gradient(45deg, rgba(255,255,255,0.035) 0 2px, transparent 2px 14px), #10131c" },
  { id: "carbon",    name: "Carbon",     css: "linear-gradient(27deg, #151515 5px, transparent 5px) 0 5px / 20px 20px, linear-gradient(207deg, #151515 5px, transparent 5px) 10px 0 / 20px 20px, linear-gradient(27deg, #222 5px, transparent 5px) 0 10px / 20px 20px, linear-gradient(207deg, #222 5px, transparent 5px) 10px 5px / 20px 20px, linear-gradient(90deg, #1b1b1b 10px, transparent 10px) 0 0 / 20px 20px, #1d1d1d" },
  { id: "aurora2",   name: "Northern",   css: "radial-gradient(1200px 400px at 20% 0%, rgba(80,255,170,0.18), transparent 60%), radial-gradient(1000px 400px at 80% 10%, rgba(140,90,255,0.2), transparent 60%), #050913" },
  { id: "matcha",    name: "Matcha",     css: "linear-gradient(160deg, #e9f2df 0%, #d8e8c8 60%, #c9dcb5 100%)" },
  { id: "stars",     name: "Stars",      css: "radial-gradient(2px 2px at 20% 30%, rgba(255,255,255,0.4), transparent 2px), radial-gradient(1.5px 1.5px at 70% 60%, rgba(255,255,255,0.3), transparent 2px), radial-gradient(2px 2px at 40% 80%, rgba(255,255,255,0.4), transparent 2px), radial-gradient(1.5px 1.5px at 85% 20%, rgba(255,255,255,0.3), transparent 2px), linear-gradient(180deg, #0A0E1A, #06080F)" },
];

/**
 * Complete themes (surfaces + text + accents), à la editor themes.
 * Picking one sets the mode too; the theme editor and transparency still
 * apply on top.
 */
export interface ThemePreset {
  id: string;
  name: string;
  mode: "dark" | "light";
  colors: Record<string, string>;
}
const T = (id: string, name: string, mode: "dark" | "light", shell: string, rail: string, list: string, input: string, bubble: string, fg: string, muted: string, dim: string, accent: string, accent2: string): ThemePreset => ({
  id, name, mode,
  colors: {
    "--bg-shell": shell, "--bg-rail": rail, "--bg-list": list, "--bg-input": input,
    "--bg-bubble-in": bubble, "--bg-surface": input, "--bg-surface-2": bubble, "--bg-void": rail,
    "--fg": fg, "--fg-muted": muted, "--fg-dim": dim, "--accent": accent, "--accent-2": accent2,
  },
});
export const THEMES: ThemePreset[] = [
  T("wave-dark", "Aquamarine", "dark", "#22252e", "#1c2029", "#272b35", "#303641", "#333946", "#f5f8fb", "#bfccd3", "#9cabb6", "#83e7dc", "#4bb4bd"),
  T("wave-light", "Aquamarine Light", "light", "#e4f3f5", "#d4edef", "#f5fcfc", "#ffffff", "#ffffff", "#16313a", "#45636b", "#56717a", "#086971", "#167487"),
  T("classic-dark", "Classic Dark", "dark", "#10161b", "#101820", "#182129", "#1c2831", "#23313b", "#edf4f6", "#a7b9c2", "#92a4ae", "#73c0b8", "#6b9ca9"),
  T("classic-light", "Classic Light", "light", "#e7efef", "#e5eeee", "#fcfdfd", "#ffffff", "#ffffff", "#18272e", "#4c636f", "#5e747e", "#286e69", "#3c7486"),
  // CeZeOs — the project's own look (the website and both server panels):
  // near-black / cream, dark green, flat; the default since 1.21.0-14.
  T("cezeos", "CeZeOs", "dark", "#0c0f0d", "#090b0a", "#0f1310", "#151a16", "#1a1f1b", "#ece8dd", "#aaa89f", "#6e6d67", "#3fa866", "#1b6b3e"),
  T("cezeos-light", "CeZeOs Light", "light", "#f2efe6", "#ebe7dc", "#f6f3eb", "#ffffff", "#ffffff", "#121512", "#535a54", "#868b84", "#2f9356", "#1b6b3e"),
  T("github-dark", "GitHub Dark", "dark", "#0d1117", "#010409", "#0d1117", "#161b22", "#161b22", "#e6edf3", "#9198a1", "#6e7681", "#2f81f7", "#a371f7"),
  T("github-light", "GitHub Light", "light", "#ffffff", "#f6f8fa", "#f6f8fa", "#ffffff", "#f6f8fa", "#1f2328", "#59636e", "#8c959f", "#0969da", "#8250df"),
  T("vscode-dark", "VS Code Dark+", "dark", "#1e1e1e", "#181818", "#252526", "#2d2d2d", "#2d2d30", "#d4d4d4", "#a0a0a0", "#6a6a6a", "#007acc", "#c586c0"),
  T("vscode-light", "VS Code Light+", "light", "#ffffff", "#f3f3f3", "#f3f3f3", "#ffffff", "#f3f3f3", "#1f1f1f", "#616161", "#8a8a8a", "#007acc", "#af00db"),
  T("darcula", "IntelliJ Darcula", "dark", "#2b2b2b", "#313335", "#3c3f41", "#45494a", "#313335", "#bbbbbb", "#a9b7c6", "#787878", "#cc7832", "#6897bb"),
  T("dracula", "Dracula", "dark", "#282a36", "#191a21", "#21222c", "#343746", "#343746", "#f8f8f2", "#bdbfc9", "#6272a4", "#bd93f9", "#ff79c6"),
  T("one-dark", "One Dark", "dark", "#282c34", "#21252b", "#21252b", "#2c313c", "#2c313c", "#abb2bf", "#8b919d", "#5c6370", "#61afef", "#c678dd"),
  T("tokyo-night", "Tokyo Night", "dark", "#1a1b26", "#16161e", "#16161e", "#24283b", "#24283b", "#c0caf5", "#a9b1d6", "#565f89", "#7aa2f7", "#bb9af7"),
  T("nord", "Nord", "dark", "#2e3440", "#272c36", "#3b4252", "#434c5e", "#3b4252", "#eceff4", "#d8dee9", "#7b88a1", "#88c0d0", "#b48ead"),
  T("catppuccin-mocha", "Catppuccin Mocha", "dark", "#1e1e2e", "#11111b", "#181825", "#313244", "#313244", "#cdd6f4", "#a6adc8", "#6c7086", "#cba6f7", "#89b4fa"),
  T("catppuccin-latte", "Catppuccin Latte", "light", "#eff1f5", "#dce0e8", "#e6e9ef", "#ffffff", "#e6e9ef", "#4c4f69", "#6c6f85", "#9ca0b0", "#8839ef", "#1e66f5"),
  T("gruvbox", "Gruvbox", "dark", "#282828", "#1d2021", "#1d2021", "#3c3836", "#3c3836", "#ebdbb2", "#bdae93", "#7c6f64", "#fabd2f", "#fe8019"),
  T("monokai", "Monokai", "dark", "#272822", "#1e1f1c", "#1e1f1c", "#3e3d32", "#3e3d32", "#f8f8f2", "#cfcfc2", "#75715e", "#a6e22e", "#f92672"),
  T("solarized-dark", "Solarized Dark", "dark", "#002b36", "#00212b", "#073642", "#073642", "#073642", "#eee8d5", "#93a1a1", "#657b83", "#2aa198", "#6c71c4"),
  T("solarized-light", "Solarized Light", "light", "#fdf6e3", "#eee8d5", "#eee8d5", "#fdf6e3", "#eee8d5", "#073642", "#586e75", "#93a1a1", "#268bd2", "#d33682"),
  T("rose-pine-dawn", "Rosé Pine Dawn", "light", "#faf4ed", "#f2e9e1", "#fffaf3", "#fffaf3", "#f2e9e1", "#575279", "#797593", "#9893a5", "#d7827e", "#907aa9"),
  T("tg-night", "Telegram Night", "dark", "#212121", "#181818", "#212121", "#2c2c2c", "#2c2c2c", "#ffffff", "#aaaaaa", "#707579", "#8774e1", "#6c5ce7"),
  T("tg-day", "Telegram Day", "light", "#ffffff", "#f4f4f5", "#ffffff", "#f4f4f5", "#ffffff", "#000000", "#707579", "#a2acb4", "#3390ec", "#6c5ce7"),
  T("amethyst-dusk", "Amethyst Dusk", "dark", "#211d2b", "#171521", "#24202f", "#302a3c", "#302a3c", "#f1eafa", "#c2b5d4", "#82758f", "#b493f4", "#e38bdc"),
  T("sakura", "Sakura", "light", "#f8edf1", "#f0e3e9", "#fff8fa", "#ffffff", "#fff8fa", "#34252d", "#6f5964", "#9d8792", "#d45e8b", "#9c75cf"),
  T("forest", "Forest", "dark", "#17241f", "#101b17", "#1a2a23", "#24372e", "#24372e", "#e8f2eb", "#b2c7b8", "#718978", "#78c89a", "#53aeb0"),
  T("amber", "Amber", "dark", "#282219", "#1c1812", "#30271c", "#3c3022", "#3c3022", "#fff3dc", "#d8c5a4", "#93816a", "#e8ad52", "#d77850"),
  T("ocean", "Ocean", "dark", "#17232b", "#101a21", "#1b2a34", "#263945", "#263945", "#e8f3f8", "#b0c6d1", "#718b99", "#5dc4d4", "#5c8ee6"),
];

/** A fully user-editable colour slot. The theme editor exposes these as
 *  colour pickers; whatever the user sets overrides the palette/mode
 *  defaults live. Keys are the CSS custom properties written on <html>. */
export interface EditableColor {
  key: string;   // CSS var, e.g. "--accent"
  label: string;
  group: "Accent" | "Surfaces" | "Text";
  /** Baseline hex for dark / light so the picker shows something sensible. */
  dark: string;
  light: string;
  /** Human description of what this colour drives — shown as a tooltip. */
  desc: string;
}

export const EDITABLE_COLORS: EditableColor[] = [
  { key: "--accent",       label: "Primary accent",   group: "Accent",   dark: "#00E5C7", light: "#00B59E", desc: "Main brand colour: buttons, your outgoing bubbles, active tabs, links and highlights." },
  { key: "--accent-2",     label: "Secondary accent", group: "Accent",   dark: "#7B5CFF", light: "#7B5CFF", desc: "Second colour of gradients and glows (send button, avatars, accent fades)." },
  { key: "--bg-shell",     label: "App background",   group: "Surfaces", dark: "#0C0F17", light: "#F7F8FB", desc: "The main window background behind the chat area." },
  { key: "--bg-rail",      label: "Side rail",        group: "Surfaces", dark: "#070A12", light: "#EEF0F6", desc: "The narrow icon rail on the far left (and the mobile bottom bar)." },
  { key: "--bg-list",      label: "Chat list",        group: "Surfaces", dark: "#0A0D15", light: "#F2F3F8", desc: "Background of the chat list and side panels." },
  { key: "--bg-input",     label: "Inputs / cards",   group: "Surfaces", dark: "#141825", light: "#FFFFFF", desc: "Text fields, cards, the message composer and other raised surfaces." },
  { key: "--bg-bubble-in", label: "Incoming bubble",  group: "Surfaces", dark: "#141825", light: "#FFFFFF", desc: "Background of messages you receive from other people." },
  { key: "--fg",           label: "Text",             group: "Text",     dark: "#E5EAF2", light: "#15181F", desc: "Primary text colour used for message content and headings." },
  { key: "--fg-muted",     label: "Muted text",       group: "Text",     dark: "#9CA3B2", light: "#4F5663", desc: "Secondary text: previews, subtitles, less important labels." },
  { key: "--fg-dim",       label: "Dim text",         group: "Text",     dark: "#5E6675", light: "#8A91A0", desc: "Faint text: timestamps, hints, section captions." },
];

/** What a double tap on a message does (exteraGram). "auto": reply with a
 *  mouse, ❤ with a finger. */
export type DblTap = "auto" | "react" | "reply" | "copy" | "forward" | "edit" | "save" | "delete" | "none";
export interface Settings {
  mode: Mode;
  palette: string;   // palette id
  density: Density;
  fontScale: number; // 0.85–1.4, the text of messages, chat rows and the composer
  /** Everything bigger or smaller, like a browser's page zoom (0.8–1.3). */
  uiScale?: number;
  wallpaper: string; // wallpaper id, or "custom"
  wallpaperCustom?: string; // legacy: CSS with a data: URL (migrated to a file)
  /** Custom wallpaper: a file in <data>/wallpapers/. */
  wallpaperPath?: string;
  /** Darkening over a custom wallpaper, 0–0.8. */
  wallpaperDim?: number;
  /** See-through menus, popovers and dialogs (frosted glass). */
  glassMenus?: boolean;
  /** Contrast rows: every other chat / person a shade darker, so neighbours don't merge. */
  contrastRows?: boolean;
  /** Shape of the interface: 0.35 square-ish … 1 standard … 1.6 round. */
  corners?: number;
  /** How solid they are with glassMenus on, 0.35–0.95. */
  menuAlpha?: number;
  // Behaviour
  enterToSend: boolean;       // Enter sends (true) vs newline (false)
  autoDownloadMedia: boolean; // auto-fetch inline media on receive
  linkPreviews: boolean;      // fetch previews for links (and videos behind them)
  /** Message times with seconds (12:30:45). */
  showSeconds?: boolean;
  // Notifications
  notifySound: boolean;       // play a chime on incoming message
  /** Android: stay connected in the background (a quiet persistent notification). Default on. */
  bgConnection?: boolean;
  notifyDesktop: boolean;     // OS desktop notification on incoming
  /** What a notification shows: the text, only who wrote, or only that
   *  there's a new message (Telegram's "Message preview"). */
  notifyPreview?: "full" | "sender" | "none";
  notifyOnV2?: boolean;       // the one-time "on by default" migration ran
  // --- Full customisation (the theme editor) ---
  /** Per-var colour overrides (CSS var → hex). Wins over palette/mode. */
  customColors?: Record<string, string>;
  /** A user-loaded UI font: label + the font file as a data: URL. */
  customFontName?: string;
  customFontData?: string;
  /** The app's own logo: follows the theme, a preset, or a custom picture. */
  appIcon?: { mode: "default" | "custom" | "theme" | "preset"; preset?: string; custom?: string };
  /** Complete theme (THEMES id); empty = the built-in look. */
  themePreset?: string;
  /** 1.21.0-14: the CeZeOs theme became the default; set once the old
   *  default (Aquamarine palette, no preset) has been moved to it. */
  cezeosV1?: boolean;
  /** Lightweight mode: no glass blur, no drifting glow, flat shadows, fewer
   *  looping animations ("auto": on for weak devices and Linux). */
  liteFx?: "auto" | "on" | "off";
  /** Telegram's day / night themes: what "Night mode" / "Day mode" switches
   *  to — the theme last used in that mode (preset, palette, own colours). */
  dayNight?: Partial<Record<"light" | "dark", { mode: Mode; palette: string; themePreset?: string; customColors?: Record<string, string>; bubbleOut?: string; bubbleIn?: string }>>;
  /** Last resolved appearance while mode=auto; keeps edits with the actual day/night look. */
  autoBase?: "light" | "dark";
  /** Opacity of block/ordinary control fills, 0–1. Foreground remains opaque. */
  alphas?: { bubbles?: number; panels?: number; inputs?: number; buttons?: number };
  // --- Chat look & media ---
  stickerSize: number;     // px
  mediaMaxWidth: number;   // px, photos / GIFs / videos in bubbles
  bubbleRadius: number;    // px
  sttModel?: "tinyasr" | "gigaam" | "server" | "whisper"; // whisper: legacy persisted preference only
  sttLanguage?: "auto" | "ru" | "en" | "uk";
  autoplayGifs: boolean;   // GIFs animate in chats (off: tap to play)
  autoplayStickers: boolean; // animated stickers / emoji play
  autoplayVideos: boolean; // round videos & link videos start muted by themselves
  // --- Sounds ---
  /** Message sound: built-in id ("ding", "pop", …) or "file:<name>". */
  messageSound: string;
  /** Reacting with this emoji saves the message to Saved Messages (private, not sent). "" = off. */
  favReaction?: string;
  /** Calendar reminders (a different sound by default). */
  reminderSound?: string;
  soundVolume: number;     // 0–1
  /** Per chat (peer / group id) sound, same ids as messageSound; "none" = silent. */
  chatSounds?: Record<string, string>;
  // --- Data and storage ---
  /** Automatic media download by kind of chat, up to `limitMb`. */
  autoDl?: { private: boolean; groups: boolean; channels: boolean; limitMb: number };
  /** Ask where to save every downloaded file. */
  askDownloadPath?: boolean;
  // --- Look of avatars ---
  /** Corner of avatars in % of their size: 50 = circle, 0 = square. */
  avatarRadius?: number;
  /** The same for groups / servers and for channels. */
  avatarRadiusGroup?: number;
  avatarRadiusChannel?: number;
  /** Phones: floating see-through panels (header, message field, tab bar)
   *  like the new Telegram, and how opaque they are (0 — only the outline). */
  /** Android widget: show the last message's text (off: names and counts). */
  widgetText?: boolean;
  /** Send error reports to the developer and to your server (on unless false). */
  reportErrors?: boolean;
  /** The Navidrome add-on (lib/music.ts): music tab, player, track cards. */
  navidrome?: boolean;
  /** Show what I play from Navidrome as my activity ("Listening to …"). */
  musicShare?: boolean;
  /** Message colours in every chat (a chat theme can still override them). */
  bubbleOut?: string;
  bubbleIn?: string;
  glass?: boolean;
  /** Floating panels' shape (phones): rounded pills or nearly square. */
  panelShape?: "round" | "square";
  glassAlpha?: number;
  /** Settings: show the sections for experienced users (network, own
   *  server, ghost mode, bots…). Off: only what everyone needs. */
  advancedSettings?: boolean;
  // --- Window title bar (desktop) ---
  titleChatName?: boolean;
  titleAccount?: boolean;
  titleUnread?: boolean;
  // --- System integration (desktop) ---
  tray?: boolean;
  trayMono?: boolean;
  restoreWindows?: boolean;
  /** Privacy rules: suggest people while typing a username (default on). */
  privSuggest?: boolean;
  /** "What's new" after an update (default on). */
  whatsNew?: boolean;
  // --- Power saving: what may move ---
  power?: { stickers: boolean; emoji: boolean; chat: boolean; calls: boolean; ui: boolean; particles?: boolean };
  /** Power saving mode: 0 off, 100 always, else "when the battery is below N%". */
  powerMode?: number;
  // ---- From exteraGram ----
  dblTapIn?: DblTap;
  dblTapOut?: DblTap;
  /** The chat list's title: the app's name, my name or my @username. */
  listTitle?: "app" | "name" | "username";
  centerTitle?: boolean;
  /** No ping / "connecting" badge next to the title. */
  hideNetBadge?: boolean;
  /** My phone number not shown in Settings and my profile header. */
  hidePhone?: boolean;
  folderTabStyle?: "chips" | "pills" | "text";
  /** Message menu: "cards" — reactions / actions / icon row as three cards (Telegram);
   *  "compact" — one small plate, text only; "auto" — cards on a phone, compact on a PC. */
  msgMenu?: "auto" | "cards" | "compact";
  /** Unread counters on folder tabs (default on). */
  folderCounters?: boolean;
  hideAllTab?: boolean;
  /** Scrolling the messages hides the phone keyboard. */
  hideKbOnScroll?: boolean;
  /** Snow over the app (winter mood). */
  snow?: boolean;
}

export const POWER_DEFAULT = { avatars: true, stickers: true, emoji: true, chat: true, calls: true, ui: true, particles: true };
export const AUTODL_DEFAULT = { private: true, groups: true, channels: true, limitMb: 25 };

/** See-through menus: how solid they are unless the slider says otherwise —
 *  mostly glass, a little matte. */
export const MENU_ALPHA = 0.55;

export const DEFAULTS: Settings = {
  mode: "dark",
  palette: "aqua",
  themePreset: "wave-dark",
  cezeosV1: true,
  density: "comfortable",
  fontScale: 1,
  wallpaper: "none",
  enterToSend: true,
  autoDownloadMedia: true,
  linkPreviews: true,
  notifySound: true,
  notifyDesktop: true,
  stickerSize: 128,
  mediaMaxWidth: 360,
  bubbleRadius: 14,
  autoplayGifs: true,
  autoplayStickers: true,
  autoplayVideos: true,
  messageSound: "ding",
  soundVolume: 0.7,
};

/**
 * Interface scale, as a page zoom (so layout, viewport units and pointer
 * coordinates all agree — CSS `zoom` would break them): the webview's zoom
 * on desktop, the viewport tag's scale on phones (MainActivity lets the tag
 * drive it on Android).
 */
let uiScaleNow = 1;
let androidWindowWidth = 0;
const PHONE_UA = typeof navigator !== "undefined" && /android|iphone|ipad/i.test(navigator.userAgent);
function applyUiScale(scale: number, force = false) {
  const s = Math.max(0.8, Math.min(1.3, Number(scale) || 1));
  if (!force && Math.abs(s - uiScaleNow) < 0.001) return;
  uiScaleNow = s;
  const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
  if (inTauri && !PHONE_UA) {
    void import("@tauri-apps/api/webview")
      .then((m) => m.getCurrentWebview().setZoom(s))
      .catch((e) => console.warn("[aqua] zoom:", e));
    return;
  }
  const meta = document.querySelector('meta[name="viewport"]');
  if (!meta) return;
  // The width is spelled out: with only a scale, Android's WebView laid the
  // page out at the screen's width and then shrank it — the app filled 90%
  // of the screen with empty strips on the right and at the bottom.
  const w = Math.round((androidWindowWidth || screen.width || innerWidth) / s);
  meta.setAttribute("content", s === 1
    ? "width=device-width, initial-scale=1.0, maximum-scale=1.0, user-scalable=no, viewport-fit=cover"
    : `width=${w}, initial-scale=${s}, minimum-scale=${s}, maximum-scale=${s}, user-scalable=no, viewport-fit=cover`);
}
if (typeof window !== "undefined" && PHONE_UA) {
  window.addEventListener("aqua-window-width", (event) => {
    const w = (event as CustomEvent<number>).detail;
    if (!Number.isFinite(w) || w <= 0 || w === androidWindowWidth) return;
    androidWindowWidth = w;
    if (uiScaleNow !== 1) applyUiScale(uiScaleNow, true);
  });
  // Turning the phone changes the screen's width.
  window.addEventListener("orientationchange", () => setTimeout(() => applyUiScale(uiScaleNow, true), 250));
}

type DayMode = "light" | "dark";
const deviceMode = (): DayMode => typeof window !== "undefined" && !!window.matchMedia?.("(prefers-color-scheme: light)").matches ? "light" : "dark";
const byId = (id?: string) => THEMES.find(x => x.id === id);
const PAIRS: readonly (readonly [string,string])[] = [
  ["wave-dark","wave-light"], ["classic-dark","classic-light"], ["cezeos","cezeos-light"],
  ["github-dark","github-light"], ["vscode-dark","vscode-light"], ["solarized-dark","solarized-light"],
  ["tg-night","tg-day"], ["catppuccin-mocha","catppuccin-latte"],
];
function pairedPreset(id: string | undefined, mode: DayMode): string {
  if (!id) return "";
  const own = byId(id);
  if (own?.mode === mode) return id;
  const pair = PAIRS.find(p => p.includes(id));
  return pair ? (byId(pair[0])?.mode === mode ? pair[0] : pair[1]) : "";
}
/** Saved theme fields intentionally exclude device-wide UI/opacity, wallpapers and behavior. */
function rememberLook(s: Settings, mode: DayMode) {
  return { mode, palette: s.palette, themePreset: s.themePreset ?? "", customColors: s.customColors, bubbleOut: s.bubbleOut, bubbleIn: s.bubbleIn };
}
function changeLook(s: Settings, from: DayMode, to: DayMode): Settings {
  if (from === to) return s;
  const saved = s.dayNight?.[to];
  const valid = saved && typeof saved === "object" && !Array.isArray(saved) && typeof saved.palette === "string" && (!saved.themePreset || byId(saved.themePreset)?.mode === to);
  const next = valid ? saved : { mode: to, palette: s.palette, themePreset: pairedPreset(s.themePreset,to), customColors: undefined, bubbleOut: undefined, bubbleIn: undefined };
  return { ...s, ...next, themePreset: next.themePreset ?? "", dayNight: { ...s.dayNight, [from]: rememberLook(s,from) } };
}
function syncAuto(s: Settings): Settings {
  if (s.mode !== "auto") return s;
  const now = deviceMode();
  const from = s.autoBase === "dark" || s.autoBase === "light" ? s.autoBase : byId(s.themePreset)?.mode ?? now;
  const switched = changeLook(s,from,now);
  if (switched === s && s.autoBase === now && (!s.themePreset || byId(s.themePreset)?.mode === now)) return s;
  return { ...switched, mode: "auto", autoBase: now, themePreset: pairedPreset(switched.themePreset,now) };
}
/** Fixed preset selection and Mode share one source of truth. */
export function selectTheme(id: string) {
  const p = byId(id);
  if (id && !p) return;
  settings.update(original => {
    const s = syncAuto(original), from = shownMode(s), to = p?.mode ?? from;
    // Tapping the already-selected card must not silently discard edits to it.
    if ((activeTheme(s)?.id ?? "") === id) return s.mode === "auto" ? { ...s, mode: to, autoBase: undefined, themePreset: id } : s;
    return { ...s, mode: to, autoBase: undefined, themePreset: id, customColors: {}, bubbleOut: undefined, bubbleIn: undefined,
      dayNight: from === to ? s.dayNight : { ...s.dayNight, [from]: rememberLook(s,from) } };
  });
}
export function setThemeMode(mode: Mode) {
  settings.update(original => {
    const s = syncAuto(original), from = shownMode(s);
    if (mode === "auto") return syncAuto({ ...s, mode: "auto", autoBase: from });
    const next=changeLook(s,from,mode);return { ...next, mode, autoBase: undefined, themePreset: pairedPreset(next.themePreset,mode) };
  });
}
/** Actual effective preset (used by the editor, selected card and palette). */
export function activeTheme(s: Settings): ThemePreset | undefined {
  const current = syncAuto(s), mode = shownMode(current);
  return byId(pairedPreset(current.themePreset,mode));
}
export function themeColor(s: Settings,key:string,dark:string,light:string): string {
  const current=syncAuto(s), preset=activeTheme(current), p=PALETTES.find(x=>x.id===current.palette)??PALETTES[0];
  return current.customColors?.[key] ?? preset?.colors[key] ?? (key==="--accent"?p.accent:key==="--accent-2"?p.accent2:shownMode(current)==="light"?light:dark);
}
export function selectedPalette(s: Settings,id:string): boolean {
  const p=PALETTES.find(x=>x.id===id);return !!p&&themeColor(s,"--accent","","").toLowerCase()===p.accent.toLowerCase()&&themeColor(s,"--accent-2","","").toLowerCase()===p.accent2.toLowerCase();
}
export function normalizeTheme(s: Settings): Settings {
  if (!["dark","light","auto"].includes(s.mode)) s={...s,mode:"dark"};
  if (s.themePreset && !byId(s.themePreset)) s={...s,themePreset:""};
  if (s.dayNight && (typeof s.dayNight!=="object"||Array.isArray(s.dayNight))) s={...s,dayNight:undefined};
  if (s.mode === "auto") return syncAuto(s);
  // The old selector stored a contradictory mode when picking a fixed preset.
  // Respect the chosen preset on migration, including the former CeZeOs alias.
  if (s.themePreset === "cezeos" && s.mode === "light") return {...s,themePreset:"cezeos-light",autoBase:undefined};
  const p=byId(s.themePreset);
  return p && p.mode !== s.mode ? {...s,mode:p.mode,autoBase:undefined} : s;
}

const KEY = "aqua-settings";

function load(): Settings {
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) return { ...DEFAULTS };
    const parsed = JSON.parse(raw) as Partial<Settings>;
    const s = { ...DEFAULTS, ...parsed };
    // A deliberately selected built-in theme was serialized without its old
    // undefined property. Preserve that choice instead of reselecting Wave.
    if (!Object.hasOwn(parsed,"themePreset") && (parsed.cezeosV1 || parsed.customColors || (parsed.palette && parsed.palette!=="aqua"))) s.themePreset = "";
    // 1.0.61: notifications are on by default (they used to start off, so
    // nobody saw them). Once; switching them off afterwards sticks.
    if (!parsed.notifyOnV2) { s.notifyDesktop = true; s.notifyOnV2 = true; }
    // 1.21.0-14: whoever still has the old default look (the Aquamarine
    // palette, no complete theme, no own colours) moves to CeZeOs, the
    // default now. Once; picking another theme afterwards sticks.
    if (!parsed.cezeosV1) {
      if (!parsed.themePreset && !parsed.customColors && (!parsed.palette || parsed.palette === "aqua")) {
        s.themePreset = "wave-" + (s.mode === "light" ? "light" : "dark");
        if (!parsed.wallpaper || parsed.wallpaper === "aurora") s.wallpaper = "none";
      }
      s.cezeosV1 = true;
    }
    return normalizeTheme(s);
  } catch {
    return { ...DEFAULTS };
  }
}

export const settings = writable<Settings>(load());
let appearanceDraft: Partial<Settings> | null = null;

export function previewAppearance(draft: Partial<Settings> | null) {
  if (appearanceDraft === draft) return;
  appearanceDraft = draft;
  applyAppearance(get(settings));
}

function applyAppearance(s: Settings) {
  apply(syncAuto(appearanceDraft ? { ...s, ...appearanceDraft } : s));
}

settings.subscribe((s) => {
  try { localStorage.setItem(KEY, JSON.stringify(s)); } catch { /* ignore */ }
  applyAppearance(s);
});

/** Write the chosen settings into CSS variables on <html>. */
function apply(s: Settings) {
  if (typeof document === "undefined") return;
  const root = document.documentElement;

  // Resolve mode (auto → prefers-color-scheme)
  const preset = activeTheme(s);
  const classic = preset?.id.startsWith("classic-") ?? false;
  const effectiveMode = shownMode(s);

  root.dataset.theme = effectiveMode;
  root.classList.toggle("classic-chat", classic);
  root.style.setProperty("color-scheme", effectiveMode);

  // Resolve palette
  const p = PALETTES.find((x) => x.id === s.palette) ?? PALETTES[0];
  // Message colours for every chat; the text on them picks itself.
  {
    const lum = (hex: string) => {
      const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim()); if (!m) return 0;
      const n = parseInt(m[1], 16), ch = (v: number) => { const c = v / 255; return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; };
      return 0.2126 * ch((n >> 16) & 255) + 0.7152 * ch((n >> 8) & 255) + 0.0722 * ch(n & 255);
    };
    for (const [v, c] of [["out", s.bubbleOut], ["in", s.bubbleIn]] as const) {
      if (c) { root.style.setProperty(`--bubble-${v}`, c); root.style.setProperty(`--bubble-${v}-fg`, lum(c) > 0.4 ? "#15181F" : "#F2F5FA"); }
      else { root.style.removeProperty(`--bubble-${v}`); root.style.removeProperty(`--bubble-${v}-fg`); }
    }
  }
  root.style.setProperty("--accent",       p.accent);
  root.style.setProperty("--accent-2",     p.accent2);
  root.style.setProperty("--accent-soft",  p.accentSoft);
  root.style.setProperty("--accent-glow",  p.accentGlow);
  root.style.setProperty("--accent-strong", p.accent);
  root.style.setProperty("--accent-2-glow", hexToRgba(p.accent2,0.35));

  // Dark vs light surfaces
  if (effectiveMode === "light") {
    root.style.setProperty("--bg-void",       "#EEF0F6");
    root.style.setProperty("--bg-shell",      "#F7F8FB");
    root.style.setProperty("--bg-rail",       "#EEF0F6");
    root.style.setProperty("--bg-list",       "#F2F3F8");
    root.style.setProperty("--bg-input",      "#FFFFFF");
    root.style.setProperty("--bg-hover",      "rgba(0, 0, 0, 0.04)");
    root.style.setProperty("--bg-active",     "rgba(0, 0, 0, 0.06)");
    root.style.setProperty("--bg-bubble-in",  "#FFFFFF");
    // Cards, menus and the floating glass panels (the tab bar, the chat's
    // header): without this the dark default stayed, and in light mode they
    // were murky grey.
    root.style.setProperty("--bg-surface",    "#FFFFFF");
    root.style.setProperty("--bg-surface-2",  "#FFFFFF");
    root.style.setProperty("--border",        "rgba(0, 0, 0, 0.08)");
    root.style.setProperty("--border-strong", "rgba(0, 0, 0, 0.16)");
    root.style.setProperty("--fg",            "#15181F");
    root.style.setProperty("--fg-muted",      "#4F5663");
    root.style.setProperty("--fg-dim",        "#8A91A0");
  } else {
    // Restore dark defaults (same values as the baked-in :root styles)
    root.style.setProperty("--bg-void",       "#06070C");
    root.style.setProperty("--bg-shell",      "#0C0F17");
    root.style.setProperty("--bg-rail",       "#070A12");
    root.style.setProperty("--bg-list",       "#0A0D15");
    root.style.setProperty("--bg-input",      "#141825");
    root.style.setProperty("--bg-hover",      "rgba(255, 255, 255, 0.04)");
    root.style.setProperty("--bg-active",     "rgba(0, 229, 199, 0.08)");
    root.style.setProperty("--bg-bubble-in",  "#141825");
    root.style.setProperty("--bg-surface",    "#171C28");
    root.style.setProperty("--bg-surface-2",  "#1A1F2E");
    root.style.setProperty("--border",        "rgba(255, 255, 255, 0.06)");
    root.style.setProperty("--border-strong", "rgba(255, 255, 255, 0.14)");
    root.style.setProperty("--fg",            "#E5EAF2");
    root.style.setProperty("--fg-muted",      "#9CA3B2");
    root.style.setProperty("--fg-dim",        "#5E6675");
  }

  // Density affects base padding & gap scale through a multiplier.
  root.style.setProperty("--density", s.density === "compact" ? "0.84" : "1");

  // Text size: message text, chat rows and the composer follow --font-scale.
  root.style.setProperty("--font-scale", String(s.fontScale));
  root.style.fontSize = `${16 * s.fontScale}px`;
  applyUiScale(s.uiScale ?? 1);

  // Chat wallpaper — ChatWindow reads `--chat-wallpaper` on the
  // .messages container. "none" clears it; "custom" uses the stored
  // data URL; everything else is a preset's CSS value.
  let wallCss = "";
  if (s.wallpaper === "custom" && s.wallpaperPath) {
    const d = s.wallpaperDim ?? 0.3;
    let url = s.wallpaperPath;
    try { url = convertFileSrc(s.wallpaperPath); } catch { /* browser preview */ }
    wallCss = `linear-gradient(rgba(12,15,23,${d}), rgba(12,15,23,${d})), url("${url}") center / cover no-repeat`;
  } else if (s.wallpaper === "custom" && s.wallpaperCustom) {
    wallCss = s.wallpaperCustom;
  } else {
    const wp = WALLPAPERS.find((w) => w.id === s.wallpaper);
    wallCss = wp?.css ?? "";
  }
  root.style.setProperty("--chat-wallpaper", wallCss || "transparent");

  // --- Complete theme preset (GitHub, VS Code, Dracula, …) ---
  if (preset) {
    for (const [k, v] of Object.entries(preset.colors)) root.style.setProperty(k, v);
    root.style.setProperty("--accent-soft", hexToRgba(preset.colors["--accent"], 0.14));
    root.style.setProperty("--accent-glow", hexToRgba(preset.colors["--accent"], 0.42));
    root.style.setProperty("--accent-strong", preset.colors["--accent"]);
    root.style.setProperty("--accent-2-glow", hexToRgba(preset.colors["--accent-2"], 0.35));
    const light = preset.mode === "light";
    root.style.setProperty("--border", light ? "rgba(0,0,0,0.09)" : "rgba(255,255,255,0.07)");
    root.style.setProperty("--border-strong", light ? "rgba(0,0,0,0.17)" : "rgba(255,255,255,0.14)");
    root.style.setProperty("--bg-hover", light ? "rgba(0,0,0,0.045)" : "rgba(255,255,255,0.045)");
    root.style.setProperty("--bg-active", hexToRgba(preset.colors["--accent"], 0.1));
    // CeZeOs is flat: no halos, no drifting glow behind the app.
    if (preset.id.startsWith("cezeos")) {
      root.style.setProperty("--accent-glow", hexToRgba(preset.colors["--accent"], 0.1));
      root.style.setProperty("--accent-2-glow", hexToRgba(preset.colors["--accent-2"], 0.08));
      root.style.setProperty("--accent-strong", light ? "#256f43" : "#56bd7c");
    }
  }

  // --- Custom colour overrides (theme editor) win over everything. ---
  const custom = s.customColors ?? {};
  for (const key of [...EDITABLE_COLORS.map(({ key }) => key), "--bg-surface", "--bg-surface-2", "--border", "--border-strong", "--bg-active"]) {
    const value = custom[key];
    if (value) root.style.setProperty(key, value);
  }
  // The editor labels this as Inputs / cards; do not leave raised cards
  // using an old preset when the input/card colour is explicitly overridden.
  if(custom["--bg-input"]&&!custom["--bg-surface"])root.style.setProperty("--bg-surface",custom["--bg-input"]);
  if(custom["--bg-input"]&&!custom["--bg-surface-2"])root.style.setProperty("--bg-surface-2",custom["--bg-input"]);
  // If the accent was customised, keep the soft/glow halos in step so
  // hovers and shadows match the new colour instead of the old teal.
  if (custom["--accent"]) {
    root.style.setProperty("--accent-soft", hexToRgba(custom["--accent"], 0.14));
    root.style.setProperty("--accent-glow", hexToRgba(custom["--accent"], 0.45));
    root.style.setProperty("--accent-strong", custom["--accent"]);
  }

  if (custom["--accent-2"]) root.style.setProperty("--accent-2-glow",hexToRgba(custom["--accent-2"],0.35));
  // Save the opaque source colours before transparency. Button foreground
  // is calculated from the actual theme and composited fills, not mode names.
  const a = s.alphas ?? {};
  const opacity = (n:number|undefined) => Number.isFinite(n) ? Math.max(0,Math.min(1,n!)) : 1;
  const buttonAlpha = opacity(a.buttons ?? a.inputs);
  const color = (key:string) => root.style.getPropertyValue(key).trim();
  const accent=color("--accent"), shell=color("--bg-shell"), surface=color("--bg-surface");
  root.style.setProperty("--bg-surface-solid",surface);
  root.style.setProperty("--button-a",`${Math.round(buttonAlpha*100)}%`);
  root.style.setProperty("--button-accent-fill",`color-mix(in srgb, ${accent} var(--button-a), transparent)`);
  root.style.setProperty("--button-neutral-fill",`color-mix(in srgb, ${surface} var(--button-a), transparent)`);
  root.style.setProperty("--button-accent-fg",contrastOnFill(accent,[shell,surface,color("--bg-list"),color("--bg-input")],buttonAlpha,effectiveMode));
  root.style.setProperty("--on-accent",contrastOnFill(accent,[shell],1,effectiveMode));
  root.classList.toggle("button-transparency",buttonAlpha<0.999);
  const fade = (key: string, alpha: number | undefined) => {
    const n=opacity(alpha); if (n >= 0.999) return;
    const cur = root.style.getPropertyValue(key).trim();
    if (cur) root.style.setProperty(key,`color-mix(in srgb, ${cur} ${Math.round(n*100)}%, transparent)`);
  };
  fade("--bg-bubble-in", a.bubbles);
  fade("--bg-list", a.panels);
  fade("--bg-rail", a.panels);
  fade("--bg-input", a.inputs);
  fade("--bg-surface", a.inputs);
  fade("--bg-surface-2", a.inputs);

  // --- Chat look ---
  root.style.setProperty("--sticker-size", `${s.stickerSize ?? 128}px`);
  root.style.setProperty("--media-max", `${s.mediaMaxWidth ?? 360}px`);
  root.style.setProperty("--bubble-r", `${s.bubbleRadius ?? 14}px`);
  root.classList.toggle("no-autoplay-stickers", s.autoplayStickers === false);
  root.classList.toggle("glass-menus", !!s.glassMenus);
  root.classList.toggle("contrast-rows", !!s.contrastRows);
  root.style.setProperty("--rk", String(s.corners ?? 1));
  const pct = (v: number | undefined) => `${Math.max(0, Math.min(50, v ?? 50))}%`;
  root.style.setProperty("--ava-r", pct(s.avatarRadius));
  root.style.setProperty("--ava-r-group", pct(s.avatarRadiusGroup ?? s.avatarRadius));
  root.style.setProperty("--ava-r-chan", pct(s.avatarRadiusChannel ?? s.avatarRadius));
  // Glass panels: opacity of the panel fill and a blur that fades with it.
  // Glass panels are a phone thing: a PC never turns them on, even when the
  // setting came over from a phone (backup / settings sync).
  // On by default (one look for header, message field and tab bar); off only when switched off.
  const glass = s.glass ?? true;
  root.classList.toggle("glass", glass && IS_MOBILE);
  root.classList.toggle("panels-square", s.panelShape === "square");
  if (glass) {
    const a = Math.max(0, Math.min(100, s.glassAlpha ?? 55));
    root.style.setProperty("--glass-a", `${a}%`);
    root.style.setProperty("--glass-blur", a === 0 ? "0px" : `${Math.round(6 + a * 0.18)}px`);
  } else {
    root.style.removeProperty("--glass-a");
    root.style.removeProperty("--glass-blur");
  }
  // Power saving classes: lib/power.ts (it also watches the battery).
  root.style.setProperty("--menu-alpha", `${Math.round((s.menuAlpha ?? MENU_ALPHA) * 100)}%`);

  // Custom UI font loaded from a file the user picked.
  applyCustomFont(s);
}

/** Choose black/white by worst-case WCAG contrast over common actual surfaces.
 * Custom photos are unbounded, but text remains opaque and has an outline at low fill. */
function contrastOnFill(accent:string,surfaces:string[],alpha:number,mode:DayMode):string {
  const rgb=(v:string):number[]|null=>{const m=/^#([0-9a-f]{6}|[0-9a-f]{3})$/i.exec(v.trim());if(!m)return null;const x=m[1].length===3?m[1].split("").map(c=>c+c).join(""):m[1];return [0,2,4].map(i=>parseInt(x.slice(i,i+2),16));};
  const lum=(v:number[])=>v.map(x=>{const c=x/255;return c<=.04045?c/12.92:((c+.055)/1.055)**2.4;}).reduce((sum,c,i)=>sum+c*[.2126,.7152,.0722][i],0);
  const fg=rgb(accent);if(!fg)return mode==="light"?"#111318":"#ffffff";
  const backgrounds=surfaces.map(x=>rgb(x)).filter((x): x is number[]=>!!x);
  if(!backgrounds.length) backgrounds.push(mode==="light"?[255,255,255]:[20,24,31]);
  const l=backgrounds.map(bg=>lum(bg.map((c,i)=>c*(1-alpha)+fg[i]*alpha)));
  const black=Math.min(...l.map(v=>(v+.05)/.05));const white=Math.min(...l.map(v=>1.05/(v+.05)));
  return black>=white?"#000000":"#ffffff";
}

/** Turn "#RRGGBB" into "rgba(r,g,b,a)". Falls back to the input on
 *  anything that isn't a 6-digit hex. */
function hexToRgba(hex: string, alpha: number): string {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return hex;
  const n = parseInt(m[1], 16);
  const r = (n >> 16) & 255, g = (n >> 8) & 255, b = n & 255;
  return `rgba(${r},${g},${b},${alpha})`;
}

const CUSTOM_FONT_FAMILY = "AquaUserFont";
let loadedFontData: string | null = null;

/** Register (once per data URL) a user-supplied font and point --font-ui
 *  at it. Clearing the font restores the default stack. */
function applyCustomFont(s: Settings) {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  if (s.customFontData) {
    if (loadedFontData !== s.customFontData && "FontFace" in window) {
      try {
        const face = new FontFace(CUSTOM_FONT_FAMILY, `url(${s.customFontData})`);
        face.load().then((f) => {
          // @ts-ignore — document.fonts is a FontFaceSet
          document.fonts.add(f);
          loadedFontData = s.customFontData ?? null;
        }).catch(() => { /* bad font file — ignore */ });
      } catch { /* ignore */ }
    }
    root.style.setProperty(
      "--font-ui",
      `"${CUSTOM_FONT_FAMILY}", "Onest", ui-sans-serif, system-ui, "Apple Color Emoji", "Segoe UI Emoji", "Noto Color Emoji", sans-serif`,
    );
  } else {
    root.style.removeProperty("--font-ui");
  }
}

/** Call once from App.svelte's onMount to kick-start the live
 *  prefers-color-scheme listener when the mode is "auto". */
export function initTheme() {
  applyAppearance(get(settings));
  if (typeof window !== "undefined" && window.matchMedia) {
    const mq = window.matchMedia("(prefers-color-scheme: light)");
    const listener = () => {
      if (get(settings).mode === "auto") settings.update(syncAuto);
    };
    try { mq.addEventListener("change", listener); } catch { mq.addListener(listener); }
  }
}


/**
 * Older versions kept a custom wallpaper as a multi-megabyte data: URL in
 * the settings — rewritten to localStorage on every settings change and
 * pushed into a CSS variable, which made the whole app sluggish. Move it
 * into the wallpaper library (a file) once.
 */
/** Longest side a wallpaper needs: the screen in device pixels, ≤ 2560. */
function wallLongSide(): number {
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  return Math.min(2560, Math.round(Math.max(screen.width || 1920, screen.height || 1080) * dpr));
}

/**
 * Shrink a picture to what the screen can show (JPEG). A 4000-px photo
 * scaled down on every repaint is what makes scrolling stutter, above all
 * when WebKit draws without the GPU. GIFs and small images come back as is.
 */
export async function fitWallpaper(bytes: number[] | Uint8Array, name: string): Promise<{ bytes: number[]; name: string }> {
  const arr = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  if (/\.gif$/i.test(name)) return { bytes: Array.from(arr), name };
  try {
    const bmp = await createImageBitmap(new Blob([arr as Uint8Array<ArrayBuffer>]));
    const max = wallLongSide();
    const long = Math.max(bmp.width, bmp.height);
    if (long <= max * 1.1 && arr.length < 1_500_000) { bmp.close?.(); return { bytes: Array.from(arr), name }; }
    const k = Math.min(1, max / long);
    const c = document.createElement("canvas");
    c.width = Math.round(bmp.width * k); c.height = Math.round(bmp.height * k);
    const ctx = c.getContext("2d");
    if (!ctx) { bmp.close?.(); return { bytes: Array.from(arr), name }; }
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(bmp, 0, 0, c.width, c.height);
    bmp.close?.();
    const blob = await new Promise<Blob | null>((r) => c.toBlob(r, "image/jpeg", 0.9));
    if (!blob) return { bytes: Array.from(arr), name };
    return { bytes: Array.from(new Uint8Array(await blob.arrayBuffer())), name: name.replace(/\.[^.]+$/, "") + "-fit.jpg" };
  } catch {
    return { bytes: Array.from(arr), name };
  }
}

/** The library renamed an extension-less file: point the setting at it. */
export function followWallpaper(list: string[]): void {
  const cur = get(settings).wallpaperPath;
  if (!cur || list.includes(cur)) return;
  const moved = list.find((w) => w.startsWith(cur + "."));
  if (moved) settings.update((x) => ({ ...x, wallpaperPath: moved }));
}

/** Once: replace an oversized wallpaper that is already in use with a fitted copy. */
export async function fitCurrentWallpaper(
  save: (name: string, bytes: number[]) => Promise<string>,
  del: (path: string) => Promise<void>,
  read: (path: string) => Promise<number[]>,
): Promise<void> {
  const s = get(settings);
  const path = s.wallpaper === "custom" ? s.wallpaperPath : undefined;
  if (!path || /-fit\.jpg$|\.gif$/i.test(path)) return;
  try {
    const raw = new Uint8Array(await read(path));
    const name = path.split(/[\\/]/).pop() ?? "wallpaper.jpg";
    const fit = await fitWallpaper(raw, name);
    if (fit.name === name) return;
    const next = await save(fit.name, fit.bytes);
    settings.update((x) => ({ ...x, wallpaperPath: next }));
    await del(path).catch(() => {});
  } catch (e) {
    console.warn("wallpaper fit", e);
  }
}

export async function migrateCustomWallpaper(save: (name: string, bytes: number[]) => Promise<string>): Promise<void> {
  const s = get(settings);
  const m = s.wallpaperCustom ? /url\("?(data:([^;]+);base64,([^")]+))"?\)/.exec(s.wallpaperCustom) : null;
  if (!m) { if (s.wallpaperCustom && s.wallpaperPath) settings.update((x) => ({ ...x, wallpaperCustom: undefined })); return; }
  try {
    const bin = atob(m[3]);
    const bytes = new Array<number>(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    const ext = m[2].split("/")[1]?.replace("jpeg", "jpg") ?? "png";
    const path = await save(`wallpaper.${ext}`, bytes);
    settings.update((x) => ({ ...x, wallpaperPath: path, wallpaperCustom: undefined }));
  } catch (e) {
    console.warn("wallpaper migration", e);
  }
}

/** The mode the interface actually shows, same source as selector and CSS. */
export function shownMode(s: Settings): DayMode {
  return s.mode === "auto" ? deviceMode() : s.mode;
}

/** Day/night quick toggle shares the Appearance Mode transition. */
export function toggleDayNight() { setThemeMode(shownMode(get(settings)) === "light" ? "dark" : "light"); }
