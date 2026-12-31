import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { tr } from "./i18n";
import { chatListSnapshots } from "./chatListSnapshots";
import { noteWrote } from "./wrote";
import type { MessagesDelta } from "./chatHistory";

/**
 * Turn a local file path into a URL the webview can load directly through
 * Tauri's asset protocol — streamed from disk, no IPC and no base64. This
 * is the fast path for inline media (images, video, audio, stickers);
 * `read_media_bytes` stays as a fallback for odd cases.
 */
/** One relay in the sign-in server picker (servers.rs). */
export interface ServerProbe {
  url: string; host: string; port: number; ip: string | null;
  scope: "loopback" | "lan" | "emulator" | "public" | null;
  ok: boolean; ms: number | null; users: number | null; online: number | null;
  country: string | null; country_code: string | null; city: string | null;
  /** Why it didn't answer (servers.rs why_failed). */
  why?: "refused" | "timeout" | "dns" | "proxy" | "http" | "other" | null;
}

/** One account on this device (accounts.rs); slot "" is the first one. */
/** A public group / channel's @name on the server (aqua-server group_names). */
export interface PublicGroup { username: string; gid: string; title: string; kind: "group" | "channel"; admin: string }

export interface AccountSlot {
  slot: string; registered: boolean; username: string | null; server_url: string | null; active: boolean;
  /** Logged out there: whose keys it still holds (if known); has_keys — it has a vault. */
  last?: string | null; has_keys?: boolean;
}

export function assetUrl(path: string | null | undefined): string {
  if (!path) return "";
  try { return convertFileSrc(path); } catch { return ""; }
}
import type {
  ArticleMedia,
  AttachResult,
  BotInfo,
  ChatMessage,
  ChatSummary,
  DirProfile,
  DownloadResult,
  FingerprintView,
  Group,
  InitInfo,
  LocalMediaList,
  Activity,
  SendResult,
  StickerImportReport,
  StickerPack,
} from "./types";

export interface LinkPreview {
  url: string;
  kind: "page" | "image" | "video" | "youtube" | "telegraph";
  site: string | null;
  title: string | null;
  description: string | null;
  image_path: string | null;
  video_url: string | null;
  video_mime: string | null;
  video_size: number | null;
  youtube_id: string | null;
  telegraph_path: string | null;
}
/** `GET /v1/me/quota` (aqua-server quota.rs). Sizes in bytes. */
export interface ServerQuota {
  tier: "guest" | "account" | "secure" | "star12" | "star35" | "star6";
  limits: { files: number; file_max: number; hist: number; backup: number; bots: number };
  files_limit: number;
  /** A guest: the files limit is shared by all guests of the server. */
  shared: boolean;
  used: { files: number; hist: number; backup: number; bots: number };
  /** Over the files limit since (s); files over it go at `free_at`. */
  over_since: number | null;
  free_at: number | null;
}
export interface CachedMedia { path: string; mime: string; size: number }
export interface TelegraphPage {
  path: string;
  url: string;
  title: string;
  description?: string;
  author_name?: string;
  author_url?: string;
  image_url?: string;
  views?: number;
  content?: import("./markup").TgNode[];
}

export interface IncomingPayload {
  account_scope?: [string,string];
  preview?: string;
  peer_id: string;
  text: string;
  time: string;
  is_new_chat: boolean;
}

export interface GpuStatus { mode: "auto" | "on" | "off"; software: boolean; reason: string; dmabuf?: boolean; dmabuf_pending?: boolean }

/** One device of my account (Settings → Devices). */
export interface PendingDevice { id: string; name: string; addr: string; at: number; added: number }
export interface DeviceTrust { pending: PendingDevice[]; trusted: string[]; this: string }
export interface SecurityState { lock: boolean; totp: boolean; backup_left: number; /** The server requires two-step codes (1.2.0). */ required?: boolean; /** Linked Telegram (@name), 1.2.0-4. */ tg?: string | null; telegram_login?: boolean }

export interface DeviceInfo {
  addr: string; id: string; primary: boolean; name: string; added: number; online: boolean; current: boolean;
}

/** Times come as local "HH:MM:SS"; the seconds show only when asked for. */
function shownTime(t: string): string {
  if (!/^\d\d:\d\d:\d\d$/.test(t)) return t;
  let secs = false;
  try { secs = !!JSON.parse(localStorage.getItem("aqua-settings") || "{}").showSeconds; } catch { /* default */ }
  return secs ? t : t.slice(0, 5);
}

const shownMessage = (m: ChatMessage): ChatMessage => ({ ...m, time: shownTime(m.time) });

/** This account's data can't be opened (vault_key.rs::BootInfo). */
export interface VaultBoot { reason: string; has_recovery: boolean }

export const api = {
  initApp:            (): Promise<InitInfo>                                        => invoke("init_app"),
  completeRegistration: (username: string, email: string | null): Promise<InitInfo> => invoke("complete_registration", { username, email }),
  logOut:             (): Promise<InitInfo>                                        => invoke("log_out"),
  listChats: async (): Promise<ChatSummary[]> => {
    const revision=chatListSnapshots.begin();
    const rows=await invoke<ChatSummary[]>("list_chats");
    return chatListSnapshots.tag(rows.map((c) => ({ ...c, time: shownTime(c.time), ...(c.id === "__replies__" ? { name: tr("Replies") } : {}), ...(c.id === "__saved__" ? { name: tr("Saved Messages"), preview: c.preview === "Note to self — only you see this" ? tr(c.preview) : c.preview } : {}) })).filter((c) => c.id !== "welcome"),revision);
  },
  /** The whole history, or only its last `limit` messages. */
  getMessages:        (peer_id: string, limit?: number): Promise<ChatMessage[]>    => invoke<ChatMessage[]>("get_messages", { peerId: peer_id, limit }).then((l) => l.map(shownMessage)),
  getMessagesDelta:   (peer_id: string, since: number | null): Promise<MessagesDelta> => invoke<MessagesDelta>("get_messages_delta", { peerId: peer_id, since }).then((d) => ({ ...d, changed: d.changed.map(shownMessage) })),
  setTzOffset:        (minutes: number): Promise<void> => invoke("set_tz_offset", { minutes }),
  /** Stars (src/stars.rs): someone's statement → its kind if real; my own from my relay. */
  starVerify:         (uid: string, star: unknown): Promise<number | null>          => invoke("star_verify", { uid, star }),
  relayIce:           (): Promise<RTCIceServer | null> => invoke("relay_ice"),
  marksLive:          (uid: string): Promise<{ star: number | null; check: boolean | null }> => invoke("marks_live", { uid }),
  myStar:             (): Promise<{ uid: string; kind: number; exp: number; sig: string } | null> => invoke("my_star"),
  sendMessage:        (peer_id: string, text: string): Promise<SendResult>        => invoke<SendResult>("send_message", { peerId: peer_id, text }).then(result=>{noteWrote(peer_id);return result;}),
  verifyFingerprint:  (peer_id: string): Promise<FingerprintView>                  => invoke("verify_fingerprint", { peerId: peer_id }),
  sessionFingerprint: (): Promise<string>                                          => invoke("session_fingerprint"),
  connectToServer:    (server_url: string, username: string): Promise<InitInfo>    => invoke("connect_to_server", { serverUrl: server_url, username }),
  setNetworkProxy:    (url: string): Promise<InitInfo>                             => invoke("set_network_proxy", { url }),

  // Email registration + user directory
  /** purpose: the relay answers at once if the e-mail already has an account (signup) or has none (signin/reset). */
  requestEmailCode:   (server_url: string, email: string, purpose?: "signup" | "signin" | "reset", nonce?: string, invite?: string): Promise<{ dev_code: string | null; delivery_failed: boolean; error: string | null }> => invoke("request_email_code", { serverUrl: server_url, email, purpose: purpose ?? null, nonce: nonce ?? null, invite: invite ?? null }),
  pollEmailCode:      (server_url: string, email: string, nonce: string): Promise<string | null> => invoke("poll_email_code", { serverUrl: server_url, email, nonce }),
  verifyEmailCode:    (server_url: string, email: string, code: string): Promise<string> => invoke("verify_email_code", { serverUrl: server_url, email, code }),
  /** A pass for a private server of my network (10 minutes, once). */
  passCreate:         (): Promise<{ pass: string; expires: number; home: string }> => invoke("pass_create"),
  changeLoginPassword: (login: string, current: string, next: string): Promise<void> => invoke("change_login_password", { login, current, next }),
  /** Sign-up without e-mail (relays 1.2.0-1+): @username + password. */
  signupPlain:        (server_url: string, username: string, password: string, display_name?: string, invite?: string, tg_ticket?: string): Promise<string> => invoke("signup_plain", { serverUrl: server_url, username, password, displayName: display_name ?? null, invite: invite ?? null, tgTicket: tg_ticket ?? null }),
  /** Add this device to an account with two-step verification. */
  signinPlain:        (server_url: string, login: string, password: string, totp?: string, recovery?: string, tg_ticket?: string): Promise<string> => invoke("signin_plain", { serverUrl: server_url, login, password, totp: totp ?? null, recovery: recovery ?? null, tgTicket: tg_ticket ?? null }),
  /** An Android Motion Photo (JPEG with a clip inside) — can go as a live photo. */
  hasMotionClip:      (path: string): Promise<boolean> => invoke("has_motion_clip", { path }),
  signinTelegramOnly: (server_url: string, login: string, tg_ticket: string, totp?: string): Promise<string> => invoke("signin_telegram_only", { serverUrl: server_url, login, tgTicket: tg_ticket, totp: totp ?? null }),
  /** Telegram sign-in (the relay's bot): start → open `link` → poll. */
  tgLoginStart:       (server_url: string): Promise<{ code: string; link: string; bot: string }> => invoke("tg_login_start", { serverUrl: server_url }),
  tgLoginPoll:        (server_url: string, code: string): Promise<{ done: boolean; ticket?: string; name?: string; error?: string | null }> => invoke("tg_login_poll", { serverUrl: server_url, code }),
  tgLink:             (ticket: string, telegramLogin?: boolean): Promise<SecurityState> => invoke("tg_link", { ticket, telegramLogin: telegramLogin ?? null }),
  tgUnlink:           (): Promise<SecurityState> => invoke("tg_unlink"),
  registerAccount:    (server_url: string, username: string, ticket: string, display_name: string, about: string, phone: string, password?: string, email?: string): Promise<void> => invoke("register_account", { serverUrl: server_url, username, ticket, displayName: display_name, about, phone, password: password || null, email: email || null }),
  listDevices:        (): Promise<DeviceInfo[]> => invoke("list_devices"),
  /** Devices of my account waiting for approval here (devtrust.rs). */
  deviceTrust:        (): Promise<DeviceTrust> => invoke("device_trust"),
  deviceApprove:      (id: string): Promise<void> => invoke("device_approve", { id }),
  deviceDecline:      (id: string): Promise<void> => invoke("device_decline", { id }),
  /** Sign-in protection: two-step codes and "no new devices" (security.rs). */
  supportFeed: (): Promise<any> => invoke("support_feed"),
  supportPolicy: (enabled: boolean, recoveryPhrase?: string): Promise<void> => invoke("support_policy", { enabled, recoveryPhrase: recoveryPhrase || null }),
  supportDecide: (id: string, allow: boolean): Promise<{code?:string,expires:number}> => invoke("support_decide", { id, allow }),
  supportFinish: (serverUrl: string, id: string, code: string): Promise<string> => invoke("support_finish", { serverUrl, id, code }),
  securityGet:        (serverUrl?: string): Promise<SecurityState> => invoke("security_get", { serverUrl: serverUrl || null }),
  securitySetLock:    (lock: boolean, code?: string): Promise<SecurityState> => invoke("security_set_lock", { lock, code: code || null }),
  /** `code`: with codes already on, a current one moves them to another app. */
  totpSetup:          (serverUrl?: string, code?: string): Promise<{ secret: string; uri: string }> => invoke("totp_setup", { serverUrl: serverUrl || null, code: code || null }),
  totpEnable:         (code: string, serverUrl?: string): Promise<{ backup: string[] }> => invoke("totp_enable", { code, serverUrl: serverUrl || null }),
  totpDisable:        (code: string): Promise<void> => invoke("totp_disable", { code }),
  totpBackup:         (code: string): Promise<{ backup: string[] }> => invoke("totp_backup", { code }),
  removeDevice:       (id: string): Promise<void> => invoke("remove_device", { id }),
  renameDevice:       (id: string, name: string): Promise<void> => invoke("rename_device", { id, name }),
  loginAccount:       (server_url: string, ticket: string, password: string, email?: string, totp?: string, recovery?: string): Promise<string> =>
    invoke("login_account", { serverUrl: server_url, ticket, password, email: email || null, totp: totp || null, recovery: recovery || null }),
  fedPeers:           (server_url: string): Promise<{ federated: boolean; self?: string; servers: string[] }> => invoke("fed_peers", { serverUrl: server_url }),
  probeServers:       (urls: string[]): Promise<ServerProbe[]>                  => invoke("probe_servers", { urls }),
  publicServers:      (): Promise<{ url: string; name: string | null; note: string | null }[]> => invoke("public_servers"),
  scanLanRelays:      (port?: number): Promise<string[]>                        => invoke("scan_lan_relays", { port: port ?? null }),
  backupStatus:       (): Promise<BackupStatus> => invoke("backup_status"),
  backupEnable:       (password: string): Promise<string> => invoke("backup_enable", { password }),
  backupPhrase:       (): Promise<string | null> => invoke("backup_phrase"),
  /** Auto-delete timer of a chat in seconds (0 = off). */
  /** Send to a bot without showing it in the chat (button press / mini app data). */
  /** My signed device list (1.2.0-5). */
  devlistStatus:      (): Promise<{ published: boolean; ver: number | null; devices: number; this_listed: boolean }> => invoke("devlist_status"),
  devlistReset:       (): Promise<void> => invoke("devlist_reset"),
  devlistResets:      (): Promise<string[]> => invoke("devlist_resets"),
  devlistResetSeen:   (user: string): Promise<void> => invoke("devlist_reset_seen", { user }),
  /** One message to a bot, without a chat with it (guest bots, the secretary). */
  botHandOver:        (bot: string, text: string): Promise<void> => invoke("bot_hand_over", { bot, text }),
  botSendRaw:         (peer_id: string, text: string): Promise<void> => invoke("bot_send_raw", { peerId: peer_id, text }),
  /** Signed initData for a bot's mini app. */
  webappInit:         (bot: string, start_param?: string): Promise<{ init_data: string; signed: boolean }> => invoke("webapp_init", { bot, startParam: start_param ?? null }),
  /** The bot's menu button. */
  /** The bot's commands (setMyCommands) for the "/" hints. */
  botCommands:        (bot: string): Promise<{ command: string; description: string }[]> => invoke("bot_commands", { bot }),
  webappMenu:         (bot: string): Promise<{ type: string; text?: string; web_app?: { url: string } }> => invoke("webapp_menu", { bot }),
  /** Save a text export (.ics/.md/.txt/.html/.csv) to a path the user picked. */
  writeTextFile:      (path: string, text: string): Promise<void> => invoke("write_text_file", { path, text }),
  /** Desktop: open a chat in its own window (or focus it). */
  openChatWindow:     (peer_id: string, title: string): Promise<void> => invoke("open_chat_window", { peerId: peer_id, title }),
  /** A [ctl:v1] control to a group's owner and admins only. */
  groupControlAdmins: (gid: string, body: string): Promise<void> => invoke("group_control_admins", { gid, body }),
  getChatTtl:         (peer_id: string): Promise<number> => invoke("get_chat_ttl", { peerId: peer_id }),
  /** Set a 1:1 chat's auto-delete timer (shared with the other person). */
  setChatTtl:         (peer_id: string, secs: number): Promise<void> => invoke("set_chat_ttl", { peerId: peer_id, secs }),
  /** Does this device know the 24-word key / does the relay have it? */
  recoveryStatus:     (): Promise<{ local: boolean; server: boolean | null }> => invoke("recovery_status"),
  /** Ensure a recovery key exists, register it on the relay, return the words. */
  recoveryCreate:     (): Promise<string> => invoke("recovery_create"),
  /** Forgotten password: e-mail ticket + 24 words (or "") → new password. */
  passwordReset:      (server_url: string, ticket: string, email: string, phrase: string, password: string): Promise<string> =>
    invoke("password_reset", { serverUrl: server_url, ticket, email, phrase, password }),
  backupNow:          (ui: string, force: boolean): Promise<BackupStatus> => invoke("backup_now", { ui, force }),
  backupDisable:      (): Promise<void> => invoke("backup_disable"),
  backupRestore:      (server_url: string, ticket: string, password: string, email: string, phrase?: string, totp?: string, recovery?: string): Promise<{ found: boolean; need_phrase: boolean; username: string | null; email: string | null; ui: string }> =>
    invoke("backup_restore", { serverUrl: server_url, ticket, password, email, phrase: phrase || null, totp: totp || null, recovery: recovery || null }),
  registerUsername:   (ticket: string, username: string, display_name: string, about: string, phone: string): Promise<void> => invoke("register_username", { ticket, username, displayName: display_name, about, phone }),
  searchDirectory:    (query: string): Promise<DirProfile[]>                        => invoke("search_directory", { query }),
  groupSearch:        (query: string): Promise<PublicGroup[]>                       => invoke("group_search", { query }),
  groupLookup:        (name: string): Promise<PublicGroup | null>                   => invoke("group_lookup", { name }),
  groupNameSet:       (gid: string, name: string, title: string, kind: string): Promise<string> => invoke("group_name_set", { gid, name, title, kind }),
  fetchDirectoryProfile: (username: string): Promise<DirProfile | null>            => invoke("fetch_directory_profile", { username }),
  followPeerByUid: (old: string, uid: string): Promise<string | null>                => invoke("follow_peer_by_uid", { old, uid }),
  publishProfile:     (display_name: string, about: string, phone: string): Promise<void> => invoke("publish_profile", { displayName: display_name, about, phone }),
  publishProfileFull: (display_name: string, about: string, phone: string, extra: Record<string, unknown>): Promise<void> =>
    invoke("publish_profile_full", { displayName: display_name, about, phone, extra }),
  // Public avatar / banner (stored on the server, visible to everyone).
  setProfileImage:      (kind: "avatar" | "banner", path: string): Promise<{ ver: number; path: string }> => invoke("set_profile_image", { kind, path }),
  setProfileImageBytes: (kind: "avatar" | "banner" | `avatar${2 | 3 | 4 | 5}` | `banner${2 | 3}`, mime: string, bytes: number[]): Promise<{ ver: number; path: string }> => invoke("set_profile_image_bytes", { kind, mime, bytes }),
  clearProfileImage:    (kind: "avatar" | "banner"): Promise<void> => invoke("clear_profile_image", { kind }),
  clearProfileMedia:    (kind: "avatar" | "banner" | "music" | `avatar${2 | 3 | 4 | 5}` | `banner${2 | 3}`): Promise<void> => invoke("clear_profile_image", { kind }),
  setProfileMediaFile:  (kind: string, path: string): Promise<{ ver: number; path: string }> => invoke("set_profile_media_file", { kind, path }),
  profileMediaPath:     (username: string, kind: string, ver: number): Promise<string | null> => invoke("profile_media_path", { username, kind, ver }),

  // Media library management
  addMediaFiles:      (target: "gifs" | "stickers" | "emoji", pack: string | null, paths: string[]): Promise<number> => invoke("add_media_files", { target, pack, paths }),
  deleteMediaItem:    (path: string): Promise<void> => invoke("delete_media_item", { path }),
  deleteStickerPack:  (title: string): Promise<void> => invoke("delete_sticker_pack", { title }),
  deleteGif:          (name: string): Promise<void> => invoke("delete_gif", { name }),
  listOwnedStickerPacks: (account: {username:string;data_dir:string;server_url:string}): Promise<Array<{ name: string; title: string; type: string; rev: number; files: unknown[]; share_url: string }>> => invoke("list_owned_sticker_packs", { account }),
  publishOwnedStickerPack: (title: string, account: {username:string;data_dir:string;server_url:string}, target?: string, expectedRev?: number): Promise<{ name: string; title: string; rev: number; share_url: string }> => invoke("publish_owned_sticker_pack", { title, account, target: target ?? null, expectedRev: expectedRev ?? null }),
  unpublishOwnedStickerPack: (name: string, expectedRev: number, account: {username:string;data_dir:string;server_url:string}): Promise<void> => invoke("unpublish_owned_sticker_pack", { name, expectedRev, account }),
  inspectOwnedPackLink: (link: string, account: {username:string;data_dir:string;server_url:string}): Promise<{name:string;title:string;type:string;rev:number;count:number;share_url:string}> => invoke("inspect_owned_pack_link", { link, account }),
  importOwnedPackLink: (link: string, account: {username:string;data_dir:string;server_url:string}): Promise<unknown> => invoke("import_owned_pack_link", { link, account }),
  createStickerPack:  (title: string, kind: "sticker" | "emoji"): Promise<string> => invoke("create_sticker_pack", { title, kind }),
  packAddFiles:       (title: string, paths: string[]): Promise<string[]> => invoke("pack_add_files", { title, paths }),
  packSetOrder:       (title: string, files: string[]): Promise<void> => invoke("pack_set_order", { title, files }),
  packSetIcon:        (title: string, file: string | null): Promise<void> => invoke("pack_set_icon", { title, file }),
  stickerSetEmoji:    (path: string, emoji: string): Promise<string> => invoke("sticker_set_emoji", { path, emoji }),
  stickerDelete:      (path: string): Promise<void> => invoke("sticker_delete", { path }),
  syncTelegramPack:   (title: string): Promise<{ title: string; changed: boolean; added: number; removed: number }> => invoke("sync_telegram_pack", { title }),
  checkPackUpdates:   (): Promise<{ title: string; changed: boolean; added: number; removed: number }[]> => invoke("check_pack_updates"),
  renameStickerPack:  (title: string, new_title: string): Promise<void> => invoke("rename_sticker_pack", { title, newTitle: new_title }),

  // Rich presence (what you're playing / listening to / watching)
  setActivityDetection: (enabled: boolean): Promise<void> => invoke("set_activity_detection", { enabled }),
  currentActivity:      (): Promise<Activity[]> => invoke("current_activity"),

  // Bots
  startBotChat:       (bot_username: string, first_message: string): Promise<ChatSummary> => invoke("start_bot_chat", { botUsername: bot_username, firstMessage: first_message }),
  createBot:          (username: string, display_name: string): Promise<BotInfo>       => invoke("create_bot", { username, displayName: display_name }),
  botManagerList: (account: BotAccount): Promise<BotSummary[]> => invoke("bot_manager_list", { account }),
  botManagerRegister: (account: BotAccount, username: string, displayName: string, operation: "create" | "rotate"): Promise<BotInfo> => invoke("bot_manager_register", { account, username, displayName, operation }),
  botManagerToken: (account: BotAccount, username: string): Promise<string | null> => invoke("bot_manager_token", { account, username }),
  botManagerDelete: (account: BotAccount, username: string): Promise<void> => invoke("bot_manager_delete", { account, username }),

  listBots:           (): Promise<BotInfo[]>                                           => invoke("list_bots"),
  gamesSearch:        (q: string): Promise<{ id: string; name: string; has_icon: boolean }[]> => invoke("games_search", { q }),
  gameIcon:           (id: string): Promise<string | null>                              => invoke("game_icon", { id }),
  gameCover:          (id: string): Promise<string | null> => invoke("game_cover", { id }),
  saveWallpaper:      (name: string, bytes: number[]): Promise<string>                  => invoke("save_wallpaper", { name, bytes }),
  listWallpapers:     (): Promise<string[]>                                            => invoke("list_wallpapers"),
  deleteWallpaper:    (path: string): Promise<void>                                    => invoke("delete_wallpaper", { path }),
  saveTempFile:       (name: string, bytes: number[]): Promise<string>                  => invoke("save_temp_file", { name, bytes }),
  /** Raw bytes onto a file in tmp/ (a recording, piece by piece): `name` starts one, `path` appends. */
  /** Voice-to-text (stt.rs): the model is downloaded once, then works offline. */
  sttStatus:          (model?: string): Promise<{ supported: boolean; ready: boolean; legacy: boolean; size: number; downloading: boolean }> => invoke("stt_status", { model }),
  sttDownload:        (model?: string): Promise<void>                                 => invoke("stt_download", { model }),
  sttDelete:          (model?: string): Promise<void>                                 => invoke("stt_delete", { model }),
  /** 16 kHz mono s16le samples as the raw body. */
  sttTranscribe:      (pcm: Uint8Array, language: string | null = null, model?: string): Promise<string> => invoke("stt_transcribe", { pcm: Array.from(pcm), language, model }),
  onSttProgress:      (fn: (p: { done: number; total: number }) => void) => listen<{ done: number; total: number }>("aqua://stt-progress", (e) => fn(e.payload)),
  tempAppend:         (bytes: Uint8Array, at: { name?: string; path?: string }): Promise<string> =>
    invoke("temp_append", bytes, { headers: { "x-name": at.name ?? "", "x-path": at.path ?? "" } }),
  saveConsoleBot:     (path: string): Promise<void>                                    => invoke("save_console_bot", { path }),
  deleteBot:          (username: string): Promise<void>                                => invoke("delete_bot", { username }),
  /** My share of the relay (quota.rs): level, limits, use; null — no quotas there. */
  serverQuota:        (): Promise<ServerQuota | null>                     => invoke("server_quota"),
  /** Bot constructor: the bot's spec on the relay (botmaker.rs). */
  botSpec: (username: string, op: "get" | "put" | "delete", spec?: unknown, account?: BotAccount): Promise<unknown> => invoke("bot_spec", { username, op, spec: spec ?? null, account: account ?? null }),
  startChatWith:      (peer_username: string, first_message: string): Promise<ChatSummary> => invoke("start_chat_with", { peerUsername: peer_username, firstMessage: first_message }),

  // Groups / supergroups / channels
  listGroups:         (): Promise<Group[]>                                             => invoke("list_groups"),
  createGroup:        (kind: string, title: string, description: string, members: string[]): Promise<Group> => invoke("create_group", { kind, title, description, members }),
  updateGroup:        (group: Group): Promise<Group>                                   => invoke("update_group", { group }),
  communityOffer: (gid: string, to: string): Promise<Group> => invoke("community_offer", { gid, to }),
  communityAccept: (gid: string): Promise<void> => invoke("community_accept", { gid }),
  linkDiscussion: (channel: string, discussion: string | null): Promise<Group> => invoke("link_discussion", { channel, discussion }),
  leaveGroup:         (gid: string): Promise<void>                                     => invoke("leave_group", { gid }),
  setPhotoPrivacy:    (everybody: boolean, allow: string[], deny: string[]): Promise<void> => invoke("set_photo_privacy", { everybody, allow, deny }),
  setLocalPrefs:      (keepDeleted: boolean, keepEdits: boolean, blocked: string[]): Promise<void> => invoke("set_local_prefs", { keepDeleted, keepEdits, blocked }),
  deleteGroupMessageOf: (gid: string, author: string, text: string): Promise<void>    => invoke("delete_group_message_of", { gid, author, text }),
  groupControlTo:     (gid: string, to: string, body: string): Promise<void>         => invoke("group_control_to", { gid, to, body }),
  groupControl:       (gid: string, body: string): Promise<void>                       => invoke("group_control", { gid, body }),
  groupSetMyTag:      (gid: string, tag: string): Promise<void>                        => invoke("group_set_my_tag", { gid, tag }),
  groupRequestJoin:   (gid: string, admin: string, title: string, note: string): Promise<void> => invoke("group_request_join", { gid, admin, title, note }),
  groupSend:          (gid: string, body: string, silent = false, asGid?: string): Promise<SendResult> => invoke("group_send", { gid, body, silent, asGid: asGid ?? null }),
  setGroupRoom:       (gid: string, room: string): Promise<void>                      => invoke("set_group_room", { gid, room }),

  // Edit / delete (local store mutation; relay the control separately)
  /** Resolves to the edited message's time (it goes along with `[edit:v1]`). */
  editMessage:        (peer_id: string, old_text: string, new_text: string, id?: string): Promise<number | null> => invoke("edit_message", { peerId: peer_id, oldText: old_text, newText: new_text, id: id ?? null }),
  editChannelPost: (gid: string, id: string, text: string): Promise<void> => invoke("edit_channel_post", { gid, id, text }),
  markThreadMentions: (peerId: string, thread: string): Promise<void> => invoke("mark_thread_mentions", { peerId, thread }),
  deleteMessage:      (peer_id: string, text: string): Promise<void>                    => invoke("delete_message", { peerId: peer_id, text }),
  deleteMessagesLocal: (peerId: string, ids: string[]): Promise<number> => invoke("delete_messages_local", { peerId, ids }),
  messageKeys: (peerId: string, ids: string[]): Promise<{ id: string; key: string; author: string; preview: string; at?: number | null }[]> => invoke("message_keys", { peerId, ids }),
  deleteChat:         (peerId: string): Promise<void> => invoke("delete_chat", { peerId }),
  markChatRead:       (peerId: string, clearMentions = true): Promise<void> => invoke("mark_chat_read", { peerId, clearMentions }),
  markVisibleMentions: (peerId: string, ids: string[], account: string, dataDir: string): Promise<void> => invoke("mark_visible_mentions", { peerId, ids, account, dataDir }),
  attachFile:         (peer_id: string, file_path: string, caption?: string): Promise<AttachResult>  => invoke("attach_file", { peerId: peer_id, filePath: file_path, caption: caption || null }),
  /** Re-send a file with a "Forwarded from" header (JSON). */
  forwardFile:        (peer_id: string, file_path: string, header: string | null, category?: string | null): Promise<AttachResult> => invoke("forward_file", { peerId: peer_id, filePath: file_path, header, category: category ?? null }),
  attachFileAs:       (peerId: string, filePath: string, mode: "file" | "media" | "compressed" | "live" | "live-loop" | "live-bounce" | "once", caption?: string): Promise<AttachResult> => invoke("attach_file_as", { peerId, filePath, mode, caption: caption || null }),
  sendEditedVideo: (peerId: string, filePath: string, startMs: number, endMs: number | null, mute: boolean, rotation: number, caption?: string): Promise<AttachResult> =>
    invoke("send_edited_video", { peerId, filePath, startMs, endMs, mute, rotation, caption: caption ?? null }),
  attachBytes:        (peerId: string, name: string, mime: string, bytes: number[], caption?: string, viewSeconds: number | null = null): Promise<AttachResult> => invoke("attach_bytes", { peerId, name, mime, bytes, caption: caption || null, viewSeconds }),
  downloadFile:       (peer_id: string, message_id: string): Promise<DownloadResult> => invoke("download_file", { peerId: peer_id, messageId: message_id }),
  /** A video sealed in pieces: a URL that plays while it downloads (saved when done). */
  streamFile:         (peerId: string, messageId: string): Promise<string> => invoke("stream_file", { peerId, messageId }),
  sendCallSignal:     (peer_id: string, signal: object): Promise<void> =>
    invoke("send_call_signal", { peerId: peer_id, signalJson: JSON.stringify(signal) }),
  // Raw control payload over the E2EE session, never shown as a bubble
  // (poll votes, read receipts).
  // A channel's direct messages (dm~…) carry text only: no typing, edits or reactions.
  sendControl:        (peer_id: string, payload: string): Promise<void> =>
    peer_id.startsWith("dm~") ? Promise.resolve() : invoke("send_control", { peerId: peer_id, payload }),
  channelDmOpen:      (gid: string, user?: string): Promise<string> => invoke("channel_dm_open", { gid, user: user ?? null }),

  // Local media (stickers + GIFs)
  sendSticker:        (peer_id: string, path: string): Promise<AttachResult>       => invoke("send_sticker", { peerId: peer_id, filePath: path }),
  sendGif:            (peer_id: string, path: string, caption?: string): Promise<AttachResult> => invoke("send_gif", { peerId: peer_id, filePath: path, caption: caption || null }),
  listStickerPackSummaries: (account: BotAccount): Promise<Array<{id:string;title:string;kind:string;editable:boolean;source:string|null;item_count:number}>> => invoke("list_sticker_pack_summaries", { account }),
  listLocalMedia:     (): Promise<LocalMediaList>                                  => invoke("list_local_media"),
  readMediaBytes:     (path: string): Promise<number[]>                            => invoke("read_media_bytes", { path }),
  /** A view-once photo / video was looked at: wipe it from this device. */
  /** The built-in browser window (desktop). */
  openBrowserWindow:  (url: string): Promise<void>                                 => invoke("open_browser_window", { url }),
  showInFolder:       (path: string): Promise<void>                                => invoke("show_in_folder", { path }),
  onceBurn:           (peerId: string, messageId: string): Promise<void>           => invoke("once_burn", { peerId, messageId }),
  notifyCall:         (peer: string, ringing: boolean): Promise<void>              => invoke("notify_call", { peer, ringing }),
  /** Android: the foreground service that keeps a call going in the background. */
  callServiceSet:     (on: boolean): Promise<void>                                 => invoke("call_service_set", { on, text: tr("Call in progress — tap to return") }),
  /** No screenshots / screen recording (Android FLAG_SECURE, Windows / macOS). Resolves false where it can't. */
  screenSecure:       (on: boolean): Promise<boolean>                              => invoke("screen_secure", { on }),
  readUserFont:       (path: string): Promise<number[]>                            => invoke("read_user_font", { path }),
  readUserImage:      (path: string): Promise<number[]>                            => invoke("read_user_image", { path }),
  // Open web: link previews, cached remote media, Telegraph pages, external links.
  linkPreview:        (url: string): Promise<LinkPreview>                           => invoke("link_preview", { url }),
  cacheRemoteMedia:   (url: string, max_mb?: number): Promise<CachedMedia>         => invoke("cache_remote_media", { url, maxMb: max_mb ?? null }),
  telegraphPage:      (path: string): Promise<TelegraphPage>                        => invoke("telegraph_page", { path }),
  openExternal:       (url: string): Promise<void>                                  => invoke("open_external", { url }),
  noteCall:           (peerId: string, direction: "in" | "out", status: string, duration: number, video: boolean): Promise<void> => invoke("note_call", { peerId, direction, status, duration, video }),
  openSavedFile:      (path: string): Promise<void>                                 => invoke("open_saved_file", { path }),
  uploadAttachment:   (peer_id: string, file_path: string, keep?: boolean, story?: boolean): Promise<ArticleMedia> => invoke("upload_attachment", { peerId: peer_id, filePath: file_path, keep: keep ?? null, story: story ?? null }),
  /** A live story of mine whose file the relay lost: put it back (true = it was gone). */
  /** The on-device detector's look at a local picture (src/nsfw.rs); null: not a picture it reads. */
  nsfwCheck:          (path: string): Promise<{ explicit: boolean; level: number } | null> => invoke("nsfw_check", { path }),
  restoreStoryFile:   (media: ArticleMedia, local?: string): Promise<boolean>      => invoke("restore_story_file", { media, local: local ?? null }),
  prepareBannerVideo: (path: string, square = false, cropX?: number, cropY?: number): Promise<string> => invoke("prepare_banner_video", { path, square, cropX, cropY }),
  gpuStatus:          (): Promise<GpuStatus> => invoke("gpu_status"),
  setDmabuf:          (on: boolean): Promise<void> => invoke("set_dmabuf", { on }),
  confirmDmabuf:      (): Promise<void> => invoke("confirm_dmabuf"),
  restartApp:         (): Promise<void> => invoke("restart_app"),
  serverPing:         (url: string, via?: string): Promise<number> => invoke("server_ping", { url, via: via ?? null }),
  accountsList:       (): Promise<AccountSlot[]> => invoke("accounts_list"),
  accountSwitch: async (slot: string, store: string): Promise<{ slot: string; store: string | null }> => {
    chatListSnapshots.suspend();
    try { return await invoke("account_switch", { slot, store }); }
    catch (e) { chatListSnapshots.resume(); throw e; }
  },
  accountBoot:        (owner: string | null, store: string): Promise<{ slot: string; store: string | null }> => invoke("account_boot", { owner, store }),
  accountForget:      (slot: string): Promise<void> => invoke("account_forget", { slot }),
  appRelaunch:        (): Promise<void> => invoke("app_relaunch"),
  /** The recovery screen (vault_key.rs); null: the app started normally. */
  vaultBootState:     (): Promise<VaultBoot | null> => invoke("vault_boot_state"),
  vaultUnlockPhrase:  (phrase: string): Promise<void> => invoke("vault_unlock_phrase", { phrase }),
  vaultSetAside:      (): Promise<void> => invoke("vault_set_aside"),
  historyFlush:       (): Promise<void> => invoke("history_flush"),
  setGpuMode:         (mode: "auto" | "on" | "off"): Promise<void>                     => invoke("set_gpu_mode", { mode }),
  fetchAttachment:    (media: ArticleMedia): Promise<string>                         => invoke("fetch_attachment", { media }),
  allowMediaPreview:  (path: string): Promise<void>                                  => invoke("allow_media_preview", { path }),
  mediaStreamUrl:     (path: string): Promise<string>                                => invoke("media_stream_url", { path }),
  transcodeMedia:     (path: string): Promise<string>                                => invoke("transcode_media", { path }),
  mediaSupport:       (): Promise<{ blocking: string[]; recommended: string[] }>    => invoke("media_support"),
  listSounds:         (): Promise<{ id: string; name: string; path: string }[]>    => invoke("list_sounds"),
  saveSound:          (name: string, bytes: number[]): Promise<{ id: string; name: string; path: string }> => invoke("save_sound", { name, bytes }),
  deleteSound:        (id: string): Promise<void>                                  => invoke("delete_sound", { id }),
  writeAceFile:       (path: string, bytes: number[]): Promise<void>                => invoke("write_theme_file", { path, bytes }),
  writeThemeFile:     (path: string, text: string): Promise<void>                   => invoke("write_theme_file", { path, text }),
  readThemeFile:      (path: string): Promise<ArrayBuffer>                               => invoke("read_theme_file", { path }),
  prepareBluetooth: (): Promise<void> => invoke("mesh_prepare_bluetooth"),
  meetQr:             (name?: string): Promise<string> => invoke("meet_qr", { name: name ?? null }),
  meetAccept:         (code: string): Promise<string> => invoke("meet_accept", { code }),
  pickedPreview:      (path: string): Promise<{ kind: "image" | "video" | "audio" | "file"; url: string | null }> => invoke("picked_preview", { path }),
  probeMediaFile:     (path: string, kind: "video" | "audio" | "size"): Promise<{ poster?: string | null; duration?: number | null; size: number; too_big: boolean }> => invoke("probe_media", { path, kind }),
  copyFileTo:         (source: string, dest: string): Promise<void>                => invoke("copy_file_to", { source, dest }),
  exportDownload:     (peerId: string, messageId: string): Promise<boolean>             => invoke("export_download", { peerId, messageId }),
  pickedMediaPath:    (path: string): Promise<string>                             => invoke("picked_media_path", { path }),

  // Voice & video messages (recorded in-browser → bytes sent to Rust → encrypted via attach pipeline)
  sendVoiceMessage:   (peer_id: string, name: string, mime: string, bytes: number[]): Promise<AttachResult> => invoke("send_voice_message", { peerId: peer_id, name, mime, bytes }),
  sendCircleVideo:    (peer_id: string, name: string, mime: string, bytes: number[]): Promise<AttachResult> => invoke("send_circle_video",  { peerId: peer_id, name, mime, bytes }),
  beginCircleVideoUpload: (): Promise<string> => invoke("begin_circle_video_upload"),
  appendCircleVideoUploadChunk: (id: string, name: string, offset: number, bytes: number[]): Promise<number> =>
    invoke("append_circle_video_upload_chunk", { id, name, offset, bytes }),
  cancelCircleVideoUpload: (id: string): Promise<void> => invoke("cancel_circle_video_upload", { id }),
  finishCircleVideoUpload: (peer_id: string, id: string, name: string, mime: string, size: number, transcript?: string | null, account?: string, dataDir?: string): Promise<AttachResult> =>
    invoke("finish_circle_video_upload", { peerId: peer_id, id, name, mime, size, transcript: transcript ?? null, account: account ?? null, dataDir: dataDir ?? null }),
  sendEditedImage:    (peer_id: string, name: string, mime: string, bytes: number[]): Promise<AttachResult> => invoke("send_edited_image",  { peerId: peer_id, name, mime, bytes }),

  // Sticker editor: save a user-created sticker PNG into the local
  // stickers library at <data_dir>/stickers/<pack>/<name>.png.
  saveSticker:        (pack: string, name: string, bytes: number[]): Promise<string> => invoke("save_sticker",       { pack, name, bytes }),
  // Import a Telegram sticker pack (link / @name / short name) using a
  // Telegram bot token. Downloads straight from the Telegram Bot API into
  // the local stickers library; never touches our own relay.
  packPreview:        (pack_ref: string): Promise<{ ref: string; title: string; kind: string; installed: boolean; local: StickerPack | null; server: Record<string, unknown> | null }> => invoke("pack_preview", { packRef: pack_ref }),
  serverPacks:        (): Promise<{ telegram: boolean; packs: { name: string; title: string; type: string; count: number; adult?: boolean; teen?: boolean }[]; banned?: string[]; removed?: Record<string, string[]> }> => invoke("server_packs"),
  importPackViaServer: (link: string): Promise<StickerImportReport>                  => invoke("import_pack_via_server", { link }),
  packFilePath:       (name: string, file: string): Promise<string>                  => invoke("pack_file_path", { name, file }),
  importTelegramStickers: (bot_token: string, pack_ref: string): Promise<StickerImportReport> =>
    invoke("import_telegram_stickers", { botToken: bot_token, packRef: pack_ref }),
};

export interface CallSignal {
  type: "offer" | "answer" | "ice" | "reject" | "hangup" | "media" | "restart";
  sdp?: string;
  candidate?: RTCIceCandidateInit;
  /** reject: "busy" when the callee is already in a call. */
  reason?: string;
  /** media: the sender's live media state. */
  muted?: boolean;
  deaf?: boolean;
  cam?: boolean;
  screen?: boolean;
  screenAudio?: boolean;
  label?: string;
}

export interface CallSignalEvent {
  from: string;
  signal: CallSignal;
}

export interface PollVoteEvent { from: string; vote: { poll: string; options?: number[]; option?: number; at?: number }; gid?: string }

/** Send a control payload to a chat: 1:1 over the session, groups via fan-out. */
export function sendChatControl(chatId: string, payload: string): Promise<void> {
  return chatId.startsWith("grp_") ? api.groupControl(chatId, payload) : api.sendControl(chatId, payload);
}

export interface BackupStatus { enabled: boolean; last: { at: number; size: number } | null; has_phrase: boolean }

export const events = {
  onIncoming:        (fn: (p: IncomingPayload) => void)   => listen<IncomingPayload>("aqua://incoming", (e) => fn(e.payload)),
  onChatsUpdated:    (fn: () => void)                      => listen("aqua://chats_updated", () => fn()),
  onDisconnected:    (fn: () => void)                      => listen("aqua://disconnected", () => fn()),
  onTransportError:  (fn: (msg: string) => void)           => listen<string>("aqua://transport_error", (e) => fn(e.payload)),
  onCallSignal:      (fn: (p: CallSignalEvent) => void)    => listen<CallSignalEvent>("aqua://call_signal", (e) => fn(e.payload)),
  onPollVote:        (fn: (p: PollVoteEvent) => void) => listen<PollVoteEvent>("aqua://poll_vote", (e) => fn(e.payload)),
  onPollClose:       (fn: (p: { from: string; close: { poll: string }; gid?: string }) => void) =>
    listen<{ from: string; close: { poll: string }; gid?: string }>("aqua://poll_close", (e) => fn(e.payload)),
  onSeen:            (fn: (p: { from: string }) => void)   => listen<{ from: string }>("aqua://seen", (e) => fn(e.payload)),
  onKeyOk:           (fn: (p: { from: string; code: string; on: boolean }) => void) =>
    listen<{ from: string; code: string; on: boolean }>("aqua://keyok", (e) => fn(e.payload)),
  onPresence:        (fn: (p: { from: string; presence: import("./presence").Presence }) => void) =>
    listen<{ from: string; presence: import("./presence").Presence }>("aqua://presence", (e) => fn(e.payload)),
  onActivity:        (fn: (a: Activity[]) => void) => listen<Activity[]>("aqua://activity", (e) => fn(e.payload)),
  onReaction:        (fn: (p: { from: string; react: { key: string; emoji: string; add: boolean }; gid?: string }) => void) =>
    listen<{ from: string; react: { key: string; emoji: string; add: boolean }; gid?: string }>("aqua://reaction", (e) => fn(e.payload)),
  onGroupsUpdated:   (fn: () => void)                      => listen("aqua://groups_updated", () => fn()),
  onGroupDeleted:    (fn: (p: { gid: string; by: string; author: string; preview: string }) => void) =>
    listen<{ gid: string; by: string; author: string; preview: string }>("aqua://group_deleted", (e) => fn(e.payload)),
  onGroupJoinRequest: (fn: (p: { gid: string; from: string }) => void) => listen<{ gid: string; from: string }>("aqua://group_join_request", (e) => fn(e.payload)),
  onGroupCall:       (fn: (p: { from: string; gid: string; signal: Record<string, unknown> }) => void) =>
    listen<{ from: string; gid: string; signal: Record<string, unknown> }>("aqua://gcall", (e) => fn(e.payload)),
  onTyping:          (fn: (p: { from: string; gid?: string }) => void)   => listen<{ from: string; gid?: string }>("aqua://typing", (e) => fn(e.payload)),
  onDevicePending:   (fn: () => void)                      => listen("aqua://device_pending", () => fn()),
};

/**
 * Convert a raw byte array (as returned by `readMediaBytes`) to a
 * `data:` URL for inline rendering. The backend already caps file size
 * (~20 MB) so we can safely base64-encode in one go.
 */
export function bytesToDataUrl(bytes: number[], mime: string): string {
  // Fast path for small blobs — build a binary string in chunks of
  // 32KB to avoid blowing out the call-stack on `apply(null, bytes)`.
  const CHUNK = 0x8000;
  const parts: string[] = [];
  for (let i = 0; i < bytes.length; i += CHUNK) {
    parts.push(String.fromCharCode.apply(null, bytes.slice(i, i + CHUNK) as unknown as number[]));
  }
  const b64 = btoa(parts.join(""));
  return `data:${mime};base64,${b64}`;
}

export interface BotAccount { username: string; data_dir: string; server_url: string }
export interface BotSummary { username: string; display_name: string; hint: string; token_available: boolean }
