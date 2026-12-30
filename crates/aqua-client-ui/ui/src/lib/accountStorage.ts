import { invoke } from "@tauri-apps/api/core";

const DEVICE_KEYS = new Set([
  "aqua-settings", "aqua.lang", "aqua.keybindings.v1", "aqua.kbH", "aqua.listWidth",
  "aqua.hostRelay", "aqua.player.volume", "aqua.player.speed", "aqua.reader.scale", "aqua.servers.v1", "aqua.updates.v1",
  "aqua.acct",
]);

/** Whose the per-account part of localStorage is (an account slot). */
export const OWNER = "aqua.acct";

// Component writers register synchronous flushes; account switch captures the
// latest edits before native code advances the active account pointer.
const flushers = new Set<() => void>();
export function registerAccountFlush(flush: () => void): () => void {
  flushers.add(flush);
  return () => { flushers.delete(flush); };
}

export function snapshot(storage: Storage = localStorage): string {
  const out: Record<string, string> = Object.create(null);
  const count = storage.length;
  for (let i = 0; i < count; i++) {
    const k = storage.key(i);
    if (k === null) throw new Error("Account storage changed during snapshot");
    if (!DEVICE_KEYS.has(k)) {
      const v = storage.getItem(k);
      if (v === null) throw new Error("Account storage changed during snapshot");
      out[k] = v;
    }
  }
  if (storage.length !== count) throw new Error("Account storage changed during snapshot");
  return JSON.stringify(out);
}

export function prepareAccountSnapshot(storage: Storage = localStorage): string {
  for (const flush of [...flushers]) flush();
  return snapshot(storage);
}

function restore(store: string | null) {
  const next = JSON.parse(store ?? "{}") as Record<string, string>;
  if (!next || Array.isArray(next) || typeof next !== "object" ||
      Object.values(next).some(v => typeof v !== "string")) throw new Error("Invalid account storage");
  const drop: string[] = [];
  for (let i = 0; i < localStorage.length; i++) {
    const k = localStorage.key(i);
    if (k && !DEVICE_KEYS.has(k) && !Object.hasOwn(next, k)) drop.push(k);
  }
  for (const k of drop) localStorage.removeItem(k);
  for (const [k, v] of Object.entries(next)) {
    if (!DEVICE_KEYS.has(k) && localStorage.getItem(k) !== v) localStorage.setItem(k, v);
  }
}

// Run before any module that reads account-specific settings or subscribes to stores.
export async function accountBoot() {
  if (!(window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) return;
  const owner = localStorage.getItem(OWNER);
  const store = snapshot();
  const result = await invoke<{slot:string; store:string|null}>("account_boot", { owner, store });
  if (result.store !== null) {
    try { restore(result.store); }
    catch (error) { restore(store); throw error; }
  }
  if (owner !== result.slot) localStorage.setItem(OWNER, result.slot);
}
