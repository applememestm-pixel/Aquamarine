<script module lang="ts">
  import { settingsOpen, settingsSection, openSettings, closeSettings } from "../panels/settings";
  export { settingsOpen, settingsSection, openSettings, closeSettings };
</script>

<script lang="ts">
  import { compositedMotionMs } from "../motion";
  import { ownAvatar } from "../people";
  import { processing as speechServices, refreshProcessing as refreshSpeech } from "../paid";
  import { defaultSpeechLanguage, downloadModel, sttProgress, speechStatus, selectedSpeechModel, type SpeechModel } from "../stt";
  import Select from "./Select.svelte";
  import { onBack, onScreenBack } from "../back";
  import MyQrSheet from "./MyQrSheet.svelte";
  import { emojiFonts, chooseEmojiStyle } from "../reactionPack";
  import { emojiFontPacks, emojiPreviewStatus, emojiFontStatus, EMOJI_FONT_SAMPLE, loadEmojiPreviews } from "../emojiFonts";
  import { paginateThemeOptions } from "../themePages";
  import { visibleEmojiPackPreviews } from "../emojiPackPreview";
  import { chatLines } from "../listLook";
  import { inAppBrowser } from "../browser";
  import { IS_MOBILE, IS_DESKTOP, IS_ANDROID } from "../platform";
  import { GUIDE } from "../errorCodes";
  import { meetOpen } from "./MeetSheet.svelte";
  import { secretary } from "../botHelpers";
  import Donut from "./Donut.svelte";
  import { LINKS } from "../links";
  import { NOTES, openWhatsNew } from "./WhatsNew.svelte";
  import { AUTODL_DEFAULT, POWER_DEFAULT, type DblTap } from "../theme";
  import { SETTINGS_INDEX } from "../settingsIndex";
  import { powerActive, battery, powerMode } from "../power";
  import { autostartEnabled, setAutostart } from "../desktop";
  import { pickFolder } from "../dialog";
  const PHONE_UI = /android|iphone|ipad/i.test(navigator.userAgent);
  import { hasWidget } from "../widget";
  import { storiesOff, storyNav, storyArchive, pinnedStories, storyArchiveOpen, myStories } from "../stories";
  import { showAdult, showTeen } from "../packRules";
  import { sensitiveBlur, type BlurMode } from "../nsfw";
  import { setStoriesOff } from "../storyFeed";
  import { plugins, pluginsOn, installPlugin, removePlugin, togglePlugin, EXAMPLE_PLUGIN, PLUGIN_CATS, pluginCategory, type PluginCat } from "../plugins";
  import { musicStatus, refreshMusic, openMusic } from "../music";
  import { ATTACH_ITEMS, attachColorKey, attachFront, attachHidden, attachDock, attachFullscreen, attachBots, toggleAttachFront, toggleAttachHidden, moveAttach, toggleAttachBot, resetAttachMenu } from "../attachMenu";
  import { chatLocks } from "../chatLocks";
  import { askSetLock, askRemoveLock, askChangeLock } from "../chatLockUi";
  /** The appearance preview opened full screen (every kind of message). */
  let pvFull = $state(false);
  let previewScreen = $state<HTMLElement | null>(null);
  let qrActions = $state(false);
  let qrSheetOpen = $state(false);
  let themePage = $state(0);
  let themeStrip = $state<HTMLDivElement>();
  const themeOptions = [null, ...THEMES];
  const pagesOfThemes = paginateThemeOptions(themeOptions);
  $effect(() => { if ($settingsOpen && section === "stickers") void loadEmojiPreviews(); });
  const ruUI = navigator.language.startsWith("ru");
  let blockPick = $state("");
  async function testNotification() {
    const { ensureNotifyPermission, osNotify } = await import("../notify");
    if (!(await ensureNotifyPermission(true))) { showToast(tr("The system doesn't allow notifications for Aquamarine")); return; }
    await osNotify("Aquamarine", tr("Notifications work 🎉"));
  }
  /** UnifiedPush (push.rs): {on, endpoint, distributor, distributors}. */
  type PushState = { fcm_ready?: boolean; on?: boolean; endpoint?: string; distributor?: string; distributors?: string[] };
  let push = $state<PushState>({});
  async function togglePush() {
    try {
      push = (await invoke<PushState | null>("push_unifiedpush_set", { on: !push.on, text: tr("New message") })) ?? {};
      setTimeout(() => void invoke<PushState | null>("push_unifiedpush_state").then((v) => (push = v ?? {})).catch(() => {}), 4000);
    } catch (e) { showToast(tr(String(e))); }
  }
  let bioAvail = $state(false);
  void biometricAvailable().then((v) => (bioAvail = v));
  let lockPick = $state("");
  const blockable = $derived($chats.filter((c) => !c.id.startsWith("grp_") && !c.id.startsWith("__") && !c.channel && c.id !== "welcome" && !$blocked.has(c.id)));
  const lockable = $derived($chats.filter((c) => !c.id.startsWith("__") && !$chatLocks[c.id]));
  import UsernameEdit from "./UsernameEdit.svelte";
  import NetworkSettings from "./NetworkSettings.svelte";
  import ColorInput from "./ColorInput.svelte";
  import { onMount } from "svelte";
  import { fitWallpaper, followWallpaper } from "../theme";
  import SegFit from "./SegFit.svelte";
  import { BUILD, BUILD_SHORT, updatePrefs, updateState, checkUpdates } from "../updates";
  import { settings, PALETTES, WALLPAPERS, EDITABLE_COLORS, THEMES, DEFAULTS, MENU_ALPHA, shownMode, activeTheme, selectTheme, setThemeMode, themeColor, selectedPalette, previewAppearance, type Mode, type Density } from "../theme";
  import { info } from "../stores";
  import { icons } from "../icons";
  import { openFileDialog } from "../dialog";
  import { DEFAULT_ICON, waveIcons, setAppIcon, validPickedIcon } from "../appIcon";
  import { cropImage } from "./ImageCropper.svelte";
  import { openStickerEditor, openStickerQueue, stickerLibraryTick } from "../panels/stickerEditor";
  import { openPackManager } from "./PackManager.svelte";
  import { askInput, closeInput } from "./InputPrompt.svelte";
  import AnimatedMedia from "./AnimatedMedia.svelte";
  import type { StickerPack } from "../types";
  import { ensureNotifyPermission, notificationPreview } from "../notify";
  import { accounts, loadAccounts, switchAccount, accountsFull } from "../accounts";
  import { api, bytesToDataUrl, assetUrl, type DeviceInfo, type GpuStatus } from "../tauri";
  import { showToast } from "./Toast.svelte";
  import type { BotInfo } from "../types";
  import VoiceVideoSettings from "./VoiceVideoSettings.svelte";
  import { openProfile } from "./ProfileModal.svelte";
  import { openRegistration, registrationDismissed } from "./RegistrationWizard.svelte";
  import { shortcutsOpen } from "../shortcuts";
  import { profile } from "../profile";
  import { myOnline, shareActivity, myActivity, activityVerb } from "../presence";
  import { reactionPack, quickReactions, reactionUrl, emojiStyle, emojiPacks, REACTION_PACK, parseReaction, importReactionPack, REACTION_PACK_LINK } from "../reactionPack";
  import PrivacyRules from "./PrivacyRules.svelte";
  import SignInProtection from "./SignInProtection.svelte";
  import { deviceTrust } from "./DeviceApproval.svelte";
  import { ghost, blocked, setBlocked } from "../ghost";
  import { lockConf, setAutoLock, lockNow, removePasscode, passcodeSetupOpen, biometricAvailable, setBiometric } from "../lock";
  import { t, lang, LANGS, tr } from "../i18n";
  import { chats, activeId, activeTab, loadActiveMessages, forgetHistory } from "../stores";
  import { BUILTIN_SOUNDS, customSounds, refreshSounds, playSound, soundLabel, addSoundBytes } from "../sounds";
  import { exportThemeToFile, sendThemeToChat, pickAndApplyTheme, pickAceProfile, exportAceProfile, applyAceProfile } from "../themeShare";
  import { askConfirm } from "./Confirm.svelte";
  import { backupState, refreshBackup, backupNow } from "../backup";
  import { handoffOn } from "../handoff";
  import { save as saveDialog } from "@tauri-apps/plugin-dialog";
  import { meshStatus, meshSyncNow, meshSetEnabled, refreshMesh } from "../mesh";
  import { botMakerFor } from "./BotMaker.svelte";
  import type { ServerQuota } from "../tauri";

  import { managerAccount, managerPreferences, placement, setManagerPlacement, systemManager, type SystemManager } from "../systemManagers";
  import { locked as managerLocked } from "../lock";
  const managerScope = $derived(managerAccount($info,$managerLocked));
  function enterManager(kind:SystemManager){closeAll();activeTab.set("chats");systemManager.set(kind);}
  // ---- Section navigation ----
  type Sec = "network" | "nearby" | "host" | "ghost" | "language" | "appearance" | "theme" | "behaviour" | "notifications" | "voice" | "wallpaper" | "accent" | "bots" | "account" | "updates" | "about" | "privacy" | "stickers" | "backups" | "devices" | "storage" | "advanced" | "power" | "window" | "music" | "plugins";
  let section = $state<Sec>("notifications");
  // Telegram-mobile style: coloured icon tiles in grouped lists.
  interface Item { id: Sec | "profile" | "shortcuts"; label: string; color: string; icon: string; hint?: string }
  const ic = (p: string) => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${p}</svg>`;
  // Telegram: three groups — me; how the app works; account & the rest.
  // (Phones showed seven groups of one or two rows — jumpy, not easier.)
  const GROUPS: Item[][] = [
    [
      { id: "profile", label: "Edit profile", color: "#007AFF", icon: ic(`<path d="M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>`) },
      { id: "devices", label: "Devices", color: "#34C759", icon: ic(`<rect x="2" y="4" width="13" height="10" rx="2"/><line x1="5" y1="18" x2="12" y2="18"/><rect x="17" y="8" width="5" height="12" rx="1"/>`) },
      { id: "privacy", label: "Privacy & Security", color: "#8E8E93", icon: ic(`<rect x="3" y="11" width="18" height="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>`) },
      { id: "ghost", label: "Ghost mode", color: "#5E5CE6", icon: ic(`<path d="M9 10h.01"/><path d="M15 10h.01"/><path d="M12 2a8 8 0 0 0-8 8v12l3-3 2.5 2.5L12 19l2.5 2.5L17 19l3 3V10a8 8 0 0 0-8-8z"/>`) },
    ],
    [
      { id: "notifications", label: "Notifications", color: "#FF3B30", icon: ic(`<path d="M18 8A6 6 0 0 0 6 8c0 7-3 9-3 9h18s-3-2-3-9"/><path d="M13.73 21a2 2 0 0 1-3.46 0"/>`) },
      { id: "behaviour", label: "Chat settings", color: "#007AFF", icon: ic(`<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>`) },
      { id: "storage", label: "Data and storage", color: "#30D158", icon: ic(`<ellipse cx="12" cy="5" rx="8" ry="3"/><path d="M4 5v6c0 1.7 3.6 3 8 3s8-1.3 8-3V5"/><path d="M4 11v6c0 1.7 3.6 3 8 3s8-1.3 8-3v-6"/>`) },
      { id: "stickers", label: "Stickers & Emoji", color: "#FF9500", icon: ic(`<circle cx="12" cy="12" r="10"/><path d="M8 14s1.5 2 4 2 4-2 4-2"/><line x1="9" y1="9" x2="9.01" y2="9"/><line x1="15" y1="9" x2="15.01" y2="9"/>`) },
      { id: "voice", label: "Voice & Video", color: "#34C759", icon: ic(`<rect x="9" y="2" width="6" height="12" rx="3"/><path d="M5 10v1a7 7 0 0 0 14 0v-1"/><line x1="12" y1="18" x2="12" y2="22"/>`) },
      { id: "appearance", label: "Appearance", color: "#32ADE6", icon: ic(`<circle cx="12" cy="12" r="5"/><line x1="12" y1="1" x2="12" y2="3"/><line x1="12" y1="21" x2="12" y2="23"/><line x1="4.22" y1="4.22" x2="5.64" y2="5.64"/><line x1="18.36" y1="18.36" x2="19.78" y2="19.78"/><line x1="1" y1="12" x2="3" y2="12"/><line x1="21" y1="12" x2="23" y2="12"/>`) },
      { id: "language", label: "Language", color: "#AF52DE", icon: ic(`<circle cx="12" cy="12" r="10"/><line x1="2" y1="12" x2="22" y2="12"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/>`) },
      { id: "power", label: "Power saving", color: "#FFCC00", icon: ic(`<rect x="2" y="7" width="17" height="10" rx="2"/><line x1="22" y1="11" x2="22" y2="13"/><path d="M10 9l-2 3h3l-2 3"/>`) },
      { id: "window", label: "Window & system", color: "#64D2FF", icon: ic(`<rect x="3" y="4" width="18" height="16" rx="2"/><line x1="3" y1="9" x2="21" y2="9"/><circle cx="6.5" cy="6.5" r=".5"/>`) },
    ],
    [
      { id: "account", label: "Account & server", color: "#007AFF", icon: ic(`<rect x="2" y="2" width="20" height="8" rx="2"/><rect x="2" y="14" width="20" height="8" rx="2"/><line x1="6" y1="6" x2="6.01" y2="6"/><line x1="6" y1="18" x2="6.01" y2="18"/>`) },
      { id: "backups", label: "Backups", color: "#30B0C7", icon: ic(`<path d="M12 2a10 10 0 1 0 10 10"/><path d="M12 6v6l4 2"/><path d="M22 2v6h-6"/>`) },
      { id: "updates", label: "Updates", color: "#34C759", icon: ic(`<path d="M12 3v12"/><path d="m7 10 5 5 5-5"/><path d="M5 21h14"/>`) },
      { id: "about", label: "About Aquamarine", color: "#8E8E93", icon: ic(`<circle cx="12" cy="12" r="10"/><line x1="12" y1="16" x2="12" y2="12"/><line x1="12" y1="8" x2="12.01" y2="8"/>`) },
      { id: "network", label: "Network & proxy", color: "#5856D6", icon: ic(`<circle cx="12" cy="12" r="10"/><path d="M2 12h20"/><path d="M12 2a15 15 0 0 1 0 20"/><path d="M12 2a15 15 0 0 0 0 20"/>`) },
      { id: "host", label: "Your own server", color: "#00C7BE", icon: ic(`<rect x="3" y="3" width="18" height="7" rx="2"/><rect x="3" y="14" width="18" height="7" rx="2"/><line x1="7" y1="6.5" x2="7.01" y2="6.5"/><line x1="7" y1="17.5" x2="7.01" y2="17.5"/><path d="M14 6.5h3M14 17.5h3"/>`) },
      { id: "nearby", label: "Without internet", color: "#0A84FF", icon: ic(`<path d="M7 7l10 10-5 5V2l5 5L7 17"/>`) },
      { id: "bots", label: "Bots", color: "#00C7BE", icon: ic(`<rect x="4" y="8" width="16" height="12" rx="2"/><path d="M12 8V4"/><circle cx="12" cy="3" r="1"/><line x1="9" y1="13" x2="9.01" y2="13"/><line x1="15" y1="13" x2="15.01" y2="13"/>`) },
      { id: "shortcuts", label: "Keyboard shortcuts", color: "#5AC8FA", icon: ic(`<rect x="2" y="6" width="20" height="12" rx="2"/><line x1="6" y1="10" x2="6.01" y2="10"/><line x1="10" y1="10" x2="10.01" y2="10"/><line x1="14" y1="10" x2="14.01" y2="10"/><line x1="18" y1="10" x2="18.01" y2="10"/><line x1="7" y1="14" x2="17" y2="14"/>`), hint: "Ctrl+/" },
      { id: "plugins", label: "Plugins", color: "#BF5AF2", icon: ic(`<path d="M10 3h4v3a2 2 0 1 0 4 0V3h3v7h-3a2 2 0 1 0 0 4h3v7h-7v-3a2 2 0 1 0-4 0v3H3v-7h3a2 2 0 1 0 0-4H3V3h7z"/>`) },
      { id: "music", label: "Music", color: "#FF2D55", icon: ic(`<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>`) },
    ],
  ];
  /** Sections for experienced users: shown under "Advanced settings". */
  const ADVANCED = new Set<string>(["ghost", "window", "network", "host", "bots", "shortcuts", "advanced", "plugins"]);
  /** Reached from another section only: Music (Navidrome) lives under Plugins. */
  const HIDDEN = new Set<string>(["music"]);
  // Computer-only sections never show on a phone (and nothing phone-only on a PC).
  const shown = (x: Item) => !((x.id === "shortcuts" || x.id === "window") && IS_MOBILE);
  // Plugins: their own panel at the very bottom, under everything else.
  const SETTINGS_GROUPS = [
    { label: "Profile and privacy", ids: ["devices", "privacy", "backups"] },
    { label: "Chats and calls", ids: ["notifications", "behaviour", "stickers", "voice", "storage", "power"] },
    { label: "Appearance and language", ids: ["appearance", "language"] },
    { label: "Account and services", ids: ["account", "updates", "nearby", "about"] },
  ].map((group) => ({
    label: group.label,
    items: group.ids.flatMap((id) => GROUPS.flat().filter((item) => item.id === id)),
  }));
  const BASIC_GROUPS = GROUPS.map((items, i) => ({
    label: ["Profile and privacy", "App preferences", "Account and services"][i],
    items: items.filter((item) => !ADVANCED.has(item.id) && !HIDDEN.has(item.id)),
  }));
  const PLUGINS_ITEM = GROUPS.flat().find((x) => x.id === "plugins")!;
  const ADVANCED_ITEMS = GROUPS.flat().filter((x) => ADVANCED.has(x.id) && x.id !== "plugins");
  const SECTIONS = GROUPS.flat().filter((x) => x.id !== "profile" && x.id !== "shortcuts") as (Item & { id: Sec })[];
  const sectionItem = $derived(GROUPS.flat().find((x) => x.id === section));
  const sectionTitle = $derived(sectionItem?.label ?? "Settings");
  /** What each section holds — a subtitle under the row (Telegram) and words the search finds it by. */
  const SUBS: Record<string, [string, string]> = {
    profile: ["Name, photo, bio, banner, colours", "avatar about username banner colour pattern links games"],
    devices: ["Phones and computers on your account", "sessions qr link device list approve"],
    privacy: ["Who sees what, passcode, two-step", "last seen online phone birthday calls voice forwards block passcode 2fa two-step authenticator"],
    ghost: ["Read without being seen", "ghost invisible typing read receipts"],
    notifications: ["Sounds, previews, quiet hours", "sound vibration reminder mute preview"],
    behaviour: ["Stories, Enter to send, attach menu, links", "stories enter send attach menu link previews seconds built-in browser"],
    storage: ["Downloads, cache, auto-download", "cache downloads folder auto-download media size"],
    power: ["Animations, autoplay, battery", "battery animations gifs videos autoplay"],
    music: ["Navidrome, the player", "navidrome subsonic player tracks"],
    stickers: ["Packs, emoji, Telegram import", "stickers emoji packs telegram import gifs"],
    voice: ["Microphone, camera, noise", "microphone camera speaker noise echo push to talk"],
    language: ["Interface language", "language translate english russian"],
    appearance: ["Theme, text size, chat list, wallpaper", "theme dark light font text size scale bubbles media wallpaper chat list lines density icon accent"],
    window: ["Tray, start with the system", "tray autostart window close minimize"],
    account: ["Server, @name, log out", "server username log out sign out delete account"],
    network: ["Proxy, connection", "proxy socks tor network connection"],
    host: ["Run a server on this device", "own server host relay"],
    nearby: ["Wi-Fi and Bluetooth without the internet", "offline mesh bluetooth wifi nearby"],
    backups: ["Save and restore chats", "backup restore export import"],
    bots: ["Your bots", "bots token api"],
    shortcuts: ["Keys for everything", "keyboard shortcuts hotkeys"],
    updates: ["New versions", "update version download"],
    advanced: ["Features being tried out", "experimental debug"],
    plugins: ["Add-ons: commands, music, menus", "plugins add-ons addons extensions navidrome catalogue javascript"],
    about: ["Version, licences, links", "about version licence github"],
  };
  // Settings search (Telegram's): by name, subtitle and what's inside.
  let navQuery = $state("");
  const navHits = $derived.by(() => {
    const q = navQuery.trim().toLowerCase();
    if (!q) return [];
    return GROUPS.flat().filter(shown).filter((it) => {
      const sub = SUBS[it.id] ?? ["", ""];
      return [it.label, tr(it.label), sub[0], tr(sub[0]), sub[1]].some((x) => x.toLowerCase().includes(q));
    });
  });
  /** Settings inside sections (settingsIndex.ts): "Night mode", "Blur
   *  explicit…" — the search used to find only section names. */
  const deepHits = $derived.by(() => {
    const q = navQuery.trim().toLowerCase();
    if (q.length < 2) return [];
    const items = new Map<string, Item>(GROUPS.flat().filter(shown).map((it) => [it.id as string, it]));
    const out: { it: Item; text: string }[] = [];
    for (const [sec, text] of SETTINGS_INDEX) {
      const it = items.get(sec);
      if (!it || out.length >= 30) continue;
      if (text.toLowerCase().includes(q) || tr(text).toLowerCase().includes(q)) out.push({ it, text });
    }
    return out;
  });
  /** Open a setting found by the search: its section, scrolled to it, lit up. */
  async function openSetting(it: Item, text: string) {
    navQuery = "";
    phoneSearch = false;
    openItem(it);
    const want = tr(text).trim();
    const tabs = it.id === "appearance" ? appearanceTabs.map(([tab]) => tab) : [];
    for (let i = 0; i < (tabs.length || 20); i++) {
      if (tabs.length) appearanceTab = tabs[i];
      await new Promise((r) => setTimeout(r, 50));
      const el = [...document.querySelectorAll<HTMLElement>(".sheet .label, .sheet .tr-title, .sheet .row-label")]
        .find((e) => (e.textContent ?? "").trim().startsWith(want));
      if (!el) continue;
      const row = (el.closest(".toggle-row, .row, .group") as HTMLElement | null) ?? el;
      row.scrollIntoView({ block: "center", behavior: compositedMotionMs(100) ? "smooth" : "instant" });
      row.classList.add("set-flash");
      setTimeout(() => row.classList.remove("set-flash"), 1800);
      return;
    }
  }
  let navMenu = $state(false);
  /** Phones: the search field shows from the 🔍 in the top bar (Telegram). */
  let phoneSearch = $state(false);
  let navSearchEl = $state<HTMLInputElement | null>(null);

  // ---- Phone layout (<= 720px): Telegram-style list of tiles; tapping one
  //      opens that section full-screen with  ‹ [icon] Title  on top. The
  //      system Back button steps back out (section -> list -> closed).
  const isPhone = () => typeof window !== "undefined" && window.matchMedia("(max-width: 720px)").matches;
  let detail = $state(false);
  // Phones have no keyboard shortcuts — hide that row there.
  let phone = $state(isPhone());
  // Settings → Music: the user's own Navidrome (src/music.rs, kept in the vault).
  let ndUrl = $state(""), ndUser = $state(""), ndPass = $state(""), ndBusy = $state(false), ndMsg = $state(""), ndOk = $state(false);
  $effect(() => { const o = $musicStatus.own; if (o) { ndUrl = o.url; ndUser = o.user; } });
  async function saveOwnNd() {
    if (!ndUrl.trim() || !ndUser.trim()) { ndMsg = tr("An address and a login are needed"); ndOk = false; return; }
    ndBusy = true; ndMsg = "";
    try {
      const r = await invoke<{ server?: string; version?: string }>("music_set_own", { url: ndUrl, user: ndUser, password: ndPass });
      ndPass = ""; ndOk = true;
      ndMsg = tr("Connected: {v}", { v: [r.server, r.version].filter(Boolean).join(" ") || "Subsonic" });
      await refreshMusic();
    } catch (e) { ndOk = false; ndMsg = String(e); }
    ndBusy = false;
  }
  async function clearOwnNd() {
    try { await invoke("music_clear_own"); ndUrl = ""; ndUser = ""; ndPass = ""; ndMsg = ""; await refreshMusic(); } catch (e) { showToast(String(e)); }
  }
  /** A plugin's `// @connect` hosts: the user says yes or no at install. */
  const askConnect = (hosts: string[], name: string) =>
    askConfirm({ title: name, text: tr("The plugin “{n}” wants to connect to: {h}. It could send there what you give it. Allow?", { n: name, h: hosts.join(", ") }), ok: tr("Allow") });
  /** Settings → Experimental → Plugins: code being pasted (null: closed). */
  let pluginPaste = $state<string | null>(null);
  let plCat = $state<PluginCat | "all">("all");
  onMount(() => {
    const mq = window.matchMedia("(max-width: 720px)");
    const on = () => { phone = mq.matches; };
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  });
  const TOUCH = typeof navigator !== "undefined" && /android|iphone|ipad/i.test(navigator.userAgent);
  function enterDetail() {
    if ($settingsOpen && isPhone()) detail = true;
  }
  function backToList() { detail = false; }
  function closeThen(open: () => void) {
    closeAll();
    open();
  }
  let settingsSheet = $state<HTMLElement | null>(null);
  function closeAll() {
    detail = false;
    closeSettings();
  }
  $effect(() => {
    if (!$settingsOpen) { detail = false; pvFull = qrSheetOpen = qrActions = navMenu = phoneSearch = false; return; }
    return onScreenBack(() => settingsSheet, closeAll);
  });
  $effect(() => {
    if ($settingsOpen && detail) return onScreenBack(() => settingsSheet?.querySelector<HTMLElement>(".content") ?? null, backToList);
  });
  $effect(() => {
    if (pvFull) return onScreenBack(() => previewScreen, () => (pvFull = false));
    if (qrActions || navMenu || phoneSearch) return onBack(() => {
      qrActions = navMenu = phoneSearch = false;
      navQuery = "";
    });
  });
  $effect(() => {
    document.body.classList.toggle("settings-open", $settingsOpen);
    return () => document.body.classList.remove("settings-open");
  });

  function openItem(it: Item) {
    if (it.id === "profile") { closeThen(() => openProfile()); return; }
    if (it.id === "shortcuts") { closeThen(() => shortcutsOpen.set(true)); return; }
    section = it.id;
    enterDetail();
  }

  // ---- Bot secretary (1.2.0-4) ----
  let secBot = $state("");
  let secScope = $state<"all" | "new" | "noncontacts">("new");
  $effect(() => { const c = $secretary; if (c) { secBot = c.bot; secScope = c.scope; } });
  async function secretaryOn() {
    const bot = secBot.trim().replace(/^@/, "").toLowerCase();
    if (!bot) return;
    try {
      const card = await api.fetchDirectoryProfile(bot);
      if (!card?.is_bot) { showToast(tr("@{b} isn't a bot", { b: bot })); return; }
    } catch (e) { showToast(String(e)); return; }
    secretary.set({ bot, scope: secScope });
    showToast(tr("@{b} answers for you now", { b: bot }));
  }

  // ---- Pass for a private server (1.2.0-4) ----
  let passCode = $state<string | null>(null);
  let passBusy = $state(false);
  async function makePass() {
    passBusy = true;
    try { passCode = (await api.passCreate()).pass; }
    catch (e) {
      const m = String(e);
      showToast(/isn't part of a network/i.test(m) ? tr("Your server isn't in a network: a pass works only between servers of one network.") : m, 5000);
    }
    passBusy = false;
  }

  // ---- Privacy ----
  async function copyFp() {
    try { await navigator.clipboard.writeText($info?.session_fingerprint ?? ""); showToast(tr("Fingerprint copied")); }
    catch { showToast(tr("Copy blocked")); }
  }
  async function logOut() {
    try {
      info.set(await api.logOut());
      registrationDismissed.set(false);
      closeSettings();
      openRegistration();
      showToast(tr("Logged out"));
    } catch (e) { showToast(`Logout failed: ${e}`); }
  }

  // ---- Stickers & Emoji: the reaction pack ----
  let rpToken = $state("");
  let rpBusy = $state(false);
  try { rpToken = localStorage.getItem("aqua.tgBotToken") ?? ""; } catch { /* ignore */ }
  async function importRp() {
    if (!rpToken.trim()) { showToast(tr("Paste a Telegram bot token (from @BotFather) first")); return; }
    rpBusy = true;
    try { const n = await importReactionPack(rpToken.trim()); showToast(`Imported ${n} reactions`); }
    catch (e) { showToast(`Import failed: ${e}`, 5000); }
    finally { rpBusy = false; }
  }

  const appearanceTabs = [
    ["themes", "Themes"], ["interface", "Interface"], ["chat-list", "Chat list"],
    ["wallpaper", "Wallpaper"], ["colours", "Colours"], ["theme", "Theme editor"], ["ace", "Theme files"],
  ] as const;
  import { DRAWER_ITEMS, drawerHidden, toggleDrawerItem } from "../drawerPrefs";
  let appearanceTab = $state<typeof appearanceTabs[number][0]>("themes");
  let appearanceNav: HTMLElement | undefined = $state();
  let contentHeaderHeight = $state(0);
  function chooseAppearanceTab(tab: typeof appearanceTab) {
    appearanceTab = tab;
    requestAnimationFrame(() => {
      const nav = appearanceNav;
      const button = nav?.querySelector('[aria-pressed="true"]');
      if (!nav || !button) return;
      const strip = nav.getBoundingClientRect();
      const target = button.getBoundingClientRect();
      if (target.left < strip.left || target.right > strip.right) {
        nav.scrollLeft += target.left - strip.left - (strip.width - target.width) / 2;
      }
    });
  }

  $effect(() => {
    if (!$settingsOpen) return;
    const want = $settingsSection;
    // The look-related pages were merged into Appearance: jump to their part.
    if (want === "drawer") {
      section = "behaviour";
      settingsSection.set(null);
      queueMicrotask(() => { enterDetail(); requestAnimationFrame(() => document.getElementById("drawer-settings")?.scrollIntoView({ block: "center" })); });
      return;
    }
    const sub = want === "wallpaper" || want === "accent" || want === "theme" ? want : null;
    if (sub || (want && SECTIONS.some((x) => x.id === want))) {
      section = (sub ? "appearance" : want) as Sec;
      settingsSection.set(null);
      queueMicrotask(enterDetail);
      if (sub) chooseAppearanceTab(sub === "accent" ? "colours" : sub);
    }
  });

  // ---- Theme editor ----
  // Effective hex for a slot: the user's override, else the mode default.
  function colorValue(key: string, dark: string, light: string): string {
    return themeColor($settings,key,dark,light);
  }
  function setColor(key: string, value: string) {
    settings.update((s) => ({ ...s, customColors: { ...(s.customColors ?? {}), [key]: value } }));
  }
  /** Back to the stock look: theme, palette, wallpaper, colours, bubbles —
   *  the rest of the settings stay. */
  function resetTheme() {
    settings.update((s) => ({
      ...s,
      mode: DEFAULTS.mode, palette: DEFAULTS.palette, wallpaper: DEFAULTS.wallpaper,
      bubbleRadius: DEFAULTS.bubbleRadius, fontScale: DEFAULTS.fontScale, density: DEFAULTS.density,
      themePreset: DEFAULTS.themePreset, customColors: {}, bubbleOut: undefined, bubbleIn: undefined, autoBase: undefined, dayNight: undefined, alphas: {},
    }));
    showToast(tr("Theme reset to defaults"));
  }
  function clearColors() {
    settings.update((s) => ({ ...s, customColors: {} }));
    showToast(tr("Custom colours cleared"));
  }
  function resetColor(key: string) {
    settings.update((s) => {
      const customColors = { ...s.customColors };
      delete customColors[key];
      return { ...s, customColors };
    });
  }
  const COLOR_GROUPS = ["Accent", "Surfaces", "Text"] as const;

  async function pickCustomFont() {
    try {
      const result = await openFileDialog({
        multiple: false, directory: false, title: "Pick a font file",
        filters: [{ name: "Fonts", extensions: ["ttf", "otf", "woff", "woff2"] }],
      });
      const path = Array.isArray(result) ? (result[0] ?? null) : result;
      if (!path) return;
      const bytes = await api.readUserFont(path);
      const lower = path.toLowerCase();
      const mime = lower.endsWith(".woff2") ? "font/woff2"
        : lower.endsWith(".woff") ? "font/woff"
        : lower.endsWith(".otf") ? "font/otf"
        : "font/ttf";
      const url = bytesToDataUrl(bytes, mime);
      const name = path.split(/[\\/]/).pop() ?? "Custom font";
      settings.update((s) => ({ ...s, customFontName: name, customFontData: url }));
      showToast(`Font set: ${name}`);
    } catch (e) {
      showToast(`Could not load font: ${e}`);
    }
  }
  function clearCustomFont() {
    settings.update((s) => ({ ...s, customFontName: undefined, customFontData: undefined }));
    showToast(tr("Font reset to default"));
  }

  // ---- Backups ----
  let bkBusy = $state(false);
  let bkPw = $state("");
  let bkPhrase = $state<string | null>(null);
  $effect(() => { if ($settingsOpen && section === "backups") { void refreshBackup(); void loadRecovery(); } });
  /** Account recovery key: known on this device / registered on the relay. */
  let rc = $state<{ local: boolean; server: boolean | null } | null>(null);
  async function loadRecovery() { try { rc = await api.recoveryStatus(); } catch { rc = null; } }
  async function rcShow() {
    const ok = await askConfirm({ title: tr("Show the recovery key?"), text: tr("Anyone who sees these 24 words and gets into your e-mail can restore your account. Make sure nobody is looking at your screen."), ok: tr("Show") });
    if (!ok) return;
    if (!rc?.local && rc?.server) {
      const again = await askConfirm({ title: tr("Make a new recovery key?"), text: tr("This device doesn't know the account's current key. A new one replaces it: the old words stop working, and the backup is sealed for the new ones."), ok: tr("Make a new one") });
      if (!again) return;
    }
    try { bkPhrase = await api.recoveryCreate(); await loadRecovery(); }
    catch (e) {
      // Offline: still show the words this device has.
      try { bkPhrase = await api.backupPhrase(); } catch { /* ignore */ }
      showToast(tr("The key isn't registered on the server yet: {e}", { e: String(e) }));
    }
  }

  // ---- Devices: every device has its own keys; all of them get every message.
  let devices = $state<DeviceInfo[] | null>(null);
  let devErr = $state<string | null>(null);
  async function loadDevices() {
    devErr = null;
    try { devices = await api.listDevices(); deviceTrust.set(await api.deviceTrust().catch(() => null)); }
    catch (e) { devices = null; devErr = String(e); }
    devList = await api.devlistStatus().catch(() => null);
  }
  /** My signed device list (devlists.rs). */
  let devList = $state<{ published: boolean; ver: number | null; devices: number; this_listed: boolean } | null>(null);
  async function devListReset() {
    const ok = await askConfirm({ title: tr("Start the device list over?"), text: tr("Only if every old device is lost. Your contacts will see a warning that your devices changed, like a changed safety code."), ok: tr("Start over"), danger: true });
    if (!ok) return;
    try { await api.devlistReset(); showToast(tr("The device list now has only this device")); devList = await api.devlistStatus().catch(() => null); }
    catch (e) { showToast(String(e)); }
  }
  $effect(() => { if ($settingsOpen && section === "devices") void loadDevices(); });
  const invoke = async <T,>(cmd: string, args?: Record<string, unknown>): Promise<T> => (await import("@tauri-apps/api/core")).invoke<T>(cmd, args);
  // After `invoke` exists (it is a const: earlier, opening Settings threw).
  $effect(() => {
    if (IS_ANDROID && $settingsOpen && section === "notifications") {
      void invoke<PushState | null>("push_unifiedpush_state").then((v) => (push = v ?? {})).catch(() => {});
    }
  });
  // ---- Data and storage (Telegram's "Download path" + "Local storage") ----
  type StConf = { mode: "default" | "temp" | "custom"; custom: string; total_mb: number; cache_mb: number; max_days: number };
  type StInfo = { conf: StConf; downloads: string; default_dir: string; temp_dir: string };
  type StStats = { images: number; videos: number; audio: number; stickers: number; files: number; cache: number; count: number };
  let st = $state<StInfo | null>(null);
  let stStats = $state<StStats | null>(null);
  let stPick = $state<Record<string, boolean>>({ images: true, videos: true, audio: true, stickers: true, files: true, cache: true });
  let stBusy = $state(false);
  type TRow = { chat: string; name: string; bytes: number; count: number };
  type Traffic = { received: Record<string, TRow[]>; sent: Record<string, TRow[]> };
  let stTx = $state<Traffic | null>(null);
  let stOpen = $state<{ side: "rx" | "tx"; kind: string } | null>(null);
  const sumOf = (rows: TRow[] | undefined) => (rows ?? []).reduce((n, r) => n + r.bytes, 0);
  const stTxTotal = $derived(stTx ? Object.values(stTx.sent).reduce((n, rows) => n + sumOf(rows), 0) : 0);
  async function stLoad() {
    void sttLoad();
    try { st = await invoke<StInfo>("storage_get"); stStats = await invoke<StStats>("storage_stats"); stTx = await invoke<Traffic>("storage_traffic"); } catch (e) { console.warn(e); }
  }
  async function stSave(patch: Partial<StConf>) {
    if (!st) return;
    try { st = await invoke<StInfo>("storage_set", { conf: { ...st.conf, ...patch } }); await invoke("storage_trim"); stStats = await invoke<StStats>("storage_stats"); }
    catch (e) { showToast(String(e)); }
  }
  let accSwitching = $state(false);
  async function accPick(slot: string) {
    if (accSwitching) return;
    accSwitching = true;
    try { await switchAccount(slot); } catch (e) { accSwitching = false; showToast(String(e)); }
  }
  const hostOf = (u: string) => u.replace(/^[a-z]+:\/\//i, "").replace(/\/+$/, "");
  $effect(() => { if (section === "account") void loadAccounts(); });
  let stt = $state<Awaited<ReturnType<typeof api.sttStatus>> | null>(null);
  let sttBusy = $state(false);
  async function sttLoad() {
    const model = $settings.sttModel;
    void refreshSpeech();
    try {
      const data = await speechStatus(model);
      if (selectedSpeechModel($settings.sttModel) === selectedSpeechModel(model)) stt = data;
    } catch { stt = null; }
  }
  async function sttInstall() {
    if (sttBusy || $sttProgress !== null) return;
    sttBusy = true;
    try { await downloadModel(); } catch (e) { showToast(String(e)); }
    finally { sttBusy = false; await sttLoad(); }
  }
  async function sttRemove() {
    if (!stt) return;
    const ok = await askConfirm({ title: tr("Delete the speech recognition model?"), text: tr("Existing transcripts stay. To make new ones, download a model again."), ok: tr("Delete"), danger: true });
    if (!ok) return;
    try { await api.sttDelete("gigaam"); } catch (e) { showToast(String(e)); }
    await sttLoad();
  }
  async function stPickFolder() {
    const p = await pickFolder(tr("Folder for downloaded files"));
    if (p) await stSave({ mode: "custom", custom: p });
  }
  async function stClear() {
    const kinds = Object.keys(stPick).filter((k) => stPick[k]);
    if (!kinds.length) return;
    const ok = await askConfirm({ title: tr("Clear {size}?", { size: fmtBytes(stSelected) }), text: tr("The files are deleted from this device only. In chats they can be downloaded again while the server keeps them."), ok: tr("Clear"), danger: true });
    if (!ok) return;
    stBusy = true;
    try { const n = await invoke<number>("storage_clear", { kinds }); showToast(tr("Freed {size}", { size: fmtBytes(n) })); await stLoad(); }
    catch (e) { showToast(String(e)); }
    stBusy = false;
  }
  const ST_KINDS = [
    { id: "images", label: "Images", color: "#4FA3FF" },
    { id: "videos", label: "Videos", color: "#B66BFF" },
    { id: "audio", label: "Music & voice", color: "#3DDC97" },
    { id: "stickers", label: "Stickers & GIFs", color: "#FF9F43" },
    { id: "files", label: "Files", color: "#FF6B8B" },
    { id: "cache", label: "Media cache", color: "#8E8E93" },
  ] as const;
  const stTotal = $derived(stStats ? ST_KINDS.reduce((n, k) => n + stStats![k.id], 0) : 0);
  const stSelected = $derived(stStats ? ST_KINDS.reduce((n, k) => n + (stPick[k.id] ? stStats![k.id] : 0), 0) : 0);
  /** Donut segments: [offset, length, colour] on a circle of length 100. */
  const stArcs = $derived.by(() => {
    if (!stStats || !stTotal) return [] as { off: number; len: number; color: string }[];
    let off = 0;
    return ST_KINDS.filter((k) => stStats![k.id] > 0).map((k) => { const len = (stStats![k.id] / stTotal) * 100; const a = { off, len, color: k.color }; off += len; return a; });
  });
  function fmtBytes(n: number): string {
    if (n < 1024) return `${n} B`;
    if (n < 1048576) return `${(n / 1024).toFixed(1)} KB`;
    if (n < 1073741824) return `${(n / 1048576).toFixed(1)} MB`;
    return `${(n / 1073741824).toFixed(2)} GB`;
  }
  $effect(() => { if ($settingsOpen && section === "storage") { void stLoad(); void quotaLoad(); } });
  // My share of the server (aqua-server quota.rs): by level, per "folder".
  let quota = $state<ServerQuota | null>(null);
  async function quotaLoad() { try { quota = await api.serverQuota(); } catch { quota = null; } }
  const TIER_NAME: Record<ServerQuota["tier"], string> = {
    guest: "Guest", account: "Account", secure: "Account with two-step verification",
    star12: "CeZeOs star 1–2", star35: "CeZeOs star 3–5", star6: "CeZeOs star 6",
  };
  const pct = (used: number, limit: number) => (limit > 0 ? Math.min(100, Math.round((used / limit) * 100)) : 0);
  async function exportChats() {
    try {
      const { save } = await import("@tauri-apps/plugin-dialog");
      const dest = await save({ defaultPath: `aquamarine-${$info?.username ?? "chats"}-${new Date().toISOString().slice(0, 10)}.json`, filters: [{ name: "JSON", extensions: ["json"] }] });
      if (!dest) return;
      const n = await invoke<number>("export_chats", { dest });
      showToast(tr("Exported: {size}", { size: fmtBytes(n) }));
    } catch (e) { showToast(String(e)); }
  }
  function setAutoDl(k: "private" | "groups" | "channels" | "limitMb", v: boolean | number) {
    settings.update((x) => ({ ...x, autoDl: { ...AUTODL_DEFAULT, ...(x.autoDl ?? {}), [k]: v } }));
  }
  // Reset only this media policy; never enable downloads if the user switched them off.
  async function resetAutoDl() {
    const account = JSON.stringify([$info?.server_url, $info?.username, $info?.data_dir]);
    const ok = await askConfirm({
      title: tr("Reset auto-download settings?"),
      text: tr("Restore the default chat types and 25 MB limit. Existing files and the auto-download switch stay unchanged."),
      ok: tr("Reset"),
    });
    if (ok && account === JSON.stringify([$info?.server_url, $info?.username, $info?.data_dir])) {
      settings.update(x => ({ ...x, autoDl: { ...AUTODL_DEFAULT } }));
    }
  }
  const pw = $derived({ ...POWER_DEFAULT, ...($settings.power ?? {}) });
  const pwMode = $derived(powerMode($settings));
  function setPower(k: keyof typeof POWER_DEFAULT, v: boolean) {
    settings.update((x) => ({ ...x, power: { ...POWER_DEFAULT, ...(x.power ?? {}), [k]: v } }));
  }
  // ---- Advanced: launch at start-up ----
  let autostart = $state(false);
  $effect(() => { if ($settingsOpen && section === "window") void autostartEnabled().then((v) => (autostart = v)); });
  async function toggleAutostart() {
    try { autostart = await setAutostart(!autostart); } catch (e) { showToast(String(e)); }
  }

  let meshBusy = $state(false);
  $effect(() => { if ($settingsOpen && section === "nearby") void refreshMesh(); });
  async function devRemove(d: DeviceInfo) {
    const ok = await askConfirm({
      title: tr("Sign out “{n}”?", { n: d.name || (d.primary ? tr("Main device") : d.id) }),
      text: d.primary ? tr("This device becomes the main one. The other device loses access to the account.") : tr("The device loses access to the account and stops getting messages."),
      ok: tr("Sign out"), danger: true,
    });
    if (!ok) return;
    try { await api.removeDevice(d.id); showToast(tr("Device signed out")); }
    catch (e) { showToast(String(e)); }
    await loadDevices();
  }
  let devEdit = $state<string | null>(null);
  let devName = $state("");
  async function devRename(d: DeviceInfo) {
    const name = devName.trim();
    devEdit = null;
    if (!name || name === d.name) return;
    try { await api.renameDevice(d.id, name); } catch (e) { showToast(String(e)); }
    await loadDevices();
  }
  function devAdded(sec: number): string {
    return sec ? new Date(sec * 1000).toLocaleDateString() : "";
  }
  function fmtWhen(sec: number): string {
    const d = new Date(sec * 1000);
    return d.toLocaleString();
  }
  async function bkEnable() {
    if (bkPw.length < 8) { showToast(tr("Password must be at least 8 characters")); return; }
    bkBusy = true;
    try {
      bkPhrase = await api.backupEnable(bkPw);
      bkPw = "";
      await refreshBackup();
      try { await backupNow(true); } catch (e) { showToast(tr("Backups are on; the first upload failed: {e}", { e: String(e) })); }
    } catch (e) { showToast(String(e)); }
    finally { bkBusy = false; }
  }
  async function bkNow() {
    bkBusy = true;
    try { await backupNow(true); showToast(tr("Backup uploaded")); }
    catch (e) { showToast(tr("Backup failed: {e}", { e: String(e) })); }
    finally { bkBusy = false; }
  }
  async function bkDisable() {
    const ok = await askConfirm({ title: tr("Turn off backups?"), text: tr("The encrypted copy on the server is deleted. Chats stay on this device."), ok: tr("Turn off"), danger: true });
    if (!ok) return;
    try { await api.backupDisable(); bkPhrase = null; await refreshBackup(); } catch (e) { showToast(String(e)); }
  }

  // ---- Bots ----
  let bots = $state<BotInfo[]>([]);
  let botUsername = $state("");
  let botDisplay = $state("");
  let botBusy = $state(false);
  let botError = $state<string | null>(null);

  // ---- Outbound proxy ("connect through a server") ----
  let proxyUrl = $state($info?.proxy ?? "");
  let proxyBusy = $state(false);
  let proxyNote = $state<string | null>(null);
  $effect(() => { proxyUrl = $info?.proxy ?? ""; });
  async function saveProxy() {
    proxyBusy = true; proxyNote = null;
    try {
      info.set(await api.setNetworkProxy(proxyUrl.trim()));
      proxyNote = (proxyUrl.trim() ? tr("Saved — applies on the next connect.") : tr("Direct connection — proxy off."));
    } catch (e) {
      proxyNote = tr("Could not set proxy: {e}", { e: String(e) });
    } finally { proxyBusy = false; }
  }

  // The old settings entry uses the same strict create/reset contract.
  // Legacy network registration remains compatible for older clients, but
  // a new client must never silently rotate when the user chose Create.
  function botAccount() {
    const i = $info;
    return i?.registered && i.connected && i.username && i.data_dir && i.server_url
      ? { username: i.username, data_dir: i.data_dir, server_url: i.server_url } : null;
  }
  function botOwnerMatches(a: ReturnType<typeof botAccount>) {
    const b = botAccount();
    return !!a && !!b && a.username===b.username && a.data_dir===b.data_dir && a.server_url===b.server_url;
  }
  function botErrorText(e: unknown) {
    return String(e).includes("bot manager needs a relay update")
      ? tr("This relay needs an update for safe bot creation and token reset.") : tr("Bot operation failed");
  }
  async function loadBots() {
    const owner=botAccount();
    if (!owner) { bots=[];botShown=new Set();return; }
    try { const rows=await api.listBots();if(botOwnerMatches(owner))bots=rows; }
    catch { if(botOwnerMatches(owner))bots=[]; }
  }

  async function createBot() {
    botError = null;
    const u = botUsername.trim().toLowerCase().replace(/^@/, "");
    if (!/^[a-z0-9_.]{3,32}$/.test(u)) { botError = tr("Username: 3–32 chars, a-z 0-9 _ ."); return; }
    const owner=botAccount();
    if(!owner||botBusy)return;
    if(bots.some(b=>b.username===u)){botError=tr("This bot already exists. Open it to reset its token.");return;}
    botBusy = true;
    try {
      const made = await api.botManagerRegister(owner,u,botDisplay.trim() || u,"create");
      if(!botOwnerMatches(owner))return;
      botUsername = ""; botDisplay = "";
      await loadBots();
      if(!botOwnerMatches(owner))return;
      botShown = new Set([...botShown, made.username]);
      showToast(tr("Bot @{u} created", { u }));
    } catch (e) {
      if(botOwnerMatches(owner)) botError = botErrorText(e);
    } finally {
      botBusy = false;
    }
  }

  // Tokens are masked until you ask to see them.
  let botShown = $state(new Set<string>());
  function toggleToken(u: string) {
    const n = new Set(botShown);
    if (n.has(u)) n.delete(u); else n.add(u);
    botShown = n;
  }
  function maskToken(tok: string, hint = "") { return tok ? tok.slice(0, 9) + "•".repeat(14) + tok.slice(-4) : "aqbot_" + "•".repeat(17) + hint; }

  async function copyText(text: string, done = tr("Copied")) {
    try { await navigator.clipboard.writeText(text); showToast(done); }
    catch { showToast(tr("Copy blocked")); }
  }
  async function copyToken(token: string) { await copyText(token, tr("Token copied")); }
  /** Telegram libraries want "<digits>:<secret>": the relay's numeric id of
   *  the bot (first 6 bytes of SHA-256 of its username) in front of the token. */
  async function tgToken(username: string, token: string): Promise<string> {
    const h = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(username)));
    let id = 0;
    for (let i = 0; i < 6; i++) id = id * 256 + h[i];
    return `${Math.max(1, id)}:${token}`;
  }
  async function copyTgToken(username: string, token: string) { await copyText(await tgToken(username, token), tr("Telegram-style token copied")); }
  const tgBase = $derived(($info?.server_url || "http://127.0.0.1:7777").replace(/\/+$/, ""));

  async function resetBotToken(b: BotInfo) {
    const owner=botAccount(); if(!owner||botBusy)return;
    const ok = await askConfirm({
      title: tr("Reset the token of @{u}?", { u: b.username }),
      text: tr("The old token stops working at once — programs using it must get the new one."),
      ok: tr("Reset token"),
      danger: true,
    });
    if (!ok || !botOwnerMatches(owner) || botBusy) return;
    botBusy=true;
    try {
      await api.botManagerRegister(owner,b.username,"","rotate");
      if(!botOwnerMatches(owner))return;
      await loadBots();
      if(!botOwnerMatches(owner))return;
      botShown = new Set([...botShown, b.username]);
      showToast(tr("New token issued"));
    } catch (e) { if(botOwnerMatches(owner))showToast(botErrorText(e)); }
    finally { botBusy=false; }
  }

  async function deleteBot(b: BotInfo) {
    const owner=botAccount();if(!owner||botBusy)return;
    const ok = await askConfirm({
      title: tr("Delete @{u}?", { u: b.username }),
      text: tr("The bot disappears from the directory and its token stops working. The username becomes free."),
      ok: tr("Delete"),
      danger: true,
    });
    if (!ok || !botOwnerMatches(owner) || botBusy) return;
    botBusy=true;
    try {
      await api.botManagerDelete(owner,b.username);
      if(!botOwnerMatches(owner))return;
      bots = bots.filter((x) => x.username !== b.username);
      showToast(tr("Bot deleted"));
    } catch (e) { if(botOwnerMatches(owner))showToast(botErrorText(e)); }
    finally {botBusy=false;}
  }

  async function openBotChat(b: BotInfo) {
    try {
      await api.startBotChat(b.username, "/start");
      const { chats, selectChat, activeTab } = await import("../stores");
      chats.set(await api.listChats());
      activeTab.set("chats");
      await selectChat(b.username);
      closeSettings();
    } catch (e) { showToast(tr("Could not start bot: {e}", { e: String(e) })); }
  }

  let consoleCmd = $derived(`python3 aqua-console.py --server ${$info?.server_url ?? "http://127.0.0.1:8080"}`);
  async function saveConsoleScript() {
    try {
      const path = await saveDialog({ title: tr("Save the console bot"), defaultPath: "aqua-console.py", filters: [{ name: "Python", extensions: ["py"] }] });
      if (!path) return;
      await api.saveConsoleBot(path);
      showToast(tr("Saved — run it with: {c}", { c: "python3 " + path.split(/[\\/]/).pop() }));
    } catch (e) { showToast(String(e)); }
  }
  let apiOpen = $state(false);
  /** Appearance: each block opens by its title, the others fold away —
   *  the page was one very long scroll. */
  function accordion(node: HTMLElement) {
    // Phone (Telegram): one plain page, every block open — folding blocks
    // that jump open and shut was the "jerky" part.
    if (IS_MOBILE) return;
    const setup = () => {
      const secs = [...node.querySelectorAll<HTMLElement>(":scope > section.group")];
      secs.forEach((sec, i) => {
        if (sec.dataset.acc) return;
        sec.dataset.acc = "1";
        sec.classList.add("acc");
        if (i === 0) sec.classList.add("open");
        const lab = sec.querySelector<HTMLElement>(":scope > .label");
        if (!lab) { sec.classList.add("open"); return; }
        lab.setAttribute("role", "button");
        lab.tabIndex = 0;
        lab.setAttribute("aria-expanded", String(sec.classList.contains("open")));
        const toggle = () => {
          const opening = !sec.classList.contains("open");
          const anchor = lab.getBoundingClientRect().top;
          const scroller = node.closest<HTMLElement>(".content");
          for (const other of node.querySelectorAll<HTMLElement>(":scope > section.acc.open")) {
            other.classList.remove("open");
            other.querySelector(":scope > .label")?.setAttribute("aria-expanded", "false");
          }
          if (opening) {
            sec.classList.add("open");
            lab.setAttribute("aria-expanded", "true");
          }
          if (scroller) scroller.scrollTop += lab.getBoundingClientRect().top - anchor;
        };
        lab.addEventListener("click", toggle);
        lab.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); toggle(); } });
      });
    };
    setup();
    const mo = new MutationObserver(setup);
    mo.observe(node, { childList: true });
    return { destroy: () => mo.disconnect() };
  }
  // Bots page: the list, or one bot (BotFather-like).
  let botSel = $state<string | null>(null);
  let botNew = $state(false);
  let botHow = $state<"console" | "tg" | "http">("console");

  // Load bots whenever the panel opens.
  $effect(() => {
    if ($settingsOpen) void loadBots();
  });

  function setMode(m: Mode) { setThemeMode(m); }
  function setPalette(id: string) {
    const color = PALETTES.find(p => p.id === id);
    if (!color) return;
    settings.update(s => ({ ...s, palette: id, customColors: { ...s.customColors,
      "--accent": color.accent, "--accent-2": color.accent2,
      "--accent-glow": color.accent+"55", "--accent-soft": color.accent+"22"
    }}));
  }
  function setDensity(d: Density) { settings.update((s) => ({ ...s, density: d })); }
  function setFontScale(v: number) { settings.update((s) => ({ ...s, fontScale: Math.max(0.85, Math.min(1.4, v)) })); }
  let uiScalePreview = $state<number | null>(null);
  function setUiScale(v: number) { settings.update((s) => ({ ...s, uiScale: Math.max(0.8, Math.min(1.3, v)) })); }
  // ---- your stickers ----
  let myPacks = $state<StickerPack[]>([]);
  /** Packs imported from Telegram: read-only, kept up to date from Telegram. */
  let tgPacks = $state<StickerPack[]>([]);
  let tgBusy = $state<string | null>(null);
  async function syncTg(p: StickerPack) {
    tgBusy = p.title;
    try {
      const r = await api.syncTelegramPack(p.title);
      showToast(r.changed ? tr("“{t}” updated: +{a} −{r}", { t: p.title, a: r.added, r: r.removed }) : tr("“{t}” is up to date", { t: p.title }));
      stickerLibraryTick.update((n) => n + 1);
    } catch (e) { showToast(String(e)); }
    finally { tgBusy = null; }
  }
  async function deleteTgPack(p: StickerPack) {
    if (!(await askConfirm({ title: tr("Delete pack?"), text: tr("“{pack}” and all its stickers are removed from this device.", { pack: p.title }), ok: tr("Delete"), danger: true }))) return;
    try { await api.deleteStickerPack(p.title); stickerLibraryTick.update((n) => n + 1); } catch (e) { showToast(String(e)); }
  }
  let openPack = $state<string | null>(null);
  let renaming = $state<string | null>(null);
  let renameTo = $state("");
  async function loadMyPacks() {
    try {
      const lib = await api.listLocalMedia();
      myPacks = lib.packs.filter((p) => !p.source && p.editable !== false);
      tgPacks = lib.packs.filter((p) => !!p.source);
    } catch { myPacks = []; tgPacks = []; }
  }
  $effect(() => { void $stickerLibraryTick; if (section === "stickers") void loadMyPacks(); });
  async function newSticker(pack?: string) {
    try {
      const result = await openFileDialog({ multiple: false, directory: false, title: tr("Pick a picture for the sticker"),
        filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif"] }] });
      const path = Array.isArray(result) ? (result[0] ?? null) : result;
      if (!path) return;
      const bytes = await api.readUserImage(path);
      const low = path.toLowerCase();
      const mime = low.endsWith(".png") ? "image/png" : low.endsWith(".webp") ? "image/webp" : low.endsWith(".gif") ? "image/gif" : "image/jpeg";
      openStickerEditor(bytes, mime, path.split(/[\\/]/).pop() ?? "sticker", pack);
    } catch (e) { showToast(`${e}`); }
  }
  /** A whole pack: name it, pick the pictures, the editor walks through them. */
  async function pickMany(title: string): Promise<string[]> {
    const result = await openFileDialog({ multiple: true, directory: false, title, filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif"] }] });
    return Array.isArray(result) ? result : result ? [result] : [];
  }
  function turnOffPasscode() {
    const pin = $lockConf?.kind === "pin";
    askInput({
      title: tr("Turn off passcode lock"),
      fields: [{ label: tr(pin ? "Passcode" : "Password"), secret: true }],
      submitLabel: tr("Turn off"),
      onSubmit: async ([pass]) => {
        try {
          return await removePasscode(pass) ? null : tr(pin ? "Wrong passcode" : "Wrong password");
        } catch (e) {
          const wait = /wait:(\d+)/.exec(String(e));
          if (wait) return tr("Too many tries. Try again in {s} s.", { s: Math.ceil(Number(wait[1]) / 1000) });
          return tr("Could not turn off passcode lock");
        }
      },
    });
  }
  function newPackFlow() {
    askInput({
      title: tr("New sticker pack"),
      description: tr("Then pick the pictures — several at once. The editor opens each in turn: cut out, caption, emoji."),
      fields: [{ label: tr("Pack name"), placeholder: tr("My stickers") }],
      submitLabel: tr("Pick pictures"),
      onSubmit: async ([name]) => {
        const n = name.trim();
        if (!n) return tr("Give the pack a name");
        if (myPacks.some((p) => p.title === n)) return tr("A pack with this name already exists");
        closeInput();
        const paths = await pickMany(tr("Pictures for “{p}”", { p: n }));
        if (paths.length) await openStickerQueue(paths, n);
        return null;
      },
    });
  }
  async function addManyTo(pack: string) {
    try { const paths = await pickMany(tr("Pictures for “{p}”", { p: pack })); if (paths.length) await openStickerQueue(paths, pack); }
    catch (e) { showToast(`${e}`); }
  }
  async function deleteMySticker(path: string) {
    try { await api.deleteMediaItem(path); await loadMyPacks(); } catch (e) { showToast(`${e}`); }
  }
  async function deleteMyPack(p: StickerPack) {
    const ok = await askConfirm({ title: tr("Delete the pack “{p}”?", { p: p.title }), text: tr("All {n} stickers in it are deleted from this device.", { n: p.items.length }), ok: tr("Delete"), danger: true });
    if (!ok) return;
    try { await api.deleteStickerPack(p.title); await loadMyPacks(); } catch (e) { showToast(`${e}`); }
  }
  async function renameMyPack(p: StickerPack) {
    const n = renameTo.trim();
    renaming = null;
    if (!n || n === p.title) return;
    try { await api.renameStickerPack(p.title, n); if (openPack === p.title) openPack = n; await loadMyPacks(); } catch (e) { showToast(`${e}`); }
  }

  // ---- app icon ----
  let iconMode = $derived($settings.appIcon?.mode === "preset" && waveIcons.includes($settings.appIcon.preset ?? "") ? $settings.appIcon.preset : $settings.appIcon?.mode === "custom" ? "custom" : "default");
  let iconBusy=$state(false);
  async function applySelectedIcon(a:Parameters<typeof setAppIcon>[0]) {
    if(iconBusy)return;
    iconBusy=true;
    try {
      const status=await setAppIcon(a);
      const note=status==="launcher-updated" ? "Launcher icon updated; the home screen may refresh later."
        : status==="custom-shortcut-requested" ? "Confirm the new home-screen shortcut in Android. The app drawer icon stays unchanged."
        : status==="custom-shortcut-updated" ? "Custom home-screen shortcut updated. The app drawer icon stays unchanged."
        : status==="window-and-shortcuts-requested" ? "Window icon updated; Windows may refresh shortcuts later."
        : "In-app icon updated; the system launcher could not be changed.";
      showToast(tr(note));
    } catch(e) {showToast(`${e}`);} finally{iconBusy=false;}
  }
  async function pickCustomIcon() {
    if(iconBusy)return;
    let src="";
    try {
      const result=await openFileDialog({multiple:false,directory:false,title:tr("Pick an icon"),filters:[{name:"Images",extensions:["png","jpg","jpeg","webp"]}]});
      const path=Array.isArray(result)?(result[0]??null):result;
      if(!path)return;
      const raw=new Uint8Array(await api.readUserImage(path));
      if(!validPickedIcon(raw))throw new Error(tr("Invalid icon image"));
      src=URL.createObjectURL(new Blob([raw]));
      // Decode before the cropper opens; reject malformed or oversized pictures.
      const probe=new Image();probe.src=src;await probe.decode();
      if(!probe.naturalWidth||!probe.naturalHeight||probe.naturalWidth>8192||probe.naturalHeight>8192||probe.naturalWidth*probe.naturalHeight>32_000_000)throw new Error(tr("Invalid icon image"));
      const blob=await cropImage(src,{aspect:1,outWidth:256,title:tr("Position the icon")});
      if(!blob)return;
      const url=bytesToDataUrl(Array.from(new Uint8Array(await blob.arrayBuffer())),blob.type||"image/webp");
      await applySelectedIcon({mode:"custom",custom:url});
    }catch(e){showToast(`${e}`);}finally{if(src)URL.revokeObjectURL(src);}
  }

  function setWallpaper(id: string) { settings.update((s) => ({ ...s, wallpaper: id })); }

  // ---- graphics mode (gpu.rs) ----
  let gpu = $state<GpuStatus | null>(null);
  const isLinuxWk = typeof document !== "undefined" && document.documentElement.classList.contains("wk-linux");
  async function toggleDmabuf() {
    if (!gpu) return;
    const on = !gpu.dmabuf;
    const ok = await askConfirm({
      title: on ? tr("Turn on direct GPU rendering?") : tr("Turn off direct GPU rendering?"),
      text: on ? tr("Frames go from the graphics card straight to the screen — much smoother on Linux. On some NVIDIA + Wayland setups the window stays blank: then do nothing, and in 20 seconds Aquamarine switches back by itself.") : tr("Aquamarine restarts in the safe mode."),
      ok: tr("Restart"),
    });
    if (!ok) return;
    try { await api.setDmabuf(on); await api.restartApp(); } catch (e) { showToast(String(e)); }
  }
  $effect(() => { if (section === "window" && !gpu) void api.gpuStatus().then((g) => (gpu = g)).catch(() => {}); });
  async function setGpu(mode: "auto" | "on" | "off") {
    try { await api.setGpuMode(mode); if (gpu) gpu = { ...gpu, mode }; showToast(tr("Restart Aquamarine to apply")); }
    catch (e) { showToast(String(e)); }
  }

  // ---- wallpaper library (files, not data: URLs) ----
  let myWalls = $state<string[]>([]);
  async function loadWalls() {
    try { myWalls = await api.listWallpapers(); } catch { myWalls = []; }
    // The library may have renamed an extension-less file (Android gallery
    // picks): follow it, so the wallpaper in use keeps showing.
    followWallpaper(myWalls);
  }
  $effect(() => { if (section === "wallpaper") void loadWalls(); });
  async function pickCustomWallpaper() {
    try {
      const result = await openFileDialog({
        multiple: true, directory: false, title: tr("Add wallpapers"),
        filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif", "avif"] }],
      });
      const paths = Array.isArray(result) ? result : result ? [result] : [];
      if (!paths.length) return;
      let last = "";
      for (const p of paths) {
        const fit = await fitWallpaper(await api.readUserImage(p), p.split(/[\\/]/).pop() ?? "wallpaper.jpg");
        last = await api.saveWallpaper(fit.name, fit.bytes);
      }
      await loadWalls();
      if (last) useWall(last);
      showToast(paths.length > 1 ? tr("{n} wallpapers added", { n: paths.length }) : tr("Wallpaper set"));
    } catch (e) {
      showToast(`Could not add wallpaper: ${e}`);
    }
  }
  function useWall(path: string) { settings.update((s) => ({ ...s, wallpaper: "custom", wallpaperPath: path, wallpaperCustom: undefined })); }
  async function removeWall(path: string) {
    try {
      await api.deleteWallpaper(path);
      if ($settings.wallpaperPath === path) settings.update((s) => ({ ...s, wallpaper: "aurora", wallpaperPath: undefined }));
      await loadWalls();
    } catch (e) { showToast(`${e}`); }
  }


  function toggle(key: "enterToSend" | "autoDownloadMedia" | "linkPreviews" | "notifySound" | "notifyDesktop" | "showSeconds") {
    settings.update((s) => ({ ...s, [key]: !s[key] }));
  }
  async function enableDesktopNotifications() {
    const on = !$settings.notifyDesktop;
    settings.update((s) => ({ ...s, notifyDesktop: on }));
    // Turning it on asks the system for permission (the old check ran
    // after the flip and so never asked).
    if (on && !(await ensureNotifyPermission(true))) showToast(tr("The system doesn't allow notifications for Aquamarine — turn them on in its settings."), 5000);
  }

  // ---- Themes / customisation / sounds ----
  function pickTheme(id: string) { selectTheme(id); }
  function themeOn(id: string, s: typeof $settings): boolean { return activeTheme(s)?.id === id; }
  function setNum(key: "stickerSize" | "mediaMaxWidth" | "bubbleRadius" | "soundVolume", v: number) {
    settings.update((s) => ({ ...s, [key]: v }));
  }
  function setFlag(key: "autoplayGifs" | "autoplayStickers" | "autoplayVideos") {
    settings.update((s) => ({ ...s, [key]: !s[key] }));
  }
  function setAlpha(key: "bubbles" | "panels" | "inputs" | "buttons", v: number) {
    settings.update((s) => ({ ...s, alphas: { ...(s.alphas ?? {}), [key]: v } }));
  }
  let themeName = $state("My theme");
  async function saveTheme() {
    try { const p = await exportThemeToFile(themeName); if (p) showToast(tr("Theme saved")); }
    catch (e) { showToast(String(e), 6000); }
  }
  async function sendTheme() {
    const id = $activeId;
    const chat = $chats.find((c) => c.id === id);
    if (!chat) { showToast(tr("Open a chat first")); return; }
    try { await sendThemeToChat(chat.id, themeName); showToast(tr("Theme sent to {name}", { name: chat.name })); }
    catch (e) { showToast(String(e), 6000); }
  }
  let aceBusy = $state(false);
  let aceDraft = $state.raw<Awaited<ReturnType<typeof pickAceProfile>>>(null);
  let aceRequest = 0;
  function cancelAce() {
    aceRequest++;
    aceDraft = null;
    previewAppearance(null);
  }
  $effect(() => {
    if (!$settingsOpen || section !== "appearance" || (isPhone() && !detail)) cancelAce();
  });
  async function openAce() {
    const request = ++aceRequest;
    aceBusy = true;
    try {
      const draft = await pickAceProfile();
      if (draft && request === aceRequest) {
        aceDraft = draft;
        previewAppearance(draft.changes);
      }
    } catch (err) { showToast(String(err)); }
    finally { aceBusy = false; }
  }
  async function applyAce() {
    if (!aceDraft || aceBusy) return;
    aceBusy = true;
    try {
      const name = await applyAceProfile(aceDraft);
      cancelAce();
      showToast(tr("Theme “{name}” applied", { name }));
    } catch (err) { showToast(String(err)); }
    finally { aceBusy = false; }
  }
  async function saveAce() {
    aceBusy = true;
    try { if (await exportAceProfile(themeName)) showToast(tr("Theme saved")); }
    catch (err) { showToast(String(err)); }
    finally { aceBusy = false; }
  }
  async function openTheme() {
    try { const n = await pickAndApplyTheme(); if (n) showToast(tr("Theme “{name}” applied", { name: n })); }
    catch (e) { showToast(String(e), 6000); }
  }
  const allSounds = $derived([
    ...BUILTIN_SOUNDS.map((b) => ({ id: b.id, name: b.name, custom: false })),
    ...$customSounds.map((c) => ({ id: "file:" + c.id, name: c.name, custom: true })),
  ]);
  $effect(() => { if (section === "notifications") void refreshSounds(); });
  async function addSounds() {
    const res = await openFileDialog({ multiple: true, directory: false, title: tr("Add sounds"), filters: [{ name: "Audio", extensions: ["mp3", "ogg", "opus", "wav", "m4a", "flac", "aac"] }] });
    const paths = Array.isArray(res) ? res : res ? [res] : [];
    for (const p of paths) {
      try {
        const bytes = new Uint8Array(await (await fetch(await (await import("../media")).streamUrl(p))).arrayBuffer());
        const f = await addSoundBytes(p.split(/[\\/]/).pop() ?? "sound.mp3", bytes);
        showToast(tr("Added “{name}”", { name: f.name }));
      } catch (e) { showToast(String(e), 6000); }
    }
  }
  async function removeSound(id: string) {
    if (!(await askConfirm({ title: tr("Delete this sound?"), ok: tr("Delete"), danger: true }))) return;
    try {
      await api.deleteSound(id.slice(5));
      settings.update((s) => ({
        ...s,
        messageSound: s.messageSound === id ? "ding" : s.messageSound,
        chatSounds: Object.fromEntries(Object.entries(s.chatSounds ?? {}).filter(([, v]) => v !== id)),
      }));
      await refreshSounds();
    } catch (e) { showToast(String(e)); }
  }
  let perChatPick = $state("");
  function setChatSound(chatId: string, id: string) {
    settings.update((s) => {
      const m = { ...(s.chatSounds ?? {}) };
      if (id) m[chatId] = id; else delete m[chatId];
      return { ...s, chatSounds: m };
    });
  }

  function reset() {
    settings.set({ ...DEFAULTS, customColors: {}, customFontName: undefined, customFontData: undefined });
  }

  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.isTrusted && !e.defaultPrevented && e.key === "Escape" && $settingsOpen) closeAll();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  // ---- a resizable window (desktop) ----
  const SIZE_KEY = "aqua.settings.size";
  function loadSheetSize(): { w: number; h: number } | null {
    try { const v = JSON.parse(localStorage.getItem(SIZE_KEY) || "null"); return v && v.w > 0 && v.h > 0 ? v : null; } catch { return null; }
  }
  let sheetSize = $state<{ w: number; h: number } | null>(loadSheetSize());
  function setSheetSize(v: { w: number; h: number } | null) {
    sheetSize = v;
    try { if (v) localStorage.setItem(SIZE_KEY, JSON.stringify(v)); else localStorage.removeItem(SIZE_KEY); } catch { /* storage blocked */ }
  }
  function startSheetResize(e: PointerEvent) {
    const sheet = (e.currentTarget as HTMLElement).parentElement!;
    const r = sheet.getBoundingClientRect();
    const x0 = e.clientX, y0 = e.clientY, w0 = r.width, h0 = r.height;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    // The window stays centred: the corner follows the pointer when both sides grow.
    const move = (ev: PointerEvent) => {
      sheetSize = { w: Math.round(Math.max(560, Math.min(window.innerWidth * 0.98, w0 + 2 * (ev.clientX - x0)))), h: Math.round(Math.max(420, Math.min(window.innerHeight * 0.96, h0 + 2 * (ev.clientY - y0)))) };
    };
    const up = () => { window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); if (sheetSize) setSheetSize(sheetSize); };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }
</script>

{#snippet previewTime(time: string, read = false, overlay = false)}
  <span class="pv-t" class:pv-on={overlay}>
    {time}
    {#if read}<span class="pv-receipt" aria-hidden="true">{@html icons.checkDouble}</span>{/if}
  </span>
{/snippet}

{#snippet searchBar()}
<label class="nav-search" class:open={phoneSearch || !!navQuery}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>
            <input placeholder={$t("Search settings")} bind:value={navQuery} bind:this={navSearchEl} />
            {#if navQuery}<button onclick={() => (navQuery = "")} aria-label={$t("Clear")}>×</button>{/if}
          </label>
{/snippet}
{#if $settingsOpen}
  <div
    class="backdrop"
    role="button"
    tabindex="-1"
    aria-label={$t("Close settings")}
    onclick={(e) => { if ((e.target as HTMLElement).classList.contains("backdrop")) closeAll(); }}
    onkeydown={(e) => { if (e.target === e.currentTarget && (e.key === "Escape" || e.key === "Enter")) closeAll(); }}
  >
    <div class="sheet" class:previewing={pvFull} bind:this={settingsSheet} data-own-back data-phone-full class:detail class:wide={section === "appearance"} class:sized={!!sheetSize} role="dialog" aria-modal="true" tabindex="-1"
      style:width={sheetSize ? `min(${sheetSize.w}px, 98vw)` : undefined} style:height={sheetSize ? `min(${sheetSize.h}px, 96vh)` : undefined}>
      <!-- Drag the corner to resize (remembered); double-click — back to the default. -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="sz-grip" onpointerdown={startSheetResize} ondblclick={() => setSheetSize(null)} title={$t("Drag to resize the window · double-click to reset")}></div>
      <div class="layout">
        <nav class="nav" inert={IS_MOBILE && detail}>
          <!-- Phones: Telegram's top bar — my QR on the left, search and ⋮ in
               a pill on the right; no title (the profile below is the title). -->
          <div class="list-head phone-only">
            <button class="tg-round" aria-expanded={qrSheetOpen} disabled={!$info?.username} onclick={() => { navMenu = false; qrActions = false; qrSheetOpen = true; }} aria-label={$t("My QR code")}>
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><path d="M14 14h3v3M21 14v.01M14 21h.01M17.5 21H21v-3.5"/></svg>
            </button>
            {#if IS_MOBILE && (phoneSearch || navQuery)}{@render searchBar()}{/if}
            <div class="tg-pill">
              <button onclick={() => { phoneSearch = !phoneSearch; if (phoneSearch) setTimeout(() => navSearchEl?.focus(), 30); else navQuery = ""; }} aria-label={$t("Search settings")} aria-pressed={phoneSearch}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>
              </button>
              <button class="more" onclick={() => (navMenu = !navMenu)} aria-label={$t("More")} aria-expanded={navMenu}>
                <svg viewBox="0 0 24 24" fill="currentColor"><circle cx="12" cy="5" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="12" cy="19" r="1.8"/></svg>
              </button>
            </div>
            <button data-x class="close" onclick={closeAll} title={$t("Close")}>×</button>
            {#if navMenu}
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
              <div class="nm-veil" onclick={() => (navMenu = false)}></div>
              <div class="nm" role="menu">
                <button role="menuitem" class="danger" onclick={() => { navMenu = false; void logOut(); }}>{$t("Log out")}</button>
              </div>
            {/if}
          </div>
          <button class="me-card" onclick={() => closeThen(() => openProfile())} title={$t("Edit profile")}>
            {#if $profile.banner_url}<span class="me-banner" style:background-image={`url("${$profile.banner_url}")`} aria-hidden="true"></span>{/if}
            <span class="me-ava" style:background={`linear-gradient(135deg, ${$profile.banner_a}, ${$profile.banner_b})`}>
              {#if $ownAvatar}<img src={$ownAvatar} alt="" />{:else}{($profile.display_name !== "You" ? $profile.display_name : $info?.username ?? "?").charAt(0).toUpperCase()}{/if}
            </span>
            <span class="me-text">
              <span class="me-name">{$profile.display_name !== "You" ? $profile.display_name : ($info?.username ?? "")}</span>
              <span class="me-sub">{!IS_MOBILE && $profile.phone && !$settings.hidePhone ? `${$profile.phone} • ` : ""}@{$info?.username ?? "—"}</span>
              <span class="me-online" class:off={!$info?.connected}>{$info?.connected ? ($myOnline === "invisible" ? "invisible" : $myOnline === "dnd" ? "do not disturb" : $myOnline) : "offline"}</span>
            </span>
          </button>
          {#if IS_MOBILE && !navQuery.trim()}
            <div class="profile-details">
              {#if $profile.phone && !$settings.hidePhone}
                <button onclick={() => closeThen(() => openProfile())}><small>{$t("Phone number")}</small><span>{$profile.phone}</span></button>
              {/if}
              {#if $profile.birthday}
                <button onclick={() => closeThen(() => openProfile())}><small>{$t("Birthday")}</small><span>{$profile.birthday}</span></button>
              {/if}
              <button onclick={() => closeThen(() => openProfile())}><small>{$t("Bio")}</small><span>{$profile.about || $t("Edit profile")}</span></button>
            </div>
          {/if}
          {#if !IS_MOBILE}{@render searchBar()}{/if}
          {#snippet navItem(it: Item)}
            <button class="nav-item" class:active={section === it.id} onclick={() => { navQuery = ""; openItem(it); }}>
              <span class="tile" style:background={it.color}>{@html it.icon}</span>
              <span class="nav-lbl">{$t(it.label)}{#if SUBS[it.id]}<small class="nav-sub">{$t(SUBS[it.id][0])}</small>{/if}</span>
              {#if it.id === "language"}<span class="nav-hint">{LANGS.find((l) => l.id === $lang)?.native}</span>{:else if it.hint}<span class="nav-hint">{it.hint}</span>{/if}
              <span class="chev">›</span>
            </button>
          {/snippet}
          {#if navQuery.trim()}
            <div class="nav-group">
              {#each navHits as it (it.id)}{@render navItem(it)}{/each}
              {#each deepHits as h (h.it.id + h.text)}
                <button class="nav-item" onclick={() => void openSetting(h.it, h.text)}>
                  <span class="tile" style:background={h.it.color}>{@html h.it.icon}</span>
                  <span class="nav-lbl">{$t(h.text)}<small class="nav-sub">{$t(h.it.label)}</small></span>
                  <span class="chev">›</span>
                </button>
              {/each}
              {#if !navHits.length && !deepHits.length}<div class="nav-none">{$t("Nothing found")}</div>{/if}
            </div>
          {:else}
          {#each (IS_MOBILE ? SETTINGS_GROUPS : BASIC_GROUPS) as g (g.label)}
            <div class="nav-section">
              <h3 class="nav-caption">{$t(g.label)}</h3>
              <div class="nav-group">
                {#each g.items.filter(shown) as it (it.id)}{@render navItem(it)}{/each}
              </div>
            </div>
          {/each}
          <div class="nav-group">
            <button class="nav-item adv-toggle" onclick={() => settings.update((x) => ({ ...x, advancedSettings: !x.advancedSettings }))}>
              <span class="tile" style:background="#636366">{@html ic(`<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>`)}</span>
              <span class="nav-lbl">{$t("Advanced settings")}<small class="adv-sub">{$t("Network, your own server, ghost mode, bots, plugins, experiments")}</small></span>
              <span class="adv-sw" class:on={$settings.advancedSettings}></span>
            </button>
          </div>
          {#if $settings.advancedSettings}
            <div class="nav-group">
              {#each ADVANCED_ITEMS.filter(shown) as it (it.id)}{@render navItem(it)}{/each}
              {@render navItem(PLUGINS_ITEM)}
            </div>
          {/if}
          {/if}
        </nav>

        <div class="content" style:--settings-head={`${contentHeaderHeight}px`}>
          <div class="head" bind:clientHeight={contentHeaderHeight}>
            <button class="back phone-only" onclick={backToList} aria-label={$t("Back")}>
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"/></svg>
            </button>
            <div class="head-title">
              {#if sectionItem}<span class="tile" style:background={sectionItem.color}>{@html sectionItem.icon}</span>{/if}
              <h2>{$t(sectionTitle)}</h2>
            </div>
            <button data-x class="close" onclick={closeAll} title={$t("Close (Esc)")}>×</button>
          </div>

      {#if section === "ghost"}
      <section class="group">
        <div class="label">{$t("Ghost mode")}</div>
        {#each ([
          ["noReadReceipts", "Don't send read receipts", "People won't see that you've read their messages"],
          ["noTyping", "Don't send “typing…”", "Nobody sees when you're writing"],
        ] as const) as [k, title, sub] (k)}
          <button class="toggle-row" role="switch" aria-checked={$ghost[k]} onclick={() => ghost.update((g) => ({ ...g, [k]: !g[k] }))}>
            <div class="tr-text"><div class="tr-title">{$t(title)}</div><div class="tr-sub">{$t(sub)}</div></div>
            <span class="switch" class:on={$ghost[k]}></span>
          </button>
        {/each}
        <button class="toggle-row" role="switch" aria-checked={$myOnline === "invisible"} onclick={() => myOnline.set($myOnline === "invisible" ? "online" : "invisible")}>
          <div class="tr-text"><div class="tr-title">{$t("Don't send online status")}</div><div class="tr-sub">{$t("You look offline but can keep chatting")}</div></div>
          <span class="switch" class:on={$myOnline === "invisible"}></span>
        </button>
      </section>
      <section class="group">
        <div class="label">{$t("Edited messages")}</div>
        {#each ([
          ["keepEdits", "Keep edit history", "Edited messages show “edited”; hover to see earlier versions"],
        ] as const) as [k, title, sub] (k)}
          <button class="toggle-row" role="switch" aria-checked={$ghost[k]} onclick={() => ghost.update((g) => ({ ...g, [k]: !g[k] }))}>
            <div class="tr-text"><div class="tr-title">{$t(title)}</div><div class="tr-sub">{$t(sub)}</div></div>
            <span class="switch" class:on={$ghost[k]}></span>
          </button>
        {/each}
        <div class="foot-note">{$t("Kept only on this device. Deleted messages are never kept: deleted means deleted, for everyone — copies forwarded elsewhere before stay.")}</div>
      </section>
      {/if}

      {#if section === "language"}
      <section class="group">
        <div class="label">{$t("Interface language")}</div>
        {#each LANGS as l (l.id)}
          <button class="lang-row" class:on={$lang === l.id} onclick={() => lang.set(l.id)}>
            <span class="lang-radio" class:on={$lang === l.id}></span>
            <span class="lang-text"><span class="lang-native">{l.native}</span><span class="lang-name">{l.name}</span></span>
          </button>
        {/each}
        <div class="foot-note">{$t("Messages are never translated or sent anywhere — this only changes the app's own text.")}</div>
      </section>
      {/if}

      {#if section === "privacy"}
      <PrivacyRules />
      <section class="group">
        <div class="label">{$t("Passcode lock")}</div>
        {#if $lockConf?.hash}
          <div class="row">
            <span class="row-label">{$t("Auto-lock")}</span>
            <SegFit label={$t("Auto-lock")} value={$lockConf.autoMin} onpick={(m) => setAutoLock(m)}
              options={([[1, "1 min"], [5, "5 min"], [15, "15 min"], [60, "1 hour"], [0, "Off"]] as const).map(([id, l]) => ({ id: id as number, label: $t(l) }))} />
          </div>
          {#if bioAvail}
            <button class="toggle-row" onclick={() => setBiometric(!$lockConf?.bio)}>
              <div class="tr-text"><div class="tr-title">{$t("Unlock with fingerprint")}</div><div class="tr-sub">{$t("Or with your face, if the phone can. The passcode still works.")}</div></div>
              <span class="switch" class:on={!!$lockConf?.bio}></span>
            </button>
          {/if}
          <div class="info-row">{#if IS_DESKTOP}<span class="v">{$t("Ctrl+L locks the app any time.")}</span>{/if}
            <button class="mini-btn" onclick={() => { closeSettings(); lockNow(); }}>{$t("Lock now")}</button>
            <button class="mini-btn" onclick={() => passcodeSetupOpen.set(true)}>{$t("Change")}</button>
            <button class="mini-btn" onclick={turnOffPasscode}>{$t("Turn off passcode lock")}</button>
          </div>
        {:else}
          <button class="mini-btn" onclick={() => passcodeSetupOpen.set(true)}>{$t("Set a passcode")}</button>
        {/if}
      </section>
      {#if $info?.registered}<SignInProtection />{/if}
      <section class="group">
        <div class="label">{$t("Blocked users")}</div>
        {#if $blocked.size === 0}
          <div class="foot-note">{$t("Nobody is blocked.")}</div>
        {:else}
          {#each [...$blocked] as u (u)}
            <div class="info-row"><span class="v">{$chats.find((c) => c.id === u)?.name ?? u} <span class="dim">@{u}</span></span><button class="mini-btn" onclick={() => setBlocked(u, false)}>{$t("Unblock")}</button></div>
          {/each}
        {/if}
        {#if blockable.length}
          <div class="row">
            <Select class="sel" bind:value={blockPick} options={[{ value: "", label: $t("Block someone…") }, ...blockable.map((c) => ({ value: c.id, label: `${c.name} · @${c.id}` }))]} />
            <button class="mini-btn danger" disabled={!blockPick} onclick={() => { setBlocked(blockPick, true); blockPick = ""; }}>{$t("Block")}</button>
          </div>
        {/if}
      </section>
      <section class="group">
        <div class="label">{$t("Locked chats")}</div>
        {#if !Object.keys($chatLocks).length}
          <div class="foot-note">{$t("No chat has its own password.")}</div>
        {/if}
        {#each Object.keys($chatLocks) as id (id)}
          <div class="info-row">
            <span class="v">🔒 {$chats.find((c) => c.id === id)?.name ?? id}</span>
            <button class="mini-btn" onclick={() => askChangeLock(id)}>{$t("Change password")}</button>
            <button class="mini-btn" onclick={() => askRemoveLock(id)}>{$t("Remove")}</button>
          </div>
        {/each}
        {#if lockable.length}
          <div class="row">
            <Select class="sel" bind:value={lockPick} options={[{ value: "", label: $t("Lock a chat…") }, ...lockable.map((c) => ({ value: c.id, label: c.name }))]} />
            <button class="mini-btn primary" disabled={!lockPick} onclick={() => { askSetLock(lockPick); lockPick = ""; }}>{$t("Set password")}</button>
          </div>
        {/if}
        <div class="foot-note">{$t("A locked chat hides its name and messages until you enter its password. Only on your devices — the other side sees nothing.")}</div>
      </section>
      <section class="group">
        <div class="label">{$t("Who sees what")}</div>
        <div class="row">
          <span class="row-label">{$t("Status")}</span>
          <SegFit label={$t("Status")} value={$myOnline} onpick={(id) => myOnline.set(id)}
            options={([["online", "Online"], ["idle", "Idle"], ["dnd", "Busy"], ["invisible", "Invisible"]] as const).map(([id, l]) => ({ id, label: $t(l) }))} />
        </div>
        <button class="toggle-row" onclick={() => shareActivity.update((v) => !v)}>
          <div class="tr-text">
            <div class="tr-title">{$t("Share my activity")}</div>
            <div class="tr-sub">
              Show people you chat with the game you play, the music you listen to and the video you watch — detected from your open windows, nothing else is read.
              {#if $shareActivity && $myActivity[0]}<br /><b>Now: {activityVerb($myActivity[0])} {$myActivity[0].name}</b>{/if}
            </div>
          </div>
          <span class="switch" class:on={$shareActivity}></span>
        </button>
      </section>
      <section class="group">
        <div class="label">{$t("Encryption")}</div>
        <div class="info-row">
          <span class="k">{$t("Fingerprint")}</span>
          <span class="v mono">{$info?.session_fingerprint ?? "—"}</span>
          <button class="mini-btn" onclick={copyFp}>{$t("Copy")}</button>
        </div>
        <div class="info-row"><span class="k">{$t("Prekeys")}</span><span class="v">{$info?.opk_available ?? 0} one-time keys · signed key rotates in {$info?.spk_rotates_in_days ?? "?"} d</span></div>
        <div class="info-row"><span class="k">{$t("Vault")}</span><span class="v mono dir" title={$info?.data_dir ?? ""}>{$info?.data_dir ?? "—"}</span></div>
        <div class="foot-note">{$t("Messages are end-to-end encrypted (X3DH + Double Ratchet). Compare fingerprints with your contact to rule out a man in the middle.")}</div>
      </section>
      <section class="group">
        <button class="danger-row" onclick={logOut}>{$t("Log out")}</button>
      </section>
      {/if}

      {#if section === "stickers"}
      {#if managerScope}
        <section class="group">
          <div class="label">{$t("System")}</div>
          <button class="bot-btn" onclick={()=>enterManager("stickers")} disabled={false}>{$t("Aquamarine Stickers")}</button>
          <button class="bot-btn" onclick={()=>setManagerPlacement(managerScope,"stickers",placement($managerPreferences,managerScope,"stickers")==="hidden"?"normal":"hidden")}>{$t(placement($managerPreferences,managerScope,"stickers")==="hidden"?"Show in chat list":"Hide from chat list")}</button>
        </section>
      {/if}
      <section class="group">
        <div class="label">{$t("Emoji pack")}</div>
        <div class="pack-options" role="group" aria-label={$t("Emoji pack")}>
          <button class="emoji-font-option" aria-pressed={$emojiStyle === "system"} onclick={() => void chooseEmojiStyle("system")}>
            <span class="emoji-font-name">{$t("System default")}</span>
            <span class="emoji-font-sample">{EMOJI_FONT_SAMPLE}</span><span class="emoji-font-radio" aria-hidden="true"></span>
          </button>
          {#each emojiFontPacks as pack (pack.id)}
            <button class="emoji-font-option" data-emoji-font={pack.id} aria-pressed={$emojiStyle === pack.id} disabled={$emojiPreviewStatus[pack.id] !== "ready"} onclick={() => void chooseEmojiStyle(pack.id)}>
              <span class="emoji-font-name">{pack.label}
                {#if $emojiFontStatus.pending === pack.id}<small>{$t("Loading…")}</small>
                {:else if $emojiFontStatus.error === pack.id}<small>{ruUI ? "Не удалось загрузить. Повторить" : "Could not load. Retry"}</small>
                {:else if $emojiPreviewStatus[pack.id] === "unavailable"}<small>{ruUI ? "Не поддерживается на устройстве" : "Unavailable on this device"}</small>{/if}
              </span>
              {#if $emojiPreviewStatus[pack.id] === "ready"}<span class="emoji-font-sample" style:font-family={'"' + pack.preview + '"'}>{EMOJI_FONT_SAMPLE}</span>
              {:else if $emojiPreviewStatus[pack.id] !== "unavailable"}<small>{$t("Loading…")}</small>{/if}
              <span class="emoji-font-radio" aria-hidden="true"></span>
            </button>
          {/each}
          {#each visibleEmojiPackPreviews({name: REACTION_PACK,title:"El Taller",items:$reactionPack.items}, $emojiPacks) as pack (pack.name)}
            <button aria-pressed={$emojiStyle === "pack:"+pack.name} onclick={() => void chooseEmojiStyle("pack:"+pack.name)}>
              {pack.title}
              <span>{#each pack.items.slice(0,3) as item}
                <AnimatedMedia src={item.url} mime={item.mime} alt={item.emoji} play="auto" emoji />
              {/each}</span>
            </button>
          {/each}
        </div>
        <div class="foot-note">{ruUI ? "Сначала загружаются шесть образцов, полный набор — только при выборе. Google может совпадать с системным. SwiftKey использует системные эмодзи; Apple и Microsoft не встроены. Для отсутствующих символов используется система." : "Six samples load first; the full font loads only when selected. Google may match your system. SwiftKey uses system emoji; Apple and Microsoft are not bundled. Missing symbols use system emoji."}</div>
        <div class="foot-note"><a href="https://github.com/googlefonts/noto-emoji" target="_blank" rel="noopener">Noto Emoji · OFL 1.1</a> · <a href="https://github.com/mozilla/twemoji-colr" target="_blank" rel="noopener">Twemoji / Mozilla · CC BY 4.0</a></div>
      </section>
      <section class="group">
        <div class="label">{$t("Reactions")}</div>
        <div class="rp-row">
          {#each [...new Set(quickReactions($reactionPack.items))] as r (r)}
            {@const ru = reactionUrl(r, $reactionPack.items, $emojiStyle)}
            <span class="rp-cell" style:font-family={emojiFonts[$emojiStyle] ?? undefined}>{#if ru}<AnimatedMedia src={ru.url} mime={ru.mime} alt={parseReaction(r).emoji} play="auto" />{:else}{r}{/if}</span>
          {/each}
        </div>
        {#if $reactionPack.source === "bundled"}
          <div class="foot-note">{$t("The")} <b>{$t("El Taller")}</b> {$t("pack ships with this build of Aquamarine — everyone sees the same reactions.")}</div>
        {:else if $reactionPack.source === "imported"}
          <div class="foot-note">{$t("Using the imported")} <b>{$t("El Taller")}</b> pack ({$reactionPack.items.length} emoji). To ship it to everyone, run <code>tools\bundle-reactions.bat</code> and rebuild.</div>
        {:else}
          <div class="foot-note">{$t("Reactions use the")} <b>{$t("El Taller")}</b> {$t("emoji pack (")}<a href={REACTION_PACK_LINK} target="_blank" rel="noopener">{$t("eltaller47")}</a>{$t("). Import it once with a Telegram bot token from @BotFather — the token only talks to Telegram.")}</div>
          <div class="rp-import">
            <input class="txt" type="password" placeholder={$t("Telegram bot token")} bind:value={rpToken} />
            <button class="mini-btn primary" onclick={importRp} disabled={rpBusy}>{$t(rpBusy ? "Importing…" : "Import")}</button>
          </div>
        {/if}
      </section>
      <section class="group">
        <div class="label">{$t("Your stickers")}</div>
        <div class="my-actions">
          <button class="mini-btn primary" onclick={newPackFlow}>＋ {$t("New pack")}</button>
          <button class="mini-btn" onclick={() => newSticker()}>＋ {$t("New sticker")}</button>
          <button class="mini-btn" onclick={() => openStickerEditor([], "", "text", myPacks[0]?.title)}>Aa {$t("Text sticker")}</button>
        </div>
        {#if myPacks.length === 0}
          <div class="foot-note">{$t("Stickers you make in the editor live here. Pick a picture — the editor cuts out the background, adds captions, drawing and a white outline, like Telegram.")}</div>
        {:else}
          {#each myPacks as p (p.title)}
            <div class="my-pack" class:open={openPack === p.title}>
              <div class="mp-head">
                <button class="mp-toggle" onclick={() => (openPack = openPack === p.title ? null : p.title)}>
                  <span class="mp-thumb">{#if p.items[0]}<AnimatedMedia src={assetUrl(p.items[0].path)} mime={p.items[0].mime} play="hover" alt="" />{/if}</span>
                  {#if renaming === p.title}
                    <!-- svelte-ignore a11y_autofocus -->
                    <input class="txt mp-rename" bind:value={renameTo} autofocus onclick={(e) => e.stopPropagation()}
                      onkeydown={(e) => { if (e.key === "Enter") void renameMyPack(p); if (e.key === "Escape") renaming = null; }}
                      onblur={() => void renameMyPack(p)} />
                  {:else}
                    <span class="mp-title">{p.title}</span>
                  {/if}
                  <span class="mp-count">{p.items.length}</span>
                  <span class="mp-chev">›</span>
                </button>
                <button class="mini-btn" onclick={() => openPackManager(p.title)} title={$t("Edit pack: emoji, order, icon, delete")}>✎ {$t("Manage")}</button>
              </div>
              {#if openPack === p.title}
                <div class="mp-grid">
                  {#each p.items as it (it.id)}
                    <div class="mp-item">
                      <AnimatedMedia src={assetUrl(it.path)} mime={it.mime} play="hover" alt={it.emoji ?? ""} />
                      {#if it.emoji}<span class="mp-emoji">{it.emoji}</span>{/if}
                      <button class="mp-del" onclick={() => deleteMySticker(it.path)} title={$t("Delete")} aria-label={$t("Delete")}>×</button>
                    </div>
                  {/each}
                  <button class="mp-add" onclick={() => addManyTo(p.title)} title={$t("Add stickers — several at once")}>＋</button>
                </div>
                <div class="my-actions">
                  <button class="mini-btn" onclick={() => { renaming = p.title; renameTo = p.title; }}>{$t("Rename")}</button>
                  <button class="mini-btn danger" onclick={() => deleteMyPack(p)}>{$t("Delete pack")}</button>
                </div>
              {/if}
            </div>
          {/each}
        {/if}
      </section>
      <section class="group">
        <div class="label">{$t("Telegram packs")}</div>
        {#if tgPacks.length === 0}
          <div class="foot-note">{$t("Packs you import from Telegram appear here. They can't be edited, but they update from Telegram.")}</div>
        {:else}
          {#each tgPacks as p (p.title)}
            <div class="my-pack" class:open={openPack === "tg:" + p.title}>
              <div class="mp-head">
                <button class="mp-toggle" onclick={() => (openPack = openPack === "tg:" + p.title ? null : "tg:" + p.title)}>
                  <span class="mp-thumb">{#if p.icon || p.items[0]}<AnimatedMedia src={assetUrl(p.icon ?? p.items[0].path)} mime={p.items.find((i) => i.path === p.icon)?.mime ?? p.items[0]?.mime ?? "image/webp"} play="hover" alt="" />{/if}</span>
                  <span class="mp-title">{p.title}</span>
                  <span class="tg-badge" title="Telegram">
                    <svg viewBox="0 0 24 24" width="12" height="12" aria-hidden="true"><path fill="currentColor" d="M21.9 4.3 18.6 19.8c-.2 1.1-.9 1.4-1.8.9l-5-3.7-2.4 2.3c-.3.3-.5.5-1 .5l.4-5.1 9.2-8.3c.4-.4-.1-.6-.6-.2L6 13.4 1.1 11.9c-1.1-.3-1.1-1.1.2-1.6L20.5 2.9c.9-.3 1.7.2 1.4 1.4Z"/></svg>
                  </span>
                  <span class="mp-count">{p.items.length}</span>
                  <span class="mp-chev">›</span>
                </button>
                <button class="mini-btn" onclick={() => syncTg(p)} disabled={tgBusy === p.title} title={$t("Get the latest version from Telegram")}>{tgBusy === p.title ? "…" : "↻"}</button>
                <button class="mini-btn danger" onclick={() => deleteTgPack(p)} title={$t("Delete pack")}>✕</button>
              </div>
              {#if openPack === "tg:" + p.title}
                <div class="mp-grid">
                  {#each p.items as it (it.id)}
                    <div class="mp-item">
                      <AnimatedMedia src={assetUrl(it.path)} mime={it.mime} play="hover" alt={it.emoji ?? ""} lazy />
                      {#if it.emoji}<span class="mp-emoji">{it.emoji}</span>{/if}
                    </div>
                  {/each}
                </div>
                {#if p.source}<div class="foot-note">t.me/{p.kind === "emoji" ? "addemoji" : "addstickers"}/{p.source}</div>{/if}
              {/if}
            </div>
          {/each}
        {/if}
      </section>
      <section class="group">
        <div class="label">{$t("Panel")}</div>
        <div class="foot-note">
          {#if IS_DESKTOP}
            {$t("Open with the smiley in the message box or")} <b>{$t("Ctrl+E")}</b>{$t(". Drop GIF / PNG / TGS files onto the panel to add them, import any Telegram sticker or emoji pack from")} <b>+</b>{$t(", and right-click a sticker or GIF in a chat to save it.")}
          {:else}
            {$t("Open with the smiley in the message box. Import any Telegram sticker or emoji pack with +, and hold a sticker or GIF in a chat to save it.")}
          {/if}
        </div>
      </section>
      {/if}

      {#if section === "appearance"}
      <div class="ap-split">
      <nav class="ap-tabs" inert={pvFull} bind:this={appearanceNav} aria-label={$t("Appearance sections")}>
        {#each appearanceTabs as [id, label] (id)}
          <button type="button" aria-pressed={appearanceTab === id} disabled={!!aceDraft && id !== "ace"} onclick={() => chooseAppearanceTab(id)}>{$t(label)}</button>
        {/each}
      </nav>
      <div class="ap-controls" inert={pvFull} use:accordion>
      {#if appearanceTab === "themes"}
      <section class="group" id="ap-themes">
        <div class="label">{$t("Themes")}</div>
        <div class="theme-pages" bind:this={themeStrip} onscroll={(e) => {
            const el = e.currentTarget;
            if (el.clientWidth) themePage = Math.min(pagesOfThemes.length - 1, Math.round(Math.abs(el.scrollLeft)/el.clientWidth));
          }}>
          {#each pagesOfThemes as group}
            <div class="themes">
              {#each group as th}
              {#if !th}
          <button class="theme-card" class:active={!activeTheme($settings)} aria-pressed={!activeTheme($settings)} data-theme-id="builtin" onclick={() => pickTheme("")} title={$t("Built-in palette")}>
            <span class="tc-prev" style={shownMode($settings)==="light"?"--s:#F7F8FB;--l:#F2F3F8;--b:#FFFFFF;--a:#00B59E;--f:#15181F":"--s:#0C0F17;--l:#0A0D15;--b:#141825;--a:#00E5C7;--f:#E5EAF2"}>
              <i class="tc-l"></i><i class="tc-in"></i><i class="tc-out"></i>
            </span>
            <span class="tc-name">{$t("Built-in palette")}</span>
          </button>
          {:else}
            <button class="theme-card" class:active={themeOn(th.id, $settings)} aria-pressed={themeOn(th.id,$settings)} data-theme-id={th.id} onclick={() => pickTheme(th.id)} title={th.name}>
              <span class="tc-prev" style={`--s:${th.colors["--bg-shell"]};--l:${th.colors["--bg-list"]};--b:${th.colors["--bg-bubble-in"]};--a:${th.colors["--accent"]};--f:${th.colors["--fg"]}`}>
                <i class="tc-l"></i><i class="tc-in"></i><i class="tc-out"></i>
              </span>
              <span class="tc-name">{th.name}</span>
            </button>
              {/if}
              {/each}
            </div>
          {/each}
        </div>
        <div class="theme-dots">
          {#each pagesOfThemes as _, i}
            <button aria-label={($t("Themes") + " " + (i+1))} aria-pressed={i===themePage} onclick={() => themeStrip?.children[i]?.scrollIntoView({block:"nearest", inline:"start", behavior:matchMedia("(prefers-reduced-motion: reduce)").matches ? "instant":"smooth"})}></button>
          {/each}
        </div>
        <div class="row">
          <span class="row-label">{$t("Mode")}</span>
          <SegFit label={$t("Mode")} value={$settings.mode} onpick={(m) => setMode(m)}
            options={(["dark", "light", "auto"] as const).map((m) => ({ id: m, label: $t(m === "dark" ? "Dark" : m === "light" ? "Light" : "Auto") }))} />
        </div>
        <!-- Telegram: the accent right under the themes, as a row of circles. -->
        <div class="acc-row" role="radiogroup" aria-label={$t("Accent colour")}>
          {#each PALETTES as p (p.id)}
            <button class="acc-dot" class:on={selectedPalette($settings,p.id)} role="radio" aria-checked={selectedPalette($settings,p.id)} title={p.name} aria-label={p.name}
              style={`--pa:${p.accent}; --pb:${p.accent2};`} onclick={() => setPalette(p.id)}></button>
          {/each}
        </div>
        <div class="foot-note">{$t("A theme sets every colour; the accent, theme editor and transparency still work on top. Share the whole look in Theme editor → Share.")}</div>
      </section>
      {:else if appearanceTab === "interface"}
      <section class="group" id="ap-interface">
        <div class="label">{$t("Appearance")}</div>
        <div class="row">
          <span class="row-label">{$t("Shape")}</span>
          <SegFit label={$t("Shape")} value={$settings.corners ?? 1} onpick={(v) => settings.update((x) => ({ ...x, corners: v }))}
            options={([[0.3, "Square"], [0.65, "Soft"], [1, "Standard"], [1.6, "Round"]] as const).map(([id, l]) => ({ id: id as number, label: $t(l) }))} />
        </div>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, contrastRows: !x.contrastRows }))}>
          <div class="tr-text"><div class="tr-title">{$t("Contrast rows")}</div><div class="tr-sub">{$t("Every other chat and person in lists is a shade darker, so neighbours don't merge (like Spotify)")}</div></div>
          <span class="switch" class:on={!!$settings.contrastRows}></span>
        </button>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, glassMenus: !x.glassMenus }))}>
          <div class="tr-text"><div class="tr-title">{$t("See-through menus")}</div><div class="tr-sub">{$t("Menus, pop-ups and windows become frosted glass over the chat")}</div></div>
          <span class="switch" class:on={!!$settings.glassMenus}></span>
        </button>
        {#if $settings.glassMenus}
          <div class="row">
            <span class="row-label">{$t("Transparency")}</span>
            <div class="range">
              <input type="range" aria-label={$t("Menu transparency")} min="5" max="65" step="5" value={Math.round((1 - ($settings.menuAlpha ?? MENU_ALPHA)) * 100)}
                oninput={(e) => settings.update((x) => ({ ...x, menuAlpha: 1 - +(e.target as HTMLInputElement).value / 100 }))} />
              <span class="range-val">{Math.round((1 - ($settings.menuAlpha ?? MENU_ALPHA)) * 100)}%</span>
            </div>
          </div>
        {/if}

        <div class="row">
          <span class="row-label">{$t("Density")}</span>
          <SegFit label={$t("Density")} value={$settings.density} onpick={(d) => setDensity(d)}
            options={(["comfortable", "compact"] as const).map((d) => ({ id: d, label: $t(d === "compact" ? "Compact" : "Comfortable") }))} />
        </div>

        <div class="row">
          <span class="row-label">{$t("Chat list")}</span>
          <SegFit label={$t("Chat list")} value={String($chatLines)} onpick={(v) => chatLines.set(v === "3" ? 3 : 2)}
            options={[{ id: "2", label: $t("Two lines") }, { id: "3", label: $t("Three lines") }]} />
        </div>

        <div class="row">
          <span class="row-label">{$t("Text size")}</span>
          <div class="range">
            <input
              type="range" min="0.85" max="1.4" step="0.05"
              value={$settings.fontScale}
              oninput={(e) => setFontScale(parseFloat((e.target as HTMLInputElement).value))}
            />
            <span class="range-val">{Math.round($settings.fontScale * 100)}%</span>
          </div>
        </div>
        <!-- Applied on release: zooming while the finger is on the slider
             would move the slider under it. -->
        <div class="row">
          <span class="row-label">{$t("Interface scale")}</span>
          <div class="range">
            <input
              type="range" min="0.8" max="1.3" step="0.05"
              value={$settings.uiScale ?? 1}
              oninput={(e) => (uiScalePreview = parseFloat((e.target as HTMLInputElement).value))}
              onchange={(e) => { uiScalePreview = null; setUiScale(parseFloat((e.target as HTMLInputElement).value)); }}
            />
            <span class="range-val">{Math.round((uiScalePreview ?? $settings.uiScale ?? 1) * 100)}%</span>
          </div>
        </div>
      </section>
      <section class="group">
        <div class="label">{$t("Avatar corners")}</div>
        {#each [["avatarRadius", "People", "ava-p"], ["avatarRadiusGroup", "Groups and servers", "ava-g"], ["avatarRadiusChannel", "Channels", "ava-c"]] as [k, l, cls] (k)}
          {@const v = (($settings as unknown as Record<string, number | undefined>)[k] ?? (k === "avatarRadius" ? undefined : $settings.avatarRadius)) ?? 50}
          <div class="ava-row">
            <span class="ava-demo {cls}" style:border-radius="{v}%">{l === "People" ? ($info?.username ?? "A").slice(0, 2).toUpperCase() : l === "Channels" ? "📢" : "👥"}</span>
            <div class="ava-ctl">
              <div class="ava-head"><b>{$t(l)}</b><span class="pill-tag">{v >= 50 ? $t("Circle") : v <= 0 ? $t("Square") : `${v}%`}</span></div>
              <div class="range"><input type="range" min="0" max="50" step="1" value={v}
                oninput={(e) => settings.update((x) => {
                  // Groups and channels used to follow "People" until moved
                  // themselves: each slider is on its own — the ones never
                  // touched keep what they show now.
                  const base = x.avatarRadius ?? 50;
                  return { ...x, avatarRadius: base, avatarRadiusGroup: x.avatarRadiusGroup ?? base, avatarRadiusChannel: x.avatarRadiusChannel ?? base, [k]: parseInt((e.target as HTMLInputElement).value) };
                })} /></div>
            </div>
          </div>
        {/each}
      </section>
      {#if IS_MOBILE}
      <section class="group">
        <div class="label">{$t("Glass panels")}</div>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, glass: !(x.glass ?? true) }))}>
          <div class="tr-text"><div class="tr-title">{$t("See-through floating panels")}</div><div class="tr-sub">{$t("The chat header, the message field and the tab bar float over the chat, like in the new Telegram")}</div></div>
          <span class="switch" class:on={$settings.glass ?? true}></span>
        </button>
        <div class="row">
          <span class="row-label">{$t("Panel shape")}</span>
          <SegFit label={$t("Panel shape")} value={$settings.panelShape ?? "round"} onpick={(v) => settings.update((x) => ({ ...x, panelShape: v }))}
            options={[{ id: "round" as const, label: $t("Rounded") }, { id: "square" as const, label: $t("Square") }]} />
        </div>
        {#if $settings.glass ?? true}
          {@const ga = $settings.glassAlpha ?? 55}
          <div class="ava-row">
            <div class="ava-ctl">
              <div class="ava-head"><b>{$t("Transparency")}</b><span class="pill-tag">{ga === 0 ? $t("Outline only") : `${100 - ga}%`}</span></div>
              <div class="range"><input type="range" aria-label={$t("Floating panel transparency")} min="0" max="100" step="5" value={100 - ga}
                oninput={(e) => settings.update((x) => ({ ...x, glassAlpha: 100 - parseInt((e.target as HTMLInputElement).value) }))} /></div>
            </div>
          </div>
        {/if}
      </section>
      {/if}
      {:else if appearanceTab === "chat-list"}
      <section class="group" id="ap-chat-list">
        <div class="label">{$t("Chat list")}</div>
        <div class="row">
          <span class="row-label">{$t("Title")}</span>
          <Select class="sel" value={$settings.listTitle ?? "app"} options={[{ value: "app", label: "Aquamarine" }, { value: "name", label: $t("My name") }, { value: "username", label: $t("My @username") }]}
            onchange={(v) => settings.update((x) => ({ ...x, listTitle: v as "app" | "name" | "username" }))} />
        </div>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, centerTitle: !x.centerTitle }))}>
          <div class="tr-text"><div class="tr-title">{$t("Title in the middle")}</div></div>
          <span class="switch" class:on={!!$settings.centerTitle}></span>
        </button>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, hideNetBadge: !x.hideNetBadge }))}>
          <div class="tr-text"><div class="tr-title">{$t("Hide the connection status")}</div>
            <div class="tr-sub">{$t("No ping next to the title; “Connecting…” still shows when there's no connection.")}</div></div>
          <span class="switch" class:on={!!$settings.hideNetBadge}></span>
        </button>
        <div class="row">
          <span class="row-label">{$t("Folder tabs")}</span>
          <Select class="sel" value={$settings.folderTabStyle ?? "chips"} options={[{ value: "chips", label: $t("Chips") }, { value: "pills", label: $t("Pills") }, { value: "text", label: $t("Text only") }]}
            onchange={(v) => settings.update((x) => ({ ...x, folderTabStyle: v as "chips" | "pills" | "text" }))} />
        </div>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, folderCounters: x.folderCounters === false }))}>
          <div class="tr-text"><div class="tr-title">{$t("Unread counters on folders")}</div></div>
          <span class="switch" class:on={$settings.folderCounters !== false}></span>
        </button>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, hideAllTab: !x.hideAllTab }))}>
          <div class="tr-text"><div class="tr-title">{$t("Hide “All chats”")}</div>
            <div class="tr-sub">{$t("When you have folders, the list opens on the first one.")}</div></div>
          <span class="switch" class:on={!!$settings.hideAllTab}></span>
        </button>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, hidePhone: !x.hidePhone }))}>
          <div class="tr-text"><div class="tr-title">{$t("Hide my phone number")}</div>
            <div class="tr-sub">{$t("In Settings, for screenshots. Who sees it is set in Privacy.")}</div></div>
          <span class="switch" class:on={!!$settings.hidePhone}></span>
        </button>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, snow: !x.snow }))}>
          <div class="tr-text"><div class="tr-title">{$t("Snow")} ❄</div></div>
          <span class="switch" class:on={!!$settings.snow}></span>
        </button>
      </section>
      {:else if appearanceTab === "wallpaper"}
      <div class="ap-div" id="ap-wallpaper"><span>{$t("Chat wallpaper")}</span></div>
      <section class="group">
        <div class="label">{$t("Message colours")}</div>
        <div class="bots-note">{$t("Your messages and theirs, in every chat. A chat's own theme (chat menu → Chat theme) wins over this.")}</div>
        <div class="row"><span class="row-label">{$t("My messages")}</span>
          <ColorInput value={$settings.bubbleOut || "#1E5A84"} size={30} oninput={(v) => settings.update((x) => ({ ...x, bubbleOut: v }))} />
          {#if $settings.bubbleOut}<button class="bot-link" onclick={() => settings.update((x) => ({ ...x, bubbleOut: undefined }))}>{$t("Reset")}</button>{/if}</div>
        <div class="row"><span class="row-label">{$t("Their messages")}</span>
          <ColorInput value={$settings.bubbleIn || "#141825"} size={30} oninput={(v) => settings.update((x) => ({ ...x, bubbleIn: v }))} />
          {#if $settings.bubbleIn}<button class="bot-link" onclick={() => settings.update((x) => ({ ...x, bubbleIn: undefined }))}>{$t("Reset")}</button>{/if}</div>
      </section>
      <section class="group">
        <div class="label">{$t("Chat wallpaper")}</div>
        <div class="walls">
          {#each WALLPAPERS as w}
            <button
              class="wall"
              class:active={$settings.wallpaper === w.id}
              onclick={() => setWallpaper(w.id)}
              title={w.name}
            >
              <span class="wall-swatch" style={w.css ? `background: ${w.css};` : "background: var(--bg-input); border-style: dashed;"}>
                {#if w.id === "none"}<span class="wall-mark">✕</span>{/if}
              </span>
              <span class="wall-name">{$t(w.name)}</span>
            </button>
          {/each}
        </div>
      </section>
      <section class="group">
        <div class="label">{$t("Your wallpapers")}</div>
        <div class="walls">
          <button class="wall" onclick={pickCustomWallpaper} title={$t("Add pictures — several at once")}>
            <span class="wall-swatch custom"><span class="wall-mark">+</span></span>
            <span class="wall-name">{$t("Add…")}</span>
          </button>
          {#each myWalls as w (w)}
            <div class="wall own" class:active={$settings.wallpaper === "custom" && $settings.wallpaperPath === w}>
              <button class="wall-pick" onclick={() => useWall(w)} title={$t("Use this wallpaper")}>
                <img class="wall-swatch img" src={assetUrl(w)} alt="" loading="lazy" />
              </button>
              <button class="wall-del" onclick={() => removeWall(w)} title={$t("Delete")} aria-label={$t("Delete")}>×</button>
            </div>
          {/each}
        </div>
        {#if $settings.wallpaper === "custom"}
          <div class="row">
            <span class="row-label">{$t("Darken")}</span>
            <div class="range">
              <input type="range" min="0" max="0.8" step="0.05" value={$settings.wallpaperDim ?? 0.3} oninput={(e) => settings.update((s) => ({ ...s, wallpaperDim: +(e.target as HTMLInputElement).value }))} />
              <span class="range-val">{Math.round(($settings.wallpaperDim ?? 0.3) * 100)}%</span>
            </div>
          </div>
        {/if}
        <div class="foot-note">{$t("Pictures are kept in the app's data folder; switch between them any time.")}</div>
      </section>
      {:else if appearanceTab === "colours"}
      <section class="group" id="ap-colours">
        <div class="label">{$t("Bubbles & media size")}</div>
        <div class="row">
          <span class="row-label">{$t("Stickers")}</span>
          <div class="range">
            <input type="range" min="80" max="256" step="8" value={$settings.stickerSize} oninput={(e) => setNum("stickerSize", +(e.target as HTMLInputElement).value)} />
            <span class="range-val">{$settings.stickerSize}px</span>
          </div>
        </div>
        <div class="row">
          <span class="row-label">{$t("Photos & GIFs")}</span>
          <div class="range">
            <input type="range" min="220" max="560" step="10" value={$settings.mediaMaxWidth} oninput={(e) => setNum("mediaMaxWidth", +(e.target as HTMLInputElement).value)} />
            <span class="range-val">{$settings.mediaMaxWidth}px</span>
          </div>
        </div>
        <div class="row">
          <span class="row-label">{$t("Bubble corners")}</span>
          <div class="range">
            <input type="range" min="2" max="24" step="1" value={$settings.bubbleRadius} oninput={(e) => setNum("bubbleRadius", +(e.target as HTMLInputElement).value)} />
            <span class="range-val">{$settings.bubbleRadius}px</span>
          </div>
        </div>
      </section>
      <div class="ap-div" id="ap-accent"><span>{$t("Colours & icon")}</span></div>
      <section class="group">
        <div class="label">{$t("Accent colour")}</div>
        <div class="palettes">
          {#each PALETTES as p}
            <button
              class="palette"
              class:active={$settings.palette === p.id}
              onclick={() => setPalette(p.id)}
              title={p.name}
              style={`--pa:${p.accent}; --pb:${p.accent2};`}
            >
              <span class="swatch"></span>
              <span class="pal-name">{p.name}</span>
              {#if $settings.palette === p.id}
                <span class="chk">{@html icons.check}</span>
              {/if}
            </button>
          {/each}
        </div>
      </section>
      <section class="group">
        <div class="label">{$t("App icon")}</div>
        <div class="icons-row">
          <button class="app-ic" class:active={iconMode === "default"} disabled={iconBusy} onclick={() => applySelectedIcon({ mode: "default" })} title="Aquamarine">
            <img src={DEFAULT_ICON} alt="" /><span>Aquamarine</span>
          </button>
          {#each waveIcons as preset, i}
            <button class="app-ic" class:active={iconMode === preset} disabled={iconBusy} onclick={() => applySelectedIcon({ mode: "preset", preset })}>
              <img src={"/" + preset + ".webp"} alt="" /><span>{["Pearl","Tide","Crystal","Bubbles"][i]}</span>
            </button>
          {/each}
          <button class="app-ic" class:active={iconMode === "custom"} disabled={iconBusy} onclick={pickCustomIcon} title={$t("Your own picture")}>
            {#if $settings.appIcon?.custom}<img src={$settings.appIcon.custom} alt="" />{:else}<span class="plus">＋</span>{/if}<span>{$t("Custom…")}</span>
          </button>
        </div>
        <div class="foot-note">{$t("Built-in icons can change the launcher. On Android, a custom picture is a separate home-screen shortcut.")}</div>
      </section>
      <div class="ap-div" id="ap-dock"><span>{$t("Attachment bar colours")}</span></div>
      <section class="group">
        <div class="label">{$t("Attachment bar colours")}</div>
        <div class="te-colors">
          {#each ATTACH_ITEMS as { id, label } (id)}
            {@const key = attachColorKey(id)}
            <div class="te-color">
              <ColorInput value={colorValue(key, "#00E5C7", "#008575")} oninput={(v) => setColor(key, v)} size={28} title={$t(label)} />
              <span class="te-name">{$t(label)}</span>
              {#if $settings.customColors?.[key]}
                <button class="mini-btn" onclick={() => resetColor(key)} aria-label={`${$t("Reset")} · ${$t(label)}`}>{$t("Reset")}</button>
              {/if}
            </div>
          {/each}
        </div>
      </section>
      {:else if appearanceTab === "theme"}
      <section class="group" id="ap-theme">
        <div class="label">{$t("Theme editor")}</div>
        <div class="te-intro">{$t("Override any colour. Changes apply live and are saved to this device.")}</div>


        {#each COLOR_GROUPS as grp}
          <div class="te-group-title">{$t(grp)}</div>
          <div class="te-colors">
            {#each EDITABLE_COLORS.filter((c) => c.group === grp) as c (c.key)}
              <label class="te-color" title={$t(c.desc)}>
                <ColorInput value={colorValue(c.key, c.dark, c.light)} oninput={(v) => setColor(c.key, v)} size={28} title={$t(c.label)} />
                <span class="te-name">{$t(c.label)}</span>
                <span class="te-help" title={$t(c.desc)}>*<span class="te-tip">{$t(c.desc)}</span></span>
              </label>
            {/each}
          </div>
        {/each}

        <div class="te-group-title">{$t("Interface font")}</div>
        <div class="te-font">
          <div class="te-font-cur">{$settings.customFontName ?? "Default (Onest)"}</div>
          <div class="te-font-btns">
            <button class="te-btn" onclick={pickCustomFont}>{$t("Load font file…")}</button>
            {#if $settings.customFontName}
              <button class="te-btn ghost" onclick={clearCustomFont}>{$t("Reset")}</button>
            {/if}
          </div>
          <div class="te-hint">{$t(".ttf · .otf · .woff · .woff2 — pick any font from your system folders.")}</div>
        </div>

        <div class="te-group-title">{$t("Transparency")}</div>
        {#each ([["bubbles", "Message bubbles"], ["panels", "Chat list & rail"], ["inputs", "Fields & cards"], ["buttons", "Button fills"]] as const) as [k, lbl] (k)}
          {@const opacity = k==="buttons" ? ($settings.alphas?.buttons ?? $settings.alphas?.inputs ?? 1) : ($settings.alphas?.[k] ?? 1)}
          <div class="row">
            <span class="row-label">{$t(lbl)}</span>
            <div class="range">
              <!-- Shown as transparency (0 % = solid, 100 % = see-through); stored as opacity. -->
              <input type="range" min="0" max="100" step="2" aria-label={$t(lbl)} value={Math.round((1-opacity)*100)} oninput={(e) => setAlpha(k, 1 - +(e.target as HTMLInputElement).value / 100)} />
              <span class="range-val">{Math.round((1-opacity)*100)}%</span>
            </div>
          </div>
        {/each}

        <button class="reset" style="margin-top:16px" onclick={clearColors}>{$t("Clear custom colours")}</button>
        <button class="reset" style="margin-top:8px" onclick={resetTheme}>{$t("Reset theme to defaults")}</button>
      </section>
      <section class="group">
        <div class="label">{$t("Share")}</div>
        <div class="foot-note" style="margin:0 0 10px">{$t("One .aquatheme file with everything: theme and colours with transparency, wallpaper, font, chat sizes, autoplay and your message sound. Others open it or tap “Apply theme” on it in a chat.")}</div>
        <div class="share-row">
          <input class="txt" bind:value={themeName} placeholder={$t("Theme name")} />
          <button class="mini-btn primary" onclick={saveTheme}>{$t("Save to file…")}</button>
          <button class="mini-btn" onclick={sendTheme}>{$t("Send to current chat")}</button>
        </div>
        <button class="mini-btn" style="margin-top:10px" onclick={openTheme}>{$t("Open a theme file…")}</button>
      </section>
      {:else}
      <section class="group">
        <div class="label">{$t("Share themes")}</div>
        <div class="share-row">
          <input class="txt" bind:value={themeName} placeholder={$t("Theme name")} />
          <button class="mini-btn primary" disabled={aceBusy || !!aceDraft} onclick={saveAce}>{$t("Export theme profile")}</button>
          <button class="mini-btn" disabled={aceBusy} onclick={openAce}>{$t("Open theme profile")}</button>
        </div>
        {#if aceDraft}
          <div class="foot-note">{aceDraft.name}</div>
          <div class="share-row">
            <button class="mini-btn primary" disabled={aceBusy} onclick={applyAce}>{$t("Apply theme")}</button>
            <button class="mini-btn" disabled={aceBusy} onclick={cancelAce}>{$t("Cancel")}</button>
          </div>
        {/if}
      </section>
      {/if}
      </div>
      <aside class="ap-preview" aria-label={$t("Preview")}>
        <div class="pv-card" bind:this={previewScreen} class:full={pvFull} role={pvFull ? "region" : undefined} aria-label={$t("Preview")}>
          <div class="pv-head">
            {#if pvFull}<button class="pv-x" data-x data-keep-x onclick={() => (pvFull = false)} aria-label={$t("Close")}><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M15 18l-6-6 6-6"/></svg></button>{/if}
            <span class="pv-ava">A</span>
            <div class="pv-meta"><b>{$t("Alice")}</b><span>{$t("online")}</span></div>
            {#if !pvFull}
              <button class="pv-full" onclick={() => (pvFull = true)} aria-label={$t("Full screen")} title={$t("Full screen")}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/></svg>
              </button>
            {/if}
          </div>
          <div class="pv-stage">
            <div class="pv-wall"></div>
            <div class="pv-msgs">
              <!-- Everything a chat can hold (seen whole in full screen; the small card shows the end). -->
              <span class="pv-date">{$t("Yesterday")}</span>
              <div class="pv-media in"><div class="pv-photo"></div>{@render previewTime("21:03", false, true)}</div>
              <div class="pv-b in">{$t("Look what I found 📸")}{@render previewTime("21:03")}</div>
              <div class="pv-media out"><div class="pv-photo pv-video"><span class="pv-play"><svg viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg></span><span class="pv-dur">0:42</span></div>{@render previewTime("21:05", true, true)}</div>
              <div class="pv-media in"><div class="pv-photo pv-gif"><span class="pv-dur">GIF</span></div></div>
              <div class="pv-emoji">😂🔥</div>
              <div class="pv-b out pv-voice"><span class="pv-vplay"><svg viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg></span><span class="pv-wave">{#each [4,8,12,7,14,10,5,11,15,9,6,12,8,4,10,13,7,5] as h, i (i)}<i style:height="{h}px"></i>{/each}</span>{@render previewTime("0:12 · 21:06", true)}</div>
              <div class="pv-b in">{$t("Haha, send it to the group")}{@render previewTime("21:07")}<span class="pv-reacts"><span class="pv-react">❤️ 2</span><span class="pv-react mine">👍 1</span></span></div>
              <div class="pv-b out pv-file"><span class="pv-fic"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6"/></svg></span><span class="pv-fn"><b>trip-plan.pdf</b><small>1.2 MB</small></span>{@render previewTime("21:08", true)}</div>
              <span class="pv-date compact-sample">{$t("Today")}</span>
              <div class="pv-b in first compact-sample">{$t("Hi! How does the new theme look?")}{@render previewTime("12:40")}</div>
              <div class="pv-b in">{$t("The wallpaper shows through here 🌊")}{@render previewTime("12:40")}</div>
              <div class="pv-b out first compact-sample"><span class="pv-reply"><b>{$t("Alice")}</b>{$t("How does the new theme look?")}</span>{$t("Looks great — every change shows up right here.")}{@render previewTime("12:41", true)}</div>
              <div class="pv-b out">{$t("Bold")} <b>{$t("text")}</b>, <a href="#top" onclick={(e) => e.preventDefault()}>{$t("a link")}</a> {$t("and")} <code>code</code>{@render previewTime("12:41", true)}</div>
              <div class="pv-sticker">🐬</div>
            </div>
          </div>
          <div class="pv-foot">
            <span class="pv-field">{$t("Write a message…")}</span>

          </div>
        </div>
        <div class="pv-note">{$t("Live preview — every change applies at once")}</div>
      </aside>
      </div>
      {/if}

      {#if section === "behaviour"}
      <section class="group" id="drawer-settings">
        <div class="label">{$t("Customize sidebar")}</div>
        {#each DRAWER_ITEMS as [id, label] (id)}
          <button type="button" class="toggle-row" role="switch" aria-checked={!$drawerHidden.includes(id)} onclick={() => toggleDrawerItem(id)}>
            <span class="tr-title">{$t(label)}</span><span class="switch" class:on={!$drawerHidden.includes(id)}></span>
          </button>
        {/each}
        <button class="mini-btn" onclick={() => drawerHidden.set([])}>{$t("Reset")}</button>
      </section>
      <section class="group">
        <div class="label">{$t("Stories")}</div>
        <button class="toggle-row" onclick={() => void setStoriesOff(!$storiesOff)}>
          <div class="tr-text"><div class="tr-title">{$t("Stories")}</div>
            <div class="tr-sub">{$t("Off: nobody's stories are shown, and yours disappear for everyone.")}</div></div>
          <span class="switch" class:on={!$storiesOff}></span>
        </button>
        {#if !$storiesOff}
          <div class="row">
            <span class="row-label">{$t("Next person")}</span>
            <Select class="sel" value={$storyNav || "cube"} options={[{ value: "cube", label: $t("Sideways") }, { value: "vertical", label: $t("Down (feed)") }]}
              onchange={(v) => storyNav.set(v === "vertical" ? "vertical" : "cube")} />
          </div>
          <button class="toggle-row" onclick={() => storyArchiveOpen.set(true)}>
            <div class="tr-text"><div class="tr-title">{$t("Story archive")}{#if $storyArchive.length + $myStories.length} · {$storyArchive.length + $myStories.length}{/if}</div>
              <div class="tr-sub">{$t("All your stories, the live ones too — only you see them. Pinned to profile: {n}.", { n: $pinnedStories.length })}</div></div>
            <span class="chev">›</span>
          </button>
        {/if}
      </section>
      <section class="group">
        <div class="label">{$t("Sensitive content")}</div>
        <div class="row">
          <span class="row-label">{$t("Blur explicit photos and stickers")}</span>
          <Select class="sel" value={$sensitiveBlur} options={[{ value: "strangers", label: $t("From people not in my contacts") }, { value: "all", label: $t("From everyone") }, { value: "off", label: $t("Don't blur") }]}
            onchange={(v) => sensitiveBlur.set(v as BlurMode)} />
        </div>
        <div class="foot-note">{$t("Pictures are checked on this device — nothing is sent anywhere. A blurred one opens with a tap.")}</div>
        <button class="toggle-row" onclick={() => showAdult.update((v) => !v)}>
          <div class="tr-text"><div class="tr-title">{$t("Show 18+ content")}</div>
            <div class="tr-sub">{$t("Off: 18+ sticker packs (marked by your server) are hidden, and their stickers in chats are blurred until tapped.")}</div></div>
          <span class="switch" class:on={$showAdult}></span>
        </button>
        <button class="toggle-row" onclick={() => showTeen.update((v) => !v)}>
          <div class="tr-text"><div class="tr-title">{$t("Show 16+ content")}</div>
            <div class="tr-sub">{$t("Off: 16+ sticker packs (half-naked: underwear, swimsuits) are hidden, and their stickers in chats are blurred until tapped.")}</div></div>
          <span class="switch" class:on={$showTeen}></span>
        </button>
      </section>
      <section class="group">
        <div class="label">{$t("Messages")}</div>
        <div class="row">
          <span class="row-label">{$t("Message menu")}</span>
          <Select class="sel" value={$settings.msgMenu ?? "auto"} options={[{ value: "auto", label: $t("Auto (cards on a phone, compact on a PC)") }, { value: "cards", label: $t("Cards") }, { value: "compact", label: $t("Compact") }]}
            onchange={(v) => settings.update((x) => ({ ...x, msgMenu: v as "auto" | "cards" | "compact" }))} />
        </div>
        <div class="row">
          <span class="row-label">{$t("Double tap — incoming")}</span>
          <Select class="sel" value={$settings.dblTapIn ?? "auto"} options={[{ value: "auto", label: $t("Default") }, { value: "react", label: $t("Reaction") }, { value: "reply", label: $t("Reply") }, { value: "copy", label: $t("Copy") }, { value: "forward", label: $t("Forward") }, { value: "save", label: $t("Save to Saved Messages") }, { value: "edit", label: $t("Edit") }, { value: "delete", label: $t("Delete") }, { value: "none", label: $t("Nothing") }]}
            onchange={(v) => settings.update((x) => ({ ...x, dblTapIn: v as DblTap }))} />
        </div>
        <div class="row">
          <span class="row-label">{$t("Double tap — mine")}</span>
          <Select class="sel" value={$settings.dblTapOut ?? "auto"} options={[{ value: "auto", label: $t("Default") }, { value: "react", label: $t("Reaction") }, { value: "reply", label: $t("Reply") }, { value: "copy", label: $t("Copy") }, { value: "forward", label: $t("Forward") }, { value: "save", label: $t("Save to Saved Messages") }, { value: "edit", label: $t("Edit") }, { value: "delete", label: $t("Delete") }, { value: "none", label: $t("Nothing") }]}
            onchange={(v) => settings.update((x) => ({ ...x, dblTapOut: v as DblTap }))} />
        </div>
        <div class="foot-note" style="margin:0 0 8px">{$t("“Default”: with a mouse — reply, with a finger — ❤.")}</div>
        {#if IS_MOBILE}
          <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, hideKbOnScroll: !x.hideKbOnScroll }))}>
            <div class="tr-text"><div class="tr-title">{$t("Hide the keyboard when scrolling")}</div></div>
            <span class="switch" class:on={!!$settings.hideKbOnScroll}></span>
          </button>
        {/if}
      </section>
      {#if IS_MOBILE}
      <section class="group">
        <div class="label">{$t("Attachment layout")}</div>
          <button class="toggle-row" role="switch" aria-checked={$attachFullscreen} onclick={() => attachFullscreen.update((v) => !v)}>
            <div class="tr-text"><div class="tr-title">{$t("Open attachments full screen")}</div></div>
            <span class="switch" class:on={$attachFullscreen}></span>
          </button>
          <button class="toggle-row" role="switch" aria-checked={$attachDock} onclick={() => attachDock.update((v) => !v)}>
            <div class="tr-text"><div class="tr-title">{$t("Floating action bar")}</div><div class="tr-sub">{$t("Show the attachment shortcuts in a rounded bar")}</div></div>
            <span class="switch" class:on={$attachDock}></span>
          </button>
      </section>
      {/if}
      <section class="group">
        <div class="label">{$t("Attach menu")}</div>
        <div class="foot-note am-hint">{$t(IS_MOBILE
          ? "Arrange the attachment carousel. The shortcuts marked First appear before the other visible items."
          : "What the 📎 button shows right away and in what order. The rest waits under “More”; hidden ones aren't shown at all.")}</div>
        {#each [...$attachFront.map((id) => ATTACH_ITEMS.find((x) => x.id === id)).filter((x) => !!x), ...ATTACH_ITEMS.filter((x) => !$attachFront.includes(x.id))] as it, i (it.id)}
          {@const front = $attachFront.includes(it.id)}
          {@const hid = $attachHidden.includes(it.id)}
          <div class="toggle-row am-row" class:off={hid}>
            <div class="tr-text"><div class="tr-title">{$t(it.label)}</div>
              <div class="tr-sub">{hid ? $t("Hidden") : front ? $t(IS_MOBILE ? "First" : "Right away") : $t(IS_MOBILE ? "In carousel" : "Under “More”")}</div></div>
            {#if front}
              <button class="am-btn" disabled={i === 0} onclick={() => moveAttach(it.id, -1)} aria-label={$t("Move up")}>↑</button>
              <button class="am-btn" disabled={i === $attachFront.length - 1} onclick={() => moveAttach(it.id, 1)} aria-label={$t("Move down")}>↓</button>
            {/if}
            <button class="am-btn" onclick={() => toggleAttachHidden(it.id)} title={$t(hid ? "Show" : "Hide")} aria-pressed={!hid} aria-label={`${$t(hid ? "Show" : "Hide")} · ${$t(it.label)}`}>
              {#if hid}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M3 3l18 18M10.6 10.6a2 2 0 0 0 2.8 2.8M9.9 5.1A9.8 9.8 0 0 1 12 5c5 0 9 4.5 10 7-.4 1-1.2 2.3-2.4 3.5M6.2 6.2C4.3 7.5 2.9 9.4 2 12c1 2.5 5 7 10 7 1.7 0 3.3-.5 4.6-1.3"/></svg>
              {:else}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M2 12c1-2.5 5-7 10-7s9 4.5 10 7c-1 2.5-5 7-10 7S3 14.5 2 12Z"/><circle cx="12" cy="12" r="3"/></svg>{/if}
            </button>
            <button class="switch-btn" onclick={() => toggleAttachFront(it.id)} disabled={hid} aria-pressed={front} aria-label={`${$t(IS_MOBILE ? "First" : "Right away")} · ${$t(it.label)}`}><span class="switch" class:on={front}></span></button>
          </div>
        {/each}
      </section>
      <section class="group">
        <div class="label">{$t("Bots in the attach menu")}</div>
        {#each $attachBots as b (b.bot)}
          <div class="toggle-row am-row">
            <div class="tr-text"><div class="tr-title">{b.title}</div><div class="tr-sub">@{b.bot}</div></div>
            <button class="mini-btn" onclick={() => toggleAttachBot(b)}>{$t("Remove")}</button>
          </div>
        {:else}
          <div class="foot-note" style="margin:0 0 8px">{$t("Open a bot with a mini app → ⋯ → “Add to attach menu”.")}</div>
        {/each}
        <button class="mini-btn" onclick={resetAttachMenu}>{$t("Reset")}</button>
      </section>
      <section class="group">
        <div class="label">{$t("Media")}</div>
        <div class="row">
          <span class="row-label">{$t("Save-to-favourites reaction")}</span>
          <SegFit label={$t("Save-to-favourites reaction")} value={$settings.favReaction ?? "⭐"} onpick={(e) => settings.update((x) => ({ ...x, favReaction: e }))}
            options={["⭐", "🔖", "📌", "💾", ""].map((e) => ({ id: e, label: e || $t("Off"), img: null }))} />
        </div>
        <div class="foot-note" style="margin:0 0 8px">{$t("React with it and the message is copied to Saved Messages. Only you see this reaction.")}</div>
        <button class="toggle-row" onclick={() => setFlag("autoplayGifs")}>
          <div class="tr-text"><div class="tr-title">{$t("Autoplay GIFs")}</div><div class="tr-sub">{$t("Off: GIFs wait for a click")}</div></div>
          <span class="switch" class:on={$settings.autoplayGifs}></span>
        </button>
        <button class="toggle-row" onclick={() => setFlag("autoplayStickers")}>
          <div class="tr-text"><div class="tr-title">{$t("Animated stickers & emoji")}</div><div class="tr-sub">{$t("Off: they play when you hover them")}</div></div>
          <span class="switch" class:on={$settings.autoplayStickers}></span>
        </button>
        <button class="toggle-row" onclick={() => setFlag("autoplayVideos")}>
          <div class="tr-text"><div class="tr-title">{$t("Autoplay videos")}</div><div class="tr-sub">{$t("Round videos and videos behind links start muted by themselves")}</div></div>
          <span class="switch" class:on={$settings.autoplayVideos}></span>
        </button>
      </section>
      <section class="group">
        <div class="label">{$t("Behaviour")}</div>
        <button class="toggle-row" onclick={() => toggle("enterToSend")}>
          <div class="tr-text">
            <div class="tr-title">{$t("Enter to send")}</div>
            <div class="tr-sub">{IS_DESKTOP ? $t("Off: Enter makes a newline, Ctrl/⌘+Enter sends") : $t("Off: Enter makes a newline, the send button sends")}</div>
          </div>
          <span class="switch" class:on={$settings.enterToSend}></span>
        </button>
        <button class="toggle-row" onclick={() => toggle("autoDownloadMedia")}>
          <div class="tr-text">
            <div class="tr-title">{$t("Auto-download media")}</div>
            <div class="tr-sub">{$t("Fetch images / voice / video automatically on receive")}</div>
          </div>
          <span class="switch" class:on={$settings.autoDownloadMedia}></span>
        </button>
        <button class="toggle-row" onclick={() => toggle("linkPreviews")}>
          <div class="tr-text">
            <div class="tr-title">{$t("Link previews")}</div>
            <div class="tr-sub">{$t("Show a card for links; videos behind links load and play in the chat. The site sees your IP (or your proxy's).")}</div>
          </div>
          <span class="switch" class:on={$settings.linkPreviews}></span>
        </button>
        {#if IS_DESKTOP}
          <button class="toggle-row" onclick={() => inAppBrowser.update((v) => !v)}>
            <div class="tr-text">
              <div class="tr-title">{$t("Built-in browser")}</div>
              <div class="tr-sub">{$t("Links open in a window of the app, not in your browser. The page gets no access to the app.")}</div>
            </div>
            <span class="switch" class:on={$inAppBrowser}></span>
          </button>
        {/if}
        <button class="toggle-row" onclick={() => { toggle("showSeconds"); forgetHistory(); void loadActiveMessages(); void api.listChats().then((c) => chats.set(c)).catch(() => {}); }}>
          <div class="tr-text">
            <div class="tr-title">{$t("Seconds in message times")}</div>
            <div class="tr-sub">{$t("12:30:45 instead of 12:30 (for messages from this version on).")}</div>
          </div>
          <span class="switch" class:on={!!$settings.showSeconds}></span>
        </button>
      </section>
      {/if}

      {#if section === "notifications"}
      {#if hasWidget}
      <section class="group">
        <div class="label">{$t("Home-screen widget")}</div>
        <div class="foot-note" style="margin:0 0 8px">{$t("Hold an empty spot on the home screen → Widgets → Aquamarine. It shows the chats with unread messages; with an app passcode — only how many.")}</div>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, widgetText: x.widgetText === false }))}>
          <div class="tr-text"><div class="tr-title">{$t("Message text in the widget")}</div><div class="tr-sub">{$t("Off: only names and counts — anyone who sees your screen won't read your messages")}</div></div>
          <span class="switch" class:on={$settings.widgetText !== false}></span>
        </button>
      </section>
      {/if}
      {#if IS_MOBILE}
      <section class="group">
        <div class="label">{$t("In the background")}</div>
        {#if push.fcm_ready}
          <div class="foot-note">{$t("Push notifications are active. Aquamarine wakes when messages arrive.")}</div>
        {:else}
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, bgConnection: x.bgConnection === false }))}>
          <div class="tr-text"><div class="tr-title">{$t("Stay connected")}</div><div class="tr-sub">{$t("New messages and their notifications arrive while the app is closed. Android shows a quiet notification “Connected” for it.")}</div></div>
          <span class="switch" class:on={$settings.bgConnection !== false}></span>
        </button>
        <button class="mini-btn" onclick={() => void invoke<boolean>("battery_exempt").then((ok) => { if (ok) showToast(tr("Battery optimisation is already off for Aquamarine")); }).catch((e) => showToast(String(e)))}>{$t("Don't let the battery saver stop it")}</button>
        <div class="foot-note">{$t("Some phones (Xiaomi, Huawei, Samsung…) still close apps in the background: allow Aquamarine to run in the background / autostart in the phone's battery settings.")}</div>
        {#if IS_ANDROID}
        <button class="toggle-row" onclick={togglePush}>
          <div class="tr-text"><div class="tr-title">{$t("Wake through UnifiedPush")}</div><div class="tr-sub">{$t("Without Google: a UnifiedPush app (for example ntfy) tells the phone that something arrived — the server sends only “wake up”, nothing of the message. The notification says only “New message”.")}</div></div>
          <span class="switch" class:on={!!push.on}></span>
        </button>
        {#if push.on}
        <div class="foot-note">{push.endpoint ? $t("Through {d}", { d: push.distributor || "" }) : $t("Waiting for the UnifiedPush app…")}</div>
        {/if}
        {/if}
        {/if}
      </section>
      {/if}
      <section class="group">
        <div class="label">{$t("Notifications")}</div>
        <button class="toggle-row" onclick={() => toggle("notifySound")}>
          <div class="tr-text">
            <div class="tr-title">{$t("Sound")}</div>
            <div class="tr-sub">{$t("Play a chime on incoming messages")}</div>
          </div>
          <span class="switch" class:on={$settings.notifySound}></span>
        </button>
        <button class="toggle-row" onclick={enableDesktopNotifications}>
          <div class="tr-text">
            <div class="tr-title">{$t("Desktop notifications")}</div>
            <div class="tr-sub">{$t("Show an OS notification when a message arrives")}</div>
          </div>
          <span class="switch" class:on={$settings.notifyDesktop}></span>
        </button>
        {#if $settings.notifyDesktop}
          <div class="row">
            <span class="row-label">{$t("Notification shows")}</span>
            <Select class="sel" value={notificationPreview($settings)} options={[{ value: "full", label: $t("Sender and text") }, { value: "sender", label: $t("Only the sender") }, { value: "none", label: $t("Only \"New message\"") }]}
              onchange={(v) => settings.update((s) => ({ ...s, notifyPreview: v as "full" | "sender" | "none" }))} />
          </div>
          <button class="mini-btn" onclick={testNotification}>{$t("Send a test notification")}</button>
          <div class="foot-note">{$t("Notifications come for chats you aren't looking at. If the test doesn't show up, notifications for Aquamarine are off in the system (on Linux — in your shell's notification settings).")}</div>
        {/if}
      </section>
      <section class="group">
        <div class="label">{$t("Sounds")}</div>
        <div class="row">
          <span class="row-label">{$t("Volume")}</span>
          <div class="range">
            <input type="range" min="0" max="1" step="0.05" value={$settings.soundVolume} oninput={(e) => setNum("soundVolume", +(e.target as HTMLInputElement).value)} onchange={() => playSound($settings.messageSound)} />
            <span class="range-val">{Math.round(($settings.soundVolume ?? 0.7) * 100)}%</span>
          </div>
        </div>
        <div class="snd-list" role="radiogroup" aria-label={$t("Message sound")}>
          {#each allSounds as snd (snd.id)}
            <div class="snd" class:on={$settings.messageSound === snd.id}>
              <button class="snd-pick" role="radio" aria-checked={$settings.messageSound === snd.id} onclick={() => { settings.update((s) => ({ ...s, messageSound: snd.id })); void playSound(snd.id); }}>
                <span class="lang-radio" class:on={$settings.messageSound === snd.id}></span>
                <span class="snd-name">{snd.name}</span>
                {#if snd.custom}<span class="snd-tag">{$t("yours")}</span>{/if}
              </button>
              <button class="icon-btn" onclick={() => playSound(snd.id)} title={$t("Listen")} aria-label={$t("Listen")}>▶</button>
              {#if snd.custom}<button class="icon-btn" onclick={() => removeSound(snd.id)} title={$t("Delete")} aria-label={$t("Delete")}>✕</button>{/if}
            </div>
          {/each}
        </div>
        <button class="mini-btn" style="margin-top:10px" onclick={addSounds}>{$t("Add sound files…")}</button>
        <div class="foot-note">{$t("Your sounds live in the app's Sounds folder: mp3, ogg, opus, wav, m4a, flac — up to 3 MB each.")}</div>
      </section>
      <section class="group">
        <div class="label">{$t("Calendar reminders")}</div>
        <div class="row">
          <span class="row-label">{$t("Reminder sound")}</span>
          <Select class="sel" value={$settings.reminderSound ?? "alarm"} options={allSounds.map((snd) => ({ value: snd.id, label: $t(snd.name) }))}
            onchange={(v) => { settings.update((x) => ({ ...x, reminderSound: v })); void playSound(v); }} />
          <button class="icon-btn" onclick={() => playSound($settings.reminderSound ?? "alarm")} aria-label={$t("Listen")}>▶</button>
        </div>
        <div class="foot-note">{$t("Events in chats remind you with a pop-up and this sound — 1 day, 1 hour or 5 minutes before, as you choose on each event.")}</div>
      </section>
      <section class="group">
        <div class="label">{$t("Per-person sounds")}</div>
        {#each Object.entries($settings.chatSounds ?? {}) as [cid, sid] (cid)}
          <div class="row">
            <span class="row-label ell">{$chats.find((c) => c.id === cid)?.name ?? cid}</span>
            <Select class="sel" value={sid} options={[{ value: "", label: $t("Default") }, ...allSounds.map((snd) => ({ value: snd.id, label: $t(snd.name) }))]}
              onchange={(v) => setChatSound(cid, v)} />
            <button class="icon-btn" onclick={() => playSound(sid)} aria-label={$t("Listen")}>▶</button>
          </div>
        {/each}
        <div class="row">
          <Select class="sel" bind:value={perChatPick}
            options={[{ value: "", label: $t("Choose a chat…") }, ...$chats.filter((c) => !($settings.chatSounds ?? {})[c.id]).map((c) => ({ value: c.id, label: c.name }))]} />
          <button class="mini-btn primary" disabled={!perChatPick} onclick={() => { setChatSound(perChatPick, $settings.messageSound === "ding" ? "chime" : "ding"); perChatPick = ""; }}>{$t("Add")}</button>
        </div>
        <div class="foot-note">{$t("Give someone their own sound — you'll know who wrote without looking.")}</div>
      </section>
      {/if}

      {#if section === "voice"}
        <VoiceVideoSettings />
      {/if}

      {#if section === "account"}
      <section class="group">
        <div class="label">{$t("Accounts")}</div>
        {#each $accounts as a (a.slot)}
          <button class="row acc-row" disabled={accSwitching || a.active} onclick={() => void accPick(a.slot)}>
            <span class="acc-ava">{(a.username || "?").charAt(0).toUpperCase()}</span>
            <span class="row-label">{a.username ? "@" + a.username : $t("Not signed in")}<small class="st-sub">{hostOf(a.server_url ?? "") || $t("Sign-in not finished")}</small></span>
            {#if a.active}<span class="acc-cur">{$t("current")}</span>{:else}<span class="acc-go">{$t("Switch")}</span>{/if}
          </button>
        {/each}
        <button class="row acc-row" disabled={accSwitching || $accountsFull} onclick={() => void accPick("new")}>
          <span class="acc-ava plus">+</span>
          <span class="row-label">{$t(accSwitching ? "Opening the account…" : "Add account")}</span>
        </button>
        <div class="foot-note">{$t("Also from the menu of your card at the bottom left (your avatar and name).")}</div>
      </section>
      <section class="group">
        <div class="label">{$t("Session")}</div>
        <div class="info-row ue">
          <span class="k">{$t("Username")}</span>
          <div class="v"><UsernameEdit /></div>
        </div>
        <div class="info-row">
          <span class="k">{$t("Server")}</span>
          <span class="v mono">{$info?.server_url ?? "not connected"}</span>
        </div>
        <div class="info-row">
          <span class="k">{$t("Fingerprint")}</span>
          <span class="v mono">{$info?.session_fingerprint ?? "—"}</span>
        </div>
        <div class="info-row">
          <span class="k">{$t("Vault")}</span>
          <span class="v mono dir">{$info?.data_dir ?? "—"}</span>
        </div>
      </section>
      {#if $settings.advancedSettings}
      <section class="group">
        <div class="label">{$t("Pass for a private server")}</div>
        <div class="bots-note">{$t("A private server of your network may let in people from this server. Make a pass and paste it there when you create the account — it proves you're @{name} from here. It works once, for 10 minutes.", { name: $info?.username ?? "" })}</div>
        {#if passCode}
          <div class="bk-phrase">
            <code class="pass-code">{passCode}</code>
            <button class="bot-link" onclick={() => navigator.clipboard?.writeText(passCode ?? "").then(() => showToast(tr("Copied")))}>{$t("Copy")}</button>
            <button class="bot-link" onclick={() => (passCode = null)}>{$t("Hide")}</button>
          </div>
        {:else}
          <button class="mini-btn" disabled={passBusy || !$info?.connected} onclick={makePass}>{passBusy ? "…" : $t("Make a pass")}</button>
        {/if}
      </section>
      {/if}
      <section class="group">
        <div class="label">{$t("Proxy")}</div>
        <button class="mini-btn" onclick={() => { section = "network"; }}>{$t("Network & proxy")} ›</button>
      </section>
      {/if}

      {#if section === "network"}
        <NetworkSettings />
      {/if}

      {#if section === "devices"}
      <section class="group">
        <div class="label">{$t("Devices")}</div>
        <div class="bots-note">{$t("Your account works on several devices at once: phone, computer, tablet. Each device has its own encryption keys and gets every message. To add one, turn on two-step verification (Privacy & Security), then open Aquamarine there and choose “Sign in” with your @username, password and the code.")}</div>
        <div class="bots-note">{$t("A new device works at once; your other devices ask whether it was you, and “Not me” signs it out. Two-step codes and turning off sign-in on new devices: Privacy & Security.")}</div>
        {#if devList}
          <div class="bk-stat">
            <span class="bk-dot" class:on={devList.published && devList.this_listed}></span>
            <span>{devList.published
              ? (devList.this_listed ? tr("Signed device list: {n} devices. Contacts encrypt only to these.", { n: devList.devices }) : tr("This device isn't on your signed list yet — your other devices add it by themselves when they're online."))
              : tr("No signed device list yet — it appears by itself in a moment.")}</span>
          </div>
          {#if devList.published && !devList.this_listed}
            <button class="bot-link danger" onclick={devListReset}>{$t("My old devices are lost — start the list over")}</button>
          {/if}
        {/if}
        {#if devErr}
          <div class="bots-note">{$t("Couldn't load the list: {e}", { e: devErr })}</div>
        {:else if !devices}
          <div class="bots-note">…</div>
        {:else}
          <div class="dev-list">
            {#each devices as d (d.id)}
              <div class="dev-row">
                <span class="bk-dot" class:on={d.online}></span>
                <div class="dev-main">
                  {#if devEdit === d.id}
                    <!-- svelte-ignore a11y_autofocus -->
                    <input class="txt dev-input" bind:value={devName} autofocus placeholder={$t("Device name")}
                      onkeydown={(e) => {
                        if (e.key === "Enter" || e.key === "Escape") { e.preventDefault(); e.stopPropagation(); }
                        if (e.key === "Enter") void devRename(d);
                        if (e.key === "Escape") devEdit = null;
                      }}
                      onblur={() => { if (devEdit === d.id) void devRename(d); }} />
                  {:else}
                  <div class="dev-name">
                    {d.name || (d.primary ? $t("Main device") : $t("Device {id}", { id: d.id.slice(0, 6) }))}
                    {#if d.current}<span class="dev-tag">{$t("this device")}</span>{/if}
                    {#if d.primary}<span class="dev-tag dim">{$t("main")}</span>{/if}
                    {#if $deviceTrust?.pending.some((p) => p.id === d.id)}<span class="dev-tag wait">{$t("new — was it you?")}</span>{/if}
                  </div>
                  <div class="dev-sub">{d.online ? $t("online") : $t("offline")}{d.added ? " · " + tr("added {d}", { d: devAdded(d.added) }) : ""} · {d.id}</div>
                  {/if}
                </div>
                {#if !d.primary && devEdit !== d.id}<button class="bot-link" onclick={() => { devName = d.name; devEdit = d.id; }}>{$t("Rename")}</button>{/if}
                {#if $deviceTrust?.pending.some((p) => p.id === d.id)}<button class="bot-link" onclick={async () => { await api.deviceApprove(d.id).catch((e) => showToast(String(e))); await loadDevices(); }}>{$t("It's me")}</button>{/if}
                {#if !d.current}<button class="bot-link danger" onclick={() => devRemove(d)}>{$t("Sign out")}</button>{/if}
              </div>
            {/each}
          </div>
        {/if}
      </section>
      <section class="group">
        <div class="label">{$t("Handoff")}</div>
        <button class="toggle-row" onclick={() => handoffOn.update((v) => !v)}>
          <div class="tr-text"><div class="tr-title">{$t("Continue on another device")}</div><div class="tr-sub">{$t("When you switch away from Aquamarine here, your other devices offer to open the same chat with what you were typing. Only your devices get it, end-to-end encrypted.")}</div></div>
          <span class="switch" class:on={$handoffOn}></span>
        </button>
      </section>
      {/if}

      {#if section === "storage"}
      {#if quota}
        <section class="group">
          <div class="label">{$t("On the server")} · {$t(TIER_NAME[quota.tier])}</div>
          {#each [
            { name: "Files of chats", used: quota.used.files, limit: quota.files_limit },
            { name: "History for your devices", used: quota.used.hist, limit: quota.limits.hist },
            { name: "Backup", used: quota.used.backup, limit: quota.limits.backup },
          ].filter((r) => r.limit > 0) as r (r.name)}
            <div class="q-row">
              <div class="q-head"><span>{$t(r.name)}</span><span class="q-num" class:over={r.used > r.limit}>{fmtBytes(r.used)} / {fmtBytes(r.limit)}</span></div>
              <div class="q-bar"><span style:width="{pct(r.used, r.limit)}%" class:over={r.used > r.limit}></span></div>
            </div>
          {/each}
          <div class="q-head q-bots"><span>{$t("Bots")}</span><span class="q-num">{quota.used.bots} / {quota.limits.bots}</span></div>
          <div class="foot-note">
            {$t("One file up to {size}.", { size: fmtBytes(quota.limits.file_max) })}
            {#if quota.shared} {$t("Without an account the space is shared by all guests of this server.")}{/if}
            {#if quota.free_at} <b class="q-warn">{$t("Your files take more than your level allows: the oldest go from the server on {date} (they stay on the devices that downloaded them).", { date: new Date(quota.free_at * 1000).toLocaleDateString() })}</b>{/if}
          </div>
        </section>
      {/if}
      <section class="group">
        <div class="label">{$t("Download path")}</div>
        {#if st}
          <button class="radio-row" class:on={st.conf.mode === "default"} onclick={() => stSave({ mode: "default" })}>
            <span class="rd"></span><span class="tr-text"><span class="tr-title">{$t(PHONE_UI ? "In the app" : "Aquamarine folder in the system “Downloads”")}</span><span class="tr-sub mono">{st.default_dir}</span></span>
          </button>
          <button class="radio-row" class:on={st.conf.mode === "temp"} onclick={() => stSave({ mode: "temp" })}>
            <span class="rd"></span><span class="tr-text"><span class="tr-title">{$t("Temporary folder, cleared when you log out")}</span><span class="tr-sub mono">{st.temp_dir}</span></span>
          </button>
          {#if !PHONE_UI}
            <button class="radio-row" class:on={st.conf.mode === "custom"} onclick={() => (st?.conf.custom ? stSave({ mode: "custom" }) : stPickFolder())}>
              <span class="rd"></span><span class="tr-text"><span class="tr-title">{$t("Your folder, cleared only by you")}</span><span class="tr-sub mono">{st.conf.custom || $t("not chosen yet")}</span></span>
              <span class="mini-btn" role="presentation" onclick={(e) => { e.stopPropagation(); void stPickFolder(); }}>{$t("Choose…")}</span>
            </button>
            <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, askDownloadPath: !x.askDownloadPath }))}>
              <div class="tr-text"><div class="tr-title">{$t("Ask where to save each file")}</div><div class="tr-sub">{$t("After a download, a “Save as” window opens.")}</div></div>
              <span class="switch" class:on={!!$settings.askDownloadPath}></span>
            </button>
          {/if}
          <div class="foot-note">{$t("New files go there; files already saved stay where they are.")}</div>
        {/if}
      </section>
      <section class="group">
        <div class="label">{$t("Automatic media download")}</div>
        <button class="toggle-row" onclick={() => toggle("autoDownloadMedia")}>
          <div class="tr-text"><div class="tr-title">{$t("Auto-download media")}</div><div class="tr-sub">{$t("Fetch images / voice / video automatically on receive")}</div></div>
          <span class="switch" class:on={$settings.autoDownloadMedia}></span>
        </button>
        {#if $settings.autoDownloadMedia}
          {@const ad = { ...AUTODL_DEFAULT, ...($settings.autoDl ?? {}) }}
          {#each [["private", "In private chats"], ["groups", "In groups"], ["channels", "In channels"]] as [k, l] (k)}
            <button class="toggle-row" onclick={() => setAutoDl(k as "private", !ad[k as "private"])}>
              <div class="tr-text"><div class="tr-title">{$t(l)}</div></div>
              <span class="switch" class:on={ad[k as "private"]}></span>
            </button>
          {/each}
          <div class="row">
            <span class="row-label">{$t("Up to")}</span>
            <SegFit label={$t("Up to")} value={ad.limitMb} onpick={(v) => setAutoDl("limitMb", v)}
              options={[1, 5, 25, 100, 500].map((v) => ({ id: v, label: `${v} ${$t("MB")}` }))} />
          </div>
          <button class="toggle-row" onclick={resetAutoDl} disabled={ad.private && ad.groups && ad.channels && ad.limitMb === AUTODL_DEFAULT.limitMb}>
            <div class="tr-text"><div class="tr-title">{$t("Reset auto-download settings")}</div><div class="tr-sub">{$t("Restore default media download preferences")}</div></div>
          </button>
        {/if}
      </section>
      <section class="group">
        <div class="label">{$t("Local storage")}</div>
        {#if stStats}
          <div class="st-top">
            <Donut size={150} title={fmtBytes(stTotal)} sub={tr("{n} files", { n: stStats.count })} fmt={fmtBytes} picked={stOpen?.side === "rx" ? stOpen.kind : ""}
              segs={ST_KINDS.map((k) => ({ id: k.id, label: $t(k.label), color: k.color, value: stStats![k.id] }))}
              onpick={(id) => (stOpen = stOpen?.side === "rx" && stOpen.kind === id ? null : { side: "rx", kind: id })} />
            <div class="st-side">
              <div class="st-cap">{$t("On this device")}</div>
              {#if stTx}
                <Donut size={110} title={fmtBytes(stTxTotal)} sub={$t("sent")} fmt={fmtBytes} picked={stOpen?.side === "tx" ? stOpen.kind : ""}
                  segs={ST_KINDS.filter((k) => k.id !== "cache").map((k) => ({ id: k.id, label: $t(k.label), color: k.color, value: sumOf(stTx!.sent[k.id]) }))}
                  onpick={(id) => (stOpen = stOpen?.side === "tx" && stOpen.kind === id ? null : { side: "tx", kind: id })} />
                <div class="st-cap">{$t("Sent by you")}</div>
              {/if}
            </div>
          </div>
          {#if stOpen && stTx}
            {@const rows = (stOpen.side === "rx" ? stTx.received : stTx.sent)[stOpen.kind] ?? []}
            {@const kk = ST_KINDS.find((k) => k.id === stOpen?.kind)}
            <div class="st-drill" style:--c={kk?.color}>
              <div class="st-drill-h"><i></i><b>{$t(kk?.label ?? "")}</b><span>{stOpen.side === "rx" ? $t("came from") : $t("went to")}</span><button class="x" onclick={() => (stOpen = null)} aria-label={$t("Close")}>×</button></div>
              {#if !rows.length}<div class="foot-note">{$t(stOpen.kind === "cache" ? "Article videos and music played in the app." : "Nothing here yet.")}</div>{/if}
              {#each rows as r (r.chat)}
                <div class="st-drow"><span class="st-dn">{r.name}</span><span class="st-dbar"><span style:width="{Math.max(3, (r.bytes / Math.max(1, rows[0].bytes)) * 100)}%"></span></span><span class="st-dv">{fmtBytes(r.bytes)} · {r.count}</span></div>
              {/each}
            </div>
          {/if}
          {#each ST_KINDS as k (k.id)}
            <button class="st-row" onclick={() => (stPick = { ...stPick, [k.id]: !stPick[k.id] })}>
              <span class="st-check" class:on={stPick[k.id]} style:--c={k.color}>✓</span>
              <span class="st-name">{$t(k.label)}{#if stTotal}<small>{Math.round((stStats[k.id] / stTotal) * 100)}%</small>{/if}</span>
              <span class="st-size">{fmtBytes(stStats[k.id])}</span>
            </button>
          {/each}
          <button class="st-clear" disabled={stBusy || !stSelected} onclick={stClear}>{$t("Clear")} {fmtBytes(stSelected)}</button>
          <div class="foot-note">{$t("Only files Aquamarine saved itself are deleted. In chats they can be downloaded again while the server keeps them.")}</div>
        {:else}
          <div class="foot-note">{$t("Counting…")}</div>
        {/if}
      </section>
      {#if st}
      <section class="group">
        <div class="label">{$t("Limits")}</div>
        <div class="row">
          <span class="row-label">{$t("Total size")}</span>
          <SegFit label={$t("Total size")} value={st.conf.total_mb} onpick={(v) => stSave({ total_mb: v })}
            options={[[1024, "1 GB"], [2048, "2 GB"], [5120, "5 GB"], [10240, "10 GB"], [0, "∞"]].map(([id, l]) => ({ id: id as number, label: String(l) }))} />
        </div>
        <div class="row">
          <span class="row-label">{$t("Media cache")}</span>
          <SegFit label={$t("Media cache")} value={st.conf.cache_mb} onpick={(v) => stSave({ cache_mb: v })}
            options={[[256, "256 MB"], [512, "512 MB"], [1024, "1 GB"], [4096, "4 GB"], [0, "∞"]].map(([id, l]) => ({ id: id as number, label: String(l) }))} />
        </div>
        <div class="row">
          <span class="row-label">{$t("Clear files older than")}</span>
          <SegFit label={$t("Clear files older than")} value={st.conf.max_days} onpick={(v) => stSave({ max_days: v })}
            options={[[7, "1 week"], [30, "1 month"], [90, "3 months"], [365, "1 year"], [0, "Never"]].map(([id, l]) => ({ id: id as number, label: $t(String(l)) }))} />
        </div>
        <div class="foot-note">{$t("When files take more, the ones unused the longest go first.")}</div>
      </section>
      {/if}
      {#if stt && (stt.supported || $speechServices.speech || $settings.sttModel)}
      <section class="group">
        <div class="label">{$t("Speech recognition")}</div>
        <div class="row">
          <span class="row-label">{$t("Speech recognition")}</span>
          <Select class="sel" value={selectedSpeechModel($settings.sttModel)}
            options={[{value:"tinyasr",label:"TinyASR · RU / EN / UK"},{value:"gigaam",label:"GigaAM v3 · RU"},
              ...($speechServices.speech || $settings.sttModel === "server" ? [{value:"server",label:$t("Transcribe on server") + " ★"}] : [])]}
            onchange={(v) => { settings.update(x => ({...x, sttModel: v as SpeechModel})); void sttLoad(); }} />
        </div>
        {#if selectedSpeechModel($settings.sttModel) === "server"}
          <div class="foot-note">{$t($speechServices.speech ? "The selected content will be sent to your Aquamarine server for processing." : "Voice-to-text isn't available on this device yet.")}</div>
        {:else if selectedSpeechModel($settings.sttModel) === "tinyasr"}
          <div class="row"><span class="row-label st-model">TinyASR · 31.9 MiB + VAD / LID
            <small class="st-sub">{$t(stt.ready ? "Local speech provider installed" : "Local speech provider not installed")}</small></span>
            <button class="mini-btn" onclick={sttLoad}>{$t("Refresh")}</button></div>
          {#if !stt.ready}<div class="foot-note">{$t("Install the separate TinyASR local speech provider signed by Aquamarine.")}</div>{/if}
          <div class="row"><span class="row-label">{$t("Speech language")}</span>
            <Select class="sel" value={$settings.sttLanguage ?? defaultSpeechLanguage()}
              options={[{value:"auto",label:$t("Auto")},{value:"ru",label:"Русский"},{value:"en",label:"English"},{value:"uk",label:"Українська"}]}
              onchange={(v)=>settings.update(x=>({...x,sttLanguage:v as "auto"|"ru"|"en"|"uk"}))} />
          </div>
          <div class="foot-note">{$t("TinyASR shows preliminary text during recognition, and then corrects it locally. No speech is sent to a server.")}</div>
        {:else if stt.supported}
        <div class="row">
          <span class="row-label st-model">{"GigaAM v3 · RU"}
            <small class="st-sub">{$t(stt.legacy ? "GigaAM is installed" : stt.ready ? "Model on this device" : "Model not downloaded")} · {(stt.size / 1_000_000).toFixed(1)} MB</small>
          </span>
          {#if !stt.ready}
            <button class="mini-btn" onclick={sttInstall} disabled={sttBusy || $sttProgress !== null || stt.downloading}>
              {$sttProgress === null ? $t("Download") : `${Math.round($sttProgress * 100)}%`}
            </button>
          {/if}
          {#if stt.ready}<button class="mini-btn danger" onclick={sttRemove} disabled={sttBusy || $sttProgress !== null || stt.downloading}>{$t("Delete")}</button>{/if}
        </div>
        <div class="foot-note">{$t("Voice messages and circles turn into text right on this device — it's downloaded the first time you tap “to text”.")}</div>
        {:else}
          <div class="foot-note">{$t("Voice-to-text isn't available on this device yet.")}</div>
        {/if}
      </section>
      {/if}
      <section class="group">
        <div class="label">{$t("Export")}</div>
        <button class="mini-btn" onclick={exportChats}>{$t("Export my chats (JSON)")}</button>
        <div class="foot-note">{$t("All your chats with texts, times and names of files — to keep or move elsewhere. The file isn't encrypted: keep it safe.")}</div>
      </section>
      {/if}

      {#if section === "advanced"}
      <section class="group">
        <div class="label">{$t("Advanced")}</div>
        <div class="bots-note">{$t("Features that are still being tried out. They may change, break or disappear in the next versions.")}</div>
      </section>
      <section class="group">
        <button class="toggle-row" onclick={() => (section = "plugins")}>
          <div class="tr-text"><div class="tr-title">🧩 {$t("Plugins")}</div><div class="tr-sub">{$t("Moved to their own section at the bottom of the list")}</div></div>
          <span class="chev">›</span>
        </button>
      </section>
      {/if}

      {#if section === "plugins"}
      <section class="group">
        <div class="label">🎵 {$t("Built-in add-ons")}</div>
        <div class="toggle-row am-row" class:off={!$settings.navidrome}>
          <div class="tr-text"><div class="tr-title">Navidrome <span class="pill-tag">{$t("built-in")}</span></div>
            <div class="tr-sub">{$t("Music tab, player, track cards, listening together")}</div></div>
          <button class="mini-btn" onclick={() => (section = "music")}>{$t("Settings")}</button>
          <button class="switch-btn" onclick={() => settings.update((s) => ({ ...s, navidrome: !s.navidrome }))} aria-label={$t("On")}><span class="switch" class:on={!!$settings.navidrome}></span></button>
        </div>
      </section>
      <section class="group">
        <div class="label">{$t("Plugins")}</div>
        <button class="toggle-row" onclick={() => pluginsOn.update((v) => !v)}>
          <div class="tr-text"><div class="tr-title">{$t("Plugins")}</div>
            <div class="tr-sub">{$t("Small JavaScript add-ons, like in exteraGram: commands, changing what you send, reacting to messages.")}</div></div>
          <span class="switch" class:on={$pluginsOn}></span>
        </button>
        {#if $pluginsOn}
          <div class="bots-note">{$t("A plugin sees the messages it's given, but runs locked away: no network, no access to your keys, files or the rest of the app. Install only plugins you trust.")}</div>
          {#if $plugins.length}
            <div class="pl-cats" role="tablist">
              <button class="pl-cat" class:on={plCat === "all"} onclick={() => (plCat = "all")}>{$t("All")} <span>{$plugins.length}</span></button>
              {#each PLUGIN_CATS.filter((c) => $plugins.some((p) => pluginCategory(p.code) === c.id)) as c (c.id)}
                <button class="pl-cat" class:on={plCat === c.id} onclick={() => (plCat = c.id)}>{c.icon} {$t(c.label)} <span>{$plugins.filter((p) => pluginCategory(p.code) === c.id).length}</span></button>
              {/each}
            </div>
          {/if}
          {#each PLUGIN_CATS.filter((c) => plCat === "all" || plCat === c.id) as c (c.id)}
            {@const list = $plugins.filter((p) => pluginCategory(p.code) === c.id).sort((a, b) => a.name.localeCompare(b.name))}
            {#if list.length}
              <div class="pl-head">{c.icon} {$t(c.label)}</div>
              {#each list as pl (pl.id)}
                <div class="toggle-row am-row" class:off={!pl.enabled}>
                  <div class="tr-text"><div class="tr-title">{pl.name} <span class="pill-tag">{pl.version}</span></div>
                    <div class="tr-sub">{pl.description || "—"}{pl.author ? ` · ${pl.author}` : ""}</div></div>
                  <button class="mini-btn" onclick={async () => { if (await askConfirm({ title: tr("Remove the plugin “{n}”?", { n: pl.name }), danger: true, ok: tr("Remove") })) removePlugin(pl.id); }}>{$t("Remove")}</button>
                  <button class="switch-btn" onclick={() => togglePlugin(pl.id)} aria-label={$t("On")}><span class="switch" class:on={pl.enabled}></span></button>
                </div>
              {/each}
            {/if}
          {/each}
          {#if !$plugins.length}
            <div class="foot-note" style="margin:0 0 8px">{$t("No plugins yet.")}</div>
          {/if}
          <div class="pl-acts">
            <button class="mini-btn" onclick={() => void api.openExternal("https://applememestm-pixel.github.io/Aquamarine/addons.html").catch((e) => showToast(String(e)))}>{$t("Add-on catalogue")}</button>
            <label class="mini-btn">{$t("Install from file…")}
              <input type="file" accept=".js,.mjs,.txt,text/javascript" hidden onchange={async (e) => {
                const f = (e.currentTarget as HTMLInputElement).files?.[0];
                if (!f) return;
                try { const p = await installPlugin(await f.text(), askConnect); showToast(tr("Plugin “{n}” installed", { n: p.name })); } catch (err) { showToast(String(err)); }
                (e.currentTarget as HTMLInputElement).value = "";
              }} />
            </label>
            <button class="mini-btn" onclick={() => (pluginPaste = pluginPaste == null ? "" : null)}>{$t("Paste code")}</button>
            <button class="mini-btn" onclick={async () => { const p = await installPlugin(EXAMPLE_PLUGIN); showToast(tr("Plugin “{n}” installed", { n: p.name })); }}>{$t("Example plugin")}</button>
          </div>
          {#if pluginPaste != null}
            <textarea class="pl-code" rows="8" spellcheck="false" placeholder={"// @name My plugin\naqua.command(\"hi\", \"Say hi\", () => \"Hi!\");"} bind:value={pluginPaste}></textarea>
            <button class="mini-btn" disabled={!pluginPaste.trim()} onclick={async () => { try { const p = await installPlugin(pluginPaste ?? "", askConnect); pluginPaste = null; showToast(tr("Plugin “{n}” installed", { n: p.name })); } catch (err) { showToast(String(err)); } }}>{$t("Install")}</button>
          {/if}
        {/if}
      </section>
      {/if}

      {#if section === "music"}
      <!-- An add-on card, like a plugin in a store: what it is, what it gives,
           what it needs — and one button to switch it on. -->
      <section class="group addon" class:on={!!$settings.navidrome}>
        <div class="ad-head">
          <span class="ad-ic"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg></span>
          <div class="ad-t">
            <b>Navidrome</b>
            <small>{$t("Add-on · music")} · {$settings.navidrome ? $t("Installed") : $t("Not installed")}</small>
          </div>
          <button class="ad-btn" class:off={!!$settings.navidrome} onclick={() => settings.update((s) => ({ ...s, navidrome: !s.navidrome }))}>
            {$settings.navidrome ? $t("Turn off") : $t("Install")}
          </button>
        </div>
        <p class="ad-desc">{$t("Your own music library inside Aquamarine. Navidrome is a free music server you run at home or on a VPS (any Subsonic server works too): Aquamarine plays from it like a streaming app — and lets you share it in chats.")}</p>
        <ul class="ad-feats">
          <li><span>🎧</span><div><b>{$t("Music tab and player")}</b><small>{$t("Search, new and frequent albums, playlists, favourites; queue, repeat, shuffle, system media keys.")}</small></div></li>
          <li><span>💬</span><div><b>{$t("Tracks in chats")}</b><small>{$t("Send a track as a card with its cover and ▶ — whoever can reach the same Navidrome plays it right away.")}</small></div></li>
          <li><span>👥</span><div><b>{$t("Listen together")}</b><small>{$t("Invite someone in a chat — their player follows yours.")}</small></div></li>
          <li><span>🤖</span><div><b>{$t("@music bot")}</b><small>{$t("On servers with Navidrome: write it a song or an artist and get cards back.")}</small></div></li>
          <li><span>🔒</span><div><b>{$t("Private")}</b><small>{$t("A server's Navidrome login never leaves the server; your own password is kept encrypted on this device.")}</small></div></li>
        </ul>
        <div class="ad-need">
          <b>{$t("What it needs")}</b>
          <span>{$t("Either the server you're on has Navidrome (its owner connects it in Aquamarine Server → Music), or you connect your own below.")}</span>
          <a href="https://www.navidrome.org/docs/installation/" target="_blank" rel="noopener noreferrer">{$t("How to install Navidrome")} ›</a>
        </div>
      </section>
      {#if $settings.navidrome}
      <section class="group">
        <div class="label">{$t("This server's music")}</div>
        {#if $musicStatus.server?.enabled}
          <div class="bots-note">✅ {$t("This server has Navidrome — everyone here can listen. Its login stays on the server.")}{$musicStatus.server.bot ? " " + tr("Bot: @{b}", { b: $musicStatus.server.bot }) : ""}</div>
        {:else}
          <div class="foot-note">{$t("This server has no Navidrome. Its owner connects one in Aquamarine Server → Music.")}</div>
        {/if}
      </section>
      <section class="group">
        <div class="label">{$t("Your own Navidrome")}</div>
        <div class="field-col"><span>{$t("Address")}</span><input class="txt" bind:value={ndUrl} placeholder="https://music.example.com" autocomplete="off" spellcheck="false" /></div>
        <div class="field-col"><span>{$t("Login")}</span><input class="txt" bind:value={ndUser} autocomplete="off" spellcheck="false" /></div>
        <div class="field-col"><span>{$t("Password")}</span><input class="txt" type="password" bind:value={ndPass} autocomplete="new-password" placeholder={$musicStatus.own ? tr("saved — leave empty to keep") : ""} /></div>
        <div class="pl-acts">
          <button class="mini-btn" disabled={ndBusy} onclick={saveOwnNd}>{ndBusy ? $t("Checking…") : $t("Connect")}</button>
          {#if $musicStatus.own}<button class="mini-btn" onclick={clearOwnNd}>{$t("Disconnect")}</button>{/if}
        </div>
        {#if ndMsg}<div class="foot-note" style:color={ndOk ? "var(--success, #3DDC97)" : "var(--danger, #FF6B81)"}>{ndMsg}</div>{/if}
        <div class="foot-note">{$t("The password is kept encrypted on this device and goes only to your Navidrome.")}</div>
      </section>
      <section class="group">
        <button class="toggle-row" onclick={() => settings.update((s) => ({ ...s, musicShare: s.musicShare === false }))}>
          <div class="tr-text"><div class="tr-title">{$t("Show what I'm listening to")}</div>
            <div class="tr-sub">{$t("“Listening to …” in your profile for people you chat with (with activity sharing on).")}</div></div>
          <span class="switch" class:on={$settings.musicShare !== false}></span>
        </button>
        <button class="mini-btn" onclick={() => { closeSettings(); openMusic(); }}>🎵 {$t("Open music")}</button>
      </section>
      {/if}
      {/if}

      {#if section === "power"}
      <section class="group">
        <div class="label">{$t("Lightweight mode")}</div>
        <div class="row">
          <span class="row-label">{$t("Lighter effects")}</span>
          <Select class="sel" value={$settings.liteFx ?? "auto"} options={[{ value: "auto", label: $t("Auto (phones and weak devices)") }, { value: "on", label: $t("On") }, { value: "off", label: $t("Off") }]}
            onchange={(v) => settings.update((x) => ({ ...x, liteFx: v as "auto" | "on" | "off" }))} />
        </div>
        <div class="foot-note">{$t("No glass blur, no moving glow, flat shadows, fewer looping animations — smoother on weaker phones and computers. Looks almost the same.")}</div>
      </section>
      <section class="group">
        <div class="label">{$t("Power saving mode")} <span class="pill-tag" class:on={$powerActive}>{$powerActive ? $t("ON") : $t("OFF")}</span></div>
        <div class="pw-scale"><span>{$t("Off")}</span><span class="mid">{pwMode > 0 && pwMode < 100 ? $t("When below {n}%", { n: pwMode }) : ""}</span><span>{$t("On")}</span></div>
        <div class="range"><input type="range" min="0" max="100" step="5" value={pwMode}
          oninput={(e) => settings.update((x) => ({ ...x, powerMode: parseInt((e.target as HTMLInputElement).value) }))} /></div>
        <div class="foot-note">{pwMode >= 100 ? $t("Power saving is always on: less movement, less battery and CPU.") : pwMode <= 0 ? $t("Power saving is off. Each switch below decides by itself.") : $battery ? $t("Automatically reduce power usage and animations when your battery is below {n}% (now {b}%{c}).", { n: pwMode, b: $battery.level, c: $battery.charging ? ", " + tr("charging") : "" }) : $t("This device doesn't tell the battery level — the mode stays off until you set it to On.")}</div>
      </section>
      <section class="group" class:pw-dim={$powerActive}>
        <div class="label">{$t("Power saving options")}</div>
        <button class="toggle-row" role="switch" aria-checked={pw.avatars} onclick={() => setPower("avatars", !pw.avatars)}>
          <div class="tr-text"><div class="tr-title">{$t("Animated avatars")}</div><div class="tr-sub">{$t("Show the first frame when avatar animation is off.")}</div></div>
          <span class="switch" class:on={pw.avatars}></span>
        </button>
        {#each [["stickers", "Animated stickers"], ["emoji", "Animated emoji"], ["chat", "Effects in chats"], ["calls", "Animations in calls"]] as [k, l] (k)}
          <button class="toggle-row" onclick={() => setPower(k as "ui", !pw[k as "ui"])}>
            <div class="tr-text"><div class="tr-title">{$t(l)}</div></div>
            <span class="switch" class:on={pw[k as "ui"]}></span>
          </button>
        {/each}
        <button class="toggle-row" onclick={() => setFlag("autoplayVideos")}>
          <div class="tr-text"><div class="tr-title">{$t("Autoplay videos")}</div></div>
          <span class="switch" class:on={$settings.autoplayVideos}></span>
        </button>
        <button class="toggle-row" onclick={() => setFlag("autoplayGifs")}>
          <div class="tr-text"><div class="tr-title">{$t("Autoplay GIFs")}</div></div>
          <span class="switch" class:on={$settings.autoplayGifs}></span>
        </button>
        <button class="toggle-row" onclick={() => setPower("particles", !pw.particles)}>
          <div class="tr-text"><div class="tr-title">{$t("Particles")}</div><div class="tr-sub">{$t("The glows moving behind the app.")}</div></div>
          <span class="switch" class:on={pw.particles}></span>
        </button>
      </section>
      <section class="group">
        <button class="toggle-row" onclick={() => setPower("ui", !pw.ui)}>
          <div class="tr-text"><div class="tr-title">{$t("Enable smooth transitions")}</div></div>
          <span class="switch" class:on={pw.ui}></span>
        </button>
        <div class="foot-note">{$t("You can disable animated transitions between different sections of the app. Stickers and emoji that don't play by themselves play on hover.")}</div>
      </section>
      {/if}

      {#if section === "window"}
      {#if gpu && IS_DESKTOP}
      <section class="group">
        <div class="label">{$t("Graphics")}</div>
        <div class="row">
          <span class="row-label">{$t("Drawing")}</span>
          <SegFit label={$t("Drawing")} value={gpu.mode} onpick={(id) => setGpu(id)}
            options={([["auto", "Auto"], ["on", "Graphics card"], ["off", "CPU"]] as const).map(([id, l]) => ({ id, label: $t(l) }))} />
        </div>
        <div class="foot-note" style="margin:4px 0 0">
          {gpu.software ? $t("Now: drawn by the CPU (no GPU compositing).") : $t("Now: the graphics card composites the window.")}
          {gpu.reason === "nvidia-mismatch" ? " " + $t("The NVIDIA driver was updated without a restart — restart the computer to get the graphics card back.") : ""}
          {$t("Auto switches to the CPU when the graphics driver can't be used. Takes effect after restarting Aquamarine.")}
        </div>
        {#if isLinuxWk && !gpu.software}
          <button class="toggle-row" onclick={toggleDmabuf}>
            <div class="tr-text"><div class="tr-title">{$t("Direct GPU rendering (DMA-BUF)")}</div><div class="tr-sub">{$t("Smoother scrolling on Linux. If the window turns blank, it switches back by itself.")}</div></div>
            <span class="switch" class:on={!!gpu.dmabuf}></span>
          </button>
        {/if}
      </section>
      {/if}
      <section class="group">
        <div class="label">{$t("Window title bar")}</div>
        {#each [["titleChatName", "Show chat name", true], ["titleAccount", "Show active account", false], ["titleUnread", "Total unread count", true]] as [k, l, def] (k)}
          {@const on = ($settings as unknown as Record<string, boolean | undefined>)[k as string] ?? def}
          <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, [k as string]: !on }))}>
            <div class="tr-text"><div class="tr-title">{$t(String(l))}</div></div>
            <span class="switch" class:on={on}></span>
          </button>
        {/each}
      </section>
      <section class="group">
        <div class="label">{$t("System integration")}</div>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, tray: !x.tray }))}>
          <div class="tr-text"><div class="tr-title">{$t("Show tray icon")}</div><div class="tr-sub">{$t("Closing the window then hides it to the tray; “Quit” in the icon's menu closes the app.")}</div></div>
          <span class="switch" class:on={!!$settings.tray}></span>
        </button>
        {#if $settings.tray}
          <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, trayMono: x.trayMono === false }))}>
            <div class="tr-text"><div class="tr-title">{$t("Use monochrome icon")}</div></div>
            <span class="switch" class:on={$settings.trayMono !== false}></span>
          </button>
        {/if}
        <button class="toggle-row" onclick={toggleAutostart}>
          <div class="tr-text"><div class="tr-title">{$t("Launch Aquamarine when the system starts")}</div></div>
          <span class="switch" class:on={autostart}></span>
        </button>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, restoreWindows: !x.restoreWindows }))}>
          <div class="tr-text"><div class="tr-title">{$t("Restore last opened windows")}</div><div class="tr-sub">{$t("Chats opened in their own windows open again on start.")}</div></div>
          <span class="switch" class:on={!!$settings.restoreWindows}></span>
        </button>
      </section>
      {/if}

      {#if section === "host"}
      <section class="group">
        <div class="label">{$t("Your own server")}</div>
        <div class="bots-note">{$t("The server is an app of its own now: Aquamarine Server. Install it on the computer or phone that will host — it starts the server when it opens, shows the addresses to give your friends and the admin panel. Messages stay end-to-end encrypted: the server only passes sealed envelopes along.")}</div>
        <div class="bots-note">{$t("Had the server running inside this app before? Aquamarine Server on this computer takes its data folder by itself — every account stays.")}</div>
        <div class="bot-actions">
          <button class="bot-btn primary" onclick={() => void api.openExternal("https://github.com/applememestm-pixel/Aquamarine/releases/latest")}>{$t("Download Aquamarine Server")}</button>
          <button class="bot-link" onclick={() => void api.openExternal("https://applememestm-pixel.github.io/Aquamarine/docs.html?d=self-hosting")}>{$t("Step by step: friends from the internet, the router, what to do without a public IP ›")}</button>
        </div>
      </section>
      {/if}

      {#if section === "nearby"}
      {@const ms = $meshStatus}
      <section class="group">
        <div class="label">{$t("Meet nearby")}</div>
        <div class="bots-note">{$t("Start a chat with someone right next to you without the internet: one shows a QR, the other scans it. The code carries the Bluetooth address — the devices connect directly, no pairing, like Briar.")}</div>
        <div class="bot-actions"><button class="bot-btn primary" onclick={() => { meetOpen.set(true); }}>{$t("Meet nearby")}</button></div>
      </section>
      <section class="group">
        <div class="label">{$t("Wi-Fi and Bluetooth, like Briar")}</div>
        <div class="bots-note">{$t("No internet or the server is down? Messages to your contacts wait on this device, and as soon as their phone or computer is on the same Wi-Fi (or hotspot) or within Bluetooth range, the two devices swap them directly. When the server is back, whatever is still waiting goes through it. Everything stays end-to-end encrypted; only contacts you've already chatted with can connect.")}</div>
        <button class="toggle-row" onclick={() => meshSetEnabled(!(ms?.enabled ?? true))}>
          <div class="tr-text"><div class="tr-title">{$t("Deliver without internet")}</div><div class="tr-sub">{ms?.ready ? $t("Listening for contacts nearby.") : $t("Not listening yet.")}</div></div>
          <span class="switch" class:on={ms?.enabled ?? true}></span>
        </button>
        <div class="mesh-ways">
          <span class="mesh-way" class:on={ms?.lan_ready}><span class="bk-dot" class:on={ms?.lan_ready}></span>Wi-Fi / {$t("local network")}</span>
          <span class="mesh-way" class:on={ms?.bt_ready}><span class="bk-dot" class:on={ms?.bt_ready}></span>Bluetooth{#if ms && !ms.bt_supported} · {$t("not on this platform yet")}{:else if ms && !ms.bt_ready && ms.note} · {$t(ms.note)}{/if}</span>
        </div>
        <div class="mesh-row">
          <div class="mesh-big">{ms?.queued ?? 0}</div>
          <div class="mesh-txt">
            <div class="tr-title">{$t("waiting to be delivered")}</div>
            <div class="tr-sub">{Object.entries(ms?.per_chat ?? {}).map(([u, n]) => `${u} · ${n}`).join(", ") || $t("Nothing is waiting.")}</div>
          </div>
          <button class="mesh-btn" disabled={meshBusy || !(ms?.supported) || !(ms?.enabled ?? true)} onclick={async () => { meshBusy = true; const e = await meshSyncNow(); meshBusy = false; showToast(e ? tr(e.replace(/^Error: /, "")) : tr("Done")); }}>
            {meshBusy || ms?.syncing ? $t("Searching…") : $t("Find contacts nearby")}
          </button>
        </div>
      </section>
      {#if ms?.last?.length}
      <section class="group">
        <div class="label">{$t("Recent meetings")}</div>
        {#each ms.last as r}
          <div class="mesh-log">
            <span class="bk-dot" class:on={!r.error}></span>
            <span class="mesh-who">{r.peer ? r.peer.split("~")[0] : r.device}</span>
            <span class="mesh-what">{r.error ? $t(r.error) : `↑${r.sent} ↓${r.received}`}</span>
            <span class="mesh-when">{new Date(r.at * 1000).toLocaleString([], { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })}</span>
          </div>
        {/each}
      </section>
      {/if}
      <section class="group">
        <div class="label">{$t("How to start")}</div>
        <div class="bots-note">{$t("For a new contact, open Meet nearby. On Android, the phone showing the code should prepare Bluetooth before the other phone scans. For an existing contact, use Find contacts nearby while the other phone is listening. You can also use the same Wi-Fi network.")}</div>
      </section>
      {/if}

      {#if section === "backups"}
      <section class="group">
        <div class="label">{$t("Encrypted backup")}</div>
        <div class="bots-note">{$t("Your keys, chats, groups and settings are sealed on this device and kept on your server — and, in a federated network, copied to every other server within seconds. None of them can read it. Sign in on a new device with your @username, password and the code and everything comes back. Photos and videos are not included. Needs two-step verification: without it the account can't leave this device, so the server keeps no copy.")}</div>
        {#if !$backupState?.enabled}
          <div class="bk-row">
            <input class="txt" type="password" placeholder={$t("Account password")} bind:value={bkPw} onkeydown={(e) => { if (e.key === "Enter") void bkEnable(); }} />
            <button class="bot-btn primary" onclick={bkEnable} disabled={bkBusy || bkPw.length < 8}>{bkBusy ? "…" : $t("Turn on")}</button>
          </div>
          <div class="bots-note">{$t("Use the password of your account: it opens the backup on a new device.")}</div>
        {:else}
          <div class="bk-stat">
            <span class="bk-dot on"></span>
            <span>{$backupState.last ? tr("Last backup: {when} · {size}", { when: fmtWhen($backupState.last.at), size: fmtBytes($backupState.last.size) }) : $t("On — no backup uploaded yet")}</span>
          </div>
          <div class="bot-actions">
            <button class="bot-btn primary" onclick={bkNow} disabled={bkBusy || !$info?.connected}>{bkBusy ? "…" : $t("Back up now")}</button>
            <span class="bot-sp"></span>
            <button class="bot-link danger" onclick={bkDisable}>{$t("Turn off")}</button>
          </div>
          <div class="bots-note">{$t("Uploaded by itself about 20 seconds after an important change (groups, contacts, profile, settings), after new messages at most every 20 minutes, and at least every 6 hours.")}</div>
        {/if}
      </section>
      <section class="group">
        <div class="label">{$t("Recovery key")}</div>
        <div class="bots-note">{$t("24 words that open your encrypted backup and, with two-step verification on, let you in on a new device when the phone with the codes is lost. The server keeps only a check derived from them — it can't reproduce the words.")}</div>
        <div class="bk-stat">
          <span class="bk-dot" class:on={rc?.server === true}></span>
          <span>
            {#if rc?.server === true}{$t("Set")}
            {:else if rc?.server === false}{$t("Not set")}
            {:else}{$t("Connect to the server to check")}{/if}
          </span>
        </div>
        <div class="bot-actions">
          <button class="bot-btn primary" onclick={rcShow} disabled={!$info?.connected && !rc?.local}>{rc?.local ? $t("Show recovery key") : $t("Create recovery key")}</button>
        </div>
        {#if bkPhrase}
          <div class="bk-phrase">
            <div class="bk-ph-title">{$t("Recovery key — write it down and keep it offline")}</div>
            <ol>{#each bkPhrase.split(" ") as w, i (i)}<li>{w}</li>{/each}</ol>
            <div class="bots-note">{$t("Nobody, including the server admin, can open the backup without the password or these words.")}</div>
            <button class="bot-link" onclick={() => navigator.clipboard?.writeText(bkPhrase ?? "").then(() => showToast(tr("Recovery key copied")))}>{$t("Copy")}</button>
            <button class="bot-link" onclick={() => (bkPhrase = null)}>{$t("Hide")}</button>
          </div>
        {/if}
      </section>
      {/if}

      {#if section === "bots"}
      {@const sel = bots.find((x) => x.username === botSel)}
      {#if managerScope}
        <section class="group">
          <div class="label">{$t("System")}</div>
          <button class="bot-btn" onclick={()=>enterManager("bots")} disabled={!$info?.connected}>{$t("Bot Manager")}</button>
          <button class="bot-btn" onclick={()=>setManagerPlacement(managerScope,"bots",placement($managerPreferences,managerScope,"bots")==="hidden"?"normal":"hidden")}>{$t(placement($managerPreferences,managerScope,"bots")==="hidden"?"Show in chat list":"Hide from chat list")}</button>
        </section>
      {/if}
      {#if !$info?.connected}
        <section class="group"><div class="bots-note">{$t("Connect to a server to create bots.")}</div></section>
      {:else if !sel}
      <!-- Like BotFather: a list of your bots; a tap opens one. -->
      <section class="group">
        <div class="bots-head">
          <div class="label">{$t("Your bots")}</div>
          <button class="bot-btn primary" onclick={() => (botNew = !botNew)}>{botNew ? $t("Cancel") : "+ " + $t("New bot")}</button>
        </div>
        {#if botNew || bots.length === 0}
          <form class="bot-create" onsubmit={(e) => { e.preventDefault(); void createBot().then(() => { if (!botError) botNew = false; }); }}>
            <label class="bc-field">
              <span>{$t("Username")}</span>
              <div class="bc-at"><i>@</i><input bind:value={botUsername} placeholder="weatherbot" spellcheck="false" autocomplete="off" oninput={() => (botUsername = botUsername.toLowerCase())} /></div>
            </label>
            <label class="bc-field">
              <span>{$t("Display name")}</span>
              <input bind:value={botDisplay} placeholder={$t("Weather")} />
            </label>
            <button class="bot-add" type="submit" disabled={botBusy || !botUsername.trim()}>{botBusy ? "…" : $t("Create")}</button>
          </form>
          {#if botError}<div class="bots-note err">{botError}</div>{/if}
        {/if}
        {#if bots.length === 0}
          <div class="bots-note">{$t("No bots yet. A bot is an account driven by a program over HTTP — create one and you get its token.")}</div>
        {:else}
          <div class="bot-rows">
            {#each bots as b (b.username)}
              <button class="bot-row" onclick={() => { botSel = b.username; botHow = "console"; }}>
                <span class="bot-ava">{(b.display_name || b.username).slice(0, 1).toUpperCase()}</span>
                <span class="bot-main"><span class="bot-name">{b.display_name || b.username} <span class="bot-tag">BOT</span></span><span class="bot-user">@{b.username}</span></span>
                <span class="bot-chev">›</span>
              </button>
            {/each}
          </div>
        {/if}
      </section>
      <section class="group">
        <div class="label">{$t("Bot secretary")}</div>
        <div class="bots-note">{$t("A bot answers people for you: their message goes to the bot, and its answer is sent to them from your account.")}</div>
        <div class="bots-note warn-note">{$t("Bots aren't end-to-end encrypted: the messages the bot gets, its owner and the server can read.")}</div>
        <div class="bk-row">
          <input class="txt" placeholder="@mybot" bind:value={secBot} disabled={!!$secretary} />
          <Select value={secScope} disabled={!!$secretary} options={[{ value: "new" as const, label: $t("Only new chats") }, { value: "noncontacts" as const, label: $t("People not in my contacts") }, { value: "all" as const, label: $t("Everyone") }]} onchange={(v) => (secScope = v)} />
          {#if $secretary}
            <button class="bot-btn" onclick={() => { secretary.set(null); showToast(tr("The secretary is off")); }}>{$t("Turn off")}</button>
          {:else}
            <button class="bot-btn primary" disabled={!secBot.trim()} onclick={secretaryOn}>{$t("Turn on")}</button>
          {/if}
        </div>
      </section>
      {:else}
      <!-- One bot: its token, how to run it, and removing it. -->
      <section class="group">
        <button class="bot-back" onclick={() => (botSel = null)}>‹ {$t("All bots")}</button>
        <div class="bot-hero">
          <span class="bot-ava big">{(sel.display_name || sel.username).slice(0, 1).toUpperCase()}</span>
          <div class="bot-main"><div class="bot-name">{sel.display_name || sel.username} <span class="bot-tag">BOT</span></div><div class="bot-user">@{sel.username}</div></div>
          <button class="bot-btn primary" onclick={() => openBotChat(sel)}>{$t("Open chat")}</button>
        </div>
      </section>
      <section class="group">
        <div class="label">{$t("Token")}</div>
        <div class="bots-note">{$t("The key of the bot's program. Keep it secret: whoever has it controls the bot.")}</div>
        <div class="bot-tokrow">
          <code class="bot-token" title={botShown.has(sel.username) ? sel.token : ""}>{botShown.has(sel.username) && sel.token ? sel.token : maskToken(sel.token, sel.hint)}</code>
          {#if sel.token}
            <button class="bot-btn" onclick={() => toggleToken(sel.username)}>{botShown.has(sel.username) ? $t("Hide") : $t("Show")}</button>
            <button class="bot-btn" onclick={() => copyToken(sel.token)}>{$t("Copy")}</button>
          {/if}
        </div>
        {#if !sel.token}<div class="bots-note">{$t("The server keeps only a fingerprint of the token, and this device doesn't have it. Reset the token to get a new one.")}</div>{/if}
        <div class="bot-actions"><button class="bot-link" onclick={() => resetBotToken(sel)}>{$t("Reset token")}</button></div>
      </section>
      <section class="group">
        <div class="label">{$t("Bot constructor")}</div>
        <div class="bots-note">{$t("No code: write its greeting, commands, answers to words and buttons — this server answers for the bot.")}</div>
        <div class="bot-actions"><button class="bot-btn primary" onclick={() => botMakerFor.set(sel.username)}>{$t("Open the constructor")}</button></div>
      </section>
      <section class="group">
        <div class="label">{$t("Run it")}</div>
        <div class="bot-tabs" role="tablist">
          <button role="tab" class:on={botHow === "console"} onclick={() => (botHow = "console")}>{$t("Console chat")}</button>
          <button role="tab" class:on={botHow === "tg"} onclick={() => (botHow = "tg")}>{$t("Telegram libraries")}</button>
          <button role="tab" class:on={botHow === "http"} onclick={() => (botHow = "http")}>HTTP API</button>
        </div>
        {#if botHow === "console"}
        <div class="bots-note">{$t("A ready-made bot: it prints a chat in your terminal and sends whatever you type. Write to your bot in Aquamarine (or let friends write to it) and answer from the console. Room mode forwards every message to everyone who joined — a tiny chat room. Needs only Python 3.")}</div>
        <div class="bot-cmd">
          <code>{consoleCmd}</code>
          <button class="bot-btn" onclick={() => copyText(consoleCmd, tr("Command copied"))}>{$t("Copy")}</button>
        </div>
        <div class="bot-actions">
          <button class="bot-btn primary" onclick={saveConsoleScript}>{$t("Save aqua-console.py…")}</button>
          <button class="bot-link" onclick={() => api.openExternal("https://github.com/applememestm-pixel/Aquamarine/blob/main/tools/aqua-console.py").catch(() => {})}>{$t("View source")}</button>
        </div>
        <div class="bots-note">{$t("It asks for the token with hidden input. Commands: /to <user>, /who, /room, /quit. Bot chats are not end-to-end encrypted.")}</div>
        {:else if botHow === "tg"}
        <div class="bots-note">{$t("This server speaks the Telegram Bot API too: a bot written for Telegram works here unchanged — give it this token and point the library at this server.")}</div>
        {#if sel.token}<div class="bot-cmd"><code>{$t("Telegram token")}</code><button class="bot-btn" onclick={() => copyTgToken(sel.username, sel.token)}>{$t("Copy")}</button></div>{/if}
        <div class="bot-cmd"><code>python-telegram-bot: .base_url("{tgBase}/bot")</code><button class="bot-btn" onclick={() => copyText(`.base_url("${tgBase}/bot")`, tr("Copied"))}>{$t("Copy")}</button></div>
        <div class="bot-cmd"><code>aiogram: TelegramAPIServer.from_base("{tgBase}")</code><button class="bot-btn" onclick={() => copyText(`TelegramAPIServer.from_base("${tgBase}")`, tr("Copied"))}>{$t("Copy")}</button></div>
        <div class="bot-cmd"><code>telegraf / grammY: apiRoot: "{tgBase}"</code><button class="bot-btn" onclick={() => copyText(`apiRoot: "${tgBase}"`, tr("Copied"))}>{$t("Copy")}</button></div>
        {:else}
<pre class="bot-api">Authorization: Bot TOKEN
GET  /v1/bot/me
     → {"{"} "username", "display_name" {"}"}
GET  /v1/bot/updates?after=ID&amp;timeout=25
     → [{"{"} "id", "from", "text", "ts" {"}"}]   (long poll, pass last id + 1)
POST /v1/bot/send   {"{"} "to": "alice", "text": "hi" {"}"}
     403 — they never wrote to the bot · 429 — 30/s per bot, 1/s per chat</pre>
        <div class="bots-note">{$t("Users start a bot by searching its @username; the first message is /start.")}</div>
        {/if}
      </section>
      <section class="group">
        <div class="bot-actions"><button class="bot-link danger" onclick={() => void deleteBot(sel).then(() => { if (!bots.some((x) => x.username === sel.username)) botSel = null; })}>{$t("Delete bot")}</button></div>
      </section>
      {/if}
      {/if}

      {#if section === "updates"}
      <section class="group">
        <div class="label">{$t("Updates")}</div>
        <div class="info-row"><span class="k">{$t("This build")}</span><span class="v mono">{BUILD.version || "—"}{BUILD_SHORT ? ` · ${BUILD_SHORT}` : ""} · {BUILD.channel}</span></div>
        <button class="toggle-row" onclick={() => updatePrefs.update((p) => ({ ...p, tester: !p.tester }))}>
          <div class="tr-text"><div class="tr-title">{$t("Tester")}</div><div class="tr-sub">{$t("Every new build installs by itself, pre-releases too. Off: releases only — they always install by themselves.")}</div></div>
          <span class="switch" class:on={$updatePrefs.tester}></span>
        </button>
        <div class="info-row">
          <span class="v">
            {#if $updateState.s === "checking"}{$t("Checking…")}
            {:else if $updateState.s === "none"}{$t("You have the newest build")}
            {:else if $updateState.s === "available" || $updateState.s === "downloading" || $updateState.s === "installing" || $updateState.s === "permission"}{$t("A new build is installing — see the card at the top")}
            {:else if $updateState.s === "error"}<span class="upd-err">{$updateState.error}</span>
            {/if}
          </span>
          <button class="mini-btn" onclick={() => checkUpdates(true)} disabled={$updateState.s === "checking" || $updateState.s === "downloading"}>{$t("Check now")}</button>
        </div>
        <div class="foot-note">{$t("The file is checked against the release's SHA-256 list before it's installed. On Android an update installs over the app only when both are signed with the same key.")}</div>
      </section>
      <section class="group">
        <div class="label">{$t("What's new")}</div>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, whatsNew: x.whatsNew === false }))}>
          <div class="tr-text"><div class="tr-title">{$t("Show what's new after updates")}</div><div class="tr-sub">{$t("A window with the release notes once after each update.")}</div></div>
          <span class="switch" class:on={$settings.whatsNew !== false}></span>
        </button>
        {#if NOTES.md}<button class="mini-btn" onclick={() => { closeSettings(); openWhatsNew(); }}>{$t("Open what's new")} · {NOTES.version}</button>{/if}
      </section>
      {/if}

      {#if section === "about"}
      <section class="group">
        <div class="label">{$t("Error reports")}</div>
        <button class="toggle-row" onclick={() => settings.update((x) => ({ ...x, reportErrors: x.reportErrors === false }))}>
          <div class="tr-text"><div class="tr-title">{$t("Send error reports")}</div>
            <div class="tr-sub">{$t("When something breaks, the developer and your server get the error, the app version and the device — never your messages. That's how bugs get fixed fast.")}</div></div>
          <span class="switch" class:on={$settings.reportErrors !== false}></span>
        </button>
        <button class="bot-link" onclick={() => void api.openExternal(GUIDE)}>{$t("What error codes mean ›")}</button>
      </section>
      <section class="group">
        <div class="label">{$t("About the app")}</div>
        <div class="about">
          <b>{$t("Aquamarine")}</b> {$t("— an end-to-end encrypted messenger.")} <span class="ab-ver">{BUILD.version || ""}</span><br />
          {$t("X3DH · Double Ratchet · ChaCha20-Poly1305 · your keys never leave this device.")}
        </div>
      </section>
      <section class="group">
        <div class="label">{$t("Links")}</div>
        {#each LINKS as l (l.id)}
          <button class="toggle-row ab-link" onclick={() => void api.openExternal(l.url).catch((e) => showToast(String(e)))}>
            <span class="ab-ic"><svg viewBox="0 0 24 24">{@html l.icon}</svg></span>
            <div class="tr-text"><div class="tr-title">{l.label}</div><div class="tr-sub">{$t(l.sub)} · {l.url.replace(/^https?:\/\//, "")}</div></div>
            <span class="ab-go">›</span>
          </button>
        {/each}
      </section>
      <section class="group">
        <button class="reset" onclick={reset}>{$t("Reset all settings to defaults")}</button>
      </section>
      {/if}

        </div>
      </div>

      <div class="foot">
        <button class="done" onclick={closeAll}>{$t("Done")}</button>
      </div>
    </div>
  </div>
{/if}
{#if $settingsOpen && qrSheetOpen && $info?.username}
  <MyQrSheet username={$info.username} uid={$info.uid ?? ""} server={$info.server_url ?? ""} name={$profile.display_name} onClose={() => (qrSheetOpen = false)} />
{/if}

<style>
  .radio-row { width: 100%; display: flex; align-items: center; gap: 12px; padding: 9px 4px; border: none; background: none; color: var(--fg); font: inherit; text-align: left; cursor: pointer; border-radius: calc(10px * var(--rk, 1)); }
  .radio-row:hover { background: var(--bg-hover); }
  .radio-row .rd { width: 18px; height: 18px; border-radius: 50%; border: 2px solid var(--fg-dim); flex-shrink: 0; position: relative; }
  .radio-row.on .rd { border-color: var(--accent); }
  .radio-row.on .rd::after { content: ""; position: absolute; inset: 3px; border-radius: 50%; background: var(--accent); }
  .radio-row .tr-text { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .tr-sub.mono { font-family: var(--font-mono); font-size: 11px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .st-top { display: flex; align-items: center; gap: 18px; margin: 4px 0 10px; }
  .st-top { flex-wrap: wrap; justify-content: center; }
  .st-side { display: flex; flex-direction: column; align-items: center; gap: 6px; }
  .st-cap { font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: .06em; color: var(--fg-dim); }
  .st-drill { margin: 4px 0 10px; padding: 10px 12px; border-radius: calc(12px * var(--rk, 1)); background: color-mix(in srgb, var(--c) 10%, var(--bg-input));
    border: 1px solid color-mix(in srgb, var(--c) 35%, transparent); animation: drill-in .2s ease-out; }
  @keyframes drill-in { from { opacity: 0; transform: translateY(-4px); } }
  .st-drill-h { display: flex; align-items: center; gap: 8px; margin-bottom: 6px; font-size: 13.5px; }
  .st-drill-h i { width: 10px; height: 10px; border-radius: 3px; background: var(--c); }
  .st-drill-h span { color: var(--fg-dim); flex: 1; } .st-drill-h .x { border: none; background: none; color: var(--fg-dim); font-size: 18px; cursor: pointer; }
  .st-drow { display: flex; align-items: center; gap: 10px; padding: 4px 0; font-size: 12.5px; }
  .st-dn { flex: 0 0 34%; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .st-dbar { flex: 1; height: 6px; border-radius: 3px; background: var(--bg-shell); overflow: hidden; }
  .st-dbar span { display: block; height: 100%; background: var(--c); border-radius: 3px; transition: width .3s; }
  .st-dv { color: var(--fg-dim); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .st-row { width: 100%; display: flex; align-items: center; gap: 10px; padding: 7px 4px; border: none; background: none; color: var(--fg); font: inherit; cursor: pointer; text-align: left; }
  .st-check { width: 18px; height: 18px; border-radius: 50%; display: grid; place-items: center; font-size: 11px; font-weight: 900; color: transparent; border: 2px solid var(--c); flex-shrink: 0; }
  .st-check.on { background: var(--c); color: #fff; }
  .st-name { flex: 1; font-size: 13.5px; } .st-name small { margin-left: 6px; color: var(--fg-dim); font-weight: 700; }
  .st-size { color: var(--accent); font-size: 12.5px; font-variant-numeric: tabular-nums; }
  .st-clear { width: 100%; margin-top: 8px; padding: 10px; border: none; border-radius: calc(12px * var(--rk, 1)); background: var(--accent); color: #06070C; font: inherit; font-weight: 800; cursor: pointer; }
  .st-clear:disabled { opacity: .45; cursor: default; }
  .pill-tag { font-size: 10px; font-weight: 800; padding: 1px 6px; border-radius: 5px; background: var(--accent); color: #06070C; margin-left: 6px; text-transform: uppercase; }
  .ava-row { display: flex; align-items: center; gap: 14px; margin: 8px 0; }
  .ava-ctl { flex: 1; min-width: 0; } .ava-head { display: flex; align-items: center; gap: 6px; font-size: 13.5px; }
  .ava-demo.ava-g { background: linear-gradient(135deg, #ff7cac, #7b5cff); } .ava-demo.ava-c { background: linear-gradient(135deg, #ffb067, #ff5f6d); }
  .ava-prev { display: flex; align-items: center; gap: 12px; margin: 6px 0 10px; }
  .ava-demo { width: 48px; height: 48px; flex-shrink: 0; display: grid; place-items: center; font-weight: 800; color: #fff; border-radius: var(--ava-r, 50%);
    background: linear-gradient(135deg, var(--accent), var(--accent-2)); }
  .host-first { display: flex; flex-direction: column; gap: 6px; padding: 12px; margin: 6px 0 10px; border-radius: calc(12px * var(--rk, 1));
    background: var(--accent-soft); border: 1px solid color-mix(in srgb, var(--accent) 30%, transparent); font-size: 13px; }
  .host-first-btns { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 4px; }
  .host-dir { font-size: 11.5px; color: var(--fg-dim); word-break: break-all; }
  .backdrop {
    position: fixed; inset: 0;
    background: rgba(6, 7, 12, 0.55);
    backdrop-filter: blur(4px);
    display: grid; place-items: center;
    z-index: 260; /* above the call overlay (250), below toasts (300) */
    animation: fade-in 0.15s ease-out;
    padding: 20px;
  }
  @keyframes fade-in { from { opacity: 0; } to { opacity: 1; } }
  .sz-grip { position: absolute; right: 2px; bottom: 2px; width: 18px; height: 18px; z-index: 5; cursor: nwse-resize; opacity: .5;
    background: linear-gradient(135deg, transparent 50%, var(--fg-dim) 50%, var(--fg-dim) 58%, transparent 58%, transparent 70%, var(--fg-dim) 70%, var(--fg-dim) 78%, transparent 78%); border-bottom-right-radius: 14px; }
  .sz-grip:hover { opacity: 1; }
  .sheet { position: relative; }
  @media (max-width: 720px) { .sz-grip { display: none; } }
  .sheet {
    width: min(940px, 96vw);
    height: min(680px, 90vh);
    display: flex; flex-direction: column;
    background: var(--bg-shell);
    border: 1px solid var(--border);
    border-radius: calc(16px * var(--rk, 1));
    box-shadow: 0 32px 80px -16px rgba(0, 0, 0, 0.6);
    overflow: hidden;
    animation: slide-up 0.22s ease-out;
  }
  :global(html.phone.wk-lowfx) .backdrop { animation: aq-fade var(--motion-quick) var(--ease-out); }
  :global(html.phone.wk-lowfx) .sheet { animation: aq-reveal var(--motion-screen) var(--ease-out); }
  .layout { flex: 1; display: grid; grid-template-columns: 290px 1fr; min-height: 0; }
  /* Telegram-mobile look: a profile card, then grouped rounded lists of
     rows with coloured icon tiles and chevrons. */
  .nav {
    border-right: 1px solid var(--border);
    padding: 14px 12px;
    display: flex; flex-direction: column; gap: 12px;
    overflow-y: auto;
    background: var(--bg-list);
  }
  .nav > * { flex-shrink: 0; }
  .me-card {
    display: flex; align-items: center; gap: 14px;
    padding: 12px; border-radius: calc(14px * var(--rk, 1)); border: none; cursor: pointer; text-align: left;
    background: var(--bg-surface); color: inherit;
  }
  .me-card:hover { background: var(--bg-hover); }
  .addon { display: flex; flex-direction: column; gap: 12px; }
  .ad-head { display: flex; align-items: center; gap: 14px; }
  .ad-ic { width: 56px; height: 56px; flex-shrink: 0; border-radius: calc(16px * var(--rk, 1)); display: grid; place-items: center; color: #fff;
    background: linear-gradient(135deg, #ff2d55, #af52de); box-shadow: 0 10px 24px -12px rgba(255,45,85,.7); }
  .ad-ic svg { width: 28px; height: 28px; }
  .ad-t { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .ad-t b { font-size: 18px; font-weight: 800; }
  .ad-t small { font-size: 12.5px; color: var(--fg-dim); }
  .addon.on .ad-t small { color: var(--accent); }
  .ad-btn { padding: 9px 18px; border: none; border-radius: calc(18px * var(--rk, 1)); background: var(--accent); color: #06070c; font: 700 14px var(--font-ui, inherit); cursor: pointer; }
  .ad-btn.off { background: var(--bg-input); color: var(--fg-muted); border: 1px solid var(--border-strong); }
  .ad-desc { margin: 0; font-size: 13.5px; line-height: 1.5; color: var(--fg-muted); }
  .ad-feats { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  .ad-feats li { display: flex; gap: 12px; align-items: flex-start; }
  .ad-feats li > span { width: 32px; height: 32px; flex-shrink: 0; border-radius: calc(10px * var(--rk, 1)); display: grid; place-items: center; background: var(--bg-input); font-size: 16px; }
  .ad-feats li div { display: flex; flex-direction: column; gap: 2px; }
  .ad-feats b { font-size: 13.5px; }
  .ad-feats small { font-size: 12px; color: var(--fg-dim); line-height: 1.4; }
  .ad-need { display: flex; flex-direction: column; gap: 4px; padding: 10px 12px; border-radius: calc(12px * var(--rk, 1)); background: var(--bg-input); font-size: 12.5px; color: var(--fg-muted); }
  .ad-need b { color: var(--fg); font-size: 13px; }
  .ad-need a { color: var(--accent); text-decoration: none; font-weight: 600; }
  .nav-search { display: flex; align-items: center; gap: 8px; height: 38px; padding: 0 12px; border-radius: calc(19px * var(--rk, 1)); background: var(--bg-surface); color: var(--fg-dim); }
  .nav-search svg { width: 17px; height: 17px; flex-shrink: 0; }
  .nav-search input { flex: 1; min-width: 0; border: none; outline: none; background: transparent; color: var(--fg); font: 14px var(--font-ui, inherit); }
  .nav-search button { border: none; background: transparent; color: var(--fg-dim); font-size: 18px; cursor: pointer; }
  .nav-sub { display: none; font-size: 12px; font-weight: 400; color: var(--fg-dim); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .nav-none { padding: 18px; text-align: center; font-size: 13px; color: var(--fg-dim); }
  .list-head { position: relative; }
  .list-head .more { display: grid; place-items: center; width: 34px; height: 34px; margin-left: auto; border: none; border-radius: 50%; background: transparent; color: var(--fg-muted); }
  .list-head .more svg { width: 20px; height: 20px; }
  .nm-veil { position: fixed; inset: 0; z-index: 30; }
  .nm { position: absolute; right: 8px; top: 44px; z-index: 31; min-width: 200px; padding: 6px; border-radius: calc(14px * var(--rk, 1)); background: var(--bg-surface); border: 1px solid var(--border-strong);
    box-shadow: 0 18px 40px -14px rgba(0,0,0,.8); display: flex; flex-direction: column; animation: nm-in .18s cubic-bezier(.2,.9,.3,1.1); transform-origin: top right; }
  @keyframes nm-in { from { opacity: 0; transform: scale(.92); } }
  .nm button { padding: 11px 12px; border: none; background: transparent; color: var(--fg); text-align: left; font: 500 14.5px var(--font-ui, inherit); border-radius: calc(9px * var(--rk, 1)); }
  .nm button:active { background: var(--bg-hover); }
  .nm .danger { color: var(--danger); }
  /* Phones (Telegram): a QR button and a search/⋮ pill on top; the profile
     in the middle with no card under it — a big avatar with a camera, the
     name, "phone • @name"; my banner faintly behind, if I have one. */
  /* The avatar rises between the buttons (the card pulls up under the bar):
     the bar lets taps through except on its buttons. */
  :global(html.phone) .list-head { padding: 0 0 2px; z-index: 2; pointer-events: none; }
  :global(html.phone) .list-head > * { pointer-events: auto; }
  .tg-pill .more { margin-left: 0; width: 38px; height: 38px; color: var(--fg); }
  .tg-round { width: 44px; height: 44px; border-radius: 50%; border: none; display: grid; place-items: center; background: var(--bg-surface); color: var(--fg); flex-shrink: 0; }
  .tg-round svg { width: 22px; height: 22px; }
  .tg-pill { display: flex; align-items: center; gap: 2px; margin-left: auto; padding: 0 4px; height: 44px; border-radius: 22px; background: var(--bg-surface); }
  .tg-pill button { width: 38px; height: 38px; display: grid; place-items: center; border: none; border-radius: 50%; background: transparent; color: var(--fg); margin: 0; }
  .tg-pill button svg { width: 21px; height: 21px; }
  .tg-pill button[aria-pressed="true"] { color: var(--accent); }
  :global(html.phone) .nav-search:not(.open) { display: none; }
  :global(html.phone) .me-card { position: relative; gap: 12px; padding: 14px 16px; overflow: hidden; text-align: left; }
  .me-banner { position: absolute; inset: 0; background-size: cover; background-position: center; opacity: .2; pointer-events: none; }
  :global(html:not(.phone)) .me-banner { display: none; }
  :global(html.phone) .me-card > :not(.me-banner) { position: relative; }
  :global(html.phone) .me-card .me-ava { width: 60px; height: 60px; font-size: 24px; }
  :global(html.phone) .me-card .me-name { font-size: 19px; font-weight: 700; }
  .profile-details { background: var(--bg-surface); overflow: hidden; border-radius: calc(12px * var(--rk, 1)); }
  .profile-details button { display: grid; gap: 3px; padding: 10px 16px; width: 100%; color: var(--fg); background: transparent; border: 0; text-align: left; font: inherit; }
  .profile-details button + button { border-top: 1px solid var(--border); }
  .profile-details small { color: var(--fg-muted); font-size: 12px; }
  .profile-details span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  :global(html.phone) .nav-item { min-height: 50px; }
  :global(html.phone) .nav-item + .nav-item { border-top: 1px solid var(--border); }
  :global(html.phone) .nav-item .tile { color: var(--accent); background: var(--accent-soft) !important; }
  :global(html.phone) .nav-sub { display: block; }
  :global(html.phone) .nav-lbl { display: flex; flex-direction: column; gap: 1px; min-width: 0; }
  .me-ava {
    position: relative; width: 58px; height: 58px; border-radius: var(--ava-r, 50%); flex-shrink: 0;
    display: grid; place-items: center; font-size: 22px; font-weight: 800; color: rgba(6, 7, 12, 0.85); overflow: hidden;
  }
  .me-ava img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .me-text { display: flex; flex-direction: column; min-width: 0; }
  .me-name { font-size: 16px; font-weight: 800; color: var(--fg); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .me-sub { font-size: 12.5px; color: var(--fg-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .me-online { font-size: 12px; color: var(--accent); }
  .me-online.off { color: var(--fg-dim); }
  .warn-note { color: #ffb454; }
  .pass-code { display: block; font-family: var(--font-mono, ui-monospace, monospace); font-size: 11.5px; word-break: break-all; user-select: all; margin-bottom: 6px; }
  .nav-caption { margin: 4px 10px 6px; color: var(--fg-muted); font-size: 12px; font-weight: 650; }
  .nav-group { background: var(--bg-surface); border-radius: calc(14px * var(--rk, 1)); overflow: hidden; }
  .adv-toggle .nav-lbl { display: flex; flex-direction: column; gap: 1px; }
  .adv-sub { font-size: 11.5px; color: var(--fg-dim); font-weight: 400; }
  .adv-sw { width: 34px; height: 20px; border-radius: calc(10px * var(--rk, 1)); background: var(--bg-hover); border: 1px solid var(--border-strong); position: relative; flex-shrink: 0; transition: background 0.15s; }
  .adv-sw::after { content: ""; position: absolute; top: 2px; left: 2px; width: 14px; height: 14px; border-radius: 50%; background: var(--fg-muted); transition: transform 0.15s, background 0.15s; }
  .adv-sw.on { background: var(--accent); border-color: transparent; }
  .adv-sw.on::after { transform: translateX(14px); background: #fff; }
  .nav-item {
    width: 100%;
    display: flex; align-items: center; gap: 12px;
    padding: 8px 12px;
    background: transparent; border: none;
    color: var(--fg); cursor: pointer;
    font-size: 14px; font-weight: 500; text-align: left;
    position: relative;
  }
  .nav-item { transition: background-color 140ms ease; }
  .nav-item:hover, .nav-item:active { background: var(--bg-hover); }
  .nav-item.active { background: var(--accent-soft); }
  .nav-item.active .nav-lbl { color: var(--accent); font-weight: 700; }
  .tile {
    width: 28px; height: 28px; border-radius: calc(8px * var(--rk, 1)); flex-shrink: 0;
    display: grid; place-items: center; color: #fff;
  }
  .tile :global(svg) { width: 16px; height: 16px; }
  .nav-lbl { flex: 1; }
  .nav-hint { font-size: 11.5px; color: var(--fg-dim); }
  .chev { color: var(--fg-dim); font-size: 18px; line-height: 1; }
  .content { overflow-y: auto; overflow-x: hidden; padding: 0 0 14px; }
  .content .head { position: sticky; top: 0; z-index: 2; background: var(--bg-shell); }
  .mini-btn {
    flex-shrink: 0; border: 1px solid var(--border-strong); background: var(--bg-input); color: var(--fg);
    border-radius: calc(8px * var(--rk, 1)); padding: 4px 10px; font-size: 12px; font-weight: 600; cursor: pointer;
  }
  .mini-btn.primary { background: var(--accent); color: #06070C; border-color: transparent; }
  .mini-btn:disabled { opacity: 0.6; }
  .foot-note { font-size: 12px; color: var(--fg-dim); line-height: 1.55; margin-top: 8px; }
  .foot-note code { font-size: 11px; }
  .lang-row {
    display: flex; align-items: center; gap: 12px; width: 100%; padding: 10px 8px; border-radius: calc(10px * var(--rk, 1));
    background: none; border: none; color: var(--fg); font: inherit; text-align: left; cursor: pointer;
  }
  .lang-row:hover { background: var(--bg-hover); }
  .lang-radio { width: 18px; height: 18px; border-radius: 50%; border: 2px solid var(--fg-dim); position: relative; flex-shrink: 0; }
  .lang-radio.on { border-color: var(--accent); }
  .lang-radio.on::after { content: ""; position: absolute; inset: 3px; border-radius: 50%; background: var(--accent); box-shadow: 0 0 8px var(--accent-glow); }
  .lang-text { display: flex; flex-direction: column; }
  .lang-native { font-size: 14px; font-weight: 700; }
  .lang-name { font-size: 12px; color: var(--fg-dim); }
  .danger-row {
    width: 100%; text-align: left; background: transparent; border: none; cursor: pointer;
    color: #ff6b6b; font-size: 14px; font-weight: 600; padding: 4px 0;
  }
  .rp-row { display: flex; gap: 8px; flex-wrap: wrap; }
  .rp-cell { width: 36px; height: 36px; display: grid; place-items: center; font-size: 26px; }
  .rp-import { display: flex; gap: 8px; margin-top: 10px; }
  .txt {
    flex: 1; min-width: 0; background: var(--bg-input); color: var(--fg);
    border: 1px solid var(--border); border-radius: calc(8px * var(--rk, 1)); padding: 7px 9px; font-size: 13px;
  }
  @keyframes slide-up {
    from { opacity: 0; transform: translateY(12px); }
    to   { opacity: 1; transform: translateY(0); }
  }
  .head {
    display: flex; align-items: center; justify-content: space-between;
    padding: 14px 18px; border-bottom: 1px solid var(--border);
  }
  .head h2 { margin: 0; font-size: 15.5px; font-weight: 700; letter-spacing: -0.01em; }
  .head-title { display: flex; align-items: center; gap: 10px; flex: 1; min-width: 0; }
  .head-title h2 { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .phone-only { display: none; }
  .back {
    width: 36px; height: 36px; margin-left: -8px; flex-shrink: 0;
    background: transparent; border: none; border-radius: calc(10px * var(--rk, 1));
    color: var(--accent); cursor: pointer; align-items: center; justify-content: center;
  }
  .back svg { width: 24px; height: 24px; }
  .back:hover { background: var(--bg-hover); }
  .list-head { align-items: center; justify-content: space-between; padding: 2px 4px 0; }

  /* ---- Phone: one screen at a time (list, or the open section) ---- */
  @media (max-width: 720px) {
    .backdrop { padding: 0; background: transparent; backdrop-filter: none; }
    .sheet {
      width: 100vw !important; height: 100% !important; border: none; border-radius: 0; box-shadow: none;
      padding: var(--sat, env(safe-area-inset-top, 0px)) var(--sar, env(safe-area-inset-right, 0px))
               var(--sab, env(safe-area-inset-bottom, 0px)) var(--sal, env(safe-area-inset-left, 0px));
      box-sizing: border-box;
    }
    .layout { grid-template-columns: minmax(0,1fr); grid-template-rows: minmax(0,1fr); position: relative; overflow: hidden; }
    .layout > :is(.nav,.content) { grid-area: 1 / 1; min-width: 0; min-height: 0; }
    .layout > .content { position: relative; z-index: 1; background: var(--bg-shell); }
    .nav { border-right: none; padding: 12px 12px 20px; }
    .nav-item { padding: 9px 12px; font-size: 14.5px; }
    .nav-item.active { background: transparent; }
    .nav-item.active .nav-lbl { color: var(--fg); font-weight: 500; }
    .tile { width: 28px; height: 28px; }
    .phone-only { display: flex; }
    .sheet:not(.detail) .content { display: none; }
    /* Keep the actual prior page laid out underneath. During Back the
       content slides over its sibling instead of exposing an empty surface. */
    .sheet.detail .nav { position: relative; z-index: 0; pointer-events: none; }
    :global(html.phone.wk-lowfx) .sheet.detail .content {
      animation: aq-reveal var(--motion-quick) var(--ease-out);
    }
    .sheet .foot { display: none; }
    .head { padding: 10px 12px; gap: 6px; }
    .head h2 { font-size: 16px; font-weight: 650; }
    .content .head { min-height: 52px; box-sizing: border-box; background: var(--bg-surface); }
    .content .head-title .tile, .content .head > .close { display: none; }
    .content > :global(.group) {
      margin: 0 0 7px;
      padding: 0 16px 7px;
      border-radius: 0;
    }
    .content > :global(.group > .label) {
      min-height: 35px;
      box-sizing: border-box;
      display: flex;
      align-items: center;
      gap: 6px;
      margin: 0 -16px;
      padding: 7px 16px;
      background: var(--bg-shell);
      color: var(--fg-muted);
      font-size: 12px;
      font-weight: 600;
    }
    .content > :global(.group > .toggle-row) { min-height: 48px; border-radius: 0; }
    .content > :global(.group > .toggle-row + .toggle-row) {
      border-top: 1px solid color-mix(in srgb, var(--border) 65%, transparent);
    }
    .content > :global(.group > .foot-note) { color: var(--fg-muted); }
    .content { padding-bottom: max(16px, env(safe-area-inset-bottom, 0px)); }
    .nav { padding-bottom: max(20px, env(safe-area-inset-bottom, 0px)); }
  }
  .close {
    width: 30px; height: 30px;
    background: transparent; border: 1px solid var(--border);
    border-radius: calc(8px * var(--rk, 1)); color: var(--fg-dim);
    font-size: 18px; line-height: 1; cursor: pointer;
  }
  .close:hover { color: var(--fg); background: var(--bg-hover); }


  /* ---- Appearance: controls on the left, a live chat preview on the right ---- */
  @media (min-width: 721px) {
    .sheet.wide:not(.sized) { width: min(1220px, 97vw); height: min(800px, 93vh); }
  }
  .ap-split { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 330px); grid-template-areas: "tabs preview" "controls preview";
    grid-template-rows: auto 1fr; gap: 8px 16px; align-items: start; padding: 12px 16px 0; box-sizing: border-box; }
  .ap-split .group { margin-inline: 0; min-width: 0; }
  .ap-tabs { grid-area: tabs; min-width: 0; position: sticky; top: var(--settings-head, 0px); z-index: 1; display: flex; gap: 6px; overflow-x: auto; padding: 8px 4px; margin: 0 0 8px; background: var(--bg-shell); scrollbar-width: none; }
  .ap-tabs button { flex: 0 0 auto; padding: 7px 11px; border: 1px solid var(--border); border-radius: 999px; background: var(--bg-surface); color: var(--fg); font-size: 12px; text-decoration: none; }
  .ap-tabs button[aria-pressed="true"] { color: var(--accent); border-color: var(--accent); }
  .ap-controls { grid-area: controls; min-width: 0; overflow-anchor: none; }
  .ap-preview { grid-area: preview; min-width: 0; position: sticky; top: var(--settings-head, 0px); display: flex; flex-direction: column; gap: 8px; }
  .mesh-ways { display: flex; flex-wrap: wrap; gap: 8px; margin: 8px 0 0; }
  .mesh-way { display: inline-flex; align-items: center; gap: 7px; padding: 6px 11px; border-radius: 999px; font-size: 12.5px; color: var(--fg-muted); background: var(--bg-input); border: 1px solid var(--border); }
  .mesh-way.on { color: var(--fg); border-color: color-mix(in srgb, var(--accent) 40%, transparent); }
  .mesh-row { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 14px; margin: 10px 0 4px; padding: 12px 14px; border-radius: calc(14px * var(--rk, 1)); background: var(--bg-input); border: 1px solid var(--border); }
  .mesh-big { font-size: 28px; font-weight: 800; color: var(--accent); min-width: 36px; text-align: center; font-variant-numeric: tabular-nums; }
  .mesh-txt { flex: 1 1 140px; min-width: 0; }
  @media (max-width: 520px) { .mesh-btn { flex: 1 1 100%; } }
  .mesh-btn { border: none; border-radius: calc(10px * var(--rk, 1)); padding: 9px 14px; background: var(--accent); color: #06070C; font: inherit; font-size: 13px; font-weight: 700; cursor: pointer; white-space: nowrap; }
  .mesh-btn:disabled { opacity: .5; cursor: default; }
  .mesh-log { display: flex; align-items: center; gap: 10px; padding: 8px 16px; font-size: 13px; }
  .mesh-who { font-weight: 600; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mesh-what { color: var(--fg-muted); flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mesh-when { color: var(--fg-dim); font-size: 12px; white-space: nowrap; }
  .ap-div { display: flex; align-items: center; gap: 12px; margin: 26px 16px 4px; scroll-margin-top: 64px; }
  .ap-div::before, .ap-div::after { content: ""; flex: 1; height: 1px; background: linear-gradient(90deg, transparent, var(--border-strong), transparent); }
  .ap-div span { font-size: 11px; font-weight: 800; letter-spacing: 0.08em; text-transform: uppercase; color: var(--fg-muted); }
  .pv-card.full { position: fixed; inset: 0; z-index: 10090; height: auto; border: none; border-radius: 0;
    padding-top: var(--sat, env(safe-area-inset-top, 0px)); padding-bottom: var(--sab, env(safe-area-inset-bottom, 0px)); animation: pv-in .25s cubic-bezier(.22,1,.36,1); }
  @keyframes pv-in { from { opacity: 0; transform: scale(.97); } }
  .pv-card.full .pv-msgs { overflow-y: auto; justify-content: flex-start; padding-bottom: 16px; }
  .pv-card.full .pv-msgs > :first-child { margin-top: auto; }
  .pv-full, .pv-x { margin-left: auto; width: 34px; height: 34px; border: none; border-radius: 50%; background: transparent; color: var(--fg-muted); display: grid; place-items: center; cursor: pointer; flex-shrink: 0; }
  .pv-x { margin-left: 0; }
  .pv-full:hover, .pv-x:hover { background: var(--bg-hover); color: var(--fg); }
  .pv-full svg, .pv-x svg { width: 18px; height: 18px; }
  .pv-media { position: relative; max-width: 62%; border-radius: var(--bubble-r, 14px); overflow: hidden; border: 1px solid var(--border); flex-shrink: 0; }
  .pv-media.in { align-self: flex-start; }
  .pv-media.out { align-self: flex-end; }
  .pv-photo { width: 190px; max-width: 100%; aspect-ratio: 4 / 3; position: relative;
    background: radial-gradient(circle at 70% 30%, color-mix(in srgb, var(--accent-2) 70%, transparent), transparent 55%), linear-gradient(160deg, var(--accent), color-mix(in srgb, var(--accent) 30%, var(--bg-shell))); }
  .pv-video { aspect-ratio: 16 / 10; background: linear-gradient(200deg, color-mix(in srgb, var(--accent-2) 60%, var(--bg-shell)), var(--bg-shell)); }
  .pv-gif { width: 150px; aspect-ratio: 1 / 1; background: conic-gradient(from 0deg, var(--accent), var(--accent-2), var(--accent)); animation: pv-spin 6s linear infinite; }
  @keyframes pv-spin { to { filter: hue-rotate(360deg); } }
  .pv-play { position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%); width: 40px; height: 40px; border-radius: 50%; display: grid; place-items: center; color: var(--fg); background: color-mix(in srgb, var(--bg-shell) 60%, transparent); }
  .pv-play svg { width: 20px; height: 20px; margin-left: 2px; }
  .pv-dur { position: absolute; left: 6px; top: 6px; font-size: 10px; font-weight: 700; color: var(--fg); background: color-mix(in srgb, var(--bg-shell) 60%, transparent); padding: 1px 6px; border-radius: calc(8px * var(--rk, 1)); }
  .pv-t.pv-on { position: absolute; right: 6px; bottom: 6px; float: none; margin: 0; color: var(--fg); background: color-mix(in srgb, var(--bg-shell) 55%, transparent); padding: 1px 6px; border-radius: calc(8px * var(--rk, 1)); }
  .pv-emoji { align-self: flex-start; font-size: 34px; line-height: 1.1; }
  .pv-voice { display: flex; align-items: center; gap: 8px; }
  .pv-vplay { width: 28px; height: 28px; border-radius: 50%; display: grid; place-items: center; color: var(--bg-shell); background: var(--accent); flex-shrink: 0; }
  .pv-vplay svg { width: 14px; height: 14px; margin-left: 2px; }
  .pv-wave { display: flex; align-items: center; gap: 2px; height: 18px; }
  .pv-wave i { width: 2.5px; border-radius: 2px; background: var(--accent); opacity: .8; }
  .pv-voice .pv-t { float: none; margin: 0 0 0 4px; white-space: nowrap; }
  .pv-reacts { display: flex; gap: 4px; clear: both; padding-top: 4px; }
  .pv-react { font-size: 11px; padding: 1px 7px; border-radius: 999px; background: var(--bg-hover); color: var(--fg); }
  .pv-react.mine { background: var(--accent-soft); color: var(--accent); }
  .pv-file { display: flex; align-items: center; gap: 9px; }
  .pv-fic { width: 32px; height: 32px; border-radius: calc(8px * var(--rk, 1)); display: grid; place-items: center; color: var(--accent); background: var(--accent-soft); flex-shrink: 0; }
  .pv-fic svg { width: 17px; height: 17px; }
  .pv-fn { display: flex; flex-direction: column; min-width: 0; }
  .pv-fn small { color: var(--fg-dim); font-size: 0.85em; }
  .pv-file .pv-t { float: none; margin: 0 0 0 6px; align-self: flex-end; }
  .pv-card { border: 1px solid var(--border-strong); border-radius: calc(16px * var(--rk, 1)); overflow: hidden; background: var(--bg-shell); display: flex; flex-direction: column; height: min(560px, calc(93vh - 140px)); }
  .pv-head { display: flex; align-items: center; gap: 10px; padding: 10px 12px; background: var(--bg-list); border-bottom: 1px solid var(--border); }
  .pv-ava { width: 32px; height: 32px; border-radius: var(--ava-r, 50%); display: grid; place-items: center; font-weight: 800; font-size: 14px; color: #06070C; background: linear-gradient(135deg, var(--accent), var(--accent-2)); }
  .pv-meta { display: flex; flex-direction: column; line-height: 1.2; }
  .pv-meta b { font-size: 13.5px; color: var(--fg); }
  .pv-meta span { font-size: 11px; color: var(--accent); }
  .pv-stage { position: relative; flex: 1; min-height: 0; isolation: isolate; overflow: hidden; }
  .pv-wall { position: absolute; inset: 0; z-index: 0; background: var(--chat-wallpaper, transparent); }
  .pv-msgs { position: relative; z-index: 1; height: 100%; box-sizing: border-box; padding: 12px 10px; display: flex; flex-direction: column; justify-content: flex-end; gap: 4px; font-size: calc(13px * var(--font-scale, 1)); }
  .pv-date { align-self: center; font-size: 10.5px; font-weight: 700; text-transform: uppercase; color: var(--fg-muted); background: color-mix(in srgb, var(--bg-shell) 70%, transparent); padding: 3px 10px; border-radius: 999px; margin-bottom: 4px; }
  .pv-b { max-width: 82%; padding: calc(7px * var(--density, 1)) 10px; line-height: 1.4; color: var(--fg); background: var(--bg-bubble-in); border: 1px solid var(--border); border-radius: var(--bubble-r, 14px); word-wrap: break-word; }
  .pv-b.in { align-self: flex-start; }
  .pv-b.in.first { border-top-left-radius: 4px; }
  .pv-b.out { align-self: flex-end; background: linear-gradient(135deg, color-mix(in srgb, var(--accent) 16%, transparent), color-mix(in srgb, var(--accent-2) 14%, transparent)), var(--bg-bubble-in); border-color: color-mix(in srgb, var(--accent) 22%, transparent); }
  .pv-b.out.first { border-top-right-radius: 4px; margin-top: 6px; }
  .pv-b a { color: var(--accent); }
  .pv-b code { font-family: var(--font-mono, monospace); font-size: 0.9em; background: var(--bg-hover); padding: 0 4px; border-radius: calc(4px * var(--rk, 1)); }
  .pv-t {
    display: inline-flex; align-items: center; gap: 2px; flex: none; float: right;
    margin: 4px 0 0 8px; color: var(--fg-dim); font-size: 10px;
    line-height: 15px; white-space: nowrap; font-variant-numeric: tabular-nums;
  }
  .pv-receipt { display: flex; align-items: center; color: var(--accent); }
  .pv-receipt :global(svg) { display: block; width: 21px; height: 15px; }
  .pv-t.pv-on .pv-receipt { color: inherit; }
  .pv-b.out .pv-t { color: var(--accent); opacity: 0.85; }
  .pv-reply { display: block; border-left: 3px solid var(--accent); padding: 2px 8px; margin-bottom: 4px; border-radius: calc(4px * var(--rk, 1)); background: var(--accent-soft); font-size: 0.9em; color: var(--fg-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .pv-reply b { display: block; color: var(--accent); font-size: 0.92em; }
  .pv-sticker { align-self: flex-start; font-size: calc(var(--sticker-size, 128px) * 0.42); line-height: 1; margin-top: 4px; }
  .pv-foot { display: flex; align-items: center; gap: 8px; padding: 9px 10px; border-top: 1px solid var(--border); background: var(--bg-list); }
  .pv-field { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12px; color: var(--fg-dim); background: var(--bg-input); border: 1px solid var(--border); border-radius: calc(10px * var(--rk, 1)); padding: 7px 10px; }
  .pv-note { text-align: center; font-size: 11.5px; color: var(--fg-dim); }
  @media (max-width: 1080px) {
    .ap-split { grid-template-columns: minmax(0, 1fr); grid-template-rows: auto auto 1fr; grid-template-areas: "preview" "tabs" "controls"; }
    .ap-preview { position: static; margin: 0; }
    .pv-card { height: min(240px, 38dvh); }
    .pv-card:not(.full) .pv-msgs > :not(.compact-sample) { display: none; }
    .pv-card:not(.full) .pv-reply { display: none; }
    .pv-card:not(.full) .pv-msgs { justify-content: center; padding-block: 6px; }
    .pv-card:not(.full) .pv-b.out.first { margin-top: 0; }
    .pv-note { display: none; }
  }
  .ap-controls :global(.acc.open > :nth-child(2)) { animation: sec-in 160ms var(--ease-out); }
  @keyframes sec-in { from { opacity: 0; transform: translateY(3px); } }
  :global(html.wk-lowfx) .ap-controls :global(.acc.open > :nth-child(2)) { animation: none; }
  @media (prefers-reduced-motion: reduce) { .ap-controls :global(.acc.open > :nth-child(2)) { animation: none; } }
  /* Global inside the panel: sections drawn by child components
     (NetworkSettings, VoiceVideoSettings) look like the rest. */
  /* Icon, then the text from the left edge, the arrow at the far right. */
  .ab-link { gap: 12px; }
  .ab-link .tr-text { flex: 1; }
  .ab-ic { width: 34px; height: 34px; border-radius: calc(10px * var(--rk, 1)); background: var(--bg-input); display: grid; place-items: center; color: var(--fg); flex-shrink: 0; }
  .ab-ic svg { width: 19px; height: 19px; }
  .ab-go { color: var(--fg-dim); font-size: 20px; }
  .ab-ver { color: var(--fg-dim); font-size: 12px; }
  .pw-scale { display: flex; justify-content: space-between; font-size: 13px; color: var(--fg-muted); margin: 2px 0 6px; }
  .pw-scale .mid { color: var(--accent); font-weight: 600; }
  .pw-dim { opacity: .55; }
  .label .pill-tag.on { background: var(--accent); color: #06070C; }
  .content :global(.group), .group {
    margin: 12px 16px 0;
    padding: 12px 16px 14px;
    background: var(--bg-surface);
    border-radius: calc(14px * var(--rk, 1));
  }
  .content :global(.group > .label), .label {
    font-size: 12px;
    font-weight: 700;
    color: var(--accent);
    margin-bottom: 10px;
  }

  .row { display: flex; align-items: center; gap: 14px; margin-bottom: 10px; }
  .row:last-child { margin-bottom: 0; }
  .row-label.st-model { flex: 1; min-width: 0; }
  .row-label { flex: 0 0 90px; color: var(--fg-muted); font-size: 13px; }

  .range { display: flex; align-items: center; gap: 10px; flex: 1; }
  .range input[type="range"] {
    flex: 1;
    accent-color: var(--accent);
  }
  .range-val { min-width: 42px; text-align: right; font-variant-numeric: tabular-nums; color: var(--fg-muted); font-size: 12px; }

  .walls {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 8px;
  }
  .wall {
    display: flex; flex-direction: column; align-items: center; gap: 6px;
    padding: 4px;
    background: transparent;
    border: 1px solid transparent;
    border-radius: calc(10px * var(--rk, 1));
    cursor: pointer;
    color: var(--fg-muted);
    transition: all 0.12s ease;
  }
  .wall:hover { color: var(--fg); }
  .wall.active {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent);
  }
  .wall-swatch {
    width: 100%;
    aspect-ratio: 4 / 3;
    border-radius: calc(8px * var(--rk, 1));
    border: 1px solid var(--border);
    background-size: cover;
    background-position: center;
    display: grid; place-items: center;
  }
  .wall-swatch.custom { border-style: dashed; }
  .wall-mark {
    font-size: 20px;
    font-weight: 300;
    color: var(--fg-dim);
  }
  .wall-name {
    font-size: 10.5px;
    font-weight: 600;
    text-align: center;
  }

  .theme-pages { display:flex; overflow-x:auto; scroll-snap-type:x mandatory; overscroll-behavior-x:contain; scrollbar-width:none; }
  .themes { display:grid; flex:0 0 100%; grid-template-columns:repeat(3,minmax(0,1fr)); grid-template-rows:repeat(2,1fr); gap:8px; scroll-snap-align:start; scroll-snap-stop:always; }
  .themes .theme-card { min-width:0; width:100%; }
  .themes .tc-name { max-width:100%; text-overflow:ellipsis; overflow:hidden; white-space:nowrap; }
  .theme-dots { display:flex; justify-content:center; }
  .theme-dots button { display:grid; place-items:center; width:28px; height:32px; border:0; background:transparent; }
  .theme-dots button::after { content:""; width:7px; height:7px; border-radius:50%; background:var(--fg-dim); }
  .theme-dots button[aria-pressed=true]::after { background:var(--accent); transform:scale(1.3); }
  .pack-options { display:grid; gap:6px; }
  .pack-options button { display:flex; justify-content:space-between; align-items:center; min-height:46px; border-radius:14px; padding:8px 12px; color:var(--fg); background:var(--bg-surface); border:1px solid var(--border); }
  .pack-options button[aria-pressed=true] { border-color:var(--accent); background:var(--accent-soft); }
  .pack-options span { display:flex; gap:6px; font-size:20px; }
  .pack-options .emoji-font-option { gap:8px; text-align:left; min-height:58px; }
  .pack-options .emoji-font-name { display:flex; flex-direction:column; font-size:14px; flex:1; min-width:0; gap:3px; }
  .emoji-font-name small { color:var(--fg-muted); font-size:11px; font-weight:400; }
  .pack-options .emoji-font-sample { font-size:18px; white-space:nowrap; flex-shrink:0; display:block; }
  .pack-options .emoji-font-radio { width:18px; height:18px; border:2px solid var(--fg-dim); border-radius:50%; flex:0 0 18px; box-sizing:border-box; display:grid; place-items:center; }
  .emoji-font-option[aria-pressed="true"] .emoji-font-radio { border-color:var(--accent); }
  .emoji-font-option[aria-pressed="true"] .emoji-font-radio:after { content:""; width:8px; height:8px; border-radius:50%; background:var(--accent); }
  .emoji-font-option:disabled { opacity:.6; cursor:default; }
  @media (max-width:390px) { .pack-options .emoji-font-sample {font-size:15px; word-spacing:-1px;} }
  .pack-options :global(.am) { width:24px; height:24px; flex:0 0 24px; }
  :global(html.phone) .tc-prev { height: 70px; }
  .acc-row { display: flex; flex-wrap: wrap; gap: 10px; padding: 12px 2px 4px; }
  .acc-dot { width: 32px; height: 32px; border-radius: 50%; border: none; padding: 0; cursor: pointer; background: linear-gradient(135deg, var(--pa), var(--pb));
    box-shadow: 0 0 0 2px var(--bg-shell), 0 0 0 2px transparent; transition: box-shadow .15s, transform .15s; }
  .acc-dot.on { box-shadow: 0 0 0 3px var(--bg-shell), 0 0 0 5px var(--pa); transform: scale(.9); }
  .theme-card {
    display: flex; flex-direction: column; gap: 6px; padding: 6px;
    border: 1.5px solid var(--border); border-radius: calc(12px * var(--rk, 1)); background: transparent;
    color: var(--fg-muted); cursor: pointer; text-align: left;
  }
  .theme-card:hover { border-color: var(--border-strong); color: var(--fg); }
  .theme-card.active { border-color: var(--accent); color: var(--accent); background: var(--accent-soft); }
  .tc-prev {
    position: relative; display: block; height: 58px; border-radius: calc(8px * var(--rk, 1)); overflow: hidden;
    background: var(--s); border: 1px solid rgba(127, 127, 127, 0.18);
  }
  .tc-prev i { position: absolute; display: block; border-radius: calc(6px * var(--rk, 1)); }
  .tc-l { left: 0; top: 0; bottom: 0; width: 28%; border-radius: 0 !important; background: var(--l); }
  .tc-in { left: 34%; top: 12px; width: 44%; height: 12px; background: var(--b); }
  .tc-out { right: 8%; top: 32px; width: 40%; height: 12px; background: color-mix(in srgb, var(--a) 55%, var(--s)); }
  .tc-name { font-size: 11.5px; font-weight: 700; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .snd-list { display: flex; flex-direction: column; gap: 2px; }
  .snd { display: flex; align-items: center; gap: 4px; border-radius: calc(9px * var(--rk, 1)); }
  .snd.on { background: var(--accent-soft); }
  .snd-pick { flex: 1; display: flex; align-items: center; gap: 10px; padding: 7px 8px; border: none; background: none; color: var(--fg); font: inherit; font-size: 13.5px; cursor: pointer; text-align: left; }
  .snd-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .snd-tag { font-size: 10.5px; font-weight: 700; color: var(--accent); }
  .icon-btn {
    flex: 0 0 30px; height: 30px; display: grid; place-items: center;
    border: none; border-radius: calc(8px * var(--rk, 1)); background: transparent; color: var(--fg-muted); cursor: pointer; font-size: 12px;
  }
  .icon-btn:hover { background: var(--bg-hover); color: var(--fg); }
  .sel {
    flex: 1; min-width: 0; height: 32px; padding: 0 8px; border-radius: calc(8px * var(--rk, 1));
    border: 1px solid var(--border); background: var(--bg-input); color: var(--fg); font: inherit; font-size: 13px;
  }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .share-row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .share-row .txt { flex: 1 1 160px; height: 32px; box-sizing: border-box; }
  .share-row .mini-btn, .rp-import .mini-btn { height: 32px; box-sizing: border-box; }
  .rp-import .txt { height: 32px; box-sizing: border-box; }
  .palettes {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 8px;
  }
  .palette {
    display: flex; align-items: center; gap: 10px;
    padding: 9px 12px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: calc(10px * var(--rk, 1));
    cursor: pointer;
    transition: all 0.12s ease;
    color: var(--fg);
    text-align: left;
  }
  .palette:hover { border-color: var(--border-strong); }
  .palette.active {
    border-color: var(--pa);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--pa) 25%, transparent);
  }
  .swatch {
    width: 20px; height: 20px;
    border-radius: 50%;
    background: linear-gradient(135deg, var(--pa), var(--pb));
    box-shadow: 0 2px 6px -1px color-mix(in srgb, var(--pa) 60%, transparent);
    flex-shrink: 0;
  }
  .pal-name { flex: 1; font-size: 13px; font-weight: 600; }
  .chk :global(svg) { width: 14px; height: 14px; color: var(--accent); }

  .info-row {
    display: flex; align-items: baseline; gap: 10px;
    padding: 6px 0;
    font-size: 12.5px;
  }
  .info-row .k { flex: 0 0 90px; color: var(--fg-dim); font-weight: 600; }
  .info-row .v { flex: 1; color: var(--fg); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .info-row.ue { align-items: flex-start; }
  .info-row.ue .v { white-space: normal; overflow: visible; }
  .info-row .mono { font-family: var(--font-mono); color: var(--fg-muted); font-size: 11.5px; }
  .info-row .dir { direction: rtl; text-align: left; }

  .upd-err { color: var(--danger, #FF4D6D); white-space: normal; }
  .about { font-size: 12.5px; color: var(--fg-muted); line-height: 1.6; }
  .about b { color: var(--accent); }

  .toggle-row {
    display: flex; align-items: center; justify-content: space-between; gap: 12px;
    width: 100%;
    padding: 9px 0;
    background: transparent; border: none; cursor: pointer;
    text-align: left; color: inherit;
    border-bottom: 1px solid var(--border);
  }
  .toggle-row:last-child { border-bottom: none; }
  /* Attach menu / nav bar rows: name, then small controls on the right. */
  .am-row { cursor: default; gap: 6px; }
  .am-row .tr-text { flex: 1; }
  .am-hint { margin: 5px 0 9px; }
  @media (max-width: 720px) {
    .am-row .am-btn { width: 36px; height: 38px; }
    .am-row .switch-btn { min-height: 42px; align-items: center; }
  }
  .am-row.off .tr-title { color: var(--fg-dim); }
  .am-btn { width: 30px; height: 30px; flex-shrink: 0; display: grid; place-items: center; border-radius: calc(8px * var(--rk, 1));
    border: 1px solid var(--border); background: var(--bg-input); color: var(--fg-muted); cursor: pointer; font: 700 14px var(--font-ui); }
  .am-btn:disabled { opacity: .35; cursor: default; }
  .am-btn svg { width: 16px; height: 16px; }
  .pl-cats { display: flex; flex-wrap: wrap; gap: 6px; margin: 4px 0 10px; }
  .pl-cat { border: 1px solid var(--border); background: var(--bg-elev, transparent); color: var(--fg-muted); border-radius: calc(100px * var(--rk, 1)); padding: 4px 10px; font-size: 12px; font-weight: 700; cursor: pointer; }
  .pl-cat span { opacity: .6; margin-left: 2px; }
  .pl-cat.on { background: var(--accent); border-color: var(--accent); color: #06070C; }
  .pl-head { font-size: 11.5px; font-weight: 800; color: var(--fg-dim); text-transform: uppercase; letter-spacing: .04em; margin: 10px 0 4px; }
  .pl-acts { display: flex; flex-wrap: wrap; gap: 8px; margin: 8px 0; }
  .pl-code { width: 100%; font: 12px/1.5 var(--font-mono, monospace); background: var(--bg-input); color: var(--fg); border: 1px solid var(--border);
    border-radius: calc(10px * var(--rk, 1)); padding: 8px 10px; margin-bottom: 8px; resize: vertical; }
  .switch-btn { background: none; border: none; padding: 0; cursor: pointer; display: flex; }
  .tr-text { min-width: 0; text-align: left; }
  .tr-title { font-size: 13.5px; font-weight: 600; color: var(--fg); }
  .tr-sub { font-size: 11.5px; color: var(--fg-dim); margin-top: 2px; }
  .switch {
    flex-shrink: 0;
    width: 40px; height: 23px;
    border-radius: 100px;
    background: var(--bg-input);
    border: 1px solid var(--border-strong);
    position: relative;
    transition: background 0.15s ease, border-color 0.15s ease;
  }
  .switch::after {
    content: '';
    position: absolute; top: 2px; left: 2px;
    width: 17px; height: 17px;
    border-radius: 50%;
    background: var(--fg-dim);
    transition: transform 0.15s ease, background 0.15s ease;
  }
  .switch.on {
    background: var(--accent-soft);
    border-color: var(--accent);
  }
  .switch.on::after { transform: translateX(17px); background: var(--accent); }

  .bots-note { font-size: 12px; color: var(--fg-dim); line-height: 1.5; margin-top: 6px; }
  .bots-note.err { color: #ff9fb0; }
  .bot-create {
    display: grid; grid-template-columns: 1fr 1fr auto; gap: 8px;
    align-items: end; margin-bottom: 10px;
  }
  .bc-field { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .bc-field > span { font-size: 11px; color: var(--fg-muted); font-weight: 600; }
  .bc-field input, .bc-at {
    height: 34px; box-sizing: border-box; width: 100%; min-width: 0;
    background: var(--bg-input); border: 1px solid var(--border);
    border-radius: calc(8px * var(--rk, 1)); color: var(--fg); font-family: inherit;
    font-size: 12.5px; padding: 0 10px; outline: none;
  }
  .bc-at { display: flex; align-items: center; gap: 2px; }
  .bc-at i { font-style: normal; color: var(--fg-dim); }
  .bc-at input { height: 100%; border: none; background: transparent; padding: 0; }
  .bc-field input:focus, .bc-at:focus-within { border-color: var(--accent); }
  .bot-add {
    height: 34px; padding: 0 16px; border: none; border-radius: calc(8px * var(--rk, 1));
    background: linear-gradient(135deg, var(--accent), var(--accent-2));
    color: var(--accent-ink, #06070C); font-weight: 700; font-size: 12.5px; cursor: pointer;
  }
  .bot-add:disabled { opacity: 0.5; cursor: not-allowed; }
  .bot-list { display: flex; flex-direction: column; gap: 8px; }
  :global(section.group.acc) > :global(.label) { cursor: pointer; display: flex; align-items: center; user-select: none; }
  :global(section.group.acc) > :global(.label)::after { content: "›"; margin-left: auto; font-size: 16px; transition: transform .26s cubic-bezier(.2,.8,.2,1); }
  :global(section.group.acc.open) > :global(.label)::after { transform: rotate(90deg); }
  :global(section.group.acc:not(.open)) > :global(:not(.label)) { display: none !important; }
  .bots-head { display: flex; align-items: center; justify-content: space-between; gap: 10px; margin-bottom: 8px; }
  .bots-head .label { margin: 0; }
  .bot-rows { display: flex; flex-direction: column; gap: 2px; }
  .bot-row { display: flex; align-items: center; gap: 12px; width: 100%; padding: 10px; border: none; background: none; color: var(--fg); font: inherit; text-align: left; cursor: pointer; border-radius: calc(12px * var(--rk, 1)); }
  .bot-row:hover { background: var(--bg-hover); }
  .bot-chev { margin-left: auto; color: var(--fg-dim); font-size: 20px; }
  .bot-back { border: none; background: none; color: var(--accent); font: inherit; font-weight: 600; cursor: pointer; padding: 0 0 10px; }
  .bot-hero { display: flex; align-items: center; gap: 14px; }
  .bot-ava.big { width: 56px; height: 56px; font-size: 24px; }
  .bot-tabs { display: flex; gap: 4px; padding: 3px; border-radius: calc(11px * var(--rk, 1)); background: var(--bg-input); border: 1px solid var(--border); margin-bottom: 10px; flex-wrap: wrap; }
  .bot-tabs button { flex: 1; border: none; background: none; color: var(--fg-muted); font: inherit; font-size: 13px; font-weight: 600; padding: 7px 10px; border-radius: calc(8px * var(--rk, 1)); cursor: pointer; white-space: nowrap; }
  .bot-tabs button.on { background: var(--accent-soft); color: var(--fg); }
  .bot-card {
    padding: 10px 12px; background: var(--bg-input);
    border: 1px solid var(--border); border-radius: calc(12px * var(--rk, 1));
    display: flex; flex-direction: column; gap: 8px;
  }
  .bot-head { display: flex; align-items: center; gap: 10px; }
  .bot-ava {
    width: 34px; height: 34px; border-radius: var(--ava-r, 50%); flex-shrink: 0;
    display: grid; place-items: center; font-weight: 700; font-size: 14px;
    background: linear-gradient(135deg, var(--accent), var(--accent-2)); color: var(--accent-ink, #06070C);
  }
  .bot-main { flex: 1; min-width: 0; }
  .bot-name { font-size: 13px; font-weight: 600; display: flex; align-items: center; gap: 6px; }
  .bot-tag {
    font-size: 9px; font-weight: 800; letter-spacing: 0.06em; padding: 1px 5px;
    border-radius: calc(4px * var(--rk, 1)); background: color-mix(in srgb, var(--accent) 18%, transparent); color: var(--accent);
  }
  .bot-user { font-size: 11.5px; color: var(--fg-dim); }
  .bot-tokrow, .bot-cmd { display: flex; align-items: center; gap: 6px; }
  .bot-token, .bot-cmd code {
    flex: 1; min-width: 0; height: 28px; line-height: 28px; padding: 0 8px; box-sizing: border-box;
    font-family: var(--font-mono); font-size: 10.5px; color: var(--fg-muted);
    background: var(--bg-shell); border: 1px solid var(--border); border-radius: calc(7px * var(--rk, 1));
    overflow: hidden; text-overflow: ellipsis; white-space: nowrap; user-select: all;
  }
  .bot-cmd { margin-top: 8px; }
  .bot-btn {
    height: 28px; padding: 0 10px; border: 1px solid var(--border); border-radius: calc(7px * var(--rk, 1));
    background: transparent; color: var(--fg-muted); font-size: 11.5px;
    font-weight: 600; cursor: pointer; flex-shrink: 0; white-space: nowrap;
  }
  .bot-btn:hover { color: var(--accent); border-color: color-mix(in srgb, var(--accent) 45%, transparent); }
  .bot-btn.primary { color: var(--accent); border-color: color-mix(in srgb, var(--accent) 45%, transparent); background: color-mix(in srgb, var(--accent) 10%, transparent); }
  .bot-actions { display: flex; align-items: center; gap: 4px; flex-wrap: wrap; margin-top: 2px; }
  .bot-sp { flex: 1; }
  .bot-link {
    border: none; background: none; padding: 4px 6px; border-radius: calc(6px * var(--rk, 1));
    color: var(--fg-dim); font-size: 11.5px; font-weight: 600; cursor: pointer;
  }
  .bot-link:hover { color: var(--accent); background: color-mix(in srgb, var(--accent) 8%, transparent); }
  .bot-link.danger:hover { color: #ff7a90; background: rgba(255, 90, 120, 0.08); }
  .bot-api-toggle {
    width: 100%; display: flex; justify-content: space-between; align-items: center;
    border: none; background: none; color: var(--fg); padding: 0;
    font-size: 12.5px; font-weight: 600; cursor: pointer;
  }
  .bot-api {
    margin: 10px 0 0; padding: 10px; border-radius: calc(8px * var(--rk, 1)); overflow-x: auto;
    background: var(--bg-shell); border: 1px solid var(--border);
    font-family: var(--font-mono); font-size: 10.5px; line-height: 1.6; color: var(--fg-muted);
  }
  @media (max-width: 520px) {
    .bot-create { grid-template-columns: 1fr; }
  }

  .tg-badge { display: inline-grid; place-items: center; width: 18px; height: 18px; border-radius: 50%; background: #2AABEE; color: #fff; flex-shrink: 0; }
  .bk-row { display: flex; gap: 8px; margin-top: 10px; }
  .dev-list { display: flex; flex-direction: column; gap: 2px; margin-top: 10px; }
  .dev-row { display: flex; align-items: center; gap: 10px; padding: 9px 4px; border-top: 1px solid var(--border); }
  .dev-row:first-child { border-top: none; }
  .dev-main { flex: 1; min-width: 0; }
  .dev-input { width: 100%; }
  .dev-name { font-size: 14px; font-weight: 600; display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .dev-sub { font-size: 12px; color: var(--fg-dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dev-tag { font-size: 10.5px; font-weight: 700; text-transform: uppercase; letter-spacing: .04em; color: var(--accent); background: color-mix(in srgb, var(--accent) 14%, transparent); border-radius: calc(6px * var(--rk, 1)); padding: 1px 6px; }
  .dev-tag.dim { color: var(--fg-dim); background: color-mix(in srgb, var(--fg-dim) 14%, transparent); }
  .dev-tag.wait { color: #F0B232; background: color-mix(in srgb, #F0B232 16%, transparent); }
  .bk-row .txt { flex: 1; min-width: 0; }
  .bk-stat { display: flex; align-items: center; gap: 8px; font-size: 13px; margin: 10px 0 6px; }
  .bk-dot { width: 8px; height: 8px; border-radius: 50%; background: var(--fg-dim); }
  .bk-dot.on { background: #34C759; box-shadow: 0 0 0 3px rgba(52, 199, 89, 0.18); }
  .bk-phrase { margin-top: 12px; padding: 12px; border-radius: calc(12px * var(--rk, 1)); border: 1px dashed color-mix(in srgb, var(--accent) 50%, transparent); background: var(--bg-input); }
  .bk-ph-title { font-size: 12px; font-weight: 700; color: var(--accent); margin-bottom: 8px; }
  .bk-phrase ol { display: grid; grid-template-columns: repeat(4, 1fr); gap: 4px 10px; margin: 0; padding-left: 22px; font-family: var(--font-mono); font-size: 12.5px; }
  @media (max-width: 520px) { .bk-phrase ol { grid-template-columns: repeat(2, 1fr); } }

  /* Theme editor */
  .te-intro { font-size: 12px; color: var(--fg-dim); line-height: 1.5; margin-bottom: 12px; }
  .te-group-title {
    font-size: 11px; font-weight: 700; color: var(--fg-muted);
    text-transform: uppercase; letter-spacing: 0.06em;
    margin: 14px 0 8px;
  }
  .te-colors { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
  @media (max-width: 480px) {
    .te-colors { grid-template-columns: minmax(0, 1fr); }
    .ap-split .row { flex-wrap: wrap; gap: 8px; }
    .ap-split .row-label { flex-basis: auto; }
  }
  .te-color {
    position: relative;
    display: flex; align-items: center; gap: 9px;
    min-width: 0; padding: 7px 10px;
    background: var(--bg-input); border: 1px solid var(--border);
    border-radius: calc(9px * var(--rk, 1)); cursor: pointer;
  }
  .te-color:hover { border-color: var(--border-strong); }
  .te-help {
    margin-left: auto; position: relative;
    width: 16px; height: 16px; flex-shrink: 0;
    display: grid; place-items: center;
    color: var(--fg-dim); font-weight: 700; cursor: help;
  }
  .te-help:hover { color: var(--accent); }
  .te-tip {
    position: absolute; bottom: calc(100% + 8px); right: -4px;
    width: 200px;
    background: var(--bg-surface-2); color: var(--fg);
    border: 1px solid var(--border-strong); border-radius: calc(9px * var(--rk, 1));
    padding: 8px 10px; font-size: 11.5px; font-weight: 400; line-height: 1.45;
    box-shadow: 0 12px 30px -8px rgba(0,0,0,0.6);
    opacity: 0; pointer-events: none; transform: translateY(4px);
    transition: opacity 0.12s ease, transform 0.12s ease; z-index: 20;
    text-align: left;
  }
  .te-help:hover .te-tip { opacity: 1; transform: translateY(0); }

  /* Live preview card */
  /* Hide the native colour input; the swatch is the visible control. */
  .te-swatch {
    width: 22px; height: 22px; border-radius: calc(6px * var(--rk, 1));
    border: 1px solid var(--border-strong); flex-shrink: 0;
  }
  .te-name { min-width: 0; overflow-wrap: anywhere; font-size: 12.5px; color: var(--fg); font-weight: 600; }

  .te-font { margin-top: 2px; }
  .te-font-cur {
    font-size: 13px; color: var(--fg); font-weight: 600;
    padding: 8px 10px; background: var(--bg-input);
    border: 1px solid var(--border); border-radius: calc(9px * var(--rk, 1)); margin-bottom: 8px;
  }
  .te-font-btns { display: flex; gap: 6px; }
  .te-btn {
    padding: 7px 12px; border-radius: calc(8px * var(--rk, 1));
    border: 1px solid var(--accent-soft); background: var(--accent-soft);
    color: var(--accent); font-size: 12.5px; font-weight: 600; cursor: pointer;
  }
  .te-btn:hover { background: color-mix(in srgb, var(--accent) 22%, transparent); }
  .te-btn.ghost {
    border-color: var(--border); background: transparent; color: var(--fg-muted);
  }
  .te-btn.ghost:hover { color: var(--fg); border-color: var(--border-strong); }
  .te-hint { font-size: 11px; color: var(--fg-dim); margin-top: 6px; line-height: 1.4; }

  .foot {
    display: flex; justify-content: space-between; gap: 10px;
    padding: 12px 18px;
    border-top: 1px solid var(--border);
    background: var(--bg-list);
  }
  .reset {
    padding: 8px 14px;
    background: transparent;
    border: 1px solid var(--border);
    border-radius: calc(10px * var(--rk, 1));
    color: var(--fg-dim);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }
  .reset:hover { color: var(--fg); border-color: var(--border-strong); }
  .done {
    padding: 8px 18px;
    background: linear-gradient(135deg, var(--accent), var(--accent-2));
    color: #06070C;
    border: none;
    border-radius: calc(10px * var(--rk, 1));
    font-size: 13px;
    font-weight: 700;
    cursor: pointer;
    box-shadow: 0 6px 16px -4px var(--accent-glow);
  }
  .done:hover { transform: translateY(-1px); }
  .icons-row { display: flex; flex-wrap: wrap; gap: 10px; }
  .app-ic { display: flex; flex-direction: column; align-items: center; gap: 5px; padding: 8px; width: 76px;
    border: 1px solid var(--border); border-radius: calc(14px * var(--rk, 1)); background: var(--bg-input); color: var(--fg-muted);
    font-size: 11px; cursor: pointer; transition: transform .25s cubic-bezier(.2,.8,.2,1), border-color .2s, background .2s; }
  .app-ic:hover { transform: translateY(-2px); }
  .app-ic.active { border-color: var(--accent); background: var(--accent-soft); color: var(--fg); }
  .app-ic img, .app-ic .plus { width: 48px; height: 48px; border-radius: calc(12px * var(--rk, 1)); object-fit: cover; }
  .app-ic .plus { display: grid; place-items: center; font-size: 22px; border: 1px dashed var(--border-strong); }
  .my-actions { display: flex; gap: 8px; flex-wrap: wrap; margin: 4px 0 10px; }
  .my-pack { border: 1px solid var(--border); border-radius: calc(12px * var(--rk, 1)); margin-bottom: 8px; overflow: hidden; transition: border-color .2s; }
  .my-pack.open { border-color: var(--accent); }
  .mp-toggle { width: 100%; display: flex; align-items: center; gap: 10px; padding: 8px 10px; border: none; background: var(--bg-input); color: var(--fg); cursor: pointer; text-align: left; }
  .mp-thumb { width: 36px; height: 36px; display: grid; place-items: center; flex-shrink: 0; }
  .mp-thumb :global(img), .mp-thumb :global(video) { max-width: 100%; max-height: 100%; }
  .mp-title { flex: 1; font-weight: 700; font-size: 13px; }
  .mp-rename { flex: 1; }
  .mp-count { font-size: 12px; color: var(--fg-dim); }
  .mp-chev { transition: transform .25s cubic-bezier(.2,.8,.2,1); color: var(--fg-dim); }
  .my-pack.open .mp-chev { transform: rotate(90deg); }
  .mp-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(72px, 1fr)); gap: 6px; padding: 10px; animation: mp-in .3s cubic-bezier(.2,.8,.2,1); }
  @keyframes mp-in { from { opacity: 0; transform: translateY(-4px); } }
  .mp-item { position: relative; aspect-ratio: 1; display: grid; place-items: center; border-radius: calc(10px * var(--rk, 1)); background: var(--bg-input); }
  .mp-item :global(img), .mp-item :global(video) { max-width: 88%; max-height: 88%; }
  .mp-emoji { position: absolute; left: 4px; bottom: 2px; font-size: 13px; }
  .mp-del { position: absolute; top: 3px; right: 3px; width: 20px; height: 20px; border-radius: 50%; border: none; background: rgba(0,0,0,.6); color: #fff;
    cursor: pointer; opacity: 0; transition: opacity .15s; line-height: 1; }
  .mp-item:hover .mp-del { opacity: 1; }
  .mp-add { aspect-ratio: 1; border-radius: calc(10px * var(--rk, 1)); border: 1.5px dashed var(--border-strong); background: none; color: var(--fg-dim); font-size: 22px; cursor: pointer; }
  .mp-add:hover { color: var(--accent); border-color: var(--accent); }
  .mini-btn.danger { color: #ff6b6b; }
  .info-row .dim { color: var(--fg-dim); font-size: 12px; }
  .wall.own { position: relative; padding: 0; }
  .wall-pick { border: none; background: none; padding: 0; cursor: pointer; width: 100%; }
  .wall-swatch.img { object-fit: cover; display: block; width: 100%; }
  .wall-del { position: absolute; top: 6px; right: 6px; width: 22px; height: 22px; border-radius: 50%; border: none;
    background: rgba(0,0,0,.6); color: #fff; cursor: pointer; opacity: 0; transition: opacity .15s; }
  .wall.own:hover .wall-del { opacity: 1; }
  .host-port { display: flex; align-items: center; gap: 10px; padding: 8px 14px 12px; font-size: 13.5px; color: var(--fg-dim); }
  .host-addr { display: flex; align-items: center; gap: 10px; padding: 8px 14px; }
  /* Settings → Music: own Navidrome form. */
  .field-col { display: flex; flex-direction: column; gap: 4px; margin-bottom: 8px; }
  .field-col > span { font-size: 12px; font-weight: 600; color: var(--fg-muted); }
  .field-col .txt { width: 100%; box-sizing: border-box; }
  :global(.set-flash) { animation: set-flash 1.8s ease-out; border-radius: calc(12px * var(--rk, 1)); }
  @keyframes set-flash { 0%, 40% { background: color-mix(in srgb, var(--accent) 22%, transparent); box-shadow: 0 0 0 2px var(--accent); } 100% { background: transparent; box-shadow: 0 0 0 2px transparent; } }
  .st-sub { margin-left: 8px; color: var(--fg-muted); font-size: 12px; }
  .acc-row { width: 100%; border: none; background: none; font: inherit; color: inherit; text-align: left; cursor: pointer; gap: 12px; }
  .acc-row:disabled { cursor: default; }
  .acc-row:not(:disabled):hover { background: var(--bg-hover); }
  .acc-ava { width: 30px; height: 30px; flex-shrink: 0; border-radius: 50%; display: grid; place-items: center; font-weight: 800; font-size: 13px; color: var(--bg-void); background: linear-gradient(135deg, var(--accent), var(--accent-2)); }
  .acc-ava.plus { background: var(--accent-soft); color: var(--accent); font-size: 18px; }
  .acc-row .row-label { flex: 1; min-width: 0; display: flex; flex-direction: column; color: var(--fg); font-size: 14px; }
  .acc-row { padding: 6px 4px; margin-bottom: 2px; border-radius: calc(10px * var(--rk, 1)); }
  .acc-row .st-sub { margin-left: 0; }
  .acc-cur { font-size: 12px; color: var(--fg-muted); }
  .acc-go { font-size: 13px; font-weight: 600; color: var(--accent); }
  .q-row { display: flex; flex-direction: column; gap: 6px; padding: 8px 0; }
  .q-head { display: flex; justify-content: space-between; gap: 10px; font-size: 14px; }
  .q-bots { padding: 8px 0; }
  .q-num { color: var(--fg-muted); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .q-num.over, .q-warn { color: var(--danger); }
  .q-bar { height: 6px; border-radius: calc(3px * var(--rk, 1)); background: color-mix(in srgb, var(--fg) 12%, transparent); overflow: hidden; }
  .q-bar span { display: block; height: 100%; border-radius: calc(3px * var(--rk, 1)); background: var(--accent); }
  .q-bar span.over { background: var(--danger); }
  .nm.qr-actions { left:8px; right:auto; transform-origin:top left; }
  .nm { transform-origin:top right; }
  .nm-veil { border:0; background:transparent; }
  .tg-round[aria-expanded=true], .tg-pill button[aria-expanded=true] { color:var(--accent); }
  :global(html.phone) .nm:not(.qr-actions) { top:4px; min-width:120px; }
  :global(html.phone) .nav-search.open { position:static; min-width:0; flex:1; height:44px; margin:0 8px; align-self:center; pointer-events:auto; }
  .sheet.previewing { width:100%; height:100%; max-width:none; max-height:none; border-radius:0; }
  @media (min-width:721px) { .sheet.previewing :is(.ap-controls,.list-head,.nav-search,.me-card) { display:none; } }
  .sheet.previewing .ap-preview { position:static; }
  @media (prefers-reduced-motion:no-preference) {
    .nm, .nav-search.open, .pv-card.full { animation:aq-enter 160ms ease-out; }
    @keyframes aq-enter { from { opacity:0; transform:translateY(-4px) scale(.97); } }
  }
</style>
