import { writable, derived } from "svelte/store";
import { api, type AccountSlot } from "./tauri";
import { tr } from "./i18n";
import { stopCircle } from "./circleSession";

/**
 * Several accounts on one device (Rust: accounts.rs). Each one has its own
 * data directory; the webview's localStorage is shared, so the per-account
 * part of it (pins, folders, privacy, drafts, …) is handed over on a switch
 * and the other account's copy comes back. What belongs to the device —
 * the look, the language, the shortcuts — stays as it is.
 */
import { OWNER, snapshot } from "./accountStorage";

export const accounts = writable<AccountSlot[]>([]);

/** Accounts one app may hold at once (accounts.rs::MAX_ACCOUNTS). */
export const MAX_ACCOUNTS = 3;
/** No room for one more: three already, none of them an unfinished sign-in
 *  ("Add account" goes back to that one). */
export const accountsFull = derived(accounts, (l) => l.length >= MAX_ACCOUNTS && l.every((a) => a.active || a.registered));

export async function loadAccounts(): Promise<AccountSlot[]> {
  try { const l = await api.accountsList(); accounts.set(l); return l; } catch { return []; }
}

/** Open another account ("new" = sign in to / create one more). The app
 *  starts over in it. */
export async function switchAccount(slot: string): Promise<void> {
  // This page keeps running until the relaunch (and a phone's WebView may
  // not write the storage out in time), so the other account's copy is put
  // in at the next start, by `accountBoot` — not here, where whatever this
  // page still saved landed on top of it (the name and photo of one account
  // ended up on another).
  try { if (localStorage.getItem(OWNER) === null) localStorage.setItem(OWNER, (await api.accountsList()).find((a) => a.active)?.slot ?? ""); } catch { /* storage blocked */ }
  try { await api.accountSwitch(slot, snapshot()); }
  catch (e) { throw String(e).includes("max-accounts") ? tr("At most {n} accounts in one app. Log out of one to add another.", { n: MAX_ACCOUNTS }) : e; }
  stopCircle();
  // The app closes and opens again in that account (where a platform can't
  // reopen itself, the next start does).
  await api.appRelaunch();
}
