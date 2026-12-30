import { writable } from "svelte/store";

export const DRAWER_ITEMS = [
  ["profile", "Profile"], ["accounts", "Switch account"], ["add", "Add account"],
  ["chats", "Chats"], ["calls", "Calls"], ["files", "Files"], ["contacts", "Contacts"],
  ["music", "Music"], ["settings", "Settings"], ["archive", "Archived chats"],
  ["saved", "Saved Messages"], ["ghost", "Ghost mode"], ["qr", "Scan QR code"], ["theme", "Day / night mode"],
] as const;

export type DrawerItem = typeof DRAWER_ITEMS[number][0];
const key = "aqua.drawerHidden.v1";
function load(): DrawerItem[] {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(key) ?? "[]");
    if (Array.isArray(raw)) return DRAWER_ITEMS.map(([id]) => id).filter((id) => raw.includes(id));
  } catch { /* use defaults */ }
  return [];
}
export const drawerHidden = writable<DrawerItem[]>(load());
drawerHidden.subscribe((hidden) => {
  try { localStorage.setItem(key, JSON.stringify(hidden)); } catch { /* storage unavailable */ }
});
export function toggleDrawerItem(id: DrawerItem) {
  drawerHidden.update((hidden) => hidden.includes(id) ? hidden.filter((item) => item !== id) : [...hidden, id]);
}
