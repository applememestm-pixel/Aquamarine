import { systemManager, closeManager } from "./systemManagers";
import { listen } from "@tauri-apps/api/event";
import { compositedMotionMs } from "./motion";
import { writable, derived, get } from "svelte/store";
import type { ChatMessage, ChatSummary, InitInfo } from "./types";
import { api, events } from "./tauri";
import { chatListSnapshots } from "./chatListSnapshots";
import { historyCache } from "./chatHistory";
import { onBack } from "./back";
import { contacts, contactMatches, displayName, saveContact } from "./contacts";
import { settings } from "./theme";
import { playSound, soundFor } from "./sounds";
import { tr, lang } from "./i18n";
import { osNotify, appInFront, justResumed } from "./notify";
import { isMention } from "./mentionPolicy";
import { IS_MOBILE, IS_ANDROID } from "./platform";
import { chatLocks, unlocked } from "./chatLocks";
import { locked } from "./lock";

function chatIsLocked(id: string): boolean {
  return get(locked) || (!!get(chatLocks)[id] && !get(unlocked)[id]);
}

/** Play a short chime + optional desktop notification for an incoming
 *  message, honouring the user's notification settings. */
export const incomingCard = writable<{peerId:string; title:string; body:string} | null>(null);
function notifyIncoming(peerId: string, preview: string, mentioned = false, scope?: [string,string]) {
  if (justResumed()) return;
  const s = get(settings);
  if (!(IS_ANDROID && mentioned) && (s.notifySound || mentioned) && (!IS_MOBILE || appInFront())) void playSound(soundFor(peerId));
  // On mobile, background notifications are delivered by Rust.
  if (IS_MOBILE && !appInFront()) return;
  const c = get(chats).find((x) => x.id === peerId);
  const hidden = get(locked) || !!get(chatLocks)[peerId];
  // By default only "New message" (review of #113): text and sender are
  // shown when the person chooses so in Settings → Notifications.
  const mode = s.notifyPreview ?? "none";
  const title = hidden || mode === "none" ? "Aquamarine" : displayName(peerId, c?.name || peerId);
  const body = hidden ? tr("New message in a locked chat")
    : mode === "none" || mode === "sender" ? tr("New message")
    : preview.trim() || tr("New message");
  if (appInFront()) {
    if (!hidden && s.notifyDesktop) incomingCard.set({peerId, title, body});
    if (IS_ANDROID && mentioned) void osNotify(title, body, peerId, true, scope);
    return;
  }
  void osNotify(title, body, peerId, mentioned, scope);
}

/** Startup info from the backend. */
export const info = writable<InitInfo | null>(null);
// Each time the link comes up: my live stories' files back on the relay if
// a restart / update of it cleared them (stories.ts::healMyStories).
{
  let was = false;
  info.subscribe((i) => {
    const now = !!i?.connected;
    if (now && !was) setTimeout(() => {
      void import("./stories").then((m) => m.healMyStories()).catch(() => {});
      // The admin's bans / removed stickers / 18+ marks (packRules.ts).
      void import("./packRules").then((m) => m.refreshPackRules(true)).catch(() => {});
    }, 3000);
    was = now;
  });
}

/** All chats, in server order. */
const chatRows = writable<ChatSummary[]>([]);
export const chats = {
  subscribe: chatRows.subscribe,
  set: (rows: ChatSummary[]) => { if (chatListSnapshots.accept(rows)) chatRows.set(rows); },
  update: chatRows.update,
};
// Service chats ("Saved Messages", "Replies") are named in the UI language
// when the list loads (tauri.ts::listChats): reload it when the language changes.
let langSeen: string | null = null;
lang.subscribe((l) => {
  if (langSeen !== null && langSeen !== l && get(chats).length) void api.listChats().then((c) => chats.set(c)).catch(() => {});
  langSeen = l;
});

/** Selected chat id. */
export const activeId = writable<string>("roma");

/** Which nav tab is active — drives what the middle column renders. */
export type NavTab = "chats" | "calls" | "files" | "contacts" | "music";
export const activeTab = writable<NavTab>("chats");

/** Messages of the currently-active chat. */
export const activeMessages = writable<ChatMessage[]>([]);

/** Local search filter. */
export const search = writable<string>("");

/** Per-chat draft, persisted to localStorage. */
const DRAFTS_KEY = "aqua-drafts";
export const drafts = writable<Record<string, string>>(loadDrafts());

drafts.subscribe((v) => {
  try {
    localStorage.setItem(DRAFTS_KEY, JSON.stringify(v));
  } catch { /* private mode, blocked storage — ignore */ }
});

function loadDrafts(): Record<string, string> {
  try {
    return JSON.parse(localStorage.getItem(DRAFTS_KEY) || "{}");
  } catch {
    return {};
  }
}

/** Derived: chats filtered by search. Matches against the chat name,
 *  the stored full name, phone, or username — so if the user set
 *  up a contact for "roma" with name "Roman R." and phone "+7...",
 *  typing any of those three finds the chat. Also enriches each
 *  chat with the stored display_name when available. */
export const visibleChats = derived([chats, search, contacts], ([$chats, $search, _$c]) => {
  const q = $search.trim().replace(/^@+/, "");
  const enriched = $chats.map((c) => {
    const name = displayName(c.id, c.name);
    // The letter on a photo-less avatar follows the name people see
    // (it was the @username's first letter: "N" for "Андрей").
    const ch = Array.from(name.replace(/^@+/, "").trim())[0];
    return { ...c, name, letter: c.id.startsWith("__") || !ch ? c.letter : ch.toUpperCase() };
  });
  if (!q) return enriched;
  const lower = q.toLowerCase();
  return enriched.filter((c) =>
    c.name.toLowerCase().includes(lower) || contactMatches(c.id, q),
  );
});

/** Derived: the active chat's summary (with stored display name). */
export const activeChat = derived([chats, activeId, contacts], ([$chats, $id, _$c]) => {
  const c = $chats.find((x) => x.id === $id);
  if (!c) return null;
  return { ...c, name: displayName(c.id, c.name) };
});

// ---------- Actions ----------

/** The first read of the account and the chats. It used to be tried once:
 *  if it failed (the backend still busy after the app came back from the
 *  background, a failed command), the window stayed empty — no chats, no
 *  connection badge — until the app was killed. Now it's retried, and again
 *  whenever the app comes back to the front with nothing loaded. */
async function loadBase(): Promise<boolean> {
  try {
    const [i, c] = await Promise.all([api.initApp(), api.listChats()]);
    info.set(i);
    chats.set(c);
    if (i.username) setTimeout(() => void import("./autoFetch").then(m => m.resumeDownloads()), 1500);
    return true;
  } catch (e) {
    console.error("loading the account failed", e);
    return false;
  }
}
let baseRetry: ReturnType<typeof setTimeout> | null = null;
function retryBase(delay = 800) {
  if (baseRetry) return;
  baseRetry = setTimeout(async () => {
    baseRetry = null;
    if (await loadBase()) { await loadActiveMessages().catch(() => {}); return; }
    retryBase(Math.min(delay * 2, 8000));
  }, delay);
}

export async function bootstrap() {
  if (typeof document !== "undefined") {
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible" && (!get(info) || !get(chats).length)) retryBase(50);
    });
  }
  // App passcode: while locked the backend answers every command with
  // "locked", so the first load comes back empty — read everything again
  // the moment the lock opens (it used to stay empty: no chats, no server).
  void import("./lock").then(({ locked }) => {
    let was = get(locked);
    locked.subscribe((l) => {
      if (was && !l) {
        if (baseRetry) { clearTimeout(baseRetry); baseRetry = null; }
        // Nothing loaded at all (groups, contacts… were refused too): start the page over.
        if (!get(info)) { setTimeout(() => location.reload(), 60); was = l; return; }
        void loadBase().then(async (ok) => { if (ok) await loadActiveMessages().catch(() => {}); else retryBase(); });
      }
      was = l;
    });
  });
  try {
    if (!(await loadBase())) { retryBase(); throw new Error("first load failed"); }
    const c = get(chats);
    const currentId = get(activeId);
    if (!c.find((x) => x.id === currentId)) {
      activeId.set(c[0]?.id ?? "");
    }
    await loadActiveMessages();

    // Auto-reconnect vs first-launch wizard. No "Connect" button in
    // the UI any more — the right thing happens on its own:
    //   - saved hints   → silent reconnect (with 4-attempt backoff)
    //   - no hints yet  → one-shot setup dialog (default server URL
    //                     + a user-chosen handle), then auto-reconnect
    //                     every launch after that.
    // No silent auto-reconnect: the entry window is always shown on launch
    // (registered users get a one-click "Continue as @me" there). This keeps
    // registration/login testable every time and never auto-enters a stale
    // session behind the user's back.
  } catch (e) {
    console.error("bootstrap failed", e);
  }

  // Load groups/channels and keep them live.
  import("./groups").then((m) => m.initGroups());

  // Wire live event listeners.
  events.onIncoming(async (p) => {
    const scope = p.account_scope;
    const owns = () => !scope || (get(info)?.username===scope[0] && get(info)?.data_dir===scope[1]);
    if(!owns())return;
    // Refresh chat list + messages for the affected peer — once for a burst
    // (what waited on the relay arrives all at once after reconnecting; a
    // full reload per message kept the app busy for seconds).
    refreshChatsSoon();
    const isActive = get(activeId) === p.peer_id;
    if (isActive) refreshActiveSoon();
    // Its photos, voice and videos come down now, open or not (autoFetch.ts).
    void import("./autoFetch").then((m) => m.autoFetchSoon(p.peer_id));
    // Notify (sound + desktop) for messages that aren't in the chat
    // you're actively looking at.
    // Archived + unmuted chats pop back out; muted chats stay silent.
    const prefs = await import("./chatPrefs");
    if (p.preview !== undefined) prefs.onIncomingForArchive(p.peer_id);
    // Someone who may not write to me (privacy → "Who can write to me"):
    // the chat waits under "Message requests", without a notification.
    const { mayWriteMe } = await import("./privacy");
    // An edit, a deletion or a timer change comes with no text: it isn't a
    // new message and made a sound (and a banner) of its own.
    // "@me" in a muted chat still pings (Telegram's mentions).
    const me = get(info)?.username;
    const mentioned = !p.peer_id.startsWith("__") && isMention(me ?? "", p.text);
    const reading = isActive && chatOnScreen() && !chatIsLocked(p.peer_id);
    if (owns() && p.preview !== undefined && !reading && (mentioned || !prefs.isMuted(p.peer_id)) && mayWriteMe(p.peer_id)) {
      notifyIncoming(p.peer_id, p.preview, mentioned, scope);
    }
    // Refresh info (opk count, etc.)
    refreshInfoSoon();
  });
  events.onChatsUpdated(() => {
    refreshChatsSoon();
    refreshInfoSoon();
    // The open chat too: a call's line (note_call), a channel post or
    // anything else written without "incoming" showed only after leaving
    // the chat and opening it again.
    if (get(activeId)) refreshActiveSoon();
  });
  listen<string>("aqua://notification-read", async ({ payload }) => {
    const { setMarkedUnread } = await import("./chatPrefs");
    setMarkedUnread(payload, false);
  });
  listen<{ peer_id: string; draft?: string }>("aqua://notification-reply", async ({ payload }) => {
    if (get(locked) || get(chatLocks)[payload.peer_id]) return;
    activeTab.set("chats");
    await selectChat(payload.peer_id);
    if (get(activeId) !== payload.peer_id || chatIsLocked(payload.peer_id)) return;
    window.dispatchEvent(new CustomEvent("aqua:focus-composer", { detail: payload.draft }));
  });
  // Auto-delete timers removed messages.
  listen<{ peer_id: string }>("aqua://expired", async (e) => {
    if (get(activeId) === e.payload.peer_id) await loadActiveMessages();
  });
  // Sent from another device of this account: show it in the open chat.
  listen<{ peer_id: string }>("aqua://own_sent", async (e) => {
    // Sent from my other device (Saved Messages included): its file comes down here.
    void import("./autoFetch").then((m) => m.autoFetchSoon(e.payload.peer_id));
    chats.set(await api.listChats());
    if (get(activeId) === e.payload.peer_id) await loadActiveMessages();
  });
  events.onTransportError((msg) => {
    console.error("transport error:", msg);
    info.update((i) => (i ? { ...i, connected: false } : i));
    // The socket is gone (network switched, connection reset): come back.
    void reconnectLoop();
  });
  // Network back / app back in front: don't wait for the next retry.
  const kick = () => { const i = get(info); if (i && !i.connected) { reconnectNow = true; void reconnectLoop(); } };
  // Ask the backend, not the last thing it said: back from the background
  // (the phone slept) the link is often dead while the app still showed
  // "connected" — messages then waited up to a minute, or until a restart.
  const recheck = () => { api.initApp().then((n) => { info.set(n); kick(); }).catch(() => kick()); };
  addEventListener("online", recheck);
  document.addEventListener("visibilitychange", () => { if (document.visibilityState === "visible") recheck(); });
  // The dot under my name trusts the app's own state: if it says "not
  // connected" while the transport is actually up (missed event), it heals.
  // Also while it says "connected": a link that died quietly shows up here
  // (Transport::is_alive) instead of never.
  setInterval(() => {
    const i = get(info);
    if (!i || !i.username || document.visibilityState === "hidden") return;
    api.initApp().then((n) => { info.set(n); if (!n.connected) kick(); }).catch(() => {});
  }, 20_000);
  events.onDisconnected(() => {
    info.update((i) => (i ? { ...i, connected: false } : i));
    void reconnectLoop();
  });
}

/** Run `fn` once for a burst of calls: shortly after the first, and once
 *  more if more came while it ran. */
function coalesced(fn: () => Promise<unknown>, wait = 100): () => void {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let busy = false;
  let again = false;
  const run = async () => {
    timer = null;
    if (busy) { again = true; return; }
    busy = true;
    try { await fn(); } catch { /* the next event retries */ }
    busy = false;
    if (again) { again = false; schedule(); }
  };
  const schedule = () => { if (!timer) timer = setTimeout(run, wait); };
  return schedule;
}
const refreshChatsSoon = coalesced(async () => chats.set(await api.listChats()));
const refreshActiveSoon = coalesced(() => loadActiveMessages());
const refreshInfoSoon = coalesced(async () => info.set(await api.initApp()), 400);

let reconnecting = false;
/** Set when the network came back: the loop skips its current pause. */
let reconnectNow = false;
/** The relay dropped us: retry it, then the other federated relays, with
 *  a growing pause, until one of them takes us back. */
async function reconnectLoop() {
  if (reconnecting) return;
  reconnecting = true;
  try {
    const delays = [1000, 3000, 7000, 15000, 30000];
    for (let n = 0; ; n++) {
      const i = get(info);
      if (!i || i.connected || !i.username || !i.server_url) return;
      // Wait, but wake up early if the network comes back meanwhile.
      const until = Date.now() + delays[Math.min(n, delays.length - 1)];
      while (Date.now() < until && !reconnectNow) await new Promise((r) => setTimeout(r, 250));
      if (reconnectNow) { reconnectNow = false; n = -1; }
      const cur = get(info);
      if (!cur || cur.connected || !cur.username || !cur.server_url) return;
      const err = await connect(cur.server_url, cur.username);
      if (!err) return;
    }
  } finally {
    reconnecting = false;
  }
}

export async function connect(server_url: string, username: string): Promise<string | null> {
  const { learnPeers, alternatives } = await import("./servers");
  const tryOne = async (url: string) => {
    const i = await api.connectToServer(url, username);
    info.set(i);
    // Also refresh the chat list — some chats become .live=true once
    // the transport is open and sessions reattach.
    try { chats.set(await api.listChats()); } catch { /* non-fatal */ }
    void learnPeers(url);
  };
  try {
    await tryOne(server_url);
    return null;
  } catch (e) {
    // The server requires two-step codes and this account has none yet:
    // set them up now (TwoFactorGate), then connect again.
    if (/two-step verification required/i.test(String(e))) {
      const { requireTwoFactor } = await import("./components/TwoFactorGate.svelte");
      await requireTwoFactor(server_url);
      try { await tryOne(server_url); return null; } catch (e2) { return String(e2); }
    }
    // Federated: the same account works on any of the relays we know —
    // unless the user locked this one (then only its own other addresses).
    const { lockedServer } = await import("./network");
    const { aliasesOf } = await import("./servers");
    const alts = lockedServer() ? aliasesOf(server_url) : alternatives(server_url);
    for (const alt of alts) {
      try {
        await tryOne(alt);
        console.info(`[aqua] ${server_url} is down — switched to ${alt}`);
        return null;
      } catch { /* next */ }
    }
    if (/server is too old/i.test(String(e))) {
      const { tr } = await import("./i18n");
      return tr("The server at {u} runs an old Aquamarine. Since 1.2.0 the app works only with servers 1.2.0 or newer — ask its owner to update it.", { u: server_url });
    }
    return String(e);
  }
}

/**
 * Silent reconnect used on boot. Retries a few times with a small
 * backoff — the server may still be coming up when the client
 * launches. Never shows the connect dialog; a lasting failure just
 * leaves the plug icon in its disconnected state so the user can
 * click it manually.
 */
export async function quickConnect(server_url: string, username: string) {
  const DELAYS_MS = [0, 1000, 3000, 7000]; // ~11s total before giving up
  for (let attempt = 0; attempt < DELAYS_MS.length; attempt++) {
    if (DELAYS_MS[attempt] > 0) {
      await new Promise((r) => setTimeout(r, DELAYS_MS[attempt]));
    }
    // The relay's other address too: its home one when the white IP doesn't
    // answer from inside, its white IP away from home.
    const { aliasesOf } = await import("./servers");
    for (const url of [server_url, ...aliasesOf(server_url)]) {
      try {
        const i = await api.connectToServer(url, username);
        info.set(i);
        try { chats.set(await api.listChats()); } catch { /* non-fatal */ }
        console.info(`[aqua] auto-reconnected to ${url} as ${username}`);
        return;
      } catch (e) {
        console.warn(`[aqua] auto-reconnect attempt ${attempt + 1} (${url}) failed:`, e);
      }
    }
  }
  console.warn("[aqua] auto-reconnect gave up — user can click the plug icon");
}

export async function startChat(
  peer_username: string,
  first_message: string,
  extra?: { full_name?: string; phone?: string },
): Promise<string | null> {
  // "@ivan" and "ivan" are the same person.
  peer_username = peer_username.trim().replace(/^@+/, "").toLowerCase();
  try {
    await api.startChatWith(peer_username, first_message);
    // Save contact metadata (name, phone) locally so the chat renders
    // as "Roman R." instead of just the raw username.
    if (extra && (extra.full_name || extra.phone)) {
      saveContact(peer_username, extra);
    }
    const updated = await api.listChats();
    chats.set(updated);
    await selectChat(peer_username);
    return null;
  } catch (e) {
    return String(e);
  }
}

/** The open chat is on screen: the app is in front, and on a phone the
 *  conversation (not the list) is showing. */
function chatOnScreen(): boolean {
  if(get(systemManager))return false;
  try {
    if (document.visibilityState !== "visible" || (!IS_MOBILE && !appInFront()) || get(activeTab) !== "chats") return false;
    return !matchMedia("(max-width: 720px)").matches || document.body.classList.contains("chat-open");
  } catch { return true; }
}
/** Messages arriving in the open chat are read at once; the counter is
 *  zeroed on the Rust side too, so a list refresh doesn't bring it back. */
function readActive() {
  const id = get(activeId);
  if (!id || !chatOnScreen() || chatIsLocked(id)) return;
  const c = get(chats).find((x) => x.id === id);
  if (!c || !c.unread) return;
  chats.update((cs) => cs.map((x) => (x.id === id ? { ...x, unread: 0 } : x)));
  void api.markChatRead(id,false).catch(() => {});
}
chats.subscribe(() => queueMicrotask(readActive));
activeTab.subscribe(() => queueMicrotask(readActive));
unlocked.subscribe(() => queueMicrotask(readActive));
locked.subscribe(() => queueMicrotask(readActive));
try {
  document.addEventListener("visibilitychange", readActive);
  window.addEventListener("focus", readActive);
} catch { /* no document */ }

export async function selectChat(id: string) {
  closeManager();
  activeId.set(id);
  const body = typeof document === "undefined" ? null : document.body;
  if (body) {
    const wasOpen = body.classList.contains("chat-open") && !body.classList.contains("chat-exiting");
    clearChatMotion();
    body.classList.remove("chat-exiting");
    body.classList.add("chat-open");
    if (!wasOpen && narrowChat()) {
      releaseChatBack?.();
      releaseChatBack = onBack((direction) => { releaseChatBack = null; backToList(direction); }, {
        move: (direction, progress) => dragChatBack(direction * progress * window.innerWidth, direction),
        cancel: cancelChatBackDrag,
      });
      const panels = getChatPanels();
      if (panels) animateChatPanels(panels, 1, 1, 0, () => {});
    }
  }
  await loadActiveMessages();
  readActive();
}

type ChatPanels = { pane: HTMLElement; list: HTMLElement; width: number };
let releaseChatBack: (() => void) | null = null;
let chatMotion: { panels: ChatPanels; animations: Animation[] } | null = null;
let chatDrag = 0;
const narrowChat = () => window.matchMedia("(max-width: 720px)").matches;

function getChatPanels(): ChatPanels | null {
  if (!narrowChat() || !compositedMotionMs(1) || get(activeTab) !== "chats") return null;
  const pane = document.querySelector<HTMLElement>(".app > .main-pane");
  const list = document.querySelector<HTMLElement>(".app > .chat-tab:not([hidden]) > .list");
  const width = pane?.clientWidth ?? 0;
  return pane && list && width && typeof pane.animate === "function" ? { pane, list, width } : null;
}

function clearChatMotion() {
  const current = chatMotion;
  chatMotion = null;
  chatDrag = 0;
  if (!current) return;
  for (const animation of current.animations) animation.cancel();
  const { pane, list } = current.panels;
  pane.style.removeProperty("transform");
  list.style.removeProperty("transform");
  document.body.classList.remove("chat-moving");
}

const slide = (x: number) => `translate3d(${x}px,0,0)`;

// Both screens share a moving edge. A gesture hands its current offset directly
// to this animation so the chat never jumps back before leaving.
function animateChatPanels(panels: ChatPanels, direction: -1 | 1, start: number, end: number, done: () => void) {
  const { pane, list, width } = panels;
  clearChatMotion();
  document.body.classList.add("chat-moving");
  const duration = Math.round(110 + 130 * Math.abs(end - start));
  const options: KeyframeAnimationOptions = { duration, easing: "cubic-bezier(.22,.72,.22,1)", fill: "both" };
  const frames = (offset: number) => [
    { transform: slide(direction * width * (start - offset)) },
    { transform: slide(direction * width * (end - offset)) },
  ];
  const animations = [pane.animate(frames(0), options), list.animate(frames(1), options)];
  const current = { panels, animations };
  chatMotion = current;
  animations[0].onfinish = () => {
    if (chatMotion !== current) return;
    done();
    clearChatMotion();
  };
}

export function dragChatBack(dx: number, direction: -1 | 1) {
  if (!document.body.classList.contains("chat-open") || document.body.classList.contains("chat-exiting")) return;
  if (!chatMotion || chatMotion.animations.length) {
    const panels = getChatPanels();
    if (!panels) return;
    clearChatMotion();
    chatMotion = { panels, animations: [] };
    document.body.classList.add("chat-moving");
  }
  const { pane, list, width } = chatMotion.panels;
  chatDrag = Math.round(Math.max(-width, Math.min(width, dx)));
  pane.style.transform = slide(chatDrag);
  list.style.transform = slide(chatDrag - direction * width);
}

export function cancelChatBackDrag() {
  if (!chatMotion || chatMotion.animations.length) return;
  const { panels } = chatMotion;
  if (!chatDrag || !getChatPanels()) { clearChatMotion(); return; }
  animateChatPanels(panels, chatDrag < 0 ? -1 : 1, Math.abs(chatDrag) / panels.width, 0, () => {});
}

/** Mobile: go back from an open chat to the chat list. */
export function backToList(swipeDirection?: -1 | 1) {
  const body = typeof document === "undefined" ? null : document.body;
  if (!body?.classList.contains("chat-open") || body.classList.contains("chat-exiting")) return;
  const panels = getChatPanels();
  if (panels) {
    const direction = swipeDirection ?? (chatDrag < 0 ? -1 : 1);
    const start = chatDrag * direction > 0 ? Math.abs(chatDrag) / panels.width : 0;
    body.classList.add("chat-exiting");
    animateChatPanels(panels, direction, start, 1, () => body.classList.remove("chat-open", "chat-exiting"));
  } else {
    clearChatMotion();
    body.classList.remove("chat-open", "chat-exiting");
  }
  const release = releaseChatBack;
  releaseChatBack = null;
  release?.();
}

/** Deep equality of plain data from the backend. Stops at the first
 *  difference and builds no strings: serialising every message twice on each
 *  refresh was felt on phones with long chats. */
function sameData(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const x = a as Record<string, unknown>, y = b as Record<string, unknown>;
  const keys = Object.keys(x);
  if (keys.length !== Object.keys(y).length) return false;
  return keys.every((k) => Object.prototype.hasOwnProperty.call(y, k) && sameData(x[k], y[k]));
}

/** Keep the old object for every message that didn't change, so a
 *  refresh after one new message doesn't re-render the whole chat. */
function reuseUnchanged(prev: ChatMessage[], next: ChatMessage[]): ChatMessage[] {
  if (prev === next) return prev;
  if (!prev.length) return next.length ? next : prev;
  const old = new Map(prev.map((m) => [m.id, m]));
  let same = prev.length === next.length;
  const out = next.map((m, i) => {
    const o = old.get(m.id);
    const keep = o && sameData(o, m) ? o : m;
    if (keep !== prev[i]) same = false;
    return keep;
  });
  return same ? prev : out;
}

function publishActiveMessages(messages: ChatMessage[]) {
  const previous = get(activeMessages);
  const next = reuseUnchanged(previous, messages);
  // Svelte notifies subscribers even when set() receives the same array.
  if (next !== previous) activeMessages.set(next);
}

const history = historyCache((id, since) => api.getMessagesDelta(id, since));
/** The next read of any chat is a full one (how times are shown changed). */
export const forgetHistory = () => history.forget();

export async function loadActiveMessages() {
  const id = get(activeId);
  if (!id) { publishActiveMessages([]); return; }
  try {
    const msgs = await history.fetch(id);
    // Another chat was opened meanwhile: its own load fills the view (before,
    // a slow answer for the old chat could land in the new one).
    if (get(activeId) !== id) return;
    publishActiveMessages(msgs);
  } catch (e) {
    console.error("get_messages failed", e);
    if (get(activeId) === id) publishActiveMessages([]);
  }
}

/**
 * Try to send a message in the active chat.
 * Returns `null` on success, or a human-readable error string on failure
 * (the caller is expected to show it as a toast and restore the input).
 */
/** Channels whose posts go out silent (the 🔔 in the channel's bar is off):
 *  no sound and no notification for the subscribers. Per channel, this device. */
export const silentChans = writable<Record<string, boolean>>((() => { try { return JSON.parse(localStorage.getItem("aqua.silentChans") ?? "{}"); } catch { return {}; } })());
silentChans.subscribe((v) => { try { localStorage.setItem("aqua.silentChans", JSON.stringify(v)); } catch { /* private mode */ } });

export async function sendCurrent(text: string, id = get(activeId)): Promise<string | null> {
  if (!id) return "No chat selected";
  if (!text.trim()) return "Message is empty";
  try {
    // Groups fan the message out to every member; 1:1 uses the direct path.
    if (id.startsWith("grp_")) {
      // "Send as" (sendAs.ts): who I write as in this group, if not myself.
      const { sendAsFor } = await import("./sendAs");
      await api.groupSend(id, text, !!get(silentChans)[id], sendAsFor(id));
    } else {
      await api.sendMessage(id, text);
    }
  } catch (e) {
    console.error("send_message failed", e);
    void loadActiveMessages();
    return String(e);
  }
  void import("./botHelpers").then((m) => m.routeGuestMentions(id, text)).catch(() => {});
  // Refreshes can fail independently of a successful send. In that case the
  // next incoming update can reload the pane without restoring a sent draft.
  try {
    const [msgs, updated] = await Promise.all([history.fetch(id), api.listChats()]);
    if (get(activeId) === id) publishActiveMessages(msgs);
    chats.set(updated);
  } catch (e) {
    console.warn("refresh after send failed", e);
  }
  return null;
}
