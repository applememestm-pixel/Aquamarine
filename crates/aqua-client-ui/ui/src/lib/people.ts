/**
 * Public profile cards of other people (and the publishing of ours).
 *
 * Cards live on the server directory (name, bio, extras) with the avatar
 * and banner images next to them, so everyone sees the same picture.
 * Fetched lazily, cached here (and the images on disk by the backend),
 * refreshed when a peer's presence says their profile version moved.
 */
import { avatarDisplay } from "./avatarDisplay";
import { writable, derived, get } from "svelte/store";
import { api, assetUrl } from "./tauri";
import { profile, updateProfile, type Profile } from "./profile";
import { info } from "./stores";
import { broadcastPresence, shareActivity } from "./presence";
import { playedTop } from "./played";
import { privacy, isPublic, photoAcl, contactSet } from "./privacy";

export interface PeerCard {
  username: string;
  display_name: string;
  about: string;
  phone: string;
  is_bot: boolean;
  extra: Record<string, unknown>;
  avatar_ver: number;
  banner_ver: number;
  /** "Favourite track" audio version (0 = none). */
  music_ver?: number;
  /** Asset URLs of the cached images ("" when none). */
  avatar: string;
  banner: string;
  /** Asset URL of the cached favourite track ("" when none). */
  music?: string;
  /** When we last fetched (ms). */
  fetched: number;
  /** Highest profile version we've seen announced in presence. */
  pv: number;
  /** The account's ID (never changes, unlike the @name). */
  uid?: string;
  /** Check mark from the relay's @verify bot. */
  verified?: boolean;
  /** A star the owner gave (0 official, 1–8 Boosty), checked against his key. */
  star?: number | null;
}

const KEY = "aqua.peerCards.v1";
function load(): Record<string, PeerCard> {
  try { return JSON.parse(localStorage.getItem(KEY) ?? "{}"); } catch { return {}; }
}
export const peerCards = writable<Record<string, PeerCard>>(load());
peerCards.subscribe((v) => { try { localStorage.setItem(KEY, JSON.stringify(v)); } catch { /* ignore */ } });

/** username → avatar URL, including ourselves. */
/** Avatars from elsewhere (group / channel photos), merged into `avatars`. */
export const extraAvatars = writable<Record<string, string>>({});

export const ownAvatar = derived([profile, avatarDisplay], ([me, display]) => display(me.avatar_url));

export const avatars = derived([peerCards, ownAvatar, info, extraAvatars, avatarDisplay], ([cards, mine, i, extra, display]) => {
  const out: Record<string, string> = { ...extra };
  for (const [u, c] of Object.entries(cards)) if (c.avatar) out[u] = display(c.avatar);
  if (i?.username && mine) out[i.username] = mine;
  return out;
});

export interface ClanInfo { text: string; badge: string; color: string; gid?: string; title?: string; owner?: string }

function asClan(v: unknown): ClanInfo | null {
  if (!v || typeof v !== "object") return null;
  const o = v as Record<string, unknown>;
  const text = typeof o.text === "string" ? o.text.slice(0, 4) : "";
  if (!text) return null;
  return {
    text,
    badge: typeof o.badge === "string" ? o.badge : "star",
    color: typeof o.color === "string" && /^#[0-9a-fA-F]{3,8}$/.test(o.color) ? o.color : "",
    gid: typeof o.gid === "string" ? o.gid : undefined,
    title: typeof o.title === "string" ? o.title.slice(0, 64) : undefined,
    owner: typeof o.owner === "string" ? o.owner : undefined,
  };
}

/** username → the server tag they wear (Discord-style), including ours. */
export const clans = derived([peerCards, profile, info], ([cards, me, i]) => {
  const out: Record<string, ClanInfo> = {};
  for (const [u, c] of Object.entries(cards)) { const t = asClan(c.extra?.clan); if (t) out[u] = t; }
  const mine = asClan(me.clan);
  if (i?.username && mine) out[i.username] = mine;
  return out;
});

/** A profile's channel (`extra.ch`), checked. */
export function asChannel(v: unknown): { gid: string; title: string; owner: string; kind: "group" | "supergroup" | "channel" } | null {
  if (!v || typeof v !== "object") return null;
  const o = v as Record<string, unknown>;
  if (typeof o.gid !== "string" || !o.gid.startsWith("grp_") || typeof o.owner !== "string") return null;
  // No kind: from before groups and servers could go there — a channel.
  const kind = o.kind === "group" || o.kind === "supergroup" ? o.kind : "channel";
  return { gid: o.gid, title: typeof o.title === "string" ? o.title.slice(0, 64) : "", owner: o.owner, kind };
}

export function str(v: unknown): string { return typeof v === "string" ? v : ""; }

const inflight = new Map<string, Promise<void>>();
const STALE_MS = 10 * 60_000;
const CHAT_PROFILE_CONCURRENCY = 4;
const pendingChatProfiles = new Set<string>();
let refreshingChatProfiles = 0;

function skip(u: string): boolean {
  return !u || u.startsWith("grp_") || u.startsWith("__") || u === get(info)?.username;
}

/** Refresh chat avatars and names in the background without starting an
 * entire sidebar's worth of directory and media requests on reconnect. */
export function queueChatProfiles(usernames: string[]) {
  if (!get(info)?.connected) { pendingChatProfiles.clear(); return; }
  const cards = get(peerCards), now = Date.now();
  for (const username of usernames) {
    const card = cards[username];
    if (!skip(username) && !inflight.has(username) && (!card || now - card.fetched >= STALE_MS)) pendingChatProfiles.add(username);
  }
  drainChatProfiles();
}

function drainChatProfiles() {
  if (!get(info)?.connected) { pendingChatProfiles.clear(); return; }
  for (const username of pendingChatProfiles) {
    if (refreshingChatProfiles >= CHAT_PROFILE_CONCURRENCY) break;
    pendingChatProfiles.delete(username);
    refreshingChatProfiles++;
    void refreshPeer(username).finally(() => {
      refreshingChatProfiles--;
      drainChatProfiles();
    });
  }
}

/** Fetch (or refresh) one person's public card + images. */
export function refreshPeer(username: string, force = false): Promise<void> {
  if (skip(username) || !get(info)?.connected) return Promise.resolve();
  const cur = get(peerCards)[username];
  if (!force && cur && Date.now() - cur.fetched < STALE_MS) return Promise.resolve();
  const running = inflight.get(username);
  if (running) return running;
  const job = (async () => {
    try {
      const card = await api.fetchDirectoryProfile(username);
      if (!card) {
        peerCards.update((m) => ({ ...m, [username]: { ...(m[username] ?? blank(username)), fetched: Date.now() } }));
        return;
      }
      // The @name now belongs to another account (relays joined and an
      // older account had it): the chat follows the ID to its new name.
      if (cur?.uid && card.uid && card.uid !== cur.uid) {
        const now = await api.followPeerByUid(username, cur.uid).catch(() => null);
        if (now && now !== username) {
          peerCards.update((m) => { const n = { ...m }; delete n[username]; return n; });
          void refreshPeer(now, true);
          return;
        }
      }
      const av = card.avatar_ver ?? 0, bv = card.banner_ver ?? 0, mv = card.music_ver ?? 0;
      // A star counts only if the owner's signature holds for this very ID (src/stars.rs).
      const st = (card.extra as Record<string, unknown> | undefined)?.st;
      const starUid = card.uid || cur?.uid || "";
      // The card's statement holds up to 8 days; the star relay knows now
      // (a star taken away goes within minutes). Can't ask it: the card.
      const cardKind = st && starUid ? await api.starVerify(starUid, st).catch(() => null) : null;
      // The check mark too: the star relay's list holds on every server
      // (signed like the star); this relay's own mark still counts.
      const live = starUid ? await api.marksLive(starUid).catch(() => null) : null;
      const starKind = live ? live.star : cardKind;
      const verified = !!(card as { verified?: boolean }).verified || live?.check === true || (!live && !!cur?.verified);
      let music = cur && cur.music_ver === mv ? (cur.music ?? "") : "";
      if (mv && !music) music = assetUrl(await api.profileMediaPath(username, "music", mv).catch(() => null));
      let avatar = cur && cur.avatar_ver === av ? cur.avatar : "";
      let banner = cur && cur.banner_ver === bv ? cur.banner : "";
      if (av && !avatar) avatar = assetUrl(await api.profileMediaPath(username, "avatar", av).catch(() => null));
      if (bv && !banner) banner = assetUrl(await api.profileMediaPath(username, "banner", bv).catch(() => null));
      peerCards.update((m) => ({
        ...m,
        [username]: {
          username,
          display_name: card.display_name === "You" ? "" : card.display_name,
          about: card.about,
          phone: card.phone,
          is_bot: card.is_bot,
          extra: (card.extra ?? {}) as Record<string, unknown>,
          avatar_ver: av, banner_ver: bv, music_ver: mv,
          avatar: av ? avatar : "", banner: bv ? banner : "", music: mv ? music : "",
          fetched: Date.now(),
          pv: m[username]?.pv ?? 0,
          uid: card.uid || cur?.uid,
          verified,
          star: starKind,
        },
      }));
    } catch { /* offline — keep the cached card */ }
    finally { inflight.delete(username); }
  })();
  inflight.set(username, job);
  return job;
}

function blank(username: string): PeerCard {
  return { username, display_name: "", about: "", phone: "", is_bot: false, extra: {}, avatar_ver: 0, banner_ver: 0, avatar: "", banner: "", fetched: 0, pv: 0 };
}

/** A peer announced profile version `pv` — refetch if it's new. */
export function notePeerProfileVersion(username: string, pv: number | undefined) {
  if (!pv) return;
  const cur = get(peerCards)[username];
  if (cur && cur.pv >= pv) return;
  peerCards.update((m) => ({ ...m, [username]: { ...(m[username] ?? blank(username)), pv } }));
  void refreshPeer(username, true);
}

// ---------------------------------------------------------------------------
// Our own public profile
// ---------------------------------------------------------------------------

function myExtra(p: Profile): Record<string, unknown> {
  return {
    banner_a: p.banner_a, banner_b: p.banner_b,
    status: p.status ?? "", pronouns: p.pronouns ?? "",
    // Restricted fields stay off the public card; allowed peers get them
    // over E2EE presence instead (presence.ts `pp`).
    birthday: isPublic("birthday") ? (p.birthday ?? "") : "", favourite_music: p.favourite_music ?? "",
    avatar_emoji: p.avatar_emoji ?? "",
    // Forwards of my messages may link to my account (Privacy → Forwarded messages).
    fwd_link: isPublic("forwards"),
    music_title: p.music_ver ? (p.music_title ?? "") : "",
    clan: p.clan ?? null,
    ch: p.channel ?? null,
    card: /^#[0-9a-f]{6}$/i.test(p.card ?? "") ? p.card : "",
    ci: Number.isFinite(p.card_i) ? Math.round(p.card_i as number) : null,
    cg: Number.isFinite(p.card_g) ? Math.round(p.card_g as number) : null,
    es: (p.estatus ?? "").trim() && p.estatus !== "-" ? p.estatus : null,
    pattern: (p.pattern ?? "").slice(0, 16),
    // `nc`: one colour (what older apps read); `ncs`: all 2–3 of a striped one.
    nc: parseNameColor(p.name_color)[0] ?? "",
    ncs: parseNameColor(p.name_color).length > 1 ? parseNameColor(p.name_color).join(",") : "",
    links: (p.links ?? []).filter((l) => /^https?:\/\//i.test(l.url)).slice(0, 12),
    games: (p.games ?? []).slice(0, 12),
    game_ids: Object.fromEntries(Object.entries(p.game_ids ?? {}).filter(([n]) => (p.games ?? []).includes(n)).slice(0, 12)),
    game_note: (p.game_note ?? "").slice(0, 140),
    // More photos / banners (their versions; the files are profile media).
    more: (p.more ?? []).filter((m) => /^(avatar[2-5]|banner[23])$/.test(m.k) && m.v > 0).map(({ k, v }) => ({ k, v })),
    lb: !!p.link_banner,
    // Auto "game collection": top games by play time, only while sharing activity.
    played: get(shareActivity) ? playedTop(8).map((g) => ({ n: g.name, h: Math.round(g.secs / 360) / 10 })) : [],
  };
}

/** The name to publish: never the "You" placeholder of a fresh device. */
export function myPublicName(p: Profile = get(profile)): string {
  const n = (p.display_name ?? "").trim();
  return n && n !== "You" ? n : (get(info)?.username ?? "");
}

/** Signed in on a new device: take my name, bio and colours from the card
 *  already on the server instead of publishing the "You" placeholder. */
/** Take my card from the server: the pictures always when the server has
 *  newer ones (they live there — uploaded from whichever device), the name,
 *  bio and look when the card is at least as new as my last edit here (`pt`).
 *  Returns whether the card won (then there's nothing to publish). */
export async function adoptMyCard(username: string): Promise<boolean> {
  try {
    const card = await api.fetchDirectoryProfile(username);
    if (!card) return false;
    const p = get(profile);
    const x = (card.extra ?? {}) as Record<string, unknown>;
    const media: Partial<Profile> = {};
    for (const kind of ["avatar", "banner"] as const) {
      const ver = (kind === "avatar" ? card.avatar_ver : card.banner_ver) ?? 0;
      const have = (kind === "avatar" ? p.avatar_ver : p.banner_ver) ?? 0;
      // A picture still waiting to go up (data: URL, no version) stays.
      const pendingHere = (kind === "avatar" ? p.avatar_url : p.banner_url)?.startsWith("data:") && !have;
      if (ver > 0 && ver !== have && !pendingHere) {
        const path = await api.profileMediaPath(username, kind, ver).catch(() => null);
        if (path) {
          const url = assetUrl(path) + `?v=${ver}`;
          if (kind === "avatar") { media.avatar_ver = ver; media.avatar_url = url; } else { media.banner_ver = ver; media.banner_url = url; }
        }
      }
    }
    if (Object.keys(media).length) updateProfile(media, true);
    const serverAt = typeof x.pt === "number" ? x.pt : 0;
    const blank = !p.display_name || p.display_name === "You";
    if (!(blank || (p.edited ?? 0) <= serverAt)) return false;
    const patch: Partial<Profile> = { edited: serverAt };
    if (card.display_name && card.display_name !== "You") patch.display_name = card.display_name;
    // Bio, phone and birthday may be private (off the card): only a value on it counts.
    if (card.about) patch.about = card.about;
    if (card.phone) patch.phone = card.phone;
    const str = (k: string) => (typeof x[k] === "string" ? (x[k] as string) : undefined);
    const num = (k: string) => (typeof x[k] === "number" ? (x[k] as number) : undefined);
    if (str("birthday")) patch.birthday = str("birthday");
    if (str("banner_a")) patch.banner_a = str("banner_a");
    if (str("banner_b")) patch.banner_b = str("banner_b");
    if (str("status") !== undefined) patch.status = str("status");
    if (str("pronouns") !== undefined) patch.pronouns = str("pronouns");
    if (str("favourite_music") !== undefined) patch.favourite_music = str("favourite_music");
    if (str("avatar_emoji") !== undefined) patch.avatar_emoji = str("avatar_emoji");
    if (str("card") !== undefined) patch.card = str("card");
    if (str("pattern") !== undefined) patch.pattern = str("pattern");
    if (str("ncs")) patch.name_color = str("ncs");
    else if (str("nc") !== undefined) patch.name_color = str("nc");
    if (num("ci") !== undefined) patch.card_i = num("ci");
    if (num("cg") !== undefined) patch.card_g = num("cg");
    patch.estatus = str("es") ?? "";
    if (Array.isArray(x.links)) patch.links = x.links as Profile["links"];
    if (Array.isArray(x.games)) patch.games = x.games as string[];
    if (str("game_note") !== undefined) patch.game_note = str("game_note");
    if (Array.isArray(x.more)) patch.more = (x.more as { k: string; v: number }[]).filter((m) => m && typeof m.k === "string" && typeof m.v === "number");
    if (typeof x.lb === "boolean") patch.link_banner = x.lb;
    updateProfile(patch, true);
    return true;
  } catch { return false; /* offline: keep what we have */ }
}

/** Push our card (name, bio, extras) to the server and tell peers. */
export async function publishMyProfile(): Promise<void> {
  const p = get(profile);
  await api.publishProfileFull(
    myPublicName(p),
    isPublic("bio") ? p.about : "",
    isPublic("phone") ? p.phone : "",
    { ...myExtra(p), pt: p.edited ?? 0, ...(p.star ? { st: p.star } : {}) },
  );
  updateProfile({ pv: Date.now() });
  broadcastPresence();
}

/** Upload a new avatar / banner from a picked file. */
export async function setMyImage(kind: "avatar" | "banner", path: string): Promise<void> {
  const r = await api.setProfileImage(kind, path);
  applyMyImage(kind, r);
}

/** Picked while offline (or the upload failed): shown here right away,
 *  uploaded as soon as the relay is reachable. */
const PENDING_KEY = "aqua.pendingImage.v1";
interface PendingImage { kind: "avatar" | "banner"; mime: string; b64: string }
function bytesToB64(bytes: number[]): string {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.slice(i, i + 0x8000));
  return btoa(s);
}
function b64ToBytes(b64: string): number[] { const s = atob(b64); const out = new Array<number>(s.length); for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i); return out; }

export async function setMyImageBytes(kind: "avatar" | "banner", mime: string, bytes: number[]): Promise<void> {
  try {
    const r = await api.setProfileImageBytes(kind, mime, bytes);
    applyMyImage(kind, r);
    clearPending(kind);
  } catch (e) {
    // Show it now; keep it for the next connection.
    const b64 = bytesToB64(bytes);
    const local = `data:${mime};base64,${b64}`;
    if (kind === "avatar") updateProfile({ avatar_url: local }); else updateProfile({ banner_url: local });
    updateProfile({ pv: Date.now() });
    try {
      const list = (JSON.parse(localStorage.getItem(PENDING_KEY) ?? "[]") as PendingImage[]).filter((p) => p.kind !== kind);
      list.push({ kind, mime, b64 });
      localStorage.setItem(PENDING_KEY, JSON.stringify(list));
    } catch { /* too big for storage: the next try needs a new pick */ }
    throw new Error(`${e} — saved here, it is uploaded when the server is reachable`);
  }
}
function clearPending(kind: "avatar" | "banner") {
  try {
    const list = (JSON.parse(localStorage.getItem(PENDING_KEY) ?? "[]") as PendingImage[]).filter((p) => p.kind !== kind);
    if (list.length) localStorage.setItem(PENDING_KEY, JSON.stringify(list)); else localStorage.removeItem(PENDING_KEY);
  } catch { /* ignore */ }
}
let flushing = false;
async function flushPendingImages() {
  if (flushing) return;
  let list: PendingImage[] = [];
  try { list = JSON.parse(localStorage.getItem(PENDING_KEY) ?? "[]"); } catch { return; }
  if (!list.length) return;
  flushing = true;
  try {
    for (const p of list) {
      try {
        const r = await api.setProfileImageBytes(p.kind, p.mime, b64ToBytes(p.b64));
        applyMyImage(p.kind, r);
        clearPending(p.kind);
      } catch { /* still offline */ }
    }
  } finally { flushing = false; }
}
// Each new connection (start, reconnect, another server or account): pending
// pictures up, then our card — edits made offline or on another relay would
// otherwise never reach this one, and people saw a bare profile.
let syncedFor = "";
info.subscribe((i) => {
  if (!i?.connected) { syncedFor = ""; return; }
  void flushPendingImages();
  const key = `${i.server_url}|${i.username}`;
  if (key !== syncedFor) { syncedFor = key; setTimeout(() => void syncMyProfileOnConnect(), 0); }
});

function applyMyImage(kind: "avatar" | "banner", r: { ver: number; path: string }) {
  const url = assetUrl(r.path) + `?v=${r.ver}`;
  if (kind === "avatar") updateProfile({ avatar_ver: r.ver, avatar_url: url });
  else updateProfile({ banner_ver: r.ver, banner_url: url });
  updateProfile({ pv: Date.now() });
  broadcastPresence();
}

/** Animated banner (GIF / short video, made silent + light) or favourite track. */
export async function setMyMediaFile(kind: "avatar" | "banner" | "music", path: string): Promise<void> {
  const r = await api.setProfileMediaFile(kind, path);
  if (kind === "music") {
    const title = (path.split(/[\\/]/).pop() ?? "").replace(/\.[^.]+$/, "").replace(/_/g, " ");
    updateProfile({ music_ver: r.ver, music_url: assetUrl(r.path), music_title: title });
    await publishMyProfile();
  } else {
    applyMyImage(kind, r);
  }
}

export async function clearMyMusic(): Promise<void> {
  await api.clearProfileMedia("music");
  updateProfile({ music_ver: 0, music_url: "", music_title: "" });
  await publishMyProfile();
}

export async function clearMyImage(kind: "avatar" | "banner"): Promise<void> {
  await api.clearProfileImage(kind);
  if (kind === "avatar") updateProfile({ avatar_ver: 0, avatar_url: "" });
  else updateProfile({ banner_ver: 0, banner_url: "" });
  updateProfile({ pv: Date.now() });
  broadcastPresence();
}

function dataUrlToBytes(url: string): { mime: string; bytes: number[] } | null {
  const m = /^data:([^;,]+);base64,(.*)$/.exec(url);
  if (!m) return null;
  const bin = atob(m[2]);
  const bytes = new Array<number>(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return { mime: m[1], bytes };
}

/** My star as the star relay has it now onto my profile; true if it changed. */
async function takeMyStar(): Promise<boolean> {
  try {
    const st = await api.myStar();
    const cur = get(profile).star ?? null;
    if ((st?.kind ?? -1) !== (cur?.kind ?? -1) || (st && cur && st.exp - cur.exp > 86_400)) { updateProfile({ star: st }, true); return true; }
  } catch { /* offline */ }
  return false;
}

/** Ask again (my profile opened): a star given or taken away shows without
 *  reconnecting — before, only connecting asked. */
let starAsked = 0;
export async function refreshMyStar(): Promise<void> {
  if (Date.now() - starAsked < 20_000) return;
  starAsked = Date.now();
  if (await takeMyStar()) await publishMyProfile();
}

/** On connect: publish our card, and migrate an old local-only avatar
 *  (a data: URL from before avatars lived on the server) up to it. */
export async function syncMyProfileOnConnect(): Promise<void> {
  const p = get(profile);
  try {
    if (p.avatar_url?.startsWith("data:") && !p.avatar_ver) {
      const d = dataUrlToBytes(p.avatar_url);
      if (d) await setMyImageBytes("avatar", d.mime, d.bytes);
    }
    // A newer card on the server (set up on another device, or this one is
    // new): take it rather than publish this device's older one over it.
    const me = get(info)?.username;
    // My star (if the owner gave me one) goes on my card.
    const starChanged = await takeMyStar();
    const adopted = me ? await adoptMyCard(me) : false;
    if (!adopted || starChanged) await publishMyProfile();
    else broadcastPresence();
    await syncPhotoPrivacy();
  } catch (e) {
    console.warn("profile sync", e);
  }
}

/** Push the profile-photo allow / deny list to the server. */
export async function syncPhotoPrivacy(): Promise<void> {
  const acl = photoAcl();
  await api.setPhotoPrivacy(acl.everybody, acl.allow, acl.deny);
}

// Re-apply privacy whenever the rules (or who counts as a contact) change:
// republish the public card, the photo list, and per-peer presence.
let privTimer: ReturnType<typeof setTimeout> | null = null;
let rulesSig = "", contactsSig = "";
let pending = { publish: false, photo: false };
function onPrivacyChanged() {
  // The chat list refreshes on every message, so only act when the rules or
  // the actual set of contacts moved.
  const rules = get(privacy);
  const rs = JSON.stringify(rules);
  const cs = [...get(contactSet)].sort().join(",");
  const rulesMoved = rulesSig !== "" && rs !== rulesSig;
  const contactsMoved = contactsSig !== "" && cs !== contactsSig && rules.photo.who === "contacts";
  rulesSig = rs; contactsSig = cs;
  if (!rulesMoved && !contactsMoved) return;
  if (rulesMoved) pending.publish = true;
  pending.photo = true;
  if (privTimer) clearTimeout(privTimer);
  privTimer = setTimeout(async () => {
    privTimer = null;
    const job = pending;
    pending = { publish: false, photo: false };
    if (!get(info)?.connected) { if (job.publish) broadcastPresence(); return; }
    if (job.publish) { try { await publishMyProfile(); } catch (e) { console.warn("publish after privacy change", e); } }
    if (job.photo) { try { await syncPhotoPrivacy(); } catch (e) { console.warn("photo privacy", e); } }
  }, 700);
}
privacy.subscribe(onPrivacyChanged);
contactSet.subscribe(onPrivacyChanged);

/** Someone's emoji status from their public card ("" when none). */
/** Name and quote colours people can pick (Telegram's profile colours):
 *  one colour, or two / three for a striped quote bar. A value is
 *  "#rrggbb" or "#rrggbb,#rrggbb[,#rrggbb]". */
export const NAME_COLORS = [
  "#FF6B6B", "#FFA94D", "#FFD43B", "#51CF66", "#20C997", "#3BC9DB", "#4DABF7", "#845EF7", "#B197FC", "#F783AC", "#E599F7", "#ADB5BD",
  "#FF6B6B,#FFC078", "#FFA94D,#FFE066", "#51CF66,#C0EB75", "#3BC9DB,#A5D8FF", "#4DABF7,#91A7FF", "#845EF7,#F783AC", "#F783AC,#FFC9C9", "#20C997,#FFD43B",
  "#4DABF7,#FF6B6B,#F8F9FA", "#FF6B6B,#F8F9FA,#51CF66", "#FFD43B,#4DABF7,#FF6B6B", "#845EF7,#3BC9DB,#51CF66", "#FFA94D,#F783AC,#845EF7",
];
/** A name colour value → its 1–3 colours ([] when none / malformed). */
export function parseNameColor(v: unknown): string[] {
  if (typeof v !== "string") return [];
  const parts = v.split(",").map((x) => x.trim()).filter(Boolean);
  return parts.length >= 1 && parts.length <= 3 && parts.every((x) => /^#[0-9a-f]{6}$/i.test(x)) ? parts : [];
}
/** The quote bar: one colour, or Telegram-like stripes of two / three. */
export function nameColorBar(cols: string[]): string {
  if (cols.length < 2) return cols[0] ?? "var(--accent)";
  const step = 6;
  return `repeating-linear-gradient(180deg, ${cols.map((c, i) => `${c} ${i * step}px ${(i + 1) * step}px`).join(", ")})`;
}
/** Someone's chosen name colours (their card: `extra.ncs`, else `extra.nc`), or []. */
export function nameColorsOf(cards: Record<string, { extra?: Record<string, unknown> } | undefined>, user: string): string[] {
  const ex = cards[user]?.extra;
  const multi = parseNameColor(ex?.ncs);
  return multi.length ? multi : parseNameColor(ex?.nc).slice(0, 1);
}

export function emojiStatusOf(cards: Record<string, { extra?: Record<string, unknown> } | undefined>, user: string): string {
  const v = cards[user]?.extra?.es;
  return typeof v === "string" ? v : "";
}
