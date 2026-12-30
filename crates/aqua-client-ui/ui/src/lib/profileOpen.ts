/** Resolve a profile on the existing, authenticated directory only.
 * No relay connection, contact creation, first message or payment implied. */
import { get } from "svelte/store";
import { info } from "./stores";
import { api } from "./tauri";
import { profileIdentityMatches, profileScopeAllowed, validProfileName, type ProfileTarget } from "./profileLink";
import { tr } from "./i18n";

export const profileAccountKey = () => { const i = get(info); return JSON.stringify([i?.username, i?.data_dir, i?.server_url, i?.uid]); };
export async function lookupLinkedProfile(target: ProfileTarget) {
  if (!validProfileName(target.username)) return { profile: null, owner: "", error: tr("Invalid Aquamarine profile link") };
  const i = get(info);
  if (!i?.connected || !i.registered || !i.server_url) return { profile: null, owner: "", error: tr("Not connected to a server") };
  const owner = profileAccountKey();
  if (!(await profileScopeAllowed(target, i.server_url))) return { profile: null, owner: "", error: tr("This profile link belongs to a different server. Choose the correct account or server yourself.") };
  if (profileAccountKey() !== owner || !get(info)?.connected) return { profile: null, owner: "", error: tr("Account changed. Open the profile link again.") };
  const p = await api.fetchDirectoryProfile(target.username).catch(() => null);
  if (profileAccountKey() !== owner || !get(info)?.connected) return { profile: null, owner: "", error: tr("Account changed. Open the profile link again.") };
  if (!p) return { profile: null, owner: "", error: tr("No user @{u} on this server", { u: target.username }) };
  if (!profileIdentityMatches(target, p)) return { profile: null, owner: "", error: tr("Profile identity does not match this link. No contact was added.") };
  return { profile: p, error: "", owner };
}
export async function openLinkedProfile(target: ProfileTarget) {
  const result = await lookupLinkedProfile(target);
  if (!result.profile) {
    const { showToast } = await import("./components/Toast.svelte");
    showToast(result.error);
    return false;
  }
  if (result.profile.username === get(info)?.username) {
    const { openProfile } = await import("./components/ProfileModal.svelte");
    if (profileAccountKey() !== result.owner || !get(info)?.connected) return false;
    openProfile();
  } else {
    const { openNewChat } = await import("./components/NewChatSheet.svelte");
    if (profileAccountKey() !== result.owner || !get(info)?.connected) return false;
    openNewChat(result.profile, result.owner);
  }
  return true;
}
