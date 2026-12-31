import { writable, get } from "svelte/store";

export type SystemManager = "stickers" | "bots";
export type ManagerPlacement = "normal" | "pinned" | "hidden";
export const systemManager = writable<SystemManager | null>(null);
export const managerPreferences = writable<Record<string, Partial<Record<SystemManager, ManagerPlacement>>>>(load());

function load() {
  try {
    const raw = JSON.parse(localStorage.getItem("aqua.systemManagerPlacement.v1") || "{}");
    return raw && typeof raw === "object" && !Array.isArray(raw) ? raw : {};
  } catch { return {}; }
}
managerPreferences.subscribe(value => {
  try { localStorage.setItem("aqua.systemManagerPlacement.v1", JSON.stringify(value)); } catch { /* device storage unavailable */ }
});
export function managerAccount(info: {registered?: boolean; username?: string | null; data_dir?: string | null; server_url?: string | null; uid?: string | null} | null | undefined, locked: boolean): string {
  return !locked && info?.registered && info.username && info.data_dir && info.server_url
    ? JSON.stringify([info.username, info.data_dir, info.server_url.replace(/\/+$/, "")]) : "";
}
export function placement(prefs: Record<string, Partial<Record<SystemManager, ManagerPlacement>>>, account: string, manager: SystemManager): ManagerPlacement {
  const value = prefs[account]?.[manager];
  return value === "pinned" || value === "hidden" ? value : "normal";
}
export function setManagerPlacement(account: string, manager: SystemManager, value: ManagerPlacement) {
  if (!account) return;
  managerPreferences.update(prefs => ({...prefs,[account]: {...prefs[account],[manager]: value}}));
  if (value === "hidden" && get(systemManager) === manager) systemManager.set(null);
}
export function closeManager(manager?: SystemManager) {
  if (!manager || get(systemManager) === manager) systemManager.set(null);
}
