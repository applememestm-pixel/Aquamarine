/**
 * Media of every chat comes down when it arrives, in the background — not
 * only in the chat that's open. The relay is a delivery point, not an
 * archive: a photo nobody fetched could be gone after a while (or, before
 * 1.21.0-20, after a restart of the server), and the chat showed
 * "Photo unavailable". Same rules as the open chat (Settings → Data and
 * storage → Automatic media download): on/off, by kind of chat, up to a size.
 * Files land in per-chat folders (download_file).
 */
import { get } from "svelte/store";
import { api } from "./tauri";
import { chats, activeId, info } from "./stores";
import { settings, AUTODL_DEFAULT } from "./theme";
import type { ChatMessage } from "./types";

const SMALL_FILE = 3 * 1024 * 1024;
/** How far back a chat is looked at on each arrival (a burst after reconnecting). */
const LOOK_BACK = 40;

import { noShare } from "./noShare";
import { chatLocks } from "./chatLocks";
import { groupMap } from "./groups";
import { mayWriteMe } from "./privacy";
import { showToast } from "./components/Toast.svelte";
import { lang } from "./i18n";
import { pendingAccountKey, pendingEntryKey, backgroundQueueDecision } from "./downloadQueueKeys";

const pending = new Map<string, Set<string>>();
const retries = new Map<string, number>();
let pausedUntil = 0;
function accountKey() {
  const i = get(info);
  return pendingAccountKey(i?.server_url, i?.username);
}
function persist(key: string) {
  if (!key) return;
  try {
    const accountPending = pending.get(key);
    if (accountPending?.size) localStorage.setItem(key, JSON.stringify([...accountPending]));
    else localStorage.removeItem(key);
  } catch { /* The running queue remains usable without WebView storage. */ }
}
export function resumeDownloads() {
  const key = accountKey();
  if (!key) return;
  try {
    const ids = JSON.parse(localStorage.getItem(key) || "[]");
    if (Array.isArray(ids)) for (const id of ids) {
      if (typeof id === "string" && get(chats).some(c => c.id === id)) autoFetchSoon(id);
    }
  } catch { /* No valid queue to restore. */ }
}
function pendingFor(account: string): Set<string> {
  let set = pending.get(account);
  if (!set) { set = new Set(); pending.set(account, set); }
  return set;
}
const timers = new Map<string, ReturnType<typeof setTimeout>>();
let queue: Promise<void> = Promise.resolve();

function inline(c: { category: string | null; mime: string | null; name: string }): boolean {
  const cat = (c.category ?? "").toLowerCase();
  if (cat === "document") return false;
  if (["sticker", "gif", "voice", "circle"].includes(cat) || cat.startsWith("live")) return true;
  const mime = (c.mime ?? "").toLowerCase();
  return mime.startsWith("image/") || mime.startsWith("video/") || mime.startsWith("audio/") || /\.(tgs|webm|mp3|ogg|opus|m4a)$/i.test(c.name);
}

/** Should this message's file come down by itself? */
export function wanted(chatId: string, m: ChatMessage): boolean {
  if (m.kind.type !== "file") return false;
  const c = m.kind.content;
  // A file mirrored from another device can be ours but have no local copy.
  if (c.saved_at || m.meta?.deleted) return false;
  const cat = (c.category ?? "").toLowerCase();
  // View-once is opened on purpose, never fetched behind your back.
  if (cat === "once" || cat === "once-seen") return false;
  // download_file handles chunked video via the native large-file path.
  const group = get(groupMap)[chatId];
  if (chatId.startsWith("grp_") && !group) return false;
  if (group?.settings.protected_content || group?.settings.ttl || get(noShare).has(chatId)) return false;
  const s = get(settings);
  if (!s.autoDownloadMedia) return false;
  const ad = { ...AUTODL_DEFAULT, ...(s.autoDl ?? {}) };
  const chat = get(chats).find((x) => x.id === chatId);
  if (!chat || get(chatLocks)[chatId] || !mayWriteMe(chatId)) return false;
  const where = chat.channel ? ad.channels : chatId.startsWith("grp_") ? ad.groups : ad.private;
  if (!where) return false;
  const cap = ad.limitMb * 1024 * 1024;
  return inline(c) ? c.size <= cap : c.size <= Math.min(SMALL_FILE, cap);
}

async function fetchChat(id: string, account: string) {
  if (backgroundQueueDecision(account, accountKey(), id, get(activeId), get(settings).autoDownloadMedia) !== "run") return false;
  if (!get(chats).some(c => c.id === id) || (id.startsWith("grp_") && !get(groupMap)[id])) {
    throw new Error("metadata pending");
  }
  const messages = await api.getMessages(id, LOOK_BACK);
  let failed = false;
  for (const m of messages) {
    if (backgroundQueueDecision(account, accountKey(), id, get(activeId), get(settings).autoDownloadMedia) !== "run") return false;
    if (!wanted(id, m)) continue;
    if (await api.getChatTtl(id)) return true;
    if (backgroundQueueDecision(account, accountKey(), id, get(activeId), get(settings).autoDownloadMedia) !== "run") return false;
    if (!wanted(id, m)) continue;
    try { await api.downloadFile(id, m.id); }
    catch (error) {
      if (/no space|disk full|read.only file system|os error (?:28|30|112|19)\b|device not ready|no such device/i.test(String(error))) {
        pausedUntil = Date.now() + 60000;
        showToast(get(lang) === "ru" ? "Загрузки приостановлены. Проверьте диск и свободное место. Повтор через минуту." : "Downloads paused. Check storage and free space. Retrying in a minute.", 6000);
        throw error;
      }
      failed = true; // Other photos in the album can still succeed.
    }
  }
  if (backgroundQueueDecision(account, accountKey(), id, get(activeId), get(settings).autoDownloadMedia) !== "run") return false;
  if (failed) throw new Error("incomplete downloads");
  return true;
}

function schedule(account: string, id: string, delay: number) {
  const taskKey = pendingEntryKey(account, id);
  if (timers.has(taskKey)) return;
  timers.set(taskKey, setTimeout(() => {
    timers.delete(taskKey);
    queue = queue.then(async () => {
      // A delayed task must never read a different account's same-named chat
      // after an account switch. Leave its persisted queue entry for resume.
      if (backgroundQueueDecision(account, accountKey(), id, get(activeId), get(settings).autoDownloadMedia) !== "run") return;
      if (Date.now() < pausedUntil) { schedule(account, id, pausedUntil - Date.now()); return; }
      try {
        const complete = await fetchChat(id, account);
        if (account !== accountKey()) return;
        if (!complete) {
          // Foreground owns the open chat. Retain pending until it closes.
          if (get(activeId) !== id && get(settings).autoDownloadMedia) schedule(account, id, 450);
          return;
        }
        retries.delete(taskKey);
        const accountPending = pendingFor(account);
        if (!timers.has(taskKey)) accountPending.delete(id);
        if (!accountPending.size) pending.delete(account);
        persist(account);
      } catch {
        if (account !== accountKey()) return;
        const n = (retries.get(taskKey) ?? 0) + 1;
        retries.set(taskKey, n);
        if (n <= 5) schedule(account, id, Math.max(pausedUntil - Date.now(), 1500 * 2 ** n));
      }
    }).catch(() => {});
  }, delay));
}

export function autoFetchSoon(id: string) {
  if (!id || (id.startsWith("__") && id !== "__saved__") || !get(settings).autoDownloadMedia) return;
  const account = accountKey();
  if (!account) return;
  const accountPending = pendingFor(account);
  if (!accountPending.has(id)) { accountPending.add(id); persist(account); }
  if (get(activeId) !== id) schedule(account, id, 450);
}

let previousActive = get(activeId);
activeId.subscribe(id => {
  const previous = previousActive;
  previousActive = id;
  const account = accountKey();
  if (previous && previous !== id && account && pending.get(account)?.has(previous)) {
    schedule(account, previous, 450);
  }
});
