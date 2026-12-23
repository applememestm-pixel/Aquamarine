/** Opening state of GroupPanel — kept out of the component so the component itself can load lazily. */
import type { DetailAction } from "../components/ChatDetailActions.svelte";
import { writable } from "svelte/store";
export const groupPanelId = writable<string | null>(null);
/** Open straight at a page (e.g. a room's settings from its context menu). */
export const groupPanelStart = writable<{ page: string; room?: string; actions?: DetailAction[] } | null>(null);
export function openGroupPanel(gid: string, start?: { page: "info" | "room-edit" | "room-perms" | "rooms"; room?: string; actions?: DetailAction[] }) {
  groupPanelStart.set(start ?? null);
  groupPanelId.set(null);
  groupPanelId.set(gid);
}
export function closeGroupPanel() { groupPanelId.set(null); }
