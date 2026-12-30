/**
 * Shareable profile references, not authentication or server invitations.
 * The website receives only the public @name. A relay scope hash and public
 * account ID live in the URL fragment (never sent to the website). A private
 * or LAN relay address itself is never copied into an HTTPS share link.
 */
export const PROFILE_ORIGIN = "https://aquamarinemessenger.pw";
export const PROFILE_PATH = "/profile.html";
export interface ProfileTarget {
  username: string;
  /** Legacy native QR only; never published by profileShareUrl. */
  server?: string;
  relayKey?: string;
  uid?: string;
}
export function validProfileName(value: string): boolean { return /^[a-z0-9_.]{3,32}$/i.test(value); }
export function validProfileUid(value: string): boolean { return /^[0-9]{10}$/.test(value); }

/** Do not interpret relay URLs containing credentials, tokens or fragments. */
export function normalizedProfileRelay(value: string): string | null {
  try {
    const u = new URL(value.trim());
    if (!["http:", "https:"].includes(u.protocol) || !u.hostname || u.username || u.password || u.search || u.hash) return null;
    return u.origin + u.pathname.replace(/\/+$/, "");
  } catch { return null; }
}
export async function profileRelayKey(relay: string): Promise<string | null> {
  const canonical = normalizedProfileRelay(relay);
  if (!canonical) return null;
  try {
    const digest = await globalThis.crypto.subtle.digest("SHA-256", new TextEncoder().encode("aqua-profile-relay-v1\0" + canonical));
    return Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, "0")).join("");
  } catch { return null; }
}

/** A link must carry either a relay scope or a public account ID; a bare
 * username must not be presented as a universal federation identity. */
export async function profileShareUrl(username: string, relay = "", uid = ""): Promise<string | null> {
  if (!validProfileName(username)) return null;
  const key = relay ? await profileRelayKey(relay) : null;
  const id = validProfileUid(uid) ? uid : "";
  if (!key && !id) return null;
  const url = new URL(PROFILE_PATH, PROFILE_ORIGIN);
  url.searchParams.set("u", username.toLowerCase());
  const scope = new URLSearchParams();
  if (key) scope.set("r", key);
  if (id) scope.set("i", id);
  url.hash = scope.toString();
  return url.href;
}

export function looksLikeProfileLink(text: string): boolean {
  try { const u = new URL(text.trim()); return u.hostname === new URL(PROFILE_ORIGIN).hostname && u.pathname === PROFILE_PATH; }
  catch { return false; }
}

export function parseProfileLink(text: string): ProfileTarget | null {
  if (typeof text !== "string" || text.length > 1024) return null;
  try {
    const u = new URL(text.trim());
    if (u.origin !== PROFILE_ORIGIN || u.pathname !== PROFILE_PATH || u.username || u.password) return null;
    const name = u.searchParams.get("u");
    if (!name || !validProfileName(name) || [...u.searchParams].length !== 1) return null;
    const fragment = new URLSearchParams(u.hash.slice(1));
    if ([...fragment].some(([k]) => k !== "r" && k !== "i") || fragment.getAll("r").length > 1 || fragment.getAll("i").length > 1) return null;
    const relayKey = fragment.get("r"), uid = fragment.get("i");
    if (relayKey !== null && !/^[a-f0-9]{64}$/.test(relayKey) || uid !== null && !validProfileUid(uid) || !relayKey && !uid) return null;
    return { username: name.toLowerCase(), ...(relayKey ? { relayKey } : {}), ...(uid ? { uid } : {}) };
  } catch { return null; }
}

/** Only inspect the current connected directory. A different relay hash is
 * allowed solely when a public UID is supplied and can be verified there. */
export async function profileScopeAllowed(target: ProfileTarget, activeRelay: string): Promise<boolean> {
  if (target.server) {
    const a = normalizedProfileRelay(target.server), b = normalizedProfileRelay(activeRelay);
    if (!a || !b || a !== b) return false;
  }
  if (target.relayKey) {
    const own = await profileRelayKey(activeRelay);
    if (!own || own !== target.relayKey) return !!target.uid && validProfileUid(target.uid);
  }
  return true;
}
export function profileIdentityMatches(target: ProfileTarget, found: { username: string; uid?: string }): boolean {
  return validProfileName(target.username) && found.username.toLowerCase() === target.username.toLowerCase()
    && (!target.uid || found.uid === target.uid);
}
