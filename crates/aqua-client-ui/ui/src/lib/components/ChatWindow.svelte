<script lang="ts">
  import {locked} from "../lock";
  import {activeTab as mentionActiveTab} from "../stores";
  import Select from "./Select.svelte";
  import { ownAvatar } from "../people";
  import { power } from "../power";
  /** `[call:v1]{dir,status,dur}` (commands.rs::note_call) → what the line says. */
  function callLine(text: string): { label: string; out: boolean; missed: boolean; dur: string } {
    let v: { dir?: string; status?: string; dur?: number } = {};
    try { v = JSON.parse(text.slice("[call:v1]".length)); } catch { /* old / broken */ }
    const out = v.dir === "out";
    const done = v.status === "completed";
    const label = done ? (out ? "Outgoing call" : "Incoming call")
      : out ? "Cancelled call" : v.status === "rejected" ? "Declined call" : "Missed call";
    const d = Math.max(0, Number(v.dur) || 0);
    const dur = done && d ? (d >= 3600 ? `${Math.floor(d / 3600)}:${String(Math.floor(d / 60) % 60).padStart(2, "0")}:${String(d % 60).padStart(2, "0")}` : `${Math.floor(d / 60)}:${String(d % 60).padStart(2, "0")}`) : "";
    return { label, out, missed: !done && !out, dur };
  }
  // Hold a sticker: it pops up big until the finger lets go (Telegram).
  let peek = $state<{ url: string; mime: string | null } | null>(null);
  let peekHeld = false;
  let peekT: ReturnType<typeof setTimeout> | null = null;
  function peekStart(e: PointerEvent, url: string | null, mime: string | null) {
    if (!url || (e.pointerType === "mouse" && e.button !== 0)) return;
    // On a phone the hold means "show it big", not the message menu (that
    // stays on a tap of the time / a swipe to reply).
    if (e.pointerType === "touch") e.stopPropagation();
    peekT = setTimeout(() => {
      // A second finger came: that's a pinch (pinchZoom.ts), not a hold.
      if (document.documentElement.classList.contains("pinching")) return;
      peekHeld = true; peek = { url, mime }; navigator.vibrate?.(12);
    }, 380);
  }
  function peekEnd() {
    if (peekT) { clearTimeout(peekT); peekT = null; }
    if (peek) setTimeout(() => (peek = null), 0);
  }
  import { emojiStatusOf } from "../people";
  import EmojiStatus from "./EmojiStatus.svelte";
  import { tick, onMount, untrack } from "svelte";
  import { chatThemes, themeStyle } from "../chatTheme";
  import ChatThemeSheet from "./ChatThemeSheet.svelte";
  import { scale as scaleIn, fade } from "svelte/transition";
  import { backOut } from "svelte/easing";
  import { calm, compositedMotionMs, motionMs } from "../motion";
  import { SvelteSet } from "svelte/reactivity";
  import { askConfirm } from "./Confirm.svelte";
  import { askSend, VIDEO_RE, type SendMode } from "./SendDialog.svelte";
  import { captureSession } from "./CameraCapture.svelte";
  import { shrinkImage } from "../imageTools";
  import { applyThemeFromPath } from "../themeShare";
  import { openFileDialog } from "../dialog";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { icons } from "../icons";
  import { fromEdge } from "../tabSwipe";
  import { circleOwnsGesture } from "../circleGesture";
  import { activeChat, activeMessages, drafts, activeId, sendCurrent, loadActiveMessages, info, chats, silentChans, selectChat } from "../stores";
  import { meshStatus, meshSyncNow, nearbyVia } from "../mesh";
  import { noShare, setNoShare, startNoShare } from "../noShare";
  import { isLive, livePlay } from "../liveMotion";
  import { IS_ANDROID, IS_DESKTOP, IS_MOBILE } from "../platform";
  import MiniPlayer from "./MiniPlayer.svelte";
  import Welcome from "./Welcome.svelte";
  import { settings } from "../theme";
  import { api, assetUrl, sendChatControl } from "../tauri";
  import { openFingerprint, verifiedKeys, keyState, verifiedBy, sendKeyOk, sunState, listenKeyOk } from "./FingerprintModal.svelte";
  import { showToast } from "./Toast.svelte";
  import { pluginCommands, pluginsOnSend, runPluginCommand, pluginButtons, pressPluginButton } from "../plugins";
  import { ATTACH_ITEMS, attachColorKey, attachFront, attachHidden, attachDock, attachFullscreen, attachBots, toggleAttachBot, type AttachId } from "../attachMenu";
  import { openRoomRequest } from "../roomNav";
  import { AUTODL_DEFAULT, type DblTap } from "../theme";
  import { openPopout } from "../popouts";
  import { startOutgoingCall, callState } from "./CallModal.svelte";
  import { openMediaPicker, closeMediaPicker, pickerState, pickerTab, panelClaimsDrop } from "./MediaPicker.svelte";
  import AnimatedMedia from "./AnimatedMedia.svelte";
  import EmojiArt from "./EmojiArt.svelte";
  import RichComposer from "./RichComposer.svelte";
  import { openProfile } from "./ProfileModal.svelte";
  import { createMessageLink, messageLinkable, parseMessageLink, type MessageJump } from "../messageLink";
  import { copyText as copyMessageLinkText } from "../clipboard";
  import { profileAccountKey } from "../profileOpen";
  import ChatDetailActions, { type DetailAction } from "./ChatDetailActions.svelte";
  import ProfileMedia from "./ProfileMedia.svelte";
  import SharedMedia from "./SharedMedia.svelte";
  import { emojiFonts, emojiStyle, emojiRuns, reactionPack, quickReactions, parseReaction, reactionUrl, loadReactionPack, REACTION_PACK, emojiPacks, reactionSource, loadEmojiPacks } from "../reactionPack";
  import { editAndSend, editVideoAndSend } from "../panels/photoEditor";
  import { transcribe, sttProgress } from "../stt";
  import { processing, refreshProcessing, translateSelected } from "../paid";
  import Snow, { lastOpened, markOpened, pileFor } from "./Snow.svelte";
  import Transcript from "./Transcript.svelte";
  import MediaPlayer from "./MediaPlayer.svelte";
  import CircleVideo from "./CircleVideo.svelte";
  import { gallery as viewerGallery, openGallery, type GalleryItem } from "./Lightbox.svelte";
  import { mediaAccountScope, messagePositionKey, articleMediaPositionKey, forgetChatMediaPositions } from "../mediaPositions";
  import { openArticleComposer } from "../panels/articleComposer";
  import { openCircleRecorder, releaseCircleHold, cancelCircleHold, circleDrag, CANCEL_PX } from "./CircleRecorder.svelte";
  import PollComposer, { openPollComposer } from "./PollComposer.svelte";
  import { openForward, type ForwardItem } from "./ForwardPicker.svelte";
  import { playQueue, type Track } from "../player";
  import { toggleSharedMedia } from "./SharedMediaPanel.svelte";
  import { backToList, dragChatBack, cancelChatBackDrag } from "../stores";
  import { onBack } from "../back";
  import { clipboardFiles } from "../pasteFiles";
  import { events } from "../tauri";
  import { pollStates, castVote, retractVote, applyRemoteVote, closePoll, viewPoll, ME as POLL_ME, type PollView } from "../polls";
  import { openStories, saneStories, allMyStories, myStories, storyArchive } from "../stories";
  import { peerPresence, setPeerPresence, broadcastPresenceTo, activityVerb, chatOnline, peerStatus, presenceNow } from "../presence";
  import { showAdult, showTeen } from "../packRules";
  import { notePeerProfileVersion, avatars, clans, peerCards, nameColorsOf, parseNameColor, nameColorBar } from "../people";
  import { profile as myProfile } from "../profile";
  import { isPublic, requestIds, allowWriter } from "../privacy";
  import { fwdHeader, type ForwardAuthor } from "./ForwardPicker.svelte";
  import ClanTag from "./ClanTag.svelte";
  import { keepOnScreen } from "../actions";
  import { openPackSheet } from "./PackSheet.svelte";
  import { ghost, noReceiptChats, setReceipts, blocked, setBlocked } from "../ghost";
  import { TTL_PRESETS, ttlLabel, ttlShort, ttlNote } from "../ttl";
  import { parseBotText, type BotKb, type KbButton } from "../botkb";
  import { openMiniApp } from "./MiniApp.svelte";
  import OfficialMark from "./OfficialMark.svelte";
  import StarMark from "./StarMark.svelte";
  import { rememberBotMenu } from "../botMenus";
  import TrackCardView from "./TrackCard.svelte";
  import { musicOn, musicSources, openMusic, parseTrack, search as searchMusic, sendCard as sendMusicCard, type Song, type Src } from "../music";
  import { parseSpecial, newId as plannerId } from "../planner";
  import { parseDoc, parseBoard, newWsId } from "../workspace";
  import DocCard, { docEditor } from "./DocCard.svelte";
  import BoardCard from "./BoardCard.svelte";
  import CapsuleCard from "./CapsuleCard.svelte";
  import CapsuleComposer, { capsuleComposer } from "./CapsuleComposer.svelte";
  import { parseCapsule } from "../capsules";
  import { btSheet } from "../bluetooth";
  import { chatLocks, unlocked, unlockChat, noteLeft, unlockChatTrusted } from "../chatLocks";
  import { biometricAvailable, confirmBiometric } from "../lock";
  import ThreadPanel, { type ThreadItem } from "./ThreadPanel.svelte";
  import { unsupportedKind } from "../compat";
  import { checkUpdates, updateState } from "../updates";
  import { noteView, viewCounts, channelStats } from "../channelStats";
  import ChannelStats, { statsFor, type StatPost } from "./ChannelStats.svelte";
  import EventCard from "./EventCard.svelte";
  import TasksCard from "./TasksCard.svelte";
  import DailyCard from "./DailyCard.svelte";
  import PlannerComposer, { openPlanner } from "./PlannerComposer.svelte";
  import { calendarFor } from "./ChatCalendar.svelte";
  import GroupCallPanel from "./GroupCallPanel.svelte";
  import { groupCall, activeGroupCalls, joinGroupCall } from "../groupCall";
  import { postBlock, tagOf, canSendKind, isAdmin, can, roomsOf, setOpenRoom } from "../groupRules";
  import { roleColor, hasPerm, rolesOn } from "../roles";
  import type { Room } from "../types";
  import { t, tr, tn, lang } from "../i18n";
  import { mutedChats, setMuted } from "../chatPrefs";
  import { insertToComposer } from "../composerBus";
  import { startRecorder, AUDIO_TYPES, openMic } from "../recorder";
  import { get } from "svelte/store";
  import { callSettings } from "../callSettings";
  import { groupMap, refreshGroups } from "../groups";
  import { sendAsPick, setSendAs, sendAsFor, shownAs, asVerified, type AsClaim } from "../sendAs";
  import Markup from "./Markup.svelte";
  import LinkPreview from "./LinkPreview.svelte";
  import Carousel, { type CarouselItem } from "./Carousel.svelte";
  import ArticleMusic from "./ArticleMusic.svelte";
  import { hasMarkup, linksIn, excerptOf, parseBlocks, wordCount } from "../markup";
  import { objectUrl, mediaUrl, streamSrc, gifStill } from "../media";
  import { openArticleReader } from "../reader";
  import { shortcutsOpen } from "../shortcuts";
  import { openGroupPanel } from "../panels/groupPanel";
  import { reactions, toggleMyReaction, applyPeerReaction, reactionChips, hashContent, pins, pinMessage, unpinMessage, pinnedIds, pinScope } from "../messageMeta";
  import { openNewChatDialog } from "../newChat";

  import { contacts, getContact } from "../contacts";
  import { stickerVerdict } from "../packRules";
  import { sensitiveBlur, nsfwOf } from "../nsfw";
  import type { ChatMessage, Group } from "../types";

  // Inline media now streams straight from disk via Tauri's asset
  // protocol — instant, no IPC byte-copy, no base64. (Previously each
  // attachment was read as a Vec<u8> over IPC and base64'd, which was slow
  // and memory-heavy for anything large.)
  function inlineUrl(path: string | null, _mime: string | null): string | null {
    return path ? assetUrl(path) : null;
  }

  // ---- Inline custom emoji ----
  // A `[ce:<packSlug>/<filename>]` token in message text renders as the
  // matching image from the local sticker/emoji library (if present).
  // "slug/filename" -> { url, mime }. Packs imported from Telegram are also
  // reachable by their Telegram short name, and the app-bundled reaction
  // pack by "eltaller47/<file>", so tokens resolve the same for everyone.
  let emojiMap = $state<Record<string, { url: string; mime: string; path?: string }>>({});
  async function loadEmojiMap() {
    try {
      const list = await api.listLocalMedia();
      const map: Record<string, { url: string; mime: string; path?: string }> = {};
      for (const it of $reactionPack.items) map[`${REACTION_PACK}/${it.file}`] = { url: it.url, mime: it.mime };
      for (const pack of list.packs) {
        const slug = pack.id.replace(/^pack:/, "");
        for (const it of pack.items) {
          const fname = it.path.split(/[\\/]/).pop() ?? "";
          if (!fname) continue;
          const v = { url: assetUrl(it.path), mime: it.mime, path: it.path };
          map[`${slug}/${fname}`] = v;
          if (pack.source) map[`${pack.source}/${fname}`] = v;
        }
      }
      emojiMap = map;
    } catch { /* ignore */ }
  }
  $effect(() => { void $reactionPack; void loadEmojiMap(); });
  /** Fallback for a custom emoji we don't have: the emoji in its file name. */
  function ceFallback(key: string): string {
    const f = key.split("/").pop() ?? "";
    const i = f.indexOf("_");
    return i > 0 ? f.slice(0, i) : "▫";
  }
  type RichPart = { t: "text"; v: string } | { t: "emoji"; key: string };
  function richParts(str: string): RichPart[] {
    const out: RichPart[] = [];
    const re = /\[ce:([^\]\s]+)\]/g;
    let last = 0; let m: RegExpExecArray | null;
    while ((m = re.exec(str))) {
      if (m.index > last) out.push({ t: "text", v: str.slice(last, m.index) });
      out.push({ t: "emoji", key: m[1] });
      last = re.lastIndex;
    }
    if (last < str.length) out.push({ t: "text", v: str.slice(last) });
    return out;
  }

  // Returns the effective render kind for a file message.
  /** All viewable photos / videos of the open chat, for the gallery viewer. */
  $effect(()=>{const chat=$activeChat?.id;if(chat&&(protectedChat||!!activeGroup?.settings.protected_content||!!$chatLocks[chat]||(chatTtlKnownFor===chat&&chatTtl>0)))forgetChatMediaPositions(chat)});
  function resumeFor(m:ChatMessage): string|false {
    const chat=$activeChat?.id;
    if(!chat||chatTtlKnownFor!==chat||chatTtl!==0||protectedChat||!!activeGroup?.settings.protected_content||!!$chatLocks[chat]||m.meta?.deleted||(m.kind.type==="file"&&(m.kind.content.view_seconds||renderKind(m.kind.content)==="once")))return false;
    return messagePositionKey(chat,m.id);
  }
  function chatGallery(): GalleryItem[] {
    const out: GalleryItem[] = [];
    const chat=$activeChat?.id, owner=mediaAccountScope();
    for (const group of rows) for (const m of membersOf(group)) {
      if (m.kind.type !== "file" || !m.kind.content.saved_at) continue;
      const c = m.kind.content;
      const rk = renderKind(c);
      const doc = rk === "file" ? docMedia(c) : null;
      if (mediaCovered(m)) continue;
      if (rk !== "image" && rk !== "video" && rk !== "gif" && !doc) continue;
      out.push({
        url: assetUrl(c.saved_at!), kind: rk === "video" || (rk === "gif" && c.mime?.startsWith("video/")) || doc === "video" ? "video" : "image", name: c.name,
        path: c.saved_at, messageId: m.id, resumeKey:resumeFor(m),
        onForward: canExportMedia(m) ? () => {
          const row=rows.flatMap(membersOf).find(x=>x.id===m.id);
          if(chat===$activeChat?.id&&owner&&owner===mediaAccountScope()&&row&&canExportMedia(row))forwardRow(row);
        } : undefined,
        onDelete: (m.outgoing||!isGroup||can(activeGroup,myUsername,"delete_messages")) ? () => {
          const row=rows.flatMap(membersOf).find(x=>x.id===m.id);
          if(chat===$activeChat?.id&&owner&&owner===mediaAccountScope()&&row&&(row.outgoing||!isGroup||can(activeGroup,myUsername,"delete_messages")))void deleteRows([row]);
        } : undefined,
        size: c.size ?? undefined, from: m.outgoing ? $t("You") : m.from, time: m.time,
      });
    }
    return out;
  }
  function openInGallery(path: string | null, messageId: string, play=false) {
    const items = chatGallery();
    const i = items.findIndex((x) => x.path === path && x.messageId === messageId);
    // Never fall back to the first/last image if the exact target is absent
    // (hidden, view-once, deleted, or missing file).
    if (i >= 0) openGallery(items, i, undefined, undefined, protectedChat, play);
  }
  /** Every audio file of the chat as a queue, starting at `path`. */
  function playChatAudio(path: string | null) {
    const tracks: (Track & { path: string })[] = [];
    for (const m of rows) {
      if (m.kind.type !== "file" || !m.kind.content.saved_at) continue;
      if (renderKind(m.kind.content) !== "audio") continue;
      tracks.push({ src: assetUrl(m.kind.content.saved_at), title: m.kind.content.name, sub: $activeChat?.name ?? "", path: m.kind.content.saved_at, resumeKey:resumeFor(m),privatePlayback:resumeFor(m)===false });
    }
    const i = Math.max(0, tracks.findIndex((x) => x.path === path));
    if (tracks.length) playQueue(tracks, i);
  }

  function renderKind(content: {
    category: string | null;
    mime: string | null;
    name: string;
  }): "sticker" | "gif" | "image" | "video" | "audio" | "voice" | "circle" | "live" | "once" | "file" {
    const cat = (content.category ?? "").toLowerCase();
    if (cat === "once" || cat === "once-seen") return "once";
    if (isLive(cat)) return "live";
    if (cat === "sticker" || content.name.toLowerCase().endsWith(".tgs") || (content.mime ?? "").toLowerCase() === "application/x-tgsticker") return "sticker";
    if (cat === "gif") return "gif";
    if (cat === "voice") return "voice";
    if (cat === "circle") return "circle";
    const mime = (content.mime ?? "").toLowerCase();
    const name = content.name.toLowerCase();
    // Music is always the player, however it was sent (like Telegram) —
    // and never a video: .m4a/.mp4 audio comes as "audio/mp4".
    if (mime.startsWith("audio/") || /\.(mp3|wav|ogg|oga|flac|m4a|opus|aac|wma|alac)$/.test(name)) return "audio";
    if (cat === "document") return "file"; // "send as file": never inline
    if (mime === "image/gif" || name.endsWith(".gif")) return "gif";
    if (mime.startsWith("image/")) return "image";
    if (mime.startsWith("video/")) return "video";
    if (mime.startsWith("audio/") || /\.(mp3|wav|ogg|flac|m4a|opus|aac)$/.test(name)) return "audio";
    return "file";
  }

  let attachMore = $state(false);
  // Telegram: the sheet opens with every action, no "More" step.
  $effect(() => { attachMore = attachMenuOpen; });
  function attachAvailable(id: AttachId): boolean {
    if (id === "bluetooth") return DESKTOP_APP;
    if (id === "sealed") return !!$activeChat && !isGroup && !isBotChat && $activeChat.id !== "__saved__";
    return true;
  }
  function runAttach(id: AttachId) {
    if (id === "media" && phoneUI) {
      pickAlbum("");
      galleryEl?.scrollTo({ top: 0 });
      return;
    }
    attachMenuOpen = false;
    const chat = $activeChat;
    switch (id) {
      case "camera": void shoot(); break;
      case "media": pickAndSendFile("media"); break;
      case "file": pickAndSendFile("file"); break;
      case "bluetooth": btSheet.set([]); break;
      case "article": if (chat) openArticleComposer(chat.id); break;
      case "poll": if (!canSendKind(activeGroup, myUsername, "poll")) { showToast(tr("Only admins can create polls here")); return; } openPollComposer(); break;
      case "event": if (chat) openPlanner("event", chat.id); break;
      case "document": void newDoc(); break;
      case "board": void newBoard(); break;
      case "checklist": if (chat) openPlanner("tasks", chat.id); break;
      case "sealed": if (chat) capsuleComposer.set(chat.id); break;
      case "music":
        if (chat && $musicOn) openMusic(chat.id);
        else void pickAndSendFile("media", true);
        break;
    }
  }

  // ---- Desktop: hovering the emoji button unfolds the panel (Telegram);
  // moving away folds it again unless you clicked inside. ----
  const HOVER_UI = typeof matchMedia === "function" && matchMedia("(hover: hover) and (pointer: fine)").matches;
  let hoverOpened = false;
  let hoverTimer: ReturnType<typeof setTimeout> | null = null;
  let hoverWatch: ReturnType<typeof setInterval> | null = null;
  function emojiHoverIn() {
    if (!HOVER_UI || $pickerState.open || !$activeChat?.live || !$activeChat || matchMedia("(max-width: 720px)").matches) return;
    if (hoverTimer) clearTimeout(hoverTimer);
    hoverTimer = setTimeout(() => {
      hoverTimer = null;
      if ($pickerState.open || !$activeChat) return;
      hoverOpened = true;
      openMediaPicker($activeChat.id);
      if (hoverWatch) clearInterval(hoverWatch);
      let away = 0;
      hoverWatch = setInterval(() => {
        const hovering = !!document.querySelector("[data-media-picker]:hover, [data-emoji-anchor]:hover");
        away = hovering ? 0 : away + 1;
        if (!hoverOpened || !$pickerState.open || away >= 2) {
          if (hoverOpened && $pickerState.open && away >= 2) closeMediaPicker();
          hoverOpened = false;
          if (hoverWatch) { clearInterval(hoverWatch); hoverWatch = null; }
        }
      }, 220);
    }, 260);
  }
  function emojiHoverOut() { if (hoverTimer) { clearTimeout(hoverTimer); hoverTimer = null; } }
  // A click or a key inside the panel keeps it open.
  $effect(() => {
    const keep = (e: Event) => { if ((e.target as Element)?.closest?.("[data-media-picker]")) hoverOpened = false; };
    document.addEventListener("pointerdown", keep, true);
    document.addEventListener("keydown", keep, true);
    return () => { document.removeEventListener("pointerdown", keep, true); document.removeEventListener("keydown", keep, true); if (hoverWatch) clearInterval(hoverWatch); };
  });

  /** A photo / video sent "as a file": still viewable in the gallery. */
  function docMedia(c: { mime: string | null; name: string }): "image" | "video" | null {
    const mime = (c.mime ?? "").toLowerCase(), n = c.name.toLowerCase();
    if (mime.startsWith("image/") && mime !== "image/svg+xml" || /\.(png|jpe?g|webp|gif|bmp|avif|heic)$/.test(n)) return "image";
    if (mime.startsWith("video/") || /\.(mp4|webm|mov|mkv|m4v)$/.test(n)) return "video";
    return null;
  }
  async function openDoc(m: { id: string }, c: { saved_at: string | null; mime: string | null; name: string }) {
    let path = c.saved_at;
    if (!path) {
      const chat = $activeChat;
      if (!chat) return;
      try { path = (await api.downloadFile(chat.id, m.id)).saved_path; await loadActiveMessages(); }
      catch (e) { showToast(tr("Could not download: {e}", { e: String(e) })); return; }
    }
    if (docMedia(c)) openInGallery(path, m.id);
    else api.openSavedFile(path).catch((e) => showToast(String(e)));
  }

  /** The type AnimatedMedia needs: a .tgs often travels as gzip / octet-stream. */
  function stickerMime(content: { mime: string | null; name: string }): string | null {
    const n = content.name.toLowerCase();
    if (n.endsWith(".tgs")) return "application/x-tgsticker";
    if (n.endsWith(".webm")) return "video/webm";
    return content.mime;
  }

  // Auto-download anything small or any sticker/gif, so the picker and
  // the inline bubble get a local path to render from.
  const AUTO_DOWNLOAD_LIMIT = 3 * 1024 * 1024; // 3 MB — covers most voice notes / images
  const AUTO_DOWNLOAD_MEDIA_LIMIT = 25 * 1024 * 1024; // bigger cap for inline media kinds
  const autoTriggered = new Set<string>();

  $effect(() => {
    const chat = $activeChat;
    const msgs = $activeMessages;
    if (!chat) return;
    if (!$settings.autoDownloadMedia) return;
    // Data and storage → Automatic media download: by kind of chat, up to a size.
    const ad = { ...AUTODL_DEFAULT, ...($settings.autoDl ?? {}) };
    const where = chat.channel ? ad.channels : chat.id.startsWith("grp_") ? ad.groups : ad.private;
    if (!where) return;
    const mediaCap = Math.min(AUTO_DOWNLOAD_MEDIA_LIMIT * 40, ad.limitMb * 1024 * 1024);
    for (const m of msgs) {
      if (m.kind.type !== "file") continue;
      // Mine too: sent from the other device, or restored from a backup
      // made there — the local copy isn't on this one.
      if (m.kind.content.saved_at) continue;
      if (autoTriggered.has(m.id)) continue;
      const kind = renderKind(m.kind.content);
      const size = m.kind.content.size;
      // Media that renders inline (sticker, gif, image, audio, voice,
      // video, circle) auto-downloads up to a generous cap so it plays
      // / shows without a manual click. Plain files only auto-download
      // when small.
      if (kind === "once") continue;
      const isInlineMedia = kind !== "file";
      const within = isInlineMedia ? size <= mediaCap : size <= Math.min(AUTO_DOWNLOAD_LIMIT, mediaCap);
      if (within) {
        autoTriggered.add(m.id);
        // Bound automatic transfers, including videos. Manual play may stream on demand.
        void autoDownload(chat.id, m.id);
      }
    }
  });

  // ---- View once (Telegram): opened one time in a viewer of its own — no
  // gallery, no saving, no forwarding, screenshots blocked where the system
  // allows — then wiped from this device. ----
  let onceView = $state<{ url: string; video: boolean; chat: string; id: string; seconds?: number } | null>(null);
  let openingOnce = false;
  let consumingOnce = false;
  let onceTimer: ReturnType<typeof setTimeout> | undefined;
  async function openOnce(m: { id: string; outgoing: boolean }, content: { saved_at: string | null; mime: string | null; name: string; view_seconds?: number }) {
    const chat = $activeChat;
    if (!chat || m.outgoing || openingOnce || consumingOnce || onceView) return;
    openingOnce = true;
    try {
      const path = content.saved_at || (await api.downloadFile(chat.id, m.id)).saved_path;
      if (!path || $activeChat?.id !== chat.id) return;
      try { await api.screenSecure(true); } catch { /* not here */ }
      const video = (content.mime ?? "").startsWith("video/") || /\.(mp4|webm|mov|m4v|mkv)$/i.test(content.name);
      onceView = { url: assetUrl(path), video, chat: chat.id, id: m.id, seconds: content.view_seconds };
    } catch (e) { showToast(`${tr("Could not open")}: ${e}`, 5000); }
    finally { openingOnce = false; }
  }
  function startOnceTimer() {
    if (onceView?.seconds) onceTimer = setTimeout(() => void closeOnce(), onceView.seconds * 1000);
  }
  async function closeOnce() {
    const v = onceView;
    if (!v) return;
    clearTimeout(onceTimer);
    consumingOnce = true;
    onceView = null;
    if (!protectedChat) { try { await api.screenSecure(false); } catch { /* not here */ } }
    try {
      await api.onceBurn(v.chat, v.id);
      if ($activeChat?.id === v.chat) await loadActiveMessages();
    } catch (error) {
      showToast(String(error));
    } finally {
      consumingOnce = false;
    }
  }
  $effect(() => { if (onceView) return onBack(() => void closeOnce()); });
  // Sharing off in this chat: screenshots are blocked too, where possible.
  $effect(() => {
    const on = protectedChat;
    void api.screenSecure(on).catch(() => {});
    return () => { if (on) void api.screenSecure(false).catch(() => {}); };
  });

  // Streamed videos (sealed in pieces): play while downloading, Telegram-fast.
  let streamUrls = $state<Record<string, string>>({});
  async function startStream(peerId: string, messageId: string) {
    if (streamUrls[messageId]) return;
    try {
      const u = await api.streamFile(peerId, messageId);
      if ($activeChat?.id === peerId) streamUrls = { ...streamUrls, [messageId]: u };
    } catch (e) {
      console.warn("stream failed", e);
      // No stream (no relay right now…): the whole file, and say it if that fails too.
      await streamFallback(peerId, messageId, !streamTapped.includes(messageId));
    }
  }
  /** The stream didn't work (failed, or stalled): drop it and fetch the file
   *  whole — what's saved then plays as a normal file. An error is said. */
  async function streamFallback(peerId: string, messageId: string, quiet = false) {
    if (streamUrls[messageId]) { const n = { ...streamUrls }; delete n[messageId]; streamUrls = n; }
    try {
      await loadInlineMedia(peerId, messageId);
    } catch (e) {
      // Started by itself (auto-download): no toast; the bubble keeps its play button.
      if (!quiet) showToast(tr("Couldn't load the video: {e}", { e: String(e) }), 6000);
      else console.warn("stream fallback", e);
    }
  }
  // The relay side of a stream failed (stream_file's fail()): to the whole file.
  $effect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    void import("@tauri-apps/api/event").then(({ listen }) => listen<{ peer_id: string; message_id: string }>("aqua://stream_failed", (e) => {
      if ($activeChat?.id === e.payload.peer_id && streamUrls[e.payload.message_id]) void streamFallback(e.payload.peer_id, e.payload.message_id);
    })).then((u) => { if (gone) u(); else off = u; }).catch(() => {});
    return () => { gone = true; off?.(); };
  });
  let streamChat = "";
  let streamTapped = $state<string[]>([]);
  $effect(() => { const id = $activeChat?.id ?? ""; if (id !== streamChat) { streamChat = id; streamUrls = {}; streamTapped = []; } });

  const loadingInlineMedia = new SvelteSet<string>();
  async function loadInlineMedia(peerId: string, messageId: string) {
    if (untrack(() => loadingInlineMedia.has(messageId))) return;
    loadingInlineMedia.add(messageId);
    try {
      await api.downloadFile(peerId, messageId);
      if ($activeChat?.id === peerId) await loadActiveMessages();
    } finally {
      loadingInlineMedia.delete(messageId);
    }
  }

  // A burst of attachments must not launch one download per history row.
  const downloadLanes = Array.from({ length: 3 }, () => Promise.resolve());
  let nextLane = 0;
  function autoDownload(peerId: string, messageId: string) {
    const lane = nextLane++ % downloadLanes.length;
    downloadLanes[lane] = downloadLanes[lane].then(async () => {
      for (let attempt = 0; attempt < 3; attempt++) {
        if ($activeChat?.id !== peerId || !$settings.autoDownloadMedia) {
          autoTriggered.delete(messageId);
          return;
        }
        const m = $activeMessages.find(m => m.id === messageId);
        if (!m || m.kind.type !== "file" || m.kind.content.saved_at) return;
        try {
          await loadInlineMedia(peerId, messageId);
          return;
        } catch (error) {
          if (attempt >= 2 || !/download_blob|not connected|network|timeout|connection reset/i.test(String(error))) throw error;
          await new Promise(resolve => setTimeout(resolve, 650 * (attempt + 1)));
        }
      }
    }).catch(error => {
      autoTriggered.delete(messageId);
      console.warn("auto-download failed", messageId, error);
    });
  }

  const failedPhotos = new SvelteSet<string>();
  function photoKey(id: string, url: string | null) { return `${id}:${url ?? ""}`; }
  async function retryPhoto(id: string, url: string | null) {
    const chat = $activeChat;
    if (!chat || loadingInlineMedia.has(id)) return;
    try {
      await loadInlineMedia(chat.id, id);
      failedPhotos.delete(photoKey(id, url));
    } catch {
      showToast(tr("Photo unavailable"));
    }
  }

  let systemInfo = $state("");
  $effect(() => { if (systemInfo) return onBack(() => (systemInfo = "")); });
  $effect(() => { if (systemInfo && $activeChat?.id !== systemInfo) systemInfo = ""; });

  function detailActions(id: string): DetailAction[] {
    const search = { id: "search", label: tr("Search in chat"), icon: icons.search, run: openSearch };
    const verify = { id: "verify", label: tr("Verify key"), icon: icons.lock, run: openPeerFingerprint };
    const actions = toolItems.filter(({ id }) => id !== "search");
    return [search, ...(!id.startsWith("__") && e2eePeer ? [verify] : []), ...actions]
      .map((action) => ({ ...action, run: () => { if ($activeChat?.id === id) action.run(); } }));
  }

  /** The header opens the matching type of chat details. */
  function openChatInfo() {
    const c = $activeChat;
    if (!c) return;
    if (c.id.startsWith("__")) {
      systemInfo = c.id;
      return;
    }
    const actions = detailActions(c.id);
    if (c.id.startsWith("grp_")) openGroupPanel(c.id, { page: "info", actions });
    else openProfile(c.id, actions);
  }

  function startVoiceCall(video = false) {
    const chat = $activeChat;
    if (!chat || !chat.live) {
      showToast(tr("No live session — connect and start a chat first"));
      return;
    }
    if ($callState.kind !== "idle") {
      showToast(tr("Already in a call"));
      return;
    }
    startOutgoingCall(chat.id, video);
  }

  /** The in-app camera: tap for a photo, hold for a video, then the send sheet. */
  async function shoot() {
    const chat = $activeChat;
    if (!chat?.live) return;
    if (chat.id.startsWith("grp_") && !canSendKind(activeGroup, myUsername, "media")) {
      showToast(tr("Admins don't allow media in this chat"));
      return;
    }
    stopCamPeek();
    attachMenuOpen = false;
    const paths = await captureSession();
    if (paths.length) await sendFiles(chat.id, paths, "media");
  }
  async function pickAndSendFile(preset?: SendMode, audioOnly = false) {
    const chat = $activeChat;
    if (!chat) {
      showToast(tr("Pick a chat on the left first"));
      return;
    }
    if (!chat.live) {
      showToast(tr("This isn't a real chat yet — click the pencil icon ✎ next to the search bar to start one with another user"), 5000);
      return;
    }
    if (chat.id.startsWith("grp_") && !canSendKind(activeGroup, myUsername, "media")) {
      showToast(tr("Admins don't allow media in this chat"));
      return;
    }
    let picked: string[] = [];
    try {
      const result = await openFileDialog({
        multiple: true,
        directory: false,
        title: "Attach files",
        filters: audioOnly ? [{ name: "Audio", extensions: ["mp3", "wav", "ogg", "flac", "m4a", "opus", "aac"] }] : [
          { name: "All files", extensions: ["*"] },
          { name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg"] },
          { name: "Videos", extensions: ["mp4", "webm", "mov", "mkv", "avi", "m4v"] },
          { name: "Audio",  extensions: ["mp3", "wav", "ogg", "flac", "m4a", "opus", "aac"] },
          { name: "Documents", extensions: ["pdf", "docx", "doc", "xlsx", "xls", "pptx", "ppt", "txt", "md", "rtf", "odt"] },
          { name: "Archives", extensions: ["zip", "7z", "rar", "tar", "gz"] },
        ],
      });
      if (Array.isArray(result)) picked = result;
      else if (result) picked = [result];
    } catch (e) {
      console.error(e);
      showToast(tr("Could not open file picker"));
      return;
    }
    if (picked.length === 0) return;
    await sendFiles(chat.id, picked, preset);
  }

  // Voice-message recorder. Uses MediaRecorder → Blob → base64 →
  // Rust writes the bytes to a temp file → routed through attach_file
  // with category="voice" so the receiver renders an audio bubble
  // labelled "Voice message".
  let recording = $state(false);
  let recordPaused = $state(false);
  let recorder: MediaRecorder | null = null;
  let recordedChunks: Blob[] = [];
  let recordStartMs = 0;
  let pauseStartMs = 0;
  let recordElapsed = $state(0);
  let recordTimer: ReturnType<typeof setInterval> | null = null;

  function togglePauseRecord() {
    if (!recorder || !recording) return;
    if (recordPaused) {
      try { recorder.resume(); } catch { /* ignore */ }
      recordStartMs += Date.now() - pauseStartMs; // exclude paused time
      recordPaused = false;
    } else {
      try { recorder.pause(); } catch { /* ignore */ }
      pauseStartMs = Date.now();
      recordPaused = true;
    }
  }

  function stopRecording() {
    try { recorder?.stop(); } catch { /* ignore */ }
  }
  async function toggleRecord() {
    if (recording) { stopRecording(); return; }
    await startRecording();
  }
  async function startRecording() {
    const chat = $activeChat;
    if (!chat || !chat.live) {
      showToast(tr("Can't record here — start a real chat first"));
      return;
    }
    if (voiceBlocked(chat.id)) return;
    if (recording) return;
    discardVoice = false;
    try {
      const stream = await openMic(get(callSettings).micId);
      recordedChunks = [];
      // Prefer opus in webm — tiny files and good quality; whatever starts.
      let st;
      try { st = startRecorder(stream, AUDIO_TYPES, (b) => recordedChunks.push(b), 1000); }
      catch (e) { stream.getTracks().forEach((t) => t.stop()); throw e; }
      recorder = st.recorder;
      const mimeType = st.mime;
      recorder.onstop = async () => {
        stream.getTracks().forEach((t) => t.stop());
        recording = false;
        recordPaused = false;
        if (recordTimer) { clearInterval(recordTimer); recordTimer = null; }
        if (discardVoice || chat.id !== $activeChat?.id || recordedChunks.length === 0) {
          recordedChunks = []; discardVoice = false; reviewOnStop = false; dictateOnStop = false; return;
        }
        const blob = new Blob(recordedChunks, { type: mimeType || "audio/webm" });
        recordedChunks = [];
        // "Stop to listen": the recording waits in a bar (play / to text /
        // send) instead of going at once.
        if (reviewOnStop) {
          reviewOnStop = false;
          openVoiceDraft(blob, recordElapsed);
          if (dictateOnStop) { dictateOnStop = false; void draftToText(); }
          return;
        }
        await sendVoiceBlob(blob);
      };
      recordStartMs = Date.now();
      recordElapsed = 0;
      recordTimer = setInterval(() => {
        if (!recordPaused) recordElapsed = Math.floor((Date.now() - recordStartMs) / 1000);
      }, 250);
      recording = true;
    } catch (e) {
      const name = (e as DOMException)?.name;
      const why = name === "NotAllowedError" ? tr("the app isn't allowed to use the microphone")
        : name === "NotFoundError" || name === "OverconstrainedError" ? tr("no microphone found — check that one is plugged in and allowed for apps")
        : e instanceof Error ? e.message : String(e);
      showToast(`${tr("Voice recording failed")}: ${why}`, 8000);
    }
  }

  /** Stop the recording and keep it to listen to / turn into text first. */
  let reviewOnStop = false;
  let dictateOnStop = false;
  let discardVoice = false;
  function stopToText() { dictateOnStop = true; stopToReview(); }
  let voiceDraft = $state<{ blob: Blob; url: string; secs: number } | null>(null);
  /** Its transcript, being edited (null: the voice bar shows). */
  let draftText = $state<string | null>(null);
  let draftBusy = $state(false);
  function stopToReview() { reviewOnStop = true; stopRecording(); }
  // A draft belongs to the chat it was recorded in: another chat drops it.
  // Snow piles up in a chat while you're away from it (PC only): its height
  // from the time since you last had it open (Snow.svelte).
  let snowPile = $state(0);
  let snowChat: string | null = null;
  $effect(() => {
    const id = $activeChat?.id ?? null;
    if (id === snowChat) return;
    if (snowChat) markOpened(snowChat);
    snowChat = id;
    snowPile = 0;
    if (!id) return;
    const at = lastOpened(id);
    if (IS_DESKTOP && at) snowPile = pileFor(Date.now() - at);
    markOpened(id);
  });
  let draftChat: string | null = null;
  $effect(() => {
    const id = $activeChat?.id ?? null;
    if (voiceDraft && draftChat !== id) closeVoiceDraft();
    if (!voiceDraft) draftChat = id;
  });
  function openVoiceDraft(blob: Blob, secs: number) {
    closeVoiceDraft();
    voiceDraft = { blob, url: URL.createObjectURL(blob), secs };
  }
  function closeVoiceDraft() {
    if (voiceDraft) URL.revokeObjectURL(voiceDraft.url);
    voiceDraft = null; draftText = null; draftBusy = false;
  }
  async function draftToText() {
    if (!voiceDraft || draftBusy) return;
    const draft = voiceDraft;
    draftBusy = true;
    try {
      const r = await transcribe(draft.blob, null);
      if (draft === voiceDraft && r != null) draftText = r;
    } catch (e) {
      showToast(tr("Couldn't turn it into text: {e}", { e: String((e as Error)?.message ?? e) }), 4000);
    } finally { if (voiceDraft === draft) draftBusy = false; }
  }
  async function sendDraftVoice() {
    const d = voiceDraft;
    if (!d) return;
    voiceDraft = null; draftText = null;
    await sendVoiceBlob(d.blob);
    URL.revokeObjectURL(d.url);
  }
  function sendDraftText() {
    const v = (draftText ?? "").trim();
    if (!v) return;
    closeVoiceDraft();
    sendNow(v);
  }

  function cancelRecord() {
    if (!recording || !recorder) return;
    discardVoice = true; // MediaRecorder may still deliver a final chunk.
    recordedChunks = [];
    try { recorder.stop(); } catch { /* ignore */ }
  }

  // ---- Composer: attach popup + one mic/camera button ----
  // Tap the media button to switch mic↔camera; hold to record (release
  // sends a voice note); drag up while holding to "lock" hands-free
  // recording so the pause/delete/send controls stay up.
  let attachMenuOpen = $state(false);
  // ---- Phones: the attach sheet with the gallery grid (Telegram) ----
  let phoneUI = $state(typeof window !== "undefined" && window.matchMedia("(max-width: 720px)").matches);
  $effect(() => {
    const mq = window.matchMedia("(max-width: 720px)");
    const on = () => (phoneUI = mq.matches);
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  });
  type GalItem = { uri: string; mime: string; video: boolean; duration: number; thumb: string };
  let gallery = $state<{ state: "idle" | "ok" | "denied" | "none"; items: GalItem[] }>({ state: "idle", items: [] });
  let attachSection = $state("media");
  let attachmentFileQuery = $state("");
  type AttachmentVolume = { id: string; label: string; primary: boolean };
  let attachmentVolumes = $state<AttachmentVolume[]>([]);
  let pickingStorage = $state(false);
  const androidFiles = IS_MOBILE && /android/i.test(navigator.userAgent);

  $effect(() => {
    if (!androidFiles || !attachmentOpen || attachSection !== "file") return;
    let live = true;
    void import("@tauri-apps/api/core").then(({ invoke }) => invoke<AttachmentVolume[]>("file_pick_volumes"))
      .then((volumes) => { if (live) attachmentVolumes = volumes; })
      .catch(() => { if (live) attachmentVolumes = []; });
    return () => { live = false; };
  });

  async function browseAttachmentStorage(location = "", audio = false) {
    const chat = $activeChat;
    if (!chat?.live || pickingStorage) return;
    if (!canSendKind(activeGroup, myUsername, "media")) {
      showToast(tr("Admins don't allow media in this chat"));
      return;
    }
    pickingStorage = true;
    try {
      let files: string[] = [];
      if (androidFiles) {
        try {
          const { invoke } = await import("@tauri-apps/api/core");
          files = await invoke<string[]>("file_pick_from", { location, audio });
        } catch {
          const picked = await openFileDialog({ multiple: true, filters: audio ? [{ name: "Audio", extensions: ["audio/*"] }] : [] });
          files = Array.isArray(picked) ? picked : [];
        }
      } else {
        const picked = await openFileDialog({
          multiple: true,
          filters: audio ? [{ name: "Audio", extensions: ["mp3", "flac", "ogg", "opus", "wav", "m4a", "aac"] }] : [],
        });
        files = Array.isArray(picked) ? picked : [];
      }
      if (files.length && attachMenuOpen && $activeChat?.id === chat.id) {
        attachMenuOpen = false;
        await sendFiles(chat.id, files, audio ? "media" : "file");
      }
    } catch (e) {
      if (!/cancel(?:l?ed)?/i.test(String(e))) showToast(tr("Could not open file picker"));
    } finally { pickingStorage = false; }
  }
  let documentDraft = $state({ title: "", body: "" });
  let boardDraft = $state({ title: "", cards: "", columns: ["", "", ""] });
  let attachmentSending = $state(false);
  let attachmentMusicQuery = $state("");
  let attachmentMusicSource = $state<Src | "">("");
  let attachmentSongs = $state<Song[]>([]);
  let attachmentMusicBusy = $state(false);
  let attachmentMusicSearched = $state(false);
  let attachmentMusicRequest = 0;

  async function findAttachmentMusic() {
    const query = attachmentMusicQuery.trim();
    const source = attachmentMusicSource || $musicSources[0];
    if (!query || !source || attachmentMusicBusy) return;
    const request = ++attachmentMusicRequest;
    attachmentMusicBusy = true;
    attachmentMusicSearched = false;
    attachmentSongs = [];
    try {
      const result = await searchMusic(source, query);
      if (request === attachmentMusicRequest) {
        attachmentSongs = result.songs;
        attachmentMusicSearched = true;
      }
    } catch (e) {
      if (request === attachmentMusicRequest) showToast(String(e));
    } finally {
      if (request === attachmentMusicRequest) attachmentMusicBusy = false;
    }
  }

  async function sendAttachmentMusic(song: Song) {
    const chat = $activeChat;
    if (!chat?.live || attachmentSending) return;
    attachmentSending = true;
    try { await sendMusicCard(chat.id, song); closeSheet(); }
    catch (e) { showToast(String(e)); }
    finally { attachmentSending = false; }
  }

  async function sendWorkspaceAttachment(kind: "document" | "board") {
    const chat = $activeChat;
    if (!chat?.live || attachmentSending) return;
    const draft = kind === "document" ? documentDraft : boardDraft;
    const title = draft.title.trim();
    if (!title) return;
    const id = newWsId();
    const payload = kind === "document"
      ? "[doc:v1]" + JSON.stringify({ id, title, body: documentDraft.body.slice(0, 20000) })
      : "[board:v1]" + JSON.stringify({
          id, title,
          cols: [tr("To do"), tr("Doing"), tr("Done")].map((fallback, i) => boardDraft.columns[i].trim() || fallback),
          cards: boardDraft.cards.split("\n").map((text) => text.trim()).filter(Boolean).slice(0, 200)
            .map((text, i) => ({ id: String(i + 1), t: text.slice(0, 500), c: 0 })),
        });
    attachmentSending = true;
    try {
      const error = await sendCurrent(payload, chat.id);
      if (error) showToast(error); else closeSheet();
    } catch (e) { showToast(String(e)); }
    finally { attachmentSending = false; }
  }
  const firstPage = 6;
  let galleryLimit = $state(firstPage);
  // Only keep the first rows in RAM while this chat stays in the foreground.
  let recentRows: { at: number; items: GalItem[] } | undefined;
  onMount(() => {
    const clear = () => { recentRows = undefined; };
    document.addEventListener("visibilitychange", clear);
    return () => document.removeEventListener("visibilitychange", clear);
  });
  const warmCount = 100;
  const pageSize = 50;
  let pagedGallery = false;
  let galleryOffset = 0;
  let galleryMore = $state(false);
  let galleryLoaded = $state(false);
  let galleryBusy = $state(false);
  let galleryRequest = 0;
  let askingGallery = false;
  let galleryPermissionAttempted = false;
  try { galleryPermissionAttempted = localStorage.getItem("aqua.gallery.permission.v1") === "1"; } catch { /* private storage */ }
  const attachmentOpen = $derived(attachMenuOpen && phoneUI);
  const attachmentMedia = $derived(attachmentOpen && attachSection === "media");
  const recentAttachFiles = $derived.by(() => {
    if (!attachmentOpen || attachSection !== "file") return [];
    const files: { path: string; name: string }[] = [];
    const seen = new Set<string>();
    for (let i = rows.length - 1; i >= 0 && files.length < 12; i--) {
      const kind = rows[i].kind;
      if (kind.type !== "file") continue;
      const { saved_at: path, name } = kind.content;
      if (!path || seen.has(path) || renderKind(kind.content) !== "file") continue;
      seen.add(path);
      files.push({ path, name });
    }
    return files;
  });
  const filteredAttachFiles = $derived(recentAttachFiles.filter((file) => file.name.toLocaleLowerCase().includes(attachmentFileQuery.trim().toLocaleLowerCase())));
  function pickRecentFile(path: string) {
    const chat = $activeChat;
    if (!chat?.live || !canSendKind(activeGroup, myUsername, "media")) return;
    attachMenuOpen = false;
    void sendFiles(chat.id, [path], "file");
  }
  let gallerySel = $state<string[]>([]);
  // Albums (Camera, Screenshots, …) in a menu at the top, like the system picker.
  type GalAlbum = { id: string; name: string; count: number; cover: string };
  let albums = $state<GalAlbum[]>([]);
  let album = $state("");
  let albumMenu = $state(false);
  const albumName = (id: string) => {
    if (id === "") return tr("All media");
    if (id === "*video") return tr("All videos");
    return albums.find((a) => a.id === id)?.name || tr("Album");
  };
  function morePhotos(node: HTMLElement) {
    const observer = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting || galleryBusy) return;
      galleryLimit = galleryOffset + pageSize;
      void galleryLoad();
    }, {root: node.closest(".ap-gallery"), rootMargin: "0px 0px " + 9 * Math.ceil((node.closest(".ap-gallery")?.clientWidth || 360) / 3) + "px 0px"});
    observer.observe(node);
    return {destroy: () => observer.disconnect()};
  }
  async function galleryLoad() {
    if (!attachmentMedia) return;
    const request = ++galleryRequest;
    const bucket = album;
    const offset = pagedGallery && galleryLimit > firstPage ? galleryOffset : 0;
    const limit = galleryLimit - offset;
    galleryMore = false;
    galleryBusy = true;
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const r = await invoke<{ granted: boolean; offset?: number; items: GalItem[] }>("gallery_recent", { limit, offset, bucket });
      if (request === galleryRequest && attachmentMedia) {
        pagedGallery = r.offset === offset;
        const items = r.items ?? [];
        const cached = !offset && !bucket && items.length === firstPage && gallery.items.length === warmCount
          && items.every((it,i) => it.uri === gallery.items[i].uri);
        const prior = offset || cached ? gallery.items : [];
        const seen = new Set(prior.map(it => it.uri));
        gallery = { state: r.granted ? "ok" : "denied",
          items: r.granted ? [...prior, ...items.filter(it => !seen.has(it.uri))] : [] };
        galleryOffset = cached ? warmCount : offset + items.length;
        galleryMore = r.granted && pagedGallery && items.length === limit;
        if (!r.granted) recentRows = undefined;
        else if (!bucket && !document.hidden && galleryOffset <= warmCount) {
          recentRows = { at: performance.now(), items: gallery.items.slice(0, warmCount) };
        }
        if (galleryMore && galleryOffset < warmCount) {
          galleryMore = false;
          galleryLimit = galleryOffset === firstPage ? 24 : Math.min(warmCount, galleryOffset + pageSize);
          requestAnimationFrame(() => {
            if (request === galleryRequest && attachmentMedia && bucket === album) void galleryLoad();
          });
        }
        galleryLoaded = true;
        if (!r.granted && !galleryPermissionAttempted) void galleryAsk();
      }
    } catch {
      if (request === galleryRequest && attachmentMedia) {
        gallery = { state: "none", items: [] };
        galleryLoaded = true;
      }
    } finally {
      if (request === galleryRequest && !askingGallery) galleryBusy = false;
    }
  }
  async function albumsLoad() {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      albums = (await invoke<{ albums: GalAlbum[] }>("gallery_albums")).albums ?? [];
    } catch { albums = []; }
  }
  function toggleAlbums() {
    albumMenu = !albumMenu;
    if (albumMenu && !albums.length) void albumsLoad();
  }
  function pickAlbum(id: string) {
    albumMenu = false;
    if (id === album) return;
    album = id;
    galleryLoaded = false;
    galleryLimit = firstPage;
    gallery = { ...gallery, items: [] };
    void galleryLoad();
  }
  // Pull the handle to resize the attachment sheet.
  let sheetFull = $state(false);
  /** Opened with text typed: low, above the message field (its height: `cmpH`). */
  let sheetAbove = $state(false);
  let cmpH = $state(0);
  let sheetDy = $state(0);
  let sheetClosing = $state(false);
  let sheetDrag: { y0: number; t0: number } | null = $state(null);
  function sheetDown(e: PointerEvent) {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    sheetDrag = { y0: e.clientY, t0: performance.now() };
    try { (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId); } catch { /* gone */ }
  }
  function sheetMove(e: PointerEvent) {
    if (!sheetDrag) return;
    const dy = e.clientY - sheetDrag.y0;
    sheetDy = Math.max(sheetFull ? 0 : -innerHeight, dy);
  }
  function sheetUp(e: PointerEvent) {
    if (!sheetDrag) return;
    const dy = e.clientY - sheetDrag.y0;
    const v = dy / Math.max(1, performance.now() - sheetDrag.t0);
    sheetDrag = null;
    sheetDy = 0;
    if (e.type === "pointercancel") return;
    if (dy < -50 || (dy < -18 && v < -0.5)) sheetFull = true;
    else if (dy > 50 || (dy > 18 && v > 0.5)) {
      if (sheetFull && dy < 320) sheetFull = false;
      else closeSheet();
    }
  }
  let galleryEl = $state<HTMLDivElement>();
  let galleryStart: { x: number; y: number } | null = null;
  function gallerySwipeStart(e: TouchEvent) {
    const touch = e.touches[0];
    galleryStart = !sheetFull && e.touches.length === 1 && touch
      ? { x: touch.clientX, y: touch.clientY } : null;
  }
  function gallerySwipeEnd(e: TouchEvent) {
    const start = galleryStart;
    galleryStart = null;
    const touch = e.changedTouches[0];
    if (!start || !touch || e.touches.length) return;
    const up = start.y - touch.clientY;
    if (up > 55 && up > Math.abs(touch.clientX - start.x) * 1.4) sheetFull = true;
  }
  function toggleAttachmentSheet() {
    if (sheetClosing) return;
    clearTimeout(attachHoverTimer);
    if (hoverAttachment && attachMenuOpen) { hoverAttachment = false; return; }
    if (attachMenuOpen) { closeSheet(); return; }
    if (phoneUI && document.activeElement instanceof HTMLElement && composerBox?.contains(document.activeElement)) {
      document.activeElement.blur();
    }
    if (phoneUI) sheetFull = $attachFullscreen;
    attachMenuOpen = true;
  }
  let attachHoverTimer: ReturnType<typeof setTimeout>;
  let hoverAttachment = false;
  function attachHover(open: boolean) {
    if (!HOVER_UI || phoneUI) return;
    clearTimeout(attachHoverTimer);
    if (open && !attachMenuOpen) {
      attachHoverTimer = setTimeout(() => { hoverAttachment = true; attachMenuOpen = true; }, 160);
    } else if (!open && hoverAttachment) {
      attachHoverTimer = setTimeout(() => { hoverAttachment = false; attachMenuOpen = false; }, 140);
    }
  }
  $effect(() => { if (!attachMenuOpen) hoverAttachment = false; });
  $effect(() => () => clearTimeout(attachHoverTimer));

  function attachSectionLabel(section: string): string {
    return $attachBots.find((b) => `bot:${b.bot}` === section)?.title
      || $pluginButtons.find((pb) => `plugin:${pb.plugin}:${pb.id}` === section)?.label
      || tr(ATTACH_ITEMS.find((item) => item.id === section)?.label ?? "Attach");
  }
  function openAttachSection(section: string) {
    const bot = $attachBots.find((b) => `bot:${b.bot}` === section);
    if (bot) {
      attachMenuOpen = false;
      openMiniApp({ bot: bot.bot, url: bot.url, from: "menu" });
      return;
    }
    const plugin = $pluginButtons.find((pb) => `plugin:${pb.plugin}:${pb.id}` === section);
    if (plugin && $activeChat) {
      attachMenuOpen = false;
      pressPluginButton(plugin, $activeChat.id);
      return;
    }
    const item = ATTACH_ITEMS.find((it) => it.id === section);
    if (item) runAttach(item.id);
  }
  function chooseAttachSection(section: string | undefined) {
    if (!section || section === attachSection) return;
    attachSection = section;
    albumMenu = false;
  }
  async function expandArticle() {
    const chat = $activeChat;
    if (!chat) return;
    attachMenuOpen = false;
    await tick(); // Flush the inline draft before the standalone editor reads it.
    openArticleComposer(chat.id);
  }
  function attachTab(e: MouseEvent, section: string) {
    const button = e.currentTarget as HTMLButtonElement;
    const track = button.parentElement;
    if (!track) return;
    if (section === "article" && attachSection === section) { void expandArticle(); return; }
    chooseAttachSection(section);
    track.scrollTo({ left: button.offsetLeft + (button.offsetWidth - track.clientWidth) / 2,
      behavior: compositedMotionMs(100) ? "smooth" : "instant" });
  }
  function attachCarousel(node: HTMLElement) {
    if (!phoneUI) return;
    let timer: ReturnType<typeof setTimeout>;
    let selected: HTMLElement | undefined;
    let touching = false;
    let motionFrame = 0;
    const resetMotion = () => {
      cancelAnimationFrame(motionFrame);
      motionFrame = 0;
      for (const button of node.querySelectorAll<HTMLElement>("button[style*='--near']")) button.style.removeProperty("--near");
    };
    function animateMotion() {
      motionFrame = 0;

      const centerX = node.scrollLeft + node.clientWidth / 2;
      const nearby = [...node.querySelectorAll<HTMLElement>(".ap-item")].map((item) => {
        const width = item.offsetWidth;
        const dist = Math.abs(centerX - item.offsetLeft - width / 2);
        return { item, near: Math.max(0, 1 - dist / Math.max(1, width)) };
      });
      for (const { item, near } of nearby) {
        if (near > 0) item.style.setProperty("--near", near.toFixed(2));
        else if (item.style.getPropertyValue("--near")) item.style.removeProperty("--near");
      }
    }
    const center = (item: HTMLElement) => item.offsetLeft + (item.offsetWidth - node.clientWidth) / 2;
    function markCenter(initial = false) {
      const buttons = [...node.querySelectorAll<HTMLButtonElement>("button")];
      const size = buttons.length / 3;
      if (size < 1 || !Number.isInteger(size)) return;
      let index = size;
      if (initial) {
        const primary = buttons.slice(size, size * 2).findIndex((button) => button.dataset.section === attachSection);
        if (primary >= 0) index += primary;
      } else {
        let distance = Infinity;
        for (const [i, button] of buttons.entries()) {
          const gap = Math.abs(center(button) - node.scrollLeft);
          if (gap < distance) { index = i; distance = gap; }
        }
      }
      const middleIndex = index % size + size;
      if (initial || middleIndex !== index) {
        node.scrollLeft = center(buttons[middleIndex]);
        index = middleIndex;
      }
      const nearest = buttons[index];
      animateMotion();
      if (nearest === selected) return;
      selected?.removeAttribute("data-centered");
      selected = nearest;
      selected?.setAttribute("data-centered", "");
      chooseAttachSection(nearest.dataset.section);
    }
    const onScroll = () => {
      if (!motionFrame) motionFrame = requestAnimationFrame(animateMotion);
      clearTimeout(timer);
      if (!touching) timer = setTimeout(markCenter, 45);
    };
    const startTouch = () => { touching = true; clearTimeout(timer); };
    const endTouch = (e: TouchEvent) => { touching = e.touches.length > 0; onScroll(); };
    const frame = requestAnimationFrame(() => markCenter(true));
    node.addEventListener("scroll", onScroll, { passive: true });
    node.addEventListener("touchstart", startTouch, { passive: true });
    node.addEventListener("touchend", endTouch, { passive: true });
    node.addEventListener("touchcancel", endTouch, { passive: true });
    return {
      destroy() {
        cancelAnimationFrame(frame);
        resetMotion();
        clearTimeout(timer);
        node.removeEventListener("scroll", onScroll);
        node.removeEventListener("touchstart", startTouch);
        node.removeEventListener("touchend", endTouch);
        node.removeEventListener("touchcancel", endTouch);
      },
    };
  }
  function closeSheet() {
    if (sheetClosing) return;
    albumMenu = false;
    const duration = phoneUI ? (IS_MOBILE ? compositedMotionMs(230) : motionMs(260)) : 0;
    if (!duration) { attachMenuOpen = false; return; }
    sheetClosing = true;
    setTimeout(() => { attachMenuOpen = false; sheetClosing = false; }, duration);
  }
  async function galleryAsk() {
    if (askingGallery) return;
    galleryPermissionAttempted = true;
    try { localStorage.setItem("aqua.gallery.permission.v1", "1"); } catch { /* private storage */ }
    askingGallery = true;
    galleryBusy = true;
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const permission = await invoke<{ granted: boolean }>("gallery_ask");
      if (permission.granted && attachmentMedia) await galleryLoad();
      else if (permission.granted) galleryLoaded = false;
    } catch { /* the system picker stays usable without library access */ }
    finally { askingGallery = false; galleryBusy = false; }
  }
  /** A gallery tile tapped: look at it full screen (the circle selects). */
  let pickedPreview = $state<{ uri: string; video: boolean; mime: string; thumb: string; url: string; loading: boolean } | null>(null);
  let previewRequest = 0;
  const galleryCopies = new Map<string, Promise<string>>();

  function closePickedPreview() {
    previewRequest++;
    pickedPreview = null;
  }

  import { renderPng, copyPng } from "../imageClipboard";
  async function copyPhoto(row: Row) {
    closeMenu();
    if (row.kind.type !== "file" || !canExportMedia(row)) return;
    try {
      const png = renderPng(assetUrl(row.kind.content.saved_at), 0);
      await copyPng(png);
      showToast(tr("Image copied"));
    } catch { showToast(tr("Could not copy image")); }
  }

  let previewTouch: Touch | undefined;
  function previewSwipe(e: TouchEvent) {
    const from = previewTouch, to = e.changedTouches[0];
    previewTouch = undefined;
    if (!from || !to || !pickedPreview) return;
    const dx = to.clientX - from.clientX;
    if (Math.abs(dx) < Math.max(42, 1.5 * Math.abs(to.clientY - from.clientY))) return;
    const index = gallery.items.findIndex(it => it.uri === pickedPreview?.uri);
    const next = index + (dx < 0 ? 1 : -1);
    if (index < 0 || !gallery.items[next]) return;
    void galleryPeek(next);
    const ms = compositedMotionMs(220);
    if (ms) (e.currentTarget as HTMLElement).animate([{transform: 'translate3d(' + (dx < 0 ? 64 : -64) + 'px,0,0)'}, {transform:'none'}], {duration:ms, easing:'ease-out'});
  }
  async function galleryPeek(i: number) {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    const item = gallery.items[i];
    if (!item) return;
    const requestId = ++previewRequest;
    pickedPreview = { uri: item.uri, video: item.video, mime: item.mime, thumb: item.thumb, url: "", loading: true };
    let copy = galleryCopies.get(item.uri);
    if (!copy) {
      copy = api.pickedMediaPath(item.uri);
      galleryCopies.set(item.uri, copy);
    }
    try {
      const path = await copy;
      if (requestId !== previewRequest || !pickedPreview) return;
      pickedPreview = { ...pickedPreview, url: assetUrl(path), loading: false };
    } catch (e) {
      if (galleryCopies.get(item.uri) === copy) galleryCopies.delete(item.uri);
      if (requestId !== previewRequest || !pickedPreview) return;
      pickedPreview = { ...pickedPreview, loading: false };
      showToast(String(e));
    }
  }

  const pickedPreviewOpen = $derived(!!pickedPreview);
  $effect(() => { if (pickedPreviewOpen) return onBack(closePickedPreview); });
  $effect(() => {
    if (!attachMenuOpen) {
      closePickedPreview();
      galleryCopies.clear();
    }
  });
  function galleryToggle(uri: string) {
    if (gallerySel.includes(uri)) {
      gallerySel = gallerySel.filter((u) => u !== uri);
    } else if (gallerySel.length < 10) {
      gallerySel = [...gallerySel, uri];
    } else {
      showToast(tr("Select up to 10 items at a time"));
    }
  }
  /** Caption typed under the picked photos (Telegram: right in the sheet). */
  let galCap = $state("");
  async function editGalleryMedia(item: { uri: string; video: boolean; mime: string }) {
    const chat = $activeChat;
    if (!chat) return;
    const draft = text.trim();
    const caption = galCap.trim() || draft;
    const wasDraft = !galCap.trim();
    try {
      const pendingCopy = galleryCopies.get(item.uri);
      attachMenuOpen = false;
      closePickedPreview();
      const sent = item.video
        ? await editPickedVideo(chat.id, await pendingCopy?.catch(() => item.uri) ?? item.uri, caption)
        : (await maybeEditThenSend(chat.id, item.uri, caption, item.mime)) === "sent";
      if (sent && wasDraft && $activeChat?.id === chat.id && text.trim() === draft) text = "";
    } catch (error) {
      showToast(`${tr("Could not open video")}: ${error}`);
    }
  }
  let reviewing = $state(false);
  async function reviewGallery() {
    const chat = $activeChat;
    if (!chat || !gallerySel.length || reviewing) return;
    reviewing = true;
    try {
      const selected = [...gallerySel];
      const pick = await Promise.all(selected.map(uri => galleryCopies.get(uri)?.catch(() => uri) ?? uri));
      if (!attachMenuOpen || chat.id !== $activeChat?.id) return;
      const draft = text.trim();
      const previews: Record<string, { thumb: string; video: boolean }> = {};
      selected.forEach((uri, i) => {
        const item = gallery.items.find(g => g.uri === uri);
        if (item?.thumb) previews[pick[i]] = { thumb: item.thumb, video: item.video };
      });
      const choice = await askSend(pick, "media", galCap.trim() || draft, previews);
      if (!choice || chat.id !== $activeChat?.id) return;
      attachMenuOpen = false;
      gallerySel = [];
      await sendFiles(chat.id, pick, "media", { choice, draft: galCap.trim() ? "" : draft });
    } finally { reviewing = false; }
  }
  // The camera tile shows the live camera, like Telegram: started with the
  // sheet (if the camera is allowed), stopped as it closes.
  let camPeek = $state<MediaStream | null>(null);
  let camPeekGen = 0;
  function stopCamPeek() {
    camPeekGen++;
    camPeek?.getTracks().forEach((t) => t.stop());
    camPeek = null;
  }
  async function startCamPeek() {
    const gen = ++camPeekGen;
    try {
      const st = await navigator.permissions?.query({ name: "camera" as PermissionName }).catch(() => null);
      if (st?.state !== "granted" || gen !== camPeekGen) return;
      const s = await navigator.mediaDevices.getUserMedia({ video: { facingMode: "environment", width: { ideal: 480 }, height: { ideal: 480 } }, audio: false });
      if (gen !== camPeekGen) { s.getTracks().forEach((t) => t.stop()); return; }
      camPeek = s;
    } catch { /* no camera or not allowed: the tile stays an icon */ }
  }
  function camVideo(v: HTMLVideoElement, s: MediaStream) {
    v.srcObject = s;
    void v.play().catch(() => {});
    return { update(n: MediaStream) { v.srcObject = n; } };
  }
  $effect(() => {
    if (!attachmentMedia || pickedPreviewOpen || !galleryLoaded) return;
    // Give the sheet its slide-in first: the camera opening is heavy.
    const t = setTimeout(() => void startCamPeek(), 500);
    return () => { clearTimeout(t); stopCamPeek(); };
  });
  function fmtDur(ms: number) { const s = Math.round(ms / 1000); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`; }
  $effect(() => {
    if (attachMenuOpen && phoneUI) {
      // In compact mode, leave room for a draft beneath the attachment sheet.
      const typed = untrack(() => text.trim().length > 0);
      sheetAbove = typed;
      cmpH = typed ? Math.round(composerBox?.getBoundingClientRect().height ?? 0) : 0;
      gallerySel = []; galCap = ""; sheetFull = untrack(() => $attachFullscreen); sheetDy = 0; albumMenu = false; album = "";
      attachSection = "media";
      attachmentFileQuery = "";
      documentDraft = { title: "", body: "" };
      boardDraft = { title: "", cards: "", columns: ["", "", ""] };
      attachmentMusicRequest++;
      attachmentMusicQuery = "";
      attachmentMusicSource = "";
      attachmentSongs = [];
      attachmentMusicSearched = false;
      attachmentMusicBusy = false;
      galleryLimit = firstPage;
      galleryLoaded = false;
      gallery = recentRows && performance.now() - recentRows.at < 60000
        ? { state: "ok", items: recentRows.items }
        : { state: "idle", items: [] };
      albums = [];
    }
  });
  $effect(() => {
    if (!attachmentMedia) return;
    untrack(() => { if (!galleryLoaded && !askingGallery) void galleryLoad(); });
    return () => { galleryRequest++; galleryBusy = false; };
  });
  let mediaMode = $state<"voice" | "circle">("voice");
  let holdTimer: ReturnType<typeof setTimeout> | null = null;
  let holdFired = false;
  let holdStartY = 0;
  let holdStartX = 0;
  let holdCancelled = false;
  let recLocked = false;

  /** The peer's privacy (or the group's rules) forbid voice / video notes. */
  function voiceBlocked(chatId: string): boolean {
    if (!chatId.startsWith("grp_") && $peerPresence[chatId]?.nv) {
      showToast(`@${chatId} doesn't accept voice and video messages from you`);
      return true;
    }
    if (chatId.startsWith("grp_") && !canSendKind(activeGroup, myUsername, "voice")) {
      showToast(tr("Admins don't allow voice messages here"));
      return true;
    }
    return false;
  }

  function mediaDown(e: PointerEvent) {
    if (!$activeChat?.live) return;
    if (voiceBlocked($activeChat.id)) return;
    holdFired = false;
    holdCancelled = false;
    recLocked = false;
    holdStartY = e.clientY;
    holdStartX = e.clientX;
    // The finger may leave the button (slide to cancel / up to lock).
    try { (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId); } catch { /* ignore */ }
    holdTimer = setTimeout(() => {
      holdFired = true;
      if (mediaMode === "voice") void startRecording();
      else if ($activeChat) openCircleRecorder($activeChat.id, true);
    }, 250);
  }
  function mediaMove(e: PointerEvent) {
    if (!holdFired || recLocked) return;
    const dx = e.clientX - holdStartX, dy = e.clientY - holdStartY;
    if (mediaMode === "circle") circleDrag.set({ x: dx, y: dy });
    if (dx < -CANCEL_PX) {
      // Slid left → thrown away (Telegram).
      holdFired = false;
      holdCancelled = true;
      if (mediaMode === "circle") cancelCircleHold(); else cancelRecord();
    } else if (-dy > 40) {
      recLocked = true; // slid up → hands-free
      if (mediaMode === "circle") releaseCircleHold(true);
    }
  }
  function mediaUp() {
    if (holdTimer) { clearTimeout(holdTimer); holdTimer = null; }
    if (holdCancelled) { holdCancelled = false; return; }
    if (!holdFired) {
      // A tap: switch mode.
      mediaMode = mediaMode === "voice" ? "circle" : "voice";
      return;
    }
    // Hold released: quick voice note sends on release; a locked
    // recording keeps going (controlled by the rec-bar).
    if (mediaMode === "voice" && !recLocked && recording) stopRecording();
    if (mediaMode === "circle" && !recLocked) releaseCircleHold();
    // Once: the window's pointerup comes here too.
    holdFired = false;
  }

  async function sendVoiceBlob(blob: Blob) {
    const chat = $activeChat;
    if (!chat) return;
    const ext = blob.type.includes("ogg") ? "ogg" : blob.type.includes("mp4") ? "m4a" : blob.type.includes("aac") ? "aac" : "webm";
    const name = `voice-${new Date().toISOString().replace(/[:.]/g, "-")}.${ext}`;
    try {
      const buf = await blob.arrayBuffer();
      const bytes = Array.from(new Uint8Array(buf));
      await api.sendVoiceMessage(chat.id, name, blob.type || "audio/webm", bytes);
      await loadActiveMessages();
    } catch (e) {
      showToast(`Voice send failed: ${e}`);
    }
  }

  function fmtRecord(secs: number): string {
    const m = Math.floor(secs / 60);
    const s = secs % 60;
    return `${m}:${String(s).padStart(2, "0")}`;
  }

  // Send a batch of files sequentially. We don't fire them in parallel
  // because each one goes through the same E2EE session (double-ratchet
  // state must advance in order), and parallel uploads of large blobs
  // would also saturate the WebSocket.
  //
  // Special case: a single image → the PhotoEditor modal opens first.
  // The user can rotate / tweak / "Send original" / "Send edited".
  // "Send original" falls through to the normal attach pipeline.
  async function sendFiles(peerId: string, paths: string[], preset?: SendMode, review?: { choice: NonNullable<Awaited<ReturnType<typeof askSend>>>; draft: string }) {
    if (!paths.length) return;
    // Telegram-style sheet: previews + "as photo/video" or "as file". What
    // was already typed in the chat comes along as the caption (before, it
    // stayed in the chat's field and the sheet's caption started empty).
    const draft = review?.draft ?? text.trim();
    const choice = review?.choice ?? await askSend(paths, preset, draft);
    if (!choice) return;
    const clearDraft = () => { if (draft && $activeChat?.id === peerId && text.trim() === draft) text = ""; };
    paths = choice.paths?.length ? choice.paths : paths;
    if (choice.edit && !choice.live && paths.length === 1) {
      try {
        const sent = "editVideo" in choice && choice.editVideo
          ? await editPickedVideo(peerId, paths[0], choice.caption)
          : (await maybeEditThenSend(peerId, paths[0], choice.caption)) === "sent";
        if (sent) clearDraft();
      } catch (error) {
        showToast(`${tr("Could not open video")}: ${error}`);
      }
      return;
    }
    clearDraft();
    let ok = 0;
    let fail = 0;
    let lastErr = "";
    // The caption travels inside the first file's message (like Telegram),
    // not as a text of its own after it.
    let cap: string | undefined = choice.caption?.trim() || undefined;
    for (const p of paths) {
      try {
        if ("once" in choice && choice.once) {
          await api.attachFileAs(peerId, p, "once", cap);
        } else if (choice.live) {
          await api.attachFileAs(peerId, p, choice.live, cap);
        } else if (choice.mode === "file") {
          await api.attachFileAs(peerId, p, "file", cap);
        } else if (isImagePath(p)) {
          await sendCompressedPhoto(peerId, p, cap);
        } else if (VIDEO_RE.test(p) && choice.mode === "compressed") {
          showToast(tr("Compressing {name}…", { name: p.split(/[\\/]/).pop() ?? "" }), 60000);
          try {
            await api.attachFileAs(peerId, p, "compressed", cap);
          } catch (e) {
            // No ffmpeg / odd file: send the original rather than nothing.
            showToast(tr("Could not compress ({e}) — sending the original", { e: String(e) }), 6000);
            await api.attachFile(peerId, p, cap);
          }
        } else {
          await api.attachFile(peerId, p, cap);
        }
        cap = undefined;
        ok++;
      } catch (e) {
        console.error("attach failed for", p, e);
        lastErr = String(e);
        fail++;
      }
    }
    // Nothing went out: keep the caption as a message rather than lose it.
    // (`cap` is left only when no file took it — it said `&& ok`, which
    // could never be true together with it, and the caption was lost.)
    if (cap && !ok) await sendCurrent(cap);
    await loadActiveMessages();
    if (fail === 0) {
      showToast(ok === 1 ? tr("File sent") : `${ok} files sent`);
    } else if (ok === 0) {
      showToast(`${tr("Send failed")}: ${tr(lastErr.replace(/^Error:\s*/, ""))}`, 6000);
    } else {
      showToast(`${ok} sent · ${fail} failed — ${tr(lastErr.replace(/^Error:\s*/, ""))}`, 6000);
    }
  }

  async function applyThemeFile(path: string | null | undefined) {
    if (!path) return;
    try {
      const name = await applyThemeFromPath(path);
      showToast(tr("Theme “{name}” applied", { name }));
    } catch (e) { showToast(String(e), 6000); }
  }

  /** "As photo": like Telegram, re-encode to ≤ 2560 px (GIFs stay as they are). */
  /** Pictures pasted into the message field: saved to a temp file and sent
   *  like picked ones (the send dialog offers caption / compression). */
  async function pasteFiles(files: File[], local: string[] = []) {
    const chat = $activeChat;
    if (!chat?.live) return;
    const paths: string[] = [...local];
    for (const f of files) {
      try {
        const ext = (f.type.split("/")[1] || "bin").replace("jpeg", "jpg").replace(/[^a-z0-9]/gi, "");
        const name = f.name && f.name !== "image.png" ? f.name : `pasted-${new Date().toISOString().replace(/[:.]/g, "-")}.${ext}`;
        paths.push(await api.saveTempFile(name, Array.from(new Uint8Array(await f.arrayBuffer()))));
      } catch (e) { showToast(`${tr("Could not paste")}: ${e}`); }
    }
    if (paths.length) await sendFiles(chat.id, paths);
  }

  async function sendCompressedPhoto(peerId: string, path: string, caption?: string) {
    if (/\.gif$/i.test(path)) { await api.attachFile(peerId, path, caption); return; }
    const bytes = await api.readUserImage(path);
    const url = await shrinkImage(new Blob([new Uint8Array(bytes)]), 2560, 0.86);
    const mime = url.slice(5, url.indexOf(";"));
    const bin = atob(url.slice(url.indexOf(",") + 1));
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    // Bigger than the original (already small / well compressed)? Send the original.
    if (out.length >= bytes.length) { await api.attachFile(peerId, path, caption); return; }
    const base = (path.split(/[\\/]/).pop() ?? "photo").replace(/\.[^.]+$/, "");
    await api.attachBytes(peerId, `${base}.${mime === "image/webp" ? "webp" : "jpg"}`, mime, Array.from(out), caption);
  }

  function isImagePath(p: string): boolean {
    return /\.(png|jpe?g|webp|bmp|gif)$/i.test(p);
  }

  async function editPickedVideo(peerId: string, source: string, caption: string) {
    const path = /^(content|file):\/\//i.test(source) ? await api.pickedMediaPath(source) : source;
    return editVideoAndSend({ peerId, path, url: assetUrl(path), caption });
  }

  async function maybeEditThenSend(peerId: string, path: string, caption = "", pickedMime?: string) {
    let bytes: number[];
    try {
      bytes = await api.readUserImage(path);
    } catch (error) {
      showToast(tr("Couldn't open this image"));
      console.warn("photo editor could not read image", error);
      return "unavailable";
    }
    const name = path.split(/[\\/]/).pop() ?? "photo";
    const isPng = bytes[0] === 0x89 && bytes[1] === 0x50 && bytes[2] === 0x4e && bytes[3] === 0x47;
    const mime = isPng ? "image/png" : pickedMime || "application/octet-stream";
    const sent = await editAndSend({ path, bytes, mime, name, peerId, caption });
    return sent ? "sent" : "cancelled";
  }

  // Drag-and-drop: Tauri 2 delivers OS file drops through its own
  // webview event (the browser's ondrop gives File objects without a
  // real path). We subscribe once per mount and route the paths
  // through the same batch pipeline as the picker.
  let draggingOver = $state(false);

  onMount(() => {
    void loadEmojiMap();
    queueMicrotask(() => autoresize());
    let unsub: (() => void) | null = null;
    const sub = getCurrentWebview().onDragDropEvent((event) => {
      const t = event.payload.type;
      if (t === "enter" || t === "over") {
        draggingOver = true;
      } else if (t === "leave") {
        draggingOver = false;
      } else if (t === "drop") {
        draggingOver = false;
        if ($panelClaimsDrop) return; // dropped onto the emoji/GIF panel
        const paths = (event.payload as unknown as { paths: string[] }).paths ?? [];
        const chat = $activeChat;
        if (!chat || !chat.live) {
          showToast(tr("No live session — connect and start a chat first"));
          return;
        }
        if (paths.length > 0) void sendFiles(chat.id, paths);
      }
    });
    sub.then((u) => { unsub = u; });

    // Window-level listeners for context menu + drag-select.
    const onDown = () => { if (menu.open) closeMenu(); if (attachMenuOpen && !reviewing) attachMenuOpen = false; };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (menu.open) closeMenu();
        else if (selecting) clearSelection();
      } else if (e.key === "Delete" && selecting && selected.size > 0) {
        const el = e.target as HTMLElement | null;
        if (el && (el.isContentEditable || /^(INPUT|TEXTAREA)$/.test(el.tagName))) return;
        e.preventDefault();
        void deleteSelection();
      }
    };
    const onUp = () => { endDrag(); if (holdTimer || holdFired) mediaUp(); };
    // Ctrl+V with the focus outside the message field: files still go in.
    const onWinPaste = (e: ClipboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (t && (t.isContentEditable || /^(INPUT|TEXTAREA)$/.test(t.tagName))) return;
      if (!$activeChat?.live || document.querySelector('[role="dialog"][aria-modal="true"]')) return;
      const got = clipboardFiles(e.clipboardData);
      if (!got.files.length && !got.paths.length) return;
      e.preventDefault();
      void pasteFiles(got.files, got.paths);
    };
    window.addEventListener("paste", onWinPaste);
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    window.addEventListener("pointerup", onUp);

    // Keyboard-control requests from lib/shortcuts.ts.
    const kb: [string, (event: Event) => void][] = [
      ["aqua:focus-composer", (event) => {
        if (!$activeChat) return;
        const draft = (event as CustomEvent<string | undefined>).detail;
        if (draft) text = text.trim() ? text + "\n" + draft : draft;
        composerEl?.focus();
      }],
      ["aqua:chat-search", () => { if ($activeChat) openSearch(); }],
      ["aqua:circle-jump", (e: Event) => {
        const detail = (e as CustomEvent<{ chatId: string; messageId: string }>).detail;
        if (detail?.chatId !== $activeChat?.id) return;
        void ensureShown(detail.messageId).then(() => document.querySelector(`[data-msg-id="${CSS.escape(detail.messageId)}"]`)?.scrollIntoView({ block: "nearest" }));
      }],
      ["aqua:jump-bottom", () => jumpToBottom()],
      ["aqua:call", () => startVoiceCall()],
      ["aqua:toggle-emoji", () => {
        if ($pickerState.open) closeMediaPicker();
        else if ($activeChat?.live) openMediaPicker($activeChat.id);
      }],
    ];
    for (const [n, f] of kb) window.addEventListener(n, f);

    // Incoming poll votes + read receipts from peers.
    let unVote: (() => void) | null = null;
    let unSeen: (() => void) | null = null;
    events.onPollVote((p) => applyRemoteVote(p.from, p.vote))
      .then((u) => { unVote = u; });
    let unClose: (() => void) | null = null;
    events.onPollClose((p) => { if (p.close?.poll) closePoll(p.close.poll, p.from); })
      .then((u) => { unClose = u; });
    events.onSeen((p) => {
      const last = $activeChat?.id === p.from ? lastMineId() : undefined;
      setSeenMark(p.from, last ?? "*");
    })
      .then((u) => { unSeen = u; });
    let unPres: (() => void) | null = null;
    events.onPresence((p) => { setPeerPresence(p.from, p.presence ?? {}); notePeerProfileVersion(p.from, p.presence?.pv); })
      .then((u) => { unPres = u; });
    listenKeyOk(); // app-wide, once (FingerprintModal)
    let unReact: (() => void) | null = null;
    events.onReaction((p) => { if (p.react?.key && p.react?.emoji) applyPeerReaction(p.react.key, p.react.emoji, !!p.react.add); })
      .then((u) => { unReact = u; });
    let unTyping: (() => void) | null = null;
    events.onTyping((p) => {
      const key = p.gid ?? p.from;
      if (p.gid) typingWho = { ...typingWho, [p.gid]: p.from };
      typingPeers = new Set(typingPeers).add(key);
      if (typingTimers[key]) clearTimeout(typingTimers[key]);
      typingTimers[key] = setTimeout(() => {
        const next = new Set(typingPeers); next.delete(key); typingPeers = next;
      }, 4000);
    }).then((u) => { unTyping = u; });

    return () => {
      if (unTyping) unTyping();
      if (unsub) unsub();
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("paste", onWinPaste);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("pointerup", onUp);
      for (const [n, f] of kb) window.removeEventListener(n, f);
      if (unVote) unVote();
      if (unClose) unClose();
      if (unSeen) unSeen();
      if (unPres) unPres();
      if (unReact) unReact();
    };
  });

  // Copy a locally-stored attachment to a user-chosen location.
  async function saveFileAs(sourcePath: string | null, suggestedName: string) {
    if (!sourcePath) return;
    try {
      const { save } = await import("@tauri-apps/plugin-dialog");
      const dest = await save({ defaultPath: suggestedName });
      if (!dest) return;
      await api.copyFileTo(sourcePath, dest);
      showToast(`Saved to ${dest}`);
    } catch (e) {
      showToast(`Save failed: ${e}`);
    }
  }

  async function downloadAttachment(messageId: string) {
    const chat = $activeChat;
    if (!chat) return;
    try {
      const res = await api.downloadFile(chat.id, messageId);
      await loadActiveMessages();
      // "Ask where to save each file": the save dialog right after.
      if ($settings.askDownloadPath) { await saveFileAs(res.saved_path, res.saved_path.split(/[\\/]/).pop() ?? "file"); return; }
      if (IS_ANDROID) {
        const name = res.saved_path.split(/[\\/]/).pop() ?? "file";
        const exported = await api.exportDownload(chat.id, messageId);
        if (!exported) { await saveFileAs(res.saved_path, name); return; }
        showToast(tr("Saved to {path}", { path: "Download/Aquamarine/" + name }));
        return;
      }
      showToast(tr("Saved to {path}", { path: res.saved_path }));
    } catch (e) {
      showToast(`Download failed: ${e}`);
    }
  }

  function fmtSize(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
    return `${(bytes / 1024 / 1024 / 1024).toFixed(2)} GB`;
  }

  let messagesEl: HTMLDivElement | undefined = $state();
  // Switching chats: the new conversation glides in instead of snapping.
  let lastShownChat = "";
  $effect(() => {
    const id = $activeId ?? "";
    const el = messagesEl;
    if (!el || !id || id === lastShownChat) return;
    const first = !lastShownChat;
    lastShownChat = id;
    const duration = IS_MOBILE ? compositedMotionMs(210) : motionMs(240);
    if (first || !duration) return;
    const change = el.animate([{ opacity: .68 }, { opacity: 1 }], { duration, easing: "cubic-bezier(.2,.8,.2,1)" });
    return () => change.cancel();
  });
  let composerEl: RichComposer | undefined = $state();
  // Telegram's smiley: emoji, stickers and GIFs live behind it.
  const SMILE_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.5"/><path d="M8 14.2s1.5 2.3 4 2.3 4-2.3 4-2.3"/><circle cx="9" cy="9.6" r=".6" fill="currentColor"/><circle cx="15" cy="9.6" r=".6" fill="currentColor"/></svg>`;
  // The button shows the picker's last tab, like Telegram.
  const STICKER_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.5V7a4 4 0 0 0-4-4H7a4 4 0 0 0-4 4v10a4 4 0 0 0 4 4h5.5"/><path d="M21 12.5 12.5 21c0-4.7 3.8-8.5 8.5-8.5z"/><circle cx="9" cy="10" r=".6" fill="currentColor"/><circle cx="15" cy="10" r=".6" fill="currentColor"/><path d="M8.5 14.5s1.2 1.5 3 1.5"/></svg>`;
  const GIF_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="2.5" y="5" width="19" height="14" rx="3.5"/><path d="M10 10.2a2 2 0 0 0-1.6-.7c-1.3 0-2 1-2 2.5s.7 2.5 2 2.5c.9 0 1.6-.5 1.6-1.6v-.6H8.6M13 9.6v4.8M16.2 14.4V9.6h2.3M16.2 12h1.9"/></svg>`;
  const KEYBOARD_ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="5" width="20" height="14" rx="3"/><path d="M6 9h.01M10 9h.01M14 9h.01M18 9h.01M6 13h.01M18 13h.01M9 15.5h6"/></svg>`;
  let text = $state("");

  // Load draft when active chat changes; save on unmount / switch.
  let prevId = "";
  $effect(() => {
    const c = $activeChat;
    if (c && c.id !== prevId) {
      // An in-progress edit is not a draft — don't persist it.
      if (prevId && !editTarget) drafts.update((d) => ({ ...d, [prevId]: text }));
      // Per-chat UI state must not leak into the next chat.
      editTarget = null;
      replyTarget = null;
      searchOpen = false;
      searchQuery = "";
      searchIdx = 0;
      selecting = false;
      selected.clear();
      text = $drafts[c.id] ?? "";
      prevId = c.id;
      scrolledUp = false;
      followsLatest = true;
      queueMicrotask(() => autoresize());
      queueScrollBottom();
    }
  });

  // New messages: follow them while reading at the bottom (not when the
  // person has scrolled up to read older ones — the ↓ button is there).
  $effect(() => {
    void $activeMessages.length;
    if (followsLatest) queueScrollBottom();
  });

  /** Stay pinned to the bottom for a moment: pictures, videos, link previews
   *  and stickers take their height after the first paint, and the chat used
   *  to open in the middle (or near the top). Any scrolling by the person
   *  lets go at once. */
  let stickUntil = 0;
  let followsLatest = true;
  let messageLinkPositioning = false;
  let messageLinkSequence = 0;
  const NEAR_BOTTOM = 40;
  let pinFrame = 0;
  let watchPin: (() => void) | undefined;
  let stopPinWatch: (() => void) | undefined;
  function pinBottom() {
    if (pinFrame) return;
    const pane = messagesEl;
    pinFrame = requestAnimationFrame(() => {
      pinFrame = 0;
      if (pane && pane === messagesEl && performance.now() < stickUntil) pane.scrollTop = pane.scrollHeight;
    });
  }
  function queueScrollBottom() {
    if(messageLinkPositioning)return;
    stickUntil = performance.now() + 3000;
    watchPin?.();
    tick().then(pinBottom);
  }
  const letGo = () => { stickUntil = 0; stopPinWatch?.(); };
  $effect(() => {
    const el = messagesEl;
    if (!el) return;
    let observing = false;
    let expiry: ReturnType<typeof setTimeout> | undefined;
    const ro = new ResizeObserver(pinBottom);
    const watch = (node: Node) => {
      if (node instanceof Element && node.parentElement === el && !node.classList.contains("quick-react")) ro.observe(node);
    };
    const mo = new MutationObserver((records) => {
      for (const record of records) {
        for (const node of record.removedNodes) if (node instanceof Element) ro.unobserve(node);
        for (const node of record.addedNodes) watch(node);
      }
      pinBottom();
    });
    const stop = () => {
      if (!observing) return;
      observing = false;
      clearTimeout(expiry);
      ro.disconnect();
      mo.disconnect();
    };
    const start = () => {
      const remaining = stickUntil - performance.now();
      if (remaining <= 0) return;
      if (!observing) {
        observing = true;
        for (const child of el.children) watch(child);
        mo.observe(el, { childList: true });
      }
      clearTimeout(expiry);
      expiry = setTimeout(stop, remaining);
    };
    watchPin = start;
    stopPinWatch = stop;
    start();
    const grabScrollbar = (event: PointerEvent) => { if (event.target === el || event.button === 1) letGo(); };
    el.addEventListener("pointerdown", grabScrollbar);
    el.addEventListener("wheel", letGo, { passive: true });
    el.addEventListener("touchstart", letGo, { passive: true });
    el.addEventListener("keydown", letGo);
    return () => {
      stop();
      watchPin = stopPinWatch = undefined;
      cancelAnimationFrame(scrollFrame);
      cancelAnimationFrame(pinFrame);
      scrollFrame = pinFrame = 0;
      lastScrollAt = -Infinity;
      fastUntil = 0;
      clearTimeout(trimTimer);
      el.removeEventListener("pointerdown", grabScrollbar);
      el.removeEventListener("wheel", letGo);
      el.removeEventListener("touchstart", letGo);
      el.removeEventListener("keydown", letGo);
    };
  });

  /** Scroll a long way up → show a floating "jump to bottom" button.
   *  Threshold is "more than one viewport away from the bottom". */
  let scrolledUp = $state(false);
  let scrollFrame = 0;
  // Plain timestamps avoid rerendering the message list on every frame.
  let lastScrollAt = -Infinity, lastScrollTop = 0, fastUntil = 0;
  function onMessagesScroll() {
    if (scrollFrame) return;
    scrollFrame = requestAnimationFrame(() => {
      scrollFrame = 0;
      const el = messagesEl;
      if (!el || messageLinkPositioning) return;
      const top = el.scrollTop, height = el.clientHeight;
      const now = performance.now();
      const elapsed = now - lastScrollAt;
      if (elapsed < 100 && Math.abs(top - lastScrollTop) > Math.max(8, elapsed * 1.2)) {
        fastUntil = now + 120;
      }
      lastScrollAt = now;
      lastScrollTop = top;
      const dist = el.scrollHeight - top - height;
      scrolledUp = dist > height * 0.9;
      if (performance.now() < stickUntil) return;
      followsLatest = dist <= NEAR_BOTTOM;
      clearTimeout(trimTimer);
      if (followsLatest && shownCount > WINDOW_STEP + WINDOW_FIRST) trimTimer = setTimeout(() => void trimOlder(), 1500);
      if (!followsLatest && top < 600) void showOlder();
    });
  }
  function jumpToBottom() {
    if (!messagesEl) return;
    messagesEl.scrollTo({ top: messagesEl.scrollHeight, behavior: compositedMotionMs(100) ? "smooth" : "instant" });
  }

  /** The rich composer grows on its own (CSS max-height); kept so the
   *  existing call sites stay simple. */
  function autoresize() {}

  async function submit() {
    if (isRequest || peerBlocked) return;
    let t = text.trim();
    if (!t) return;
    const chat = $activeChat;

    // Editing an existing message rather than sending a new one.
    if (editTarget && chat) {
      const et = editTarget;
      editTarget = null;
      text = "";
      queueMicrotask(() => autoresize());
      if (t === et.old) return; // no change
      try {
        if (isChannel && et.id) {
          await api.editChannelPost(chat.id, et.id, t);
          await loadActiveMessages();
          return;
        }
        const at = await api.editMessage(chat.id, et.old, t, et.id);
        if (chat.id !== "__saved__") {
          // `at`: which of several same-text messages (older apps ignore it).
          void sendChatControl(chat.id, "[edit:v1]" + JSON.stringify({ old: et.old, new: t, ...(at ? { at } : {}) })).catch(() => {});
        }
        await loadActiveMessages();
        chats.set(await api.listChats());
      } catch (e) {
        showToast(`Edit failed: ${e}`);
      }
      return;
    }

    // Short-circuit non-live chats with a clear instruction instead of
    // silently failing on the backend.
    if (chat && !chat.live) {
      showToast(
        "This isn't a real chat yet. Click the big “+ Start new chat” button at the top of the list, or type a username in the search bar and hit the green card that appears.",
        6000,
      );
      return;
    }
    if (chat && chat.id.startsWith("grp_")) {
      const wait = slowModeWait(chat.id);
      if (wait > 0) { showToast(`Slow mode: wait ${wait}s before your next message`); return; }
      if (/https?:\/\/\S/i.test(t) && !canSendKind(activeGroup, myUsername, "link")) {
        showToast(tr("Admins don't allow links in this chat"));
        return;
      }
    }
    if (!chat) return;
    const original = text;
    const rt = replyTarget;
    // Claim this draft before any asynchronous plugin or network callback.
    text = "";
    replyTarget = null;
    queueMicrotask(() => autoresize());
    let err: string | null;
    try {
      const pc = /^\/([a-z0-9_]+)(?:\s+([\s\S]*))?$/i.exec(t);
      const plug = pc ? $pluginCommands.find((c) => c.cmd === pc[1].toLowerCase()) : undefined;
      if (plug) {
        const out = await runPluginCommand(plug, (pc?.[2] ?? "").trim(), chat.id);
        if (!out) return;
        t = out;
      }
      const transformed = await pluginsOnSend(chat.id, t);
      if (transformed === null) {
        err = "A plugin stopped this message";
      } else {
        const payload = rt
          ? "[reply:v1]" + JSON.stringify({ quoted_author: rt.author, quoted_text: rt.text, text: transformed })
          : transformed;
        err = await sendCurrent(payload, chat.id);
      }
    } catch (e) {
      err = String(e);
    }
    if (err) {
      if ($activeChat?.id !== chat.id) {
        drafts.update((d) => ({ ...d, [chat.id]: d[chat.id]?.trim() ? `${original}\n${d[chat.id]}` : original }));
      } else {
        text = text.trim() ? `${original}\n${text}` : original;
        replyTarget = replyTarget ?? rt;
        queueMicrotask(() => autoresize());
      }
      showToast(tr(err), 6000);
    } else if (chat.id.startsWith("grp_")) {
      armSlowMode(chat.id);
    }
  }

  /** Rows the user can reply to (newest last), for Ctrl+↑ / Ctrl+↓. */
  let kbReplyIdx = -1;
  function kbReply(dir: -1 | 1) {
    const list = rows.filter((r) => textOf(r) != null || r.kind.type === "file");
    if (!list.length) return;
    if (kbReplyIdx < 0 || !replyTarget) kbReplyIdx = list.length;
    kbReplyIdx = Math.max(0, Math.min(list.length, kbReplyIdx + dir));
    if (kbReplyIdx >= list.length) { replyTarget = null; kbReplyIdx = -1; return; }
    const row = list[kbReplyIdx];
    replyTarget = { author: authorOf(row), text: snippetOf(row).slice(0, 180), who: whoOf(row) };
    void ensureShown(row.id).then(() =>
      document.querySelector(`[data-msg-id="${CSS.escape(row.id)}"]`)?.scrollIntoView({ block: "nearest" }));
  }

  // ---- Article card in the chat ------------------------------------------
  type ArticleContent = Extract<ChatMessage["kind"], { type: "article" }>["content"];
  const cardCache = new WeakMap<object, ReturnType<typeof buildCard>>();
  function buildCard(art: ArticleContent) {
    const images = art.images ?? [];
    const media = art.media ?? [];
    const blocks = parseBlocks(art.body, "article");
    // Slides in reading order: every photo / video the galleries show.
    const seen = new Set<string>();
    const slides: CarouselItem[] = [];
    for (const b of blocks) {
      if (b.t !== "gallery") continue;
      for (const r of b.items) {
        const key = r.kind + r.i;
        if (seen.has(key)) continue;
        seen.add(key);
        if (r.kind === "image" && images[r.i]) slides.push({ kind: "image", src: objectUrl(images[r.i]) });
        else if (r.kind === "video" && media[r.i]?.kind === "video") {
          const mv = media[r.i];
          slides.push({ kind: "video", poster: mv.poster ? objectUrl(mv.poster) : undefined, resolve: () => mediaUrl(mv), mediaId:mv.cid, label: mv.name.replace(/\.[a-z0-9]{2,5}$/i, "") });
        }
      }
    }
    if (!slides.length) images.forEach((u) => slides.push({ kind: "image", src: objectUrl(u) }));
    const words = wordCount(blocks);
    return {
      slides,
      photos: images.length,
      videos: media.filter((x) => x.kind === "video").length,
      tracks: media.filter((x) => x.kind === "audio"),
      excerpt: excerptOf(art.body),
      readMin: Math.max(1, Math.round(words / 200)),
    };
  }
  function articleCard(art: ArticleContent) {
    let c = cardCache.get(art);
    if (!c) { c = buildCard(art); cardCache.set(art, c); }
    return c;
  }
  function openCardPhotos(slides: CarouselItem[], i: number, restricted=false) {
    const photos = slides.filter((x) => x.kind === "image" && x.src);
    const at = photos.indexOf(slides[i]);
    if (photos.length) openGallery(photos.map((x) => ({ url: x.src!, kind: "image" as const })), Math.max(0, at),undefined,undefined,restricted);
  }

  // ---- "/" commands (Telegram-style) ------------------------------------
  interface SlashCmd { cmd: string; desc: string; run: () => void }
  function replaceText(v: string) { text = v; queueMicrotask(() => composerEl?.focus()); }
  function sendNow(v: string) { text = v; void submit(); }
  let slashCmds = $derived.by((): SlashCmd[] => [
    { cmd: "article", desc: $t("Write an article with photos"), run: () => { text = ""; if ($activeChat) openArticleComposer($activeChat.id); } },
    { cmd: "poll", desc: $t("Create a poll or quiz"), run: () => {
      text = "";
      if (!canSendKind(activeGroup, myUsername, "poll")) { showToast(tr("Only admins can create polls here")); return; }
      openPollComposer();
    } },
    { cmd: "file", desc: $t("Send photos, videos or files"), run: () => { text = ""; void pickAndSendFile(); } },
    { cmd: "gif", desc: $t("Emoji, stickers & GIFs"), run: () => { text = ""; if ($activeChat) openMediaPicker($activeChat.id); } },
    { cmd: "sticker", desc: $t("Emoji, stickers & GIFs"), run: () => { text = ""; if ($activeChat) openMediaPicker($activeChat.id); } },
    { cmd: "video", desc: $t("Record a round video message"), run: () => { text = ""; if ($activeChat) openCircleRecorder($activeChat.id); } },
    { cmd: "call", desc: $t("Voice call"), run: () => { text = ""; if (isGroup && activeGroup) void joinGroupCall(activeGroup.id); else startVoiceCall(); } },
    { cmd: "search", desc: $t("Search in this chat"), run: () => { text = ""; openSearch(); } },
    ...(isGroup && activeGroup ? [
      { cmd: "rules", desc: $t("Post this chat's rules"), run: () => activeGroup?.rules ? sendNow(`📜 ${tr("Rules")}\n${activeGroup.rules}`) : (text = "", showToast(tr("No rules set — admins add them in Edit"))) },
      { cmd: "top", desc: $t("Top chatters this week"), run: () => sendNow(topChatters()) },
      { cmd: "pick", desc: $t("Pick a random member"), run: () => { const u = pickOne(activeGroup!.members.map((m) => m.username)); if (u) sendNow(`🎯 ${tr("The chosen one")}: @${u}`); } },
      { cmd: "ship", desc: $t("Ship two random members"), run: () => {
        const ms = activeGroup!.members.map((m) => m.username);
        if (ms.length < 2) { text = ""; showToast(tr("Need at least two members")); return; }
        const a = pickOne(ms)!; const b = pickOne(ms.filter((x) => x !== a))!;
        sendNow(`💘 @${a} + @${b} = ${Math.floor(Math.random() * 101)}%`);
      } },
    ] : []),
    { cmd: "8ball", desc: $t("Ask the magic 8-ball"), run: () => sendNow(`🎱 ${tr(pickOne(EIGHT_BALL)!)}`) },
    { cmd: "dice", desc: $t("Roll a die"), run: () => sendNow(`🎲 ${1 + Math.floor(Math.random() * 6)}`) },
    { cmd: "coin", desc: $t("Flip a coin"), run: () => sendNow(`🪙 ${Math.random() < 0.5 ? $t("Heads") : $t("Tails")}`) },
    { cmd: "shrug", desc: "¯\\_(ツ)_/¯", run: () => replaceText("¯\\_(ツ)_/¯ ") },
    { cmd: "tableflip", desc: "(╯°□°)╯︵ ┻━┻", run: () => replaceText("(╯°□°)╯︵ ┻━┻ ") },
    { cmd: "unflip", desc: "┬─┬ノ( º _ ºノ)", run: () => replaceText("┬─┬ノ( º _ ºノ) ") },
    { cmd: "lenny", desc: "( ͡° ͜ʖ ͡°)", run: () => replaceText("( ͡° ͜ʖ ͡°) ") },
    { cmd: "spoiler", desc: $t("Hidden text: ||like this||"), run: () => replaceText("||") },
    // Keyboard shortcuts are a computer thing: no /help on phones.
    ...(IS_DESKTOP ? [{ cmd: "help", desc: $t("Keyboard shortcuts and formatting"), run: () => { text = ""; shortcutsOpen.set(true); } }] : []),
  ].concat($pluginCommands.map((c) => ({ cmd: c.cmd, desc: "🧩 " + (c.desc || c.plugin), run: () => replaceText(`/${c.cmd} `) })))
    // A plugin can't take a built-in command's name, nor two plugins one name.
    .filter((c, i, all) => all.findIndex((x) => x.cmd === c.cmd) === i));
  let slashIdx = $state(0);
  let slashHidden = $state("");
  // A bot's own commands (setMyCommands), like Telegram: listed first, a
  // tap sends the command straight away.
  let botCmds = $state<{ command: string; description: string }[]>([]);
  // Keyed by the chat and "is a bot" only: any chat-list or card refresh
  // re-ran it — the list emptied and was asked again on every message.
  const cmdBot = $derived.by(() => { const id = $activeChat?.id; return id && !id.startsWith("grp_") && $peerCards[id]?.is_bot ? id : ""; });
  $effect(() => {
    const id = cmdBot;
    botCmds = [];
    if (!id) return;
    void api.botCommands(id).then((l) => { if (cmdBot === id && Array.isArray(l)) botCmds = l; }).catch(() => {});
  });
  // A /command tapped in a message (Markup.svelte) is sent to this chat.
  $effect(() => {
    // Only to a bot: in a chat with a person or a group, a tap on "/start"
    // in their message sent it from me.
    const h = (e: Event) => { const v = (e as CustomEvent<string>).detail; if (v && isBotChat) sendNow("/" + v); };
    window.addEventListener("aqua:botcmd", h);
    return () => window.removeEventListener("aqua:botcmd", h);
  });
  let slashMatches = $derived.by(() => {
    const m = /^\/([\p{L}\w]*)$/u.exec(text);
    if (!m || $activeChat?.live !== true || slashHidden === text) return [];
    const q = m[1].toLowerCase();
    const fromBot: SlashCmd[] = botCmds.map((c) => ({ cmd: c.command, desc: c.description, run: () => sendNow("/" + c.command) }));
    const all = [...fromBot, ...slashCmds.filter((c) => !fromBot.some((b) => b.cmd === c.cmd))];
    return all.filter((c) => c.cmd.startsWith(q));
  });
  $effect(() => { void slashMatches.length; slashIdx = 0; });

  // "@" suggestions (Telegram): the group's members; in a chat of two only
  // the other person (owner: not everyone you know — they aren't in this chat);
  // picking one finishes the @name.
  let atIdx = $state(0);
  let atHidden = $state("");
  let atMatches = $derived.by((): { user: string; name: string }[] => {
    const m = /(?:^|\s)@([A-Za-z0-9_.]{0,32})$/.exec(text);
    if (!m || atHidden === text || $activeChat?.live !== true) return [];
    const q = m[1].toLowerCase();
    const pool: { user: string; name: string }[] = activeGroup
      ? activeGroup.members.map((x) => ({ user: x.username, name: $chats.find((c) => c.id === x.username)?.name ?? x.username }))
      : $activeChat && !$activeChat.id.startsWith("__") ? [{ user: $activeChat.id, name: $activeChat.name }] : [];
    const me = myUsername;
    return pool.filter((p) => p.user !== me && (p.user.toLowerCase().startsWith(q) || p.name.toLowerCase().includes(q))).slice(0, 8);
  });
  $effect(() => { void atMatches.length; atIdx = 0; });
  function pickAt(u: string) {
    text = text.replace(/@([A-Za-z0-9_.]{0,32})$/, `@${u} `);
    atHidden = "";
    queueMicrotask(() => composerEl?.focus());
  }
  function atKey(e: KeyboardEvent): boolean {
    if (!atMatches.length) return false;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = atMatches.length;
      atIdx = (atIdx + (e.key === "ArrowDown" ? 1 : n - 1)) % n;
      return true;
    }
    if (e.key === "Enter" || e.key === "Tab") { e.preventDefault(); pickAt(atMatches[Math.min(atIdx, atMatches.length - 1)].user); return true; }
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); atHidden = text; return true; }
    return false;
  }
  function runSlash(c: SlashCmd) { slashHidden = ""; c.run(); }
  /** Returns true when the key was used by the command popup. */
  function slashKey(e: KeyboardEvent): boolean {
    if (!slashMatches.length) return false;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = slashMatches.length;
      slashIdx = (slashIdx + (e.key === "ArrowDown" ? 1 : n - 1)) % n;
      return true;
    }
    if (e.key === "Enter" || e.key === "Tab") {
      e.preventDefault();
      runSlash(slashMatches[Math.min(slashIdx, slashMatches.length - 1)]);
      return true;
    }
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); slashHidden = text; return true; }
    return false;
  }

  function onKey(e: KeyboardEvent) {
    if (atKey(e)) return;
    if (slashKey(e)) return;
    const ctrl = e.ctrlKey || e.metaKey;
    if (e.key === "ArrowUp" && !ctrl && !e.shiftKey && !e.altKey && text.length === 0 && !editTarget) {
      // Telegram: ↑ in an empty box edits your last message.
      const mine = [...rows].reverse().find((r) => r.outgoing && (r.kind.type === "text" || r.kind.type === "reply"));
      if (mine) { e.preventDefault(); startEdit(mine); }
      return;
    }
    if (ctrl && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      e.preventDefault();
      kbReply(e.key === "ArrowUp" ? -1 : 1);
      return;
    }
    if (e.key === "Escape") {
      if (editTarget) { e.preventDefault(); e.stopPropagation(); cancelEdit(); return; }
      if (replyTarget) { e.preventDefault(); e.stopPropagation(); cancelReply(); kbReplyIdx = -1; return; }
      composerEl?.blur();
      return;
    }
    if (e.key !== "Enter") return;
    if (!IS_MOBILE && $settings.enterToSend) {
      // Enter sends; Shift+Enter is a newline.
      if (!e.shiftKey) { e.preventDefault(); submit(); }
    } else {
      // Enter is a newline; Ctrl/⌘+Enter sends.
      if (e.metaKey || e.ctrlKey) { e.preventDefault(); submit(); }
    }
  }

  async function openPeerFingerprint() {
    const c = $activeChat;
    if (!c) return;
    try {
      const view = await api.verifyFingerprint(c.id);
      peerKey = { id: c.id, key: view.peer_key, hex: view.hex };
      openFingerprint(view, c.id);
    } catch (e) {
      showToast(tr(String(e)));
    }
  }

  // Key check: every encrypted one-to-one chat gets the shield; it fills in
  // once the words were compared, and turns amber if the key changed since.
  let peerKey = $state<{ id: string; key: string | null; hex?: string } | null>(null);
  const e2eePeer = $derived(!!$activeChat && $activeChat.live && $activeChat.has_lock && !$activeChat.id.startsWith("grp_") && $activeChat.id !== "__saved__");
  $effect(() => {
    const id = e2eePeer ? $activeChat?.id : null;
    if (!id) { peerKey = null; return; }
    api.verifyFingerprint(id).then((v) => { if ($activeChat?.id === id) peerKey = { id, key: v.peer_key, hex: v.hex }; })
      .catch(() => { if ($activeChat?.id === id) peerKey = { id, key: null }; });
  });
  const keyCheck = $derived(peerKey && peerKey.id === $activeChat?.id ? keyState(peerKey.id, peerKey.key, $verifiedKeys) : "unverified");
  // The CeZeOs sun in the header (instead of the shield): half until the code
  // is compared, whole once BOTH marked it (each side tells the other, [keyok:v1]).
  const sun = $derived(peerKey && peerKey.id === $activeChat?.id ? sunState(peerKey.id, peerKey.key, peerKey.hex, $verifiedKeys, $verifiedBy) : "none");
  // Marked before the other side could hear it (older builds): tell them once a run.
  const toldKeyOk = new Set<string>();
  $effect(() => {
    const pk = peerKey;
    // Once a run per opened chat: whether they got our mark we can't tell
    // (our sun being whole only says we got theirs).
    if (!pk?.hex || keyCheck !== "verified" || toldKeyOk.has(pk.id + pk.hex)) return;
    toldKeyOk.add(pk.id + pk.hex);
    sendKeyOk(pk.id, pk.hex, true);
  });

  // ---- Message grouping ----

  interface Row extends ChatMessage {
    first: boolean;
    last: boolean;
    outgoing: boolean;
    /** Photos sent together (same sender, same minute, no captions): shown
     *  as one album grid; the row itself is the last of them. */
    album?: Row[];
  }
  let myUsername = $derived($info?.username ?? "");
  let isGroup = $derived($activeChat?.id?.startsWith("grp_") ?? false);
  // "Jump to latest" right above the message field (wherever it floats),
  // not a fixed 160 px up the chat.
  let composerBox = $state<HTMLElement | null>(null);
  let jumpBottom = $state(84);
  $effect(() => {
    if (!scrolledUp || !composerBox) return;
    const el = composerBox;
    const host = el.closest(".active-chat") as HTMLElement | null;
    const upd = () => { if (host) jumpBottom = Math.max(12, Math.round(host.getBoundingClientRect().bottom - el.getBoundingClientRect().top + 10)); };
    upd();
    const ro = new ResizeObserver(upd);
    ro.observe(el);
    if (host) ro.observe(host);
    return () => ro.disconnect();
  });
  let activeGroup = $derived($activeChat ? $groupMap[$activeChat.id] : undefined);
  // ---- "Send message as…" (Telegram): myself, this group, a channel I run ----
  /** Whom I can write as here: groups / channels / servers I'm an admin of. */
  const asChoices = $derived(activeGroup ? Object.values($groupMap).filter((g) => isAdmin(g, myUsername)).sort((a, b) => (a.id === activeGroup?.id ? -1 : b.id === activeGroup?.id ? 1 : 0)) : []);
  const asPicked = $derived(asChoices.find((group) => group.id === $sendAsPick[$activeChat?.id ?? ""]));
  let asDialog = $state<HTMLDialogElement>();
  let identityOpen = $state(false);
  let asChat = $state("");
  let asDraft = $state("");
  function openIdentity(chat: string) {
    if (!asDialog || asDialog.open) return;
    asChat = chat;
    asDraft = asPicked?.id ?? "";
    asDialog.showModal();
    identityOpen = true;
  }
  function confirmIdentity() {
    if ($activeChat?.id === asChat && (!asDraft || asChoices.some((choice) => choice.id === asDraft))) {
      setSendAs(asChat, asDraft);
    }
    asDialog?.close();
  }
  $effect(() => {
    if ($activeChat?.id !== asChat) asDialog?.close();
  });
  $effect(() => {
    if (identityOpen) return onBack(() => asDialog?.close());
  });
  /** Seen by everyone here, or checkable: this group itself, a group they
   *  share with me, or a public channel (its @name's owner). */
  const asNote = (g: { id: string; settings: { public_link?: string } }) =>
    g.id === activeGroup?.id || g.settings.public_link ? "" : tr("only its members see it as this");

  // ---- Channel views (subscribers report to admins; see channelStats.ts) ----
  let isChannel = $derived(activeGroup?.kind === "channel");
  let amChanAdmin = $derived(!!activeGroup && isChannel && isAdmin(activeGroup, myUsername));
  $effect(() => {
    const el = messagesEl, gid = $activeChat?.id;
    void shownRows.length;
    if (!el || !gid || !isChannel || lockedNow) return;
    const asAdmin = amChanAdmin;
    const io = new IntersectionObserver((entries) => {
      for (const e of entries) {
        const k = (e.target as HTMLElement).dataset.vkey;
        if (e.isIntersecting && k) { noteView(gid, k, asAdmin); io.unobserve(e.target); }
      }
    }, { root: el, threshold: 0.6 });
    void tick().then(() => el.querySelectorAll("[data-vkey]").forEach((n) => io.observe(n)));
    return () => io.disconnect();
  });

  // A ping is consumed only when its own message bubble is visible in the
  // current room and no modal or lock covers it. Scroll/history can keep
  // other pings unread, even after the chat's ordinary unread count is zero.
  $effect(() => {
    const el=messagesEl, peer=$activeChat?.id, account=$info?.username, dataDir=$info?.data_dir;
    const pending=shownRows.filter(r=>r.meta?.unread_ping===""&&!r.outgoing&&!r.meta?.deleted).map(r=>r.id);
    if(!el||!peer||!account||!dataDir||lockedNow||$locked||$mentionActiveTab!=="chats"||!pending.length)return;
    const sent=new Set<string>();
    let disposed=false;
    async function check() {
      if(!el||!peer||!account||!dataDir||disposed||document.visibilityState!=="visible"||$activeId!==peer||$info?.username!==account||$info?.data_dir!==dataDir||lockedNow||$locked||$mentionActiveTab!=="chats"||thread)return;
      if(phoneUI&&!document.body.classList.contains("chat-open"))return;
      const ids=pending.filter(id=>{
        if(sent.has(id))return false;
        const row=el.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"] .bubble`);
        if(!row)return false;
        const r=row.getBoundingClientRect(),root=el.getBoundingClientRect();
        const top=Math.max(root.top,r.top,0),bottom=Math.min(root.bottom,r.bottom,innerHeight);
        if(bottom-top<Math.min(30,r.height*.5))return false;
        const x=Math.max(0,Math.min(innerWidth-1,(r.left+r.right)/2)),y=(top+bottom)/2;
        return row.contains(document.elementFromPoint(x,y));
      }).slice(0,128);
      if(!ids.length)return;
      ids.forEach(id=>sent.add(id));
      try{await api.markVisibleMentions(peer,ids,account,dataDir);}catch{ids.forEach(id=>sent.delete(id));}
    }
    const timer=setInterval(()=>void check(),350);
    return()=>{disposed=true;clearInterval(timer);};
  });

  let statPosts = $derived.by<StatPost[]>(() => {
    if (!amChanAdmin || $statsFor !== $activeChat?.id) return [];
    return rows.filter((r) => r.kind.type !== "system" && r.kind.type !== "date_separator").map((r) => {
      const key = reactionKey(r);
      const rc = $reactions[key];
      return { key, id: r.id, text: snippetOf(r).replace(/\s+/g, " ").slice(0, 120), time: r.time, reactions: rc ? rc.mine.length + Object.values(rc.peer).reduce((a, b) => a + b, 0) : 0, comments: commentCount.get(key) ?? 0 };
    });
  });

  // ---- Threads: comments under posts, replies gathered under a message ----
  interface Cmt { id: string; from: string; time: string; to: string; t: string; re: { a: string; t: string } | null; outgoing: boolean; as: AsClaim | null }
  let comments = $derived.by<Cmt[]>(() => {
    const out: Cmt[] = [];
    for (const m of roomMessages) {
      if (!isComment(m) || m.kind.type !== "text") continue;
      try {
        const v = JSON.parse(m.kind.content.text.slice(8));
        if (typeof v?.to !== "string" || typeof v?.t !== "string") continue;
        const re = v.re && typeof v.re.a === "string" && typeof v.re.t === "string" ? { a: v.re.a.slice(0, 60), t: v.re.t.slice(0, 160) } : null;
        const mine = m.from === "me" || m.from === myUsername;
        out.push({ id: m.id, from: mine ? myUsername : m.from, time: m.time, to: v.to, t: v.t.slice(0, 4000), re, outgoing: mine, as: shownAs(m.meta, m.from, $asVerified) });
      } catch { /* not a comment */ }
    }
    return out;
  });
  let commentCount = $derived.by(() => { const c = new Map<string, number>(); for (const x of comments) c.set(x.to, (c.get(x.to) ?? 0) + 1); return c; });
  /** The last three people who commented on a post (Telegram's avatars on the bar). */
  let commentAuthors = $derived.by(() => {
    const c = new Map<string, string[]>();
    for (let i = comments.length - 1; i >= 0; i--) {
      const x = comments[i], l = c.get(x.to) ?? [];
      if (l.length < 3 && !l.includes(x.from)) { l.push(x.from); c.set(x.to, l); }
    }
    return c;
  });
  /** Reply id → the id of the message it answers: the nearest one above with
   *  the quoted text — its author's when the name maps back. By the text alone
   *  every sticker ("Sticker") or every "ок" counted the reply as its own.
   *  One pass: a look back from each reply was felt in long chats. */
  let replyTargets = $derived.by(() => {
    const m = new Map<string, string>();
    if (!rows.some((r) => r.kind.type === "reply")) return m;
    /** The latest message so far with a text, and with that text by an author. */
    const byText = new Map<string, string>();
    const byAuthor = new Map<string, string>();
    for (const r of rows) {
      if (r.kind.type === "reply") {
        const q = r.kind.content.quoted_text;
        const to = byAuthor.get(JSON.stringify([q, quoteUser(r.kind.content.quoted_author)])) ?? byText.get(q);
        if (to !== undefined) m.set(r.id, to);
      }
      const q = quoteOf(r);
      byText.set(q, r.id);
      byAuthor.set(JSON.stringify([q, whoOf(r)]), r.id);
    }
    return m;
  });
  /** Message id → how many replies it has. */
  let replyCount = $derived.by(() => {
    const c = new Map<string, number>();
    for (const to of replyTargets.values()) c.set(to, (c.get(to) ?? 0) + 1);
    return c;
  });
  const quoteOf = (m: ChatMessage) => snippetOf(m).slice(0, 180);
  /** Telegram's seven name colours, picked by the name. */
  const PEER_COLORS = ["#FF6B6B", "#FFA94D", "#B197FC", "#51CF66", "#3BC9DB", "#4DABF7", "#F783AC"];
  /** Everyone's own pick (profile → Name and reply colour): 1–3 colours. */
  function peerColors(name: string): string[] {
    const own = name === myUsername ? parseNameColor($myProfile.name_color) : nameColorsOf($peerCards, name);
    if (own.length) return own;
    let h = 0;
    for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) | 0;
    return [PEER_COLORS[Math.abs(h) % PEER_COLORS.length]];
  }
  function peerColor(name: string): string { return peerColors(name)[0]; }
  /** Who a quote's author is: replies carry a name as shown (in a 1:1 chat,
   *  the chat's name), so map it back to the account for its colour. */
  function quoteUser(qa: string): string {
    if (qa === myUsername || qa === "You") return myUsername;
    if (!isGroup && $activeChat && (qa === $activeChat.name || qa === $activeChat.id)) return $activeChat.id;
    return qa;
  }
  /** A reply to a story ("🎬 Story: caption" — StoryViewer.sendReply):
   *  open that story (its owner's, or mine from the archive). The reply
   *  carries no id, so it's found by its caption, else the newest. */
  function openQuotedStory(qa: string, quoted: string): boolean {
    const m = quoted.match(/^(🎬|📷) ([^:]+)(?:: ([\s\S]*))?$/);
    if (!m || ![tr("Story"), "Story", "История"].includes(m[2].trim())) return false;
    const cap = (m[3] ?? "").trim();
    const owner = quoteUser(qa);
    const mine = owner === myUsername;
    const list = mine ? allMyStories($myStories, $storyArchive) : saneStories($peerPresence[owner]?.st);
    if (!list.length) { showToast(tr("That story is gone — stories last a day")); return true; }
    let i = cap ? list.findIndex((s) => (s.caption ?? "").slice(0, 120).trim() === cap) : -1;
    if (i < 0 && cap) { showToast(tr("That story is gone — stories last a day")); return true; }
    if (i < 0) i = mine ? 0 : list.length - 1;
    openStories([mine ? "" : owner], mine ? "" : owner, mine ? "archive" : "live", i);
    return true;
  }
  /** Tap on a quote: to the message it quotes (the nearest one above). */
  function jumpToQuoted(fromId: string, quoted: string, qa = "") {
    if (openQuotedStory(qa, quoted)) return;
    const to = replyTargets.get(fromId);
    if (to) { window.dispatchEvent(new CustomEvent("aqua:jump", { detail: to })); return; }
    const at = rows.findIndex((r) => r.id === fromId);
    for (let i = (at < 0 ? rows.length : at) - 1; i >= 0; i--) {
      // A quote of part of a message (Telegram's "Quote") is inside it.
      const q = quoteOf(rows[i]);
      if (q === quoted || (quoted.length >= 3 && snippetOf(rows[i]).includes(quoted))) { window.dispatchEvent(new CustomEvent("aqua:jump", { detail: rows[i].id })); return; }
    }
    showToast(tr("The original message isn't here any more"));
  }
  let thread = $state<{
    kind: "comments" | "replies"; root: Row;
    linked?: { source: string; group: string; key: string; legacy: Cmt[]; author: string; scroll: number; account: string | null | undefined; dataDir: string | null | undefined };
  } | null>(null);
  // Only a different chat closes the thread: $activeChat is a new object on
  // every chat-list refresh (each sent comment), and the panel shut itself.
  const threadChatId = $derived($activeChat?.id);
  $effect(() => { void threadChatId; thread = null; });
  let threadItems = $derived.by<ThreadItem[]>(() => {
    const th = thread;
    if (!th) return [];
    if (th.kind === "comments") {
      const key = th.linked?.key ?? reactionKey(th.root);
      const items = comments.filter(c => c.to === key);
      if (th.linked) items.unshift(...th.linked.legacy.map(c => ({ ...c, id: "source:" + c.id })));
      return items.map((c) => ({ id: c.id, author: c.from, time: c.time, text: c.t, outgoing: c.outgoing, re: c.re, depth: c.re ? 1 : 0, as: c.as ? { gid: c.as.gid, title: c.as.title } : null }));
    }
    // Replies, and replies to those (Telegram's "replies" view).
    const out: ThreadItem[] = [];
    let level = [th.root.id];
    const seen = new Set<string>();
    for (let depth = 0; depth < 4 && level.length; depth++) {
      const next: string[] = [];
      for (const r of rows) {
        if (r.kind.type !== "reply" || seen.has(r.id) || !level.includes(replyTargets.get(r.id) ?? "")) continue;
        seen.add(r.id);
        out.push({ id: r.id, author: r.outgoing ? myUsername : (isGroup ? r.from : ($activeChat?.name ?? r.from)), time: r.time, text: r.kind.content.text, outgoing: r.outgoing, re: depth ? { a: r.kind.content.quoted_author, t: r.kind.content.quoted_text } : null, depth });
        next.push(r.id);
      }
      level = next;
    }
    return out;
  });
  // ---- Phones: the chat (and its wallpaper) runs on under the header and
  // the message field, whose pieces float over it (Telegram); "glass" only
  // makes them see-through. What sits above and under the messages (header,
  // reply bar, field…) is measured, and the message list reaches that far
  // with as much padding, so nothing hides behind. ----
  $effect(() => {
    const root = chatRoot;
    if (!root || !phoneUI) { root?.style.removeProperty("--below-h"); root?.style.removeProperty("--above-h"); return; }
    let raf = 0;
    const measure = () => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => {
        const stage = root.querySelector(":scope > .msg-stage");
        if (!stage) return;
        const sum = (dir: "previousElementSibling" | "nextElementSibling") => {
          let h = 0;
          for (let el = stage[dir] as HTMLElement | null; el; el = el[dir] as HTMLElement | null) {
            const cs = getComputedStyle(el);
            if (cs.position === "absolute" || cs.position === "fixed" || cs.display === "none") continue;
            h += el.offsetHeight + parseFloat(cs.marginTop) + parseFloat(cs.marginBottom);
            el.setAttribute("data-gf", "");
          }
          return Math.round(h);
        };
        root.style.setProperty("--above-h", `${sum("previousElementSibling")}px`);
        root.style.setProperty("--below-h", `${sum("nextElementSibling")}px`);
      });
    };
    const ro = new ResizeObserver(measure);
    const watch = () => { ro.disconnect(); ro.observe(root); for (const el of Array.from(root.children)) ro.observe(el); measure(); };
    const mo = new MutationObserver(watch);
    mo.observe(root, { childList: true });
    watch();
    return () => { ro.disconnect(); mo.disconnect(); cancelAnimationFrame(raf); root.style.removeProperty("--below-h"); root.style.removeProperty("--above-h"); };
  });

  let commentsAllowed = $derived(!!activeGroup && activeGroup.settings.comments !== false);
  // Hold "Comments": a peek at just that post's comments (not the whole
  // chat), like the long press on a chat in the list.
  let cmtPeek = $state<Row | null>(null);
  let cmtHeld = false;
  let cmtT: ReturnType<typeof setTimeout> | null = null;
  function cmtDown(e: PointerEvent, m: Row) {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    e.stopPropagation();
    cmtT = setTimeout(() => { cmtHeld = true; cmtPeek = m; navigator.vibrate?.(12); }, 380);
  }
  function cmtUp() { if (cmtT) { clearTimeout(cmtT); cmtT = null; } }
  const cmtPeekItems = $derived.by(() => {
    if (!cmtPeek) return [];
    const key = reactionKey(cmtPeek);
    return comments.filter((c) => c.to === key).slice(-30);
  });
  $effect(() => { if (cmtPeek) return onBack(() => (cmtPeek = null)); });
  async function openThread(row: Row, kind?: "comments" | "replies") {
    closeMenu();
    const k = kind ?? "comments";
    if (k !== "comments" || !commentsAllowed) return;
    if (k === "comments" && activeGroup?.kind === "channel") {
      const source = activeGroup.id;
      const previous = activeGroup.settings.discussion_history?.find(entry => (row.at ?? 0) <= entry.through);
      const group = previous?.group || activeGroup.settings.discussion_group;
      if (group) {
        const discussion = $groupMap[group];
        if (!discussion || !discussion.members.some(m => m.username === myUsername) || discussion.banned?.includes(myUsername)) {
          if (discussion?.banned?.includes(myUsername)) {
            showToast($t("Join the discussion group to see these comments"));
          } else if (await askConfirm({ title: $t("Join the discussion group to see these comments"), text: $t("The group administrator will receive your request."), ok: $t("Send request") })) {
            try {
              await api.groupRequestJoin(group, discussion?.owner ?? activeGroup.owner, discussion?.title ?? activeGroup.title, "");
              showToast($t("Request sent"));
            } catch (e) { showToast(String(e)); }
          }
          return;
        }
        const old = reactionKey(row);
        const key = row.meta?.post_id ?? old;
        const legacy = comments.filter(comment => comment.to === old || comment.to === key);
        const author = authorOf(row);

        const scroll = messagesEl?.scrollTop ?? 0;
        const account = $info?.username, dataDir = $info?.data_dir;
        await selectChat(group);
        await tick();
        if ($activeId !== group || $info?.username !== account || $info?.data_dir !== dataDir) return;
        thread = { kind: "comments", root: row, linked: { source, group, key, legacy, author, scroll, account, dataDir } };
        return;
      }
    }
    thread = { kind: k, root: row };
  }

  async function closeComments() {
    const current = thread;
    thread = null;
    if (!current?.linked || $activeId !== current.linked.group || $info?.username !== current.linked.account || $info?.data_dir !== current.linked.dataDir) return;
    const link = current.linked;
    await selectChat(link.source);
    await tick();
    if ($activeId === link.source && $info?.username === link.account && $info?.data_dir === link.dataDir && messagesEl) messagesEl.scrollTop = link.scroll;
  }

  async function backToPost() {
    const current = thread;
    if (!current?.linked) return;
    await selectChat(current.linked.source);
    await tick();
    window.dispatchEvent(new CustomEvent("aqua:jump", { detail: current.root.id }));
  }

  $effect(() => {
    const th=thread, peer=$activeId, account=$info?.username, dataDir=$info?.data_dir;
    if(!th||!peer||!account||!dataDir||lockedNow||$locked)return;
    const sent=new Set<string>();let disposed=false;
    async function check(){
      if(!th||!peer||!account||!dataDir||disposed||thread!==th||$activeId!==peer||$info?.username!==account||$info?.data_dir!==dataDir||lockedNow||$locked||document.visibilityState!=="visible")return;
      const byPeer=new Map<string,string[]>();
      for(const el of document.querySelectorAll<HTMLElement>(".th-list [data-thread-message]")){
        const id=el.dataset.threadMessage;if(!id||sent.has(id))continue;
        const r=el.getBoundingClientRect(),root=el.closest(".th-list")!.getBoundingClientRect(),top=Math.max(root.top,r.top,0),bottom=Math.min(root.bottom,r.bottom,innerHeight);
        if(bottom-top<Math.min(30,r.height*.5))continue;
        if(!el.contains(document.elementFromPoint((r.left+r.right)/2,(top+bottom)/2)))continue;
        const source=id.startsWith("source:")?th.linked?.source:peer;if(!source)continue;
        const list=byPeer.get(source)??[];if(list.length>=128)continue;
        list.push(id.startsWith("source:")?id.slice(7):id);byPeer.set(source,list);sent.add(id);
      }
      for(const [target,ids] of byPeer)try{await api.markVisibleMentions(target,ids,account,dataDir);}catch{for(const id of ids){sent.delete(id);sent.delete("source:"+id);}}
    }
    const timer=setInterval(()=>void check(),350);
    return()=>{disposed=true;clearInterval(timer);};
  });

  async function sendThread(text: string, re: { a: string; t: string } | null) {
    const th = thread, chat = $activeChat;
    if (!th || !chat) return false;
    const body = th.kind === "comments"
      ? "[cmt:v1]" + JSON.stringify({ to: th.linked?.key ?? reactionKey(th.root), t: text, ...(re ? { re } : {}) })
      : "[reply:v1]" + JSON.stringify({ quoted_author: re?.a ?? authorOf(th.root), quoted_text: re ? re.t.slice(0, 180) : quoteOf(th.root), text });
    try {
      if (chat.id.startsWith("grp_")) await api.groupSend(chat.id, body, false, sendAsFor(chat.id));
      else await api.sendMessage(chat.id, body);
      if ($activeChat?.id === chat.id) await loadActiveMessages();
      return true;
    } catch (e) { showToast(String(e)); return false; }
  }

  // ---- Chat password (only for me) ----
  let lockedNow = $derived(!!$activeChat && !!$chatLocks[$activeChat.id] && !$unlocked[$activeChat.id]);
  let lockPass = $state("");
  let lockErr = $state(false);
  let lockBusy = $state(false);
  let prevChat = "";
  $effect(() => {
    const id = $activeChat?.id ?? "";
    untrack(() => {
      if (prevChat && prevChat !== id) noteLeft(prevChat);
      prevChat = id;
      lockPass = ""; lockErr = false;
      if (id && $unlocked[id]) unlocked.update((u) => ({ ...u, [id]: Date.now() }));
    });
  });
  // The fingerprint opens a locked chat too (phones that have it).
  let bioForChat = $state(false);
  $effect(() => { if (lockedNow) void biometricAvailable().then((v) => (bioForChat = v)); });
  let bioAsked = "";
  $effect(() => {
    // Ask once when the chat is opened, like the app's own lock screen.
    const id = $activeChat?.id ?? "";
    if (lockedNow && bioForChat && id && bioAsked !== id) { bioAsked = id; void bioUnlock(); }
  });
  async function bioUnlock() {
    const id = $activeChat?.id;
    if (!id) return;
    if (await confirmBiometric(tr("Open the chat"))) unlockChatTrusted(id);
  }
  async function tryUnlock() {
    if (!$activeChat || lockBusy) return;
    lockBusy = true;
    const ok = await unlockChat($activeChat.id, lockPass);
    lockBusy = false;
    lockErr = !ok;
    if (ok) lockPass = "";
  }

  /** This chat is in its own window (calls stay in the main one). */
  const POPOUT = typeof document !== "undefined" && document.documentElement.classList.contains("popout");

  // ---- Bots: keyboards, mini apps, menu button ----
  let isBotChat = $derived(!!$activeChat && $activeChat.live && !$activeChat.has_lock && !$activeChat.id.startsWith("grp_"));
  let kbBusy = $state<string | null>(null);
  /** The reply keyboard the bot left open (newest bot message that set or removed one). */
  let replyKb = $derived.by<BotKb | null>(() => {
    if (!isBotChat) return null;
    const msgs = $activeMessages;
    let mineAfter = false;
    for (let i = msgs.length - 1; i >= 0; i--) {
      const m = msgs[i];
      if (m.from === "me") { mineAfter = true; continue; }
      if (m.kind.type !== "text" || !m.kind.content.text.startsWith("[kb:v1]")) continue;
      const { kb } = parseBotText(m.kind.content.text);
      if (!kb || kb.kind === "inline") continue;
      if (kb.kind === "remove") return null;
      if (kb.once && mineAfter) return null;
      return kb;
    }
    return null;
  });
  let replyKbHidden = $state(false);
  $effect(() => { void replyKb; replyKbHidden = false; });
  let botMenu = $state<{ text: string; url: string } | null>(null);
  $effect(() => {
    const id = $activeChat?.id;
    botMenu = null;
    if (!id || !isBotChat) return;
    api.webappMenu(id).then((m) => {
      const menu = m?.type === "web_app" && m.web_app?.url && /^(https:\/\/|aqua:relay\/)/.test(m.web_app.url) ? { text: m.text || tr("Open"), url: m.web_app.url } : null;
      rememberBotMenu(id, menu);
      if ($activeChat?.id === id && menu) botMenu = menu;
    }).catch(() => {});
  });
  async function pressKb(b: KbButton, kb: BotKb) {
    const chat = $activeChat;
    if (!chat) return;
    if (b.url) { void api.openExternal(b.url).catch(() => {}); return; }
    if (b.wa) { openMiniApp({ bot: chat.id, url: b.wa, buttonText: b.t, from: kb.kind === "reply" ? "reply" : "inline" }); return; }
    if (b.contact || b.location) { showToast(tr("Sharing a contact or location with bots isn't supported yet")); return; }
    if (b.q !== undefined) { composerEl?.insert(`@${chat.id} ${b.q}`); return; }
    if (b.cb !== undefined && kb.kind === "inline") {
      const key = `${kb.m}:${b.cb}`;
      kbBusy = key;
      try { await api.botSendRaw(chat.id, "[cb:v1]" + JSON.stringify({ m: kb.m, d: b.cb })); }
      catch (e) { showToast(String(e)); }
      finally { setTimeout(() => { if (kbBusy === key) kbBusy = null; }, 900); }
      return;
    }
    // Reply keyboard: the label is an ordinary message, like in Telegram.
    try {
      await api.sendMessage(chat.id, b.t);
      await loadActiveMessages();
      chats.set(await api.listChats());
    } catch (e) { showToast(String(e)); }
  }

  // ---- Auto-delete timer + read receipts of this chat (header ⏱ menu) ----
  let chatTtl = $state(0);
  let chatTtlKnownFor = $state("");
  let ttlMenu = $state(false);
  // ---- Header: one call button (audio / video), one tools menu ----
  let callMenu = $state(false);
  let toolsMenu = $state(false);
  const DESKTOP_APP = typeof navigator !== "undefined" && !/android|iphone|ipad/i.test(navigator.userAgent);
  const IC = {
    phone: icons.phone,
    video: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m22 8-6 4 6 4V8Z"/><rect x="2" y="6" width="14" height="12" rx="2"/></svg>',
    tools: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7.5" height="7.5" rx="2"/><rect x="13.5" y="3" width="7.5" height="7.5" rx="2"/><rect x="3" y="13.5" width="7.5" height="7.5" rx="2"/><circle cx="17.25" cy="17.25" r="3.75"/></svg>',
    cal: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="5" width="18" height="16" rx="3"/><line x1="3" y1="10" x2="21" y2="10"/><line x1="8" y1="3" x2="8" y2="7"/><line x1="16" y1="3" x2="16" y2="7"/></svg>',
    ttl: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="13" r="8"/><path d="M12 9v4l2.5 2"/><path d="M9.5 2.5h5"/><path d="M12 2.5V5"/></svg>',
    stats: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><line x1="6" y1="20" x2="6" y2="12"/><line x1="12" y1="20" x2="12" y2="4"/><line x1="18" y1="20" x2="18" y2="9"/></svg>',
    palette: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a9 9 0 1 0 0 18c1.1 0 1.8-.9 1.8-1.9 0-.5-.2-.9-.5-1.3-.3-.3-.5-.8-.5-1.3 0-1 .8-1.8 1.8-1.8H17a4 4 0 0 0 4-4C21 6.4 17 3 12 3Z"/><circle cx="7.5" cy="11" r="1.2"/><circle cx="10.5" cy="7" r="1.2"/><circle cx="15" cy="7.5" r="1.2"/></svg>',
    win: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="5" width="14" height="14" rx="2"/><path d="M14 3h7v7"/><path d="M21 3l-8 8"/></svg>',
  };
  type HdrItem = { id: string; label: string; sub?: string; icon: string; on?: boolean; run: () => void };
  let callChoices = $derived.by((): HdrItem[] => {
    const c = $activeChat;
    if (!c || POPOUT) return [];
    if (isGroup && activeGroup) {
      const gid = activeGroup.id;
      const chan = activeGroup.kind === "channel";
      const speaker = !chan || isAdmin(activeGroup, myUsername);
      const out: HdrItem[] = [];
      if (speaker || $activeGroupCalls[gid]) out.push({ id: "voice", label: chan ? (speaker ? tr("Start a live stream") : tr("Listen to the live stream")) : tr("Voice chat"), icon: IC.phone, on: $groupCall?.gid === gid, run: () => void joinGroupCall(gid) });
      if (speaker) out.push({ id: "video", label: tr("Video chat"), icon: IC.video, run: () => void joinGroupCall(gid, { video: true }) });
      return out;
    }
    if (c.id === "__saved__" || isBotChat) return [];
    return [
      { id: "audio", label: tr("Audio call"), icon: IC.phone, run: () => startVoiceCall(false) },
      { id: "video", label: tr("Video call"), icon: IC.video, run: () => startVoiceCall(true) },
    ];
  });
  // Channels: "feed" view (exteraGram's feed) — wide cards in one column,
  // no avatars; per channel, remembered on this device.
  let feedChans = $state<Record<string, boolean>>((() => { try { return JSON.parse(localStorage.getItem("aqua.feedView") ?? "{}"); } catch { return {}; } })());
  // The feed (wide cards) is a reader's view on a phone (owner): not on a PC,
  // not for the channel's admins.
  let feedAllowed = $derived(isChannel && IS_MOBILE && !amChanAdmin);
  let feedView = $derived(feedAllowed && !!feedChans[$activeChat?.id ?? ""]);
  function setFeedView(id: string, on: boolean) {
    feedChans = { ...feedChans, [id]: on };
    try { localStorage.setItem("aqua.feedView", JSON.stringify(feedChans)); } catch { /* private mode */ }
  }
  let toolItems = $derived.by((): HdrItem[] => {
    const c = $activeChat;
    if (!c) return [];
    const out: HdrItem[] = [];
    // Phones: search lives here, so the name gets the header's width.
    if (phoneUI) out.push({ id: "search", label: tr("Search in chat"), icon: icons.search, on: searchOpen, run: () => (searchOpen ? closeSearch() : openSearch()) });
    out.push({ id: "theme", label: tr("Chat theme"), sub: tr("Colours and background of this chat"), icon: IC.palette, on: !!$chatThemes[c.id], run: () => (themeFor = c.id) });
    if (c.id !== "__saved__" && !isBotChat) out.push({ id: "cal", label: tr("Calendar"), sub: tr("Events and reminders of this chat"), icon: IC.cal, on: $calendarFor === c.id, run: () => calendarFor.set($calendarFor === c.id ? null : c.id) });
    if (ttlEditable || chatTtl) out.push({ id: "ttl", label: tr("Auto-delete & read receipts"), sub: chatTtl ? tr("Auto-delete: {t}", { t: ttlLabel(chatTtl) }) : tr("Off"), icon: IC.ttl, on: chatTtl > 0, run: () => (ttlMenu = true) });
    if (!isGroup && !isBotChat && c.id !== "__saved__" && c.id !== "__replies__" && c.live) {
      const on = $noShare.has(c.id);
      out.push({ id: "noshare", label: tr(on ? "Allow sharing" : "Disable sharing"), sub: tr(on ? "Forwarding, copying and saving are off for both of you" : "No forwarding, copying or saving — for both of you"), icon: icons.lock, on,
        run: () => void setNoShare(c.id, !on).then(() => showToast(tr(on ? "Sharing is allowed again" : "Sharing is off in this chat — for both of you. A modified app or a camera can still copy."), 5000)) });
    }
    if (feedAllowed) out.push({ id: "feed", label: tr(feedView ? "Chat view" : "Feed view"), sub: tr(feedView ? "Posts as messages" : "Posts as wide cards, like a news feed"), icon: IC.tools, on: feedView, run: () => setFeedView(c.id, !feedView) });
    if (amChanAdmin) out.push({ id: "stats", label: tr("Channel statistics"), sub: tr("Views, reactions, comments"), icon: IC.stats, on: $statsFor === c.id, run: () => statsFor.set($statsFor === c.id ? null : c.id) });
    if (isBotChat && botMenu) {
      const bm = botMenu, added = $attachBots.some((b) => b.bot === c.id);
      out.push({ id: "attachbot", label: tr(added ? "Remove from attach menu" : "Add to attach menu"), sub: tr("Open {b} from the 📎 menu in any chat", { b: bm.text }), icon: icons.attach, on: added,
        run: () => { toggleAttachBot({ bot: c.id, title: c.name || bm.text, url: bm.url }); showToast(tr(added ? "Removed from the attach menu" : "Added to the attach menu")); } });
    }
    if (DESKTOP_APP && !POPOUT) out.push({ id: "win", label: tr("Open in a new window"), sub: "Ctrl + " + tr("click"), icon: IC.win, run: () => void openPopout(c.id, c.name).catch((e) => showToast(String(e))) });
    return out;
  });
  $effect(() => { void $activeChat?.id; callMenu = false; toolsMenu = false; });
  $effect(() => {
    const id = $activeChat?.id;
    void $chats;
    ttlMenu = false;
    if (untrack(() => chatTtlKnownFor) !== id) chatTtlKnownFor = "";
    if (!id) { chatTtl = 0; return; }
    const g = $groupMap[id];
    if (g) { chatTtl = g.settings.ttl ?? 0; chatTtlKnownFor = id; return; }
    api.getChatTtl(id).then((v) => { if ($activeChat?.id === id) { chatTtl = v; chatTtlKnownFor = id; } }).catch(() => { if ($activeChat?.id === id) chatTtl = 0; });
  });
  /** May I change this chat's timer? (1:1 with a live session; group admins) */
  let ttlEditable = $derived(
    !!$activeChat && $activeChat.id !== "__saved__" &&
    (activeGroup ? isAdmin(activeGroup, myUsername) : $activeChat.live && $activeChat.has_lock),
  );
  async function setTtl(secs: number) {
    const chat = $activeChat;
    ttlMenu = false;
    if (!chat || secs === chatTtl) return;
    try {
      if (activeGroup) {
        const g = JSON.parse(JSON.stringify(activeGroup));
        g.settings.ttl = secs;
        g.log = [...(g.log ?? []), { at: new Date().toLocaleString(), by: myUsername, text: secs ? `set auto-delete to ${ttlLabel(secs)}` : "turned off auto-delete" }].slice(-200);
        await api.updateGroup(g);
        await refreshGroups();
      } else {
        await api.setChatTtl(chat.id, secs);
        await loadActiveMessages();
      }
      chatTtl = secs;
    } catch (e) { showToast(String(e)); }
  }

  // ---- server rules / welcome note (once per change) ---------------------
  const rulesKey = (g: Group) => `aqua.rulesSeen.${g.id}`;
  const rulesHash = (g: Group) => { let h = 0; for (const c of `${g.rules ?? ""}|${g.welcome ?? ""}`) h = (h * 31 + c.charCodeAt(0)) | 0; return String(h); };
  let rulesTick = $state(0);
  let rulesNote = $derived.by(() => {
    void rulesTick;
    const g = activeGroup;
    if (!g || g.kind === "channel" || (!g.rules && !g.welcome)) return null;
    try { if (localStorage.getItem(rulesKey(g)) === rulesHash(g)) return null; } catch { /* storage off: show */ }
    return { rules: g.rules ?? "", welcome: g.owner === myUsername ? "" : g.welcome ?? "" };
  });
  function dismissRules() {
    if (activeGroup) try { localStorage.setItem(rulesKey(activeGroup), rulesHash(activeGroup)); } catch { /* ignore */ }
    rulesTick++;
  }
  // ---- server fun -------------------------------------------------------
  function pickOne<T>(a: T[]): T | undefined { return a[Math.floor(Math.random() * a.length)]; }
  function topChatters(): string {
    const week = Date.now() - 7 * 864e5;
    const n: Record<string, number> = {};
    for (const m of $activeMessages) { const at = Date.parse(m.time); if (at >= week && m.from) n[m.from] = (n[m.from] ?? 0) + 1; }
    const top = Object.entries(n).sort((a, b) => b[1] - a[1]).slice(0, 5);
    if (!top.length) return tr("🏆 Nobody has said anything this week");
    return `🏆 ${tr("Top chatters this week")}\n` + top.map(([u, c], i) => `${["🥇", "🥈", "🥉", "4.", "5."][i]} @${u} — ${c}`).join("\n");
  }
  const EIGHT_BALL = ["It is certain", "Without a doubt", "Yes — definitely", "Most likely", "Signs point to yes",
    "Reply hazy, try again", "Ask again later", "Cannot predict now", "Don't count on it", "My sources say no", "Very doubtful"];
  // Can the current user post here? (Same rules the backend enforces on
  // receive — groupRules.ts / state.rs may_post.)
  // ---- supergroup rooms (Discord-style channels) ---------------------------
  const ROOM_KEY = "aqua.rooms.active.v1", SEEN_KEY = "aqua.rooms.seen.v1";
  const readJson = <T,>(k: string, d: T): T => { try { return JSON.parse(localStorage.getItem(k) ?? "") as T; } catch { return d; } };
  let roomPick = $state<Record<string, string>>(readJson(ROOM_KEY, {}));
  let roomSeen = $state<Record<string, Record<string, number>>>(readJson(SEEN_KEY, {}));
  let rooms = $derived(roomsOf(activeGroup));
  let textRooms = $derived(rooms.filter((r) => r.kind === "text" && (!rolesOn(activeGroup) || hasPerm(activeGroup, myUsername, "view_room", r))));
  let activeRoom = $derived.by((): Room | null => {
    if (!activeGroup || !textRooms.length) return null;
    return textRooms.find((r) => r.id === roomPick[activeGroup.id]) ?? textRooms[0];
  });
  const roomOfMsg = (m: ChatMessage) => m.meta?.room && textRooms.some((r) => r.id === m.meta!.room) ? m.meta.room : textRooms[0]?.id;
  let roomCounts = $derived.by(() => {
    const c: Record<string, number> = {};
    if (textRooms.length) for (const m of $activeMessages) { const r = roomOfMsg(m); if (r) c[r] = (c[r] ?? 0) + 1; }
    return c;
  });
  let roomMessages = $derived(activeRoom ? $activeMessages.filter((m) => roomOfMsg(m) === activeRoom!.id) : $activeMessages);
  // Tell the backend where sends go, and mark the open room as read.
  $effect(() => {
    const g = activeGroup, r = activeRoom;
    if (!g) return;
    setOpenRoom(g.id, r);
    void api.setGroupRoom(g.id, r?.id ?? "").catch(() => {});
    if (r) {
      const n = roomCounts[r.id] ?? 0;
      if ((roomSeen[g.id]?.[r.id] ?? -1) !== n) {
        roomSeen = { ...roomSeen, [g.id]: { ...(roomSeen[g.id] ?? {}), [r.id]: n } };
        try { localStorage.setItem(SEEN_KEY, JSON.stringify(roomSeen)); } catch { /* ignore */ }
      }
    }
  });
  // ---- voice room full screen (Discord) ----
  let voiceView = $state<Record<string, string>>({});   // gid → voice room id
  let voiceChat = $state(false);
  let headerH = $state(64);
  let headerEl = $state<HTMLElement | null>(null);
  // Measured only for the voice view (a size binding here kept a
  // ResizeObserver busy on every repaint of the chat).
  $effect(() => { if (fullVoice && headerEl) headerH = headerEl.offsetTop + headerEl.offsetHeight; });
  let inMyCall = $derived(!!activeGroup && $groupCall?.gid === activeGroup.id);
  let fullVoice = $derived(!!activeGroup && !!voiceView[activeGroup.id] && inMyCall);
  let voiceRoomName = $derived(activeGroup ? rooms.find((r) => r.id === voiceView[activeGroup.id])?.name ?? "" : "");
  // The call ended → back to the chat.
  let hadCall = false;
  $effect(() => {
    const on = !!$groupCall;
    if (hadCall && !on) voiceView = {};
    hadCall = on;
  });
  function openVoiceFull() { if (activeGroup) voiceView = { ...voiceView, [activeGroup.id]: rooms.find((r) => r.kind === "voice")?.id ?? "voice" }; }

  function pickRoom(r: Room) {
    if (!activeGroup) return;
    if (r.kind === "voice") {
      if (rolesOn(activeGroup) && !hasPerm(activeGroup, myUsername, "connect", r)) { showToast(tr("You can't join this voice room")); return; }
      voiceView = { ...voiceView, [activeGroup.id]: r.id };
      voiceChat = false;
      if (!inMyCall) void joinGroupCall(activeGroup.id);
      return;
    }
    if (voiceView[activeGroup.id]) { const { [activeGroup.id]: _, ...rest } = voiceView; voiceView = rest; }
    roomPick = { ...roomPick, [activeGroup.id]: r.id };
    try { localStorage.setItem(ROOM_KEY, JSON.stringify(roomPick)); } catch { /* ignore */ }
  }
  // A room picked from the server icon's list in the chat list.
  $effect(() => {
    const req = $openRoomRequest, g = activeGroup;
    if (!req || !g || g.id !== req.gid) return;
    const r = rooms.find((x) => x.id === req.room);
    openRoomRequest.set(null);
    if (r) untrack(() => pickRoom(r));
  });
  const MUTE_KEY = "aqua.rooms.muted.v1";
  let roomMuted = $state<Record<string, boolean>>(readJson(MUTE_KEY, {}));
  const isRoomMuted = (r: Room) => !!activeGroup && !!roomMuted[`${activeGroup.id}/${r.id}`];
  const roomUnread = (r: Room) => activeGroup && !isRoomMuted(r) ? Math.max(0, (roomCounts[r.id] ?? 0) - (roomSeen[activeGroup.id]?.[r.id] ?? roomCounts[r.id] ?? 0)) : 0;
  let roomsOpen = $state(false);
  let roomOverlayNow = $state(matchMedia("(max-width: 760px)").matches);
  onMount(() => {
    const mq = matchMedia("(max-width: 760px)");
    const change = () => { roomOverlayNow = mq.matches; if (!mq.matches) roomsOpen = false; };
    mq.addEventListener("change", change);
    return () => mq.removeEventListener("change", change);
  });
  $effect(() => { if (roomsOpen) return onBack(() => (roomsOpen = false)); });
  $effect(() => { void $activeChat?.id; roomsOpen = false; });
  // ---- room context menu (right click) ----
  let roomMenu = $state<{ r: Room; x: number; y: number } | null>(null);
  const canEditRooms = $derived(!!activeGroup && (can(activeGroup, myUsername, "change_info") || hasPerm(activeGroup, myUsername, "manage_rooms")));
  function openRoomMenu(e: MouseEvent, r: Room) {
    e.preventDefault();
    const W = 220, H = 230;
    roomMenu = { r, x: Math.min(e.clientX, window.innerWidth - W - 8), y: Math.min(e.clientY, window.innerHeight - H - 8) };
  }
  function markRoomRead(r: Room) {
    if (!activeGroup) return;
    roomSeen = { ...roomSeen, [activeGroup.id]: { ...(roomSeen[activeGroup.id] ?? {}), [r.id]: roomCounts[r.id] ?? 0 } };
    try { localStorage.setItem(SEEN_KEY, JSON.stringify(roomSeen)); } catch { /* ignore */ }
  }
  function toggleRoomMute(r: Room) {
    if (!activeGroup) return;
    const k = `${activeGroup.id}/${r.id}`;
    const { [k]: was, ...rest } = roomMuted;
    roomMuted = was ? rest : { ...rest, [k]: true };
    try { localStorage.setItem(MUTE_KEY, JSON.stringify(roomMuted)); } catch { /* ignore */ }
    showToast(was ? tr("Room unmuted") : tr("Room muted"));
  }
  async function deleteRoomQuick(r: Room) {
    const g = activeGroup;
    if (!g) return;
    if ((g.rooms ?? []).filter((x) => x.kind === "text").length < 2 && r.kind === "text") { showToast(tr("Keep at least one text room")); return; }
    if (!(await askConfirm({ title: tr("Delete room?"), text: tr("“{room}” disappears for everyone. Its messages move to the first room.", { room: r.name }), ok: tr("Delete"), danger: true }))) return;
    const next = JSON.parse(JSON.stringify(g)) as typeof g;
    next.rooms = (next.rooms ?? []).filter((x) => x.id !== r.id);
    next.log = [...(next.log ?? []), { at: new Date().toLocaleString(), by: myUsername, text: `deleted room ${r.name}` }].slice(-200);
    try { await api.updateGroup(next); await refreshGroups(); } catch (e) { showToast(`Couldn't save: ${e}`, 5000); }
  }
  $effect(() => {
    if (!roomMenu) return;
    const close = (e: Event) => { if (!(e.target as HTMLElement)?.closest?.(".room-menu")) roomMenu = null; };
    const key = (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); roomMenu = null; } };
    document.addEventListener("pointerdown", close, true);
    document.addEventListener("keydown", key, true);
    window.addEventListener("blur", close);
    return () => { document.removeEventListener("pointerdown", close, true); document.removeEventListener("keydown", key, true); window.removeEventListener("blur", close); };
  });

  let postBlocked = $derived(
    activeRoom?.readonly && !isAdmin(activeGroup, myUsername)
      ? tr("Only admins write in #{room}", { room: activeRoom.name })
      : postBlock(activeGroup, myUsername, activeRoom));
  /** A person you blocked: no composer, an "Unblock" bar instead (Telegram). */
  let peerBlocked = $derived(!!$activeChat && !activeGroup && !$activeChat.channel && $blocked.has($activeChat.id));
  let canPost = $derived(postBlocked === null && !peerBlocked && $activeChat?.id !== "__replies__");
  /** A message request: someone not on my "who can write to me" list. */
  let isRequest = $derived(!!$activeChat && !activeGroup && $requestIds.has($activeChat.id));
  /** Channel / group forbids forwarding, copying and saving. */
  startNoShare();
  void import("../chatTheme").then((m) => m.startChatThemes());
  void import("../botHelpers").then((m) => m.startBotHelpers());
  // Someone's devices changed without their old devices signing it.
  onMount(() => {
    const offs: Array<() => void> = [];
    void import("@tauri-apps/api/event").then(({ listen }) => {
      void listen<{ user: string }>("aqua://devlist_reset", (e) => {
        showToast(tr("@{u} started their device list over: all the old devices are gone. If you didn't expect this, compare the safety code with them.", { u: e.payload.user }), 9000);
        void api.devlistResetSeen(e.payload.user).catch(() => {});
      }).then((f) => offs.push(f));
      void listen<{ user: string; why: string }>("aqua://devlist_refused", (e) => {
        showToast(tr("A device of @{u} that their own devices didn't approve was ignored ({why}).", { u: e.payload.user, why: e.payload.why }), 8000);
      }).then((f) => offs.push(f));
    }).catch(() => {});
    return () => offs.forEach((f) => f());
  });
  /** 1:1 chat with "Disable sharing" on (either person turned it on). */
  let dmNoShare = $derived(!isGroup && !!$activeChat && $noShare.has($activeChat.id));
  let protectedChat = $derived((!!activeGroup?.settings.protected_content && !isAdmin(activeGroup, myUsername)) || dmNoShare);
  /** Reactions the chat allows (null = any). */
  let allowedReactions = $derived.by((): string[] | null => {
    const g = activeGroup;
    if (!g) return null;
    const mode = g.settings.reactions ?? "all";
    if (mode === "none") return [];
    if (mode === "some") return g.settings.allowed_reactions ?? [];
    return null;
  });
  function filterReactions(list: string[]): string[] {
    const a = allowedReactions;
    return a == null ? list : list.filter((r) => a.includes(r));
  }
  // ---- Slow mode ----
  const lastSentAt: Record<string, number> = {};
  let slowLeft = $state(0);
  let slowTimer: ReturnType<typeof setInterval> | null = null;
  function slowModeWait(chatId: string): number {
    const g = $groupMap[chatId];
    const sec = g?.settings.slow_mode ?? 0;
    if (!g || !sec || isAdmin(g, myUsername)) return 0;
    const at = lastSentAt[chatId] ?? 0;
    return Math.max(0, Math.ceil((at + sec * 1000 - Date.now()) / 1000));
  }
  function armSlowMode(chatId: string) {
    lastSentAt[chatId] = Date.now();
    slowLeft = slowModeWait(chatId);
    if (slowTimer) clearInterval(slowTimer);
    if (slowLeft > 0) {
      slowTimer = setInterval(() => {
        slowLeft = $activeChat ? slowModeWait($activeChat.id) : 0;
        if (slowLeft <= 0 && slowTimer) { clearInterval(slowTimer); slowTimer = null; }
      }, 1000);
    }
  }
  $effect(() => {
    const id = $activeChat?.id;
    untrack(() => { slowLeft = id ? slowModeWait(id) : 0; });
  });
  // Comments ([cmt:v1]) live in threads under their message, not in the flow.
  const isComment = (m: ChatMessage) => m.kind.type === "text" && m.kind.content.text.startsWith("[cmt:v1]");
  let flowMessages = $derived(roomMessages.some(isComment) ? roomMessages.filter((m) => !isComment(m)) : roomMessages);
  let rows = $derived(computeRows(flowMessages, myUsername, $lang));

  // Keep history prepends small so a fast scroll doesn't mount a large batch
  // of bubbles and media in a single frame.
  const WINDOW_FIRST = IS_ANDROID ? 24 : 40;
  const WINDOW_STEP = 32;
  let shownCount = $state(WINDOW_FIRST);
  // This chat's own look (chatTheme.ts): CSS variables on <main>.
  let themeFor = $state<string | null>(null);
  let chatLook = $derived(themeStyle($chatThemes[$activeChat?.id ?? ""]));
  let shownRows = $derived(rows.length > shownCount ? rows.slice(rows.length - shownCount) : rows);
  // Only messages that arrive while this chat is open animate in, like
  // Telegram: every bubble used to replay its entrance on each redraw
  // (switching chats, loading history) — the jitter people saw.
  let freshChat = "";
  let freshKnown = new Set<string>();
  let fresh = $state(new Set<string>());
  $effect(() => {
    const chat = $activeId ?? "";
    const ids = rows.map((r) => r.id);
    untrack(() => {
      if (chat !== freshChat) { freshChat = chat; freshKnown = new Set(ids); fresh = new Set(); return; }
      const added = ids.filter((x) => !freshKnown.has(x));
      for (const x of added) freshKnown.add(x);
      // Many at once = history loading in, not new messages.
      if (added.length && added.length <= 3) fresh = new Set([...fresh, ...added].slice(-12));
    });
  });
  $effect(() => {
    void $activeChat?.id;
    untrack(() => { clearTimeout(trimTimer); shownCount = WINDOW_FIRST; });
  });
  let growing = false;
  async function showOlder() {
    const el = messagesEl, peer = $activeChat?.id;
    if (growing || messageLinkPositioning || !el || shownCount >= rows.length) return;
    growing = true;
    const h0 = el.scrollHeight;
    // Keep history mounts within the frame budget during a fling.
    shownCount += performance.now() < fastUntil ? 16 : WINDOW_STEP;
    await tick();
    if (el === messagesEl && peer === $activeChat?.id && !messageLinkPositioning) {
      // A prepend shifts the scroll origin without moving the reader.
      const shift = el.scrollHeight - h0;
      lastScrollTop += shift;
      el.scrollTop += shift;
    }
    growing = false;
  }
  /** Rows pile up while reading back. Once the person rests at the bottom
   *  again, take the old ones out: a long history left in the page made every
   *  layout slow on phones. Not while searching or selecting. */
  let trimTimer: ReturnType<typeof setTimeout> | undefined;
  async function trimOlder() {
    const el = messagesEl, peer = $activeChat?.id;
    if (growing || messageLinkPositioning || !el || searchOpen || selecting) return;
    if (el.scrollHeight - el.scrollTop - el.clientHeight > NEAR_BOTTOM) return;
    growing = true;
    shownCount = Math.max(WINDOW_FIRST, WINDOW_STEP);
    await tick();
    if (el === messagesEl && peer === $activeChat?.id && !messageLinkPositioning) el.scrollTop = el.scrollHeight;
    growing = false;
  }
  /** Make sure a row is rendered before scrolling to it. */
  async function ensureShown(id: string) {
    const idx = rows.findIndex((r) => r.id === id);
    if (idx < 0) return;
    const need = rows.length - idx + 20;
    if (need > shownCount) { shownCount = need; await tick(); }
  }

  // Row objects are reused while their message and grouping are unchanged,
  // so the keyed list only touches rows that actually changed.
  let rowCache = new WeakMap<ChatMessage, Row>();
  function rowOf(m: ChatMessage, first: boolean, last: boolean, outgoing: boolean): Row {
    const c = rowCache.get(m);
    if (c && c.first === first && c.last === last && c.outgoing === outgoing) return c;
    const r = { ...m, first, last, outgoing } as Row;
    rowCache.set(m, r);
    return r;
  }

  // ---- day dividers ("Today", "Yesterday", "12 November") ----
  const dayKey = (d: Date) => `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
  const secsOf = (time: string) => { const [h, m, s] = time.split(":").map(Number); return (h || 0) * 3600 + (m || 0) * 60 + (s || 0); };
  /** The day of each message. Messages from before 1.20.1-3 carry only
   *  "HH:MM:SS": their day is counted back from the next dated one — the
   *  clock jumping back by more than an hour means midnight passed. */
  function daysOf(msgs: ChatMessage[]): (Date | null)[] {
    const out: (Date | null)[] = new Array(msgs.length).fill(null);
    let anchor: Date | null = null;
    let after: number | null = null;
    for (let i = msgs.length - 1; i >= 0; i--) {
      const m = msgs[i];
      if (m.at) {
        anchor = new Date(m.at * 1000);
        after = m.time ? secsOf(m.time) : null;
      } else if (anchor && m.time && /^\d\d:\d\d/.test(m.time)) {
        const cur = secsOf(m.time);
        if (after !== null && cur > after + 3600) anchor = new Date(anchor.getFullYear(), anchor.getMonth(), anchor.getDate() - 1);
        after = cur;
      } else if (!anchor || !m.time) {
        continue;
      }
      out[i] = anchor;
    }
    // Not dated yet (just sent, still being saved): the day of the one before.
    for (let i = 1; i < out.length; i++) if (!out[i] && out[i - 1] && msgs[i].kind.type !== "date_separator") out[i] = out[i - 1];
    return out;
  }
  function dayLabel(d: Date, _l: string): string {
    const now = new Date();
    const yest = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
    if (dayKey(d) === dayKey(now)) return $t("Today");
    if (dayKey(d) === dayKey(yest)) return $t("Yesterday");
    const loc = $lang === "ru" ? "ru-RU" : "en-US";
    return d.toLocaleDateString(loc, d.getFullYear() === now.getFullYear() ? { day: "numeric", month: "long" } : { day: "numeric", month: "long", year: "numeric" });
  }
  /** One object per divider, so the keyed list keeps its element. */
  const daySeps = new Map<string, ChatMessage>();
  function daySep(d: Date): ChatMessage {
    const label = dayLabel(d, $lang);
    const id = `day-${dayKey(d)}`;
    const old = daySeps.get(id);
    if (old && old.kind.type === "date_separator" && old.kind.content.label === label) return old;
    const m = { id, from: "system", time: "", kind: { type: "date_separator", content: { label } } } as ChatMessage;
    daySeps.set(id, m);
    return m;
  }

  function computeRows(msgs: ChatMessage[], me: string, _lang: string): Row[] {
    const out: Row[] = [];
    const days = daysOf(msgs);
    let lastDay = "";
    let prevFrom: string | null = null;
    let prevTime: string | null = null;
    const mine = (from: string) => from === "me" || (me !== "" && from === me);
    // Telegram-style grouping: a run of messages from the same sender within
    // the same minute sticks together tightly; a sender change OR a new
    // minute starts a fresh block with a little breathing room.
    const sameGroup = (a: ChatMessage, fromPrev: string | null, timePrev: string | null) =>
      a.from === fromPrev && a.time.slice(0, 5) === timePrev?.slice(0, 5);
    const ids = new Set<string>();
    for (let i = 0; i < msgs.length; i++) {
      const m = msgs[i];
      // A repeated id would break the keyed list for the whole chat.
      if (ids.has(m.id)) continue;
      ids.add(m.id);
      const day = days[i];
      if (m.kind.type === "date_separator") lastDay = "";
      else if (day && dayKey(day) !== lastDay) {
        lastDay = dayKey(day);
        if (!ids.has(`day-${lastDay}`)) {
          ids.add(`day-${lastDay}`);
          out.push(rowOf(daySep(day), false, false, false));
          prevFrom = null;
          prevTime = null;
        }
      }
      if (m.kind.type === "system" || m.kind.type === "date_separator") {
        out.push(rowOf(m, false, false, false));
        prevFrom = null;
        prevTime = null;
        continue;
      }
      const next = msgs[i + 1];
      const first = !sameGroup(m, prevFrom, prevTime);
      const last =
        !next ||
        next.kind.type === "system" ||
        next.kind.type === "date_separator" ||
        (!!days[i + 1] && !!day && dayKey(days[i + 1]!) !== dayKey(day)) ||
        next.from !== m.from ||
        next.time.slice(0, 5) !== m.time.slice(0, 5);
      out.push(rowOf(m, first, last, mine(m.from)));
      prevFrom = m.from;
      prevTime = m.time;
    }
    return photoAlbums(out);
  }

  /** A run of plain photos from one sender in one minute → one album row
   *  (Telegram's look). Each photo is still its own message underneath. */
  function albumable(r: Row): boolean {
    if (r.kind.type !== "file") return false;
    const c = r.kind.content;
    return renderKind(c) === "image" && !!c.saved_at;
  }
  function albumCaption(r: Row) {
    return r.kind.type === "file" ? r.kind.content.caption : null;
  }
  function photoAlbums(rows: Row[]): Row[] {
    const out: Row[] = [];
    for (let i = 0; i < rows.length; i++) {
      const r = rows[i];
      if (!albumable(r)) { out.push(r); continue; }
      let j = i;
      while (j + 1 < rows.length && albumable(rows[j + 1]) && !albumCaption(rows[j + 1]) && rows[j + 1].from === r.from
        && rows[j + 1].time.slice(0, 5) === r.time.slice(0, 5) && j + 1 - i < 10) j++;
      if (j === i) { out.push(r); continue; }
      const run = rows.slice(i, j + 1);
      const lastRow = run[run.length - 1];
      out.push({ ...lastRow, first: r.first, album: run });
      i = j;
    }
    return out;
  }

  const SENDER_PAIRS = [
    ["#00E5C7","#7B5CFF"],["#FF7CAC","#FFB067"],["#4ADE80","#22D3EE"],
    ["#C084FC","#F472B6"],["#22D3EE","#6366F1"],["#FFB067","#FF4D6D"],
    ["#F472B6","#FBBF24"],["#60A5FA","#A855F7"],
  ];
  function senderGradient(from: string): string {
    let h = 0;
    for (let i = 0; i < from.length; i++) h = (h * 31 + from.charCodeAt(i)) >>> 0;
    const [a, b] = SENDER_PAIRS[h % SENDER_PAIRS.length];
    return `linear-gradient(135deg, ${a} 0%, ${b} 100%)`;
  }
  function chatGradient(from: string): string {
    if (from === "me" || (myUsername && from === myUsername))
      return "linear-gradient(135deg, #FF7CAC 0%, #FFB067 100%)";
    // In a group each sender gets their own deterministic colour.
    if (isGroup) return senderGradient(from);
    return $activeChat?.gradient ?? "linear-gradient(135deg, #666, #999)";
  }

  // ---- Message selection, context menu, forward (Telegram-style) ----
  let selecting = $state(false);
  // Fine-grained: only rows whose membership changes re-render (a new Set
  // per pointer move re-rendered every message → jerky drag-select).
  const selected = new SvelteSet<string>();
  /** GIFs the user started while "Autoplay GIFs" is off. */
  const gifPlaying = new SvelteSet<string>();
  /** 18+ stickers / explicit pictures opened with a tap (packRules.ts, nsfw.ts). */
  const adultShown = new SvelteSet<string>();
  /** Cover this incoming picture? The detector's verdict (nsfw.ts), for
   *  everyone or only people not in my contacts, as set; while it's still
   *  looking (a fraction of a second, once per file) it stays covered. */
  /** Tap on a blurred 18+ / 16+ picture: shown only when that age is turned
   *  on in Settings → Chat settings; otherwise the blur stays (the owner). */
  function revealAdult(id: string, teen: boolean) {
    if (!(teen ? $showTeen : $showAdult)) {
      showToast(tr(teen ? "Turn on 16+ content in Settings → Chat settings to see it" : "Turn on 18+ content in Settings → Chat settings to see it"), 4500);
      return;
    }
    adultShown.add(id);
  }
  function coverMedia(m: Pick<Row, "outgoing" | "from" | "id">, path: string | null | undefined): boolean {
    if (!path || m.outgoing || adultShown.has(m.id) || $sensitiveBlur === "off") return false;
    if ($activeChat?.id === "__saved__") return false;
    if ($sensitiveBlur === "strangers" && $contacts[m.outgoing ? myUsername : isGroup ? m.from : ($activeChat?.id ?? m.from)]) return false;
    return $nsfwOf(path) !== "clean";
  }
  function mediaCovered(m: ChatMessage): boolean {
    if (m.kind.type !== "file") return false;
    const c = m.kind.content;
    const kind = renderKind(c);
    if (kind !== "image" && kind !== "gif" && kind !== "sticker") return false;
    return coverMedia({ id: m.id, from: m.from, outgoing: m.from === "me" || (!!myUsername && m.from === myUsername) }, c.saved_at);
  }
  function canExportMedia(m: ChatMessage): boolean {
    return !protectedChat && m.kind.type === "file" && !!m.kind.content.saved_at && renderKind(m.kind.content) !== "once" && !mediaCovered(m);
  }
  // Custom (non-Chromium) context menu.
  let menu = $state<{ open: boolean; x: number; y: number; row: Row | null; media?: Row; touch?: boolean }>({ open: false, x: 0, y: 0, row: null });

  // Back (phone button / gesture) closes these, newest first (lib/back.ts).
  $effect(() => { if (attachMenuOpen) return onBack(() => closeSheet()); });
  $effect(() => { if (selecting) return onBack(() => clearSelection()); });
  $effect(() => { if (menu.open) return onBack(() => closeMenu()); });
  $effect(() => { if (searchOpen) return onBack(() => closeSearch()); });
  // The header menus (tools, calls, timer) are part of this chat: Back folds
  // them, it doesn't leave the chat.
  $effect(() => { if (toolsMenu || callMenu || ttlMenu) return onBack(() => { toolsMenu = false; callMenu = false; ttlMenu = false; }); });

  function selectedCount() { return selected.size; }
  /** The one selected message, when it's exactly one. */
  let selOne = $derived(selected.size === 1 ? rows.find((x) => selected.has(x.id)) ?? null : null);
  let selMore = $state(false);
  $effect(() => { if (!selecting) selMore = false; });

  function toggleSelect(id: string) {
    if (selected.has(id)) selected.delete(id); else selected.add(id);
    if (selected.size === 0) selecting = false;
  }
  function startSelection(row: Row) {
    selecting = true;
    selected.clear();
    selected.add(row.id);
    anchorId = row.id;
  }
  function clearSelection() {
    selecting = false;
    selected.clear();
    anchorId = null;
  }

  // ---- Touch, as in Telegram: a tap opens the menu with reactions at once;
  // a long press on the words selects text (the system's handles), a long
  // press beside them selects the whole message.
  let lastPointerType = "mouse";
  let tap: { x: number; y: number; t: number; menuOpen: boolean } | null = null;
  function notePointer(e: PointerEvent) {
    lastPointerType = e.pointerType || "mouse";
    tap = { x: e.clientX, y: e.clientY, t: performance.now(), menuOpen: menu.open };
  }
  /** Things inside a bubble that do something on their own when tapped. */
  const TAP_OWN = "a, button, input, textarea, select, video, audio, canvas, label, summary, [role=button], [contenteditable], .media-img-btn, .reaction-chip, .spoiler:not(.revealed)";
  /** Is (x, y) over actual characters (not the padding beside them)? */
  function pointOnText(x: number, y: number): boolean {
    const el = document.elementFromPoint(x, y);
    if (!el || !el.closest(".bubble") || el.closest(".bubble-meta")) return false;
    const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    for (let n = walk.nextNode(); n; n = walk.nextNode()) {
      if (!n.textContent?.trim()) continue;
      range.selectNodeContents(n);
      for (const b of range.getClientRects()) {
        if (x >= b.left - 2 && x <= b.right + 2 && y >= b.top - 2 && y <= b.bottom + 2) return true;
      }
    }
    return false;
  }
  function openTouchMenu(row: Row, x: number, y: number) {
    menu = { open: true, x, y, row, touch: true };
  }
  /** The menu must not lie over the message it's for (Telegram): once it's
   *  drawn and its size is known, it goes under the bubble, or above it when
   *  there's no room below. Only a bubble taller than the screen keeps it at
   *  the finger. */
  let menuEl = $state<HTMLDivElement | null>(null);
  $effect(() => {
    const el = menuEl, row = menu.row;
    if (!menu.open || !el || !row) return;
    requestAnimationFrame(() => requestAnimationFrame(() => {
      if (!menu.open || menu.row !== row || !el.isConnected) return;
      const b = document.querySelector(`[data-msg-id="${CSS.escape(row.id)}"] .bubble`) ?? document.querySelector(`[data-msg-id="${CSS.escape(row.id)}"]`);
      if (!b) return;
      const r = b.getBoundingClientRect();
      const h = el.offsetHeight, w = el.offsetWidth;
      const vv = window.visualViewport;
      const vh = Math.min(window.innerHeight, vv ? vv.height + vv.offsetTop : Infinity) - 16;
      const m = el.getBoundingClientRect();
      if (m.top >= r.bottom - 1 || m.bottom <= r.top + 1) return;   // already clear of it
      let top: number;
      if (r.bottom + 6 + h <= vh) top = r.bottom + 6;
      else if (r.top - 6 - h >= 8) top = r.top - 6 - h;
      else {
        // No room for all of it on either side: the bigger side, scrolling
        // inside — still not over the message (unless it fills the screen).
        const below = vh - (r.bottom + 6), above = r.top - 6 - 8;
        const room = Math.max(below, above);
        if (room < Math.min(h, 320)) return;
        el.style.maxHeight = `${room}px`; el.style.overflowY = "auto";
        top = below >= above ? r.bottom + 6 : 8;
      }
      el.style.top = `${top}px`;
      // Next to the bubble's side, inside the window.
      const left = Math.min(Math.max(8, menu.touch ? r.left : m.left), window.innerWidth - 8 - w);
      el.style.left = `${left}px`;
    }));
  });

  function onMsgClick(row: Row, e?: MouseEvent) {
    // Swallow the click that trails a real drag-select so it doesn't
    // immediately toggle the start row back off.
    if (draggedMoved) { draggedMoved = false; return; }
    // Shift+click: a range; Ctrl/⌘+click: pick one without the menu.
    if (e && e.shiftKey && (selecting || anchorId)) { e.preventDefault(); getSelection()?.removeAllRanges(); selectRangeTo(row.id); return; }
    if (e && (e.ctrlKey || e.metaKey) && lastPointerType === "mouse" && !(e.target as HTMLElement).closest("a")) {
      selecting = true; toggleSelect(row.id); anchorId = row.id; return;
    }
    if (selecting) { toggleSelect(row.id); anchorId = row.id; return; }
    const t0 = tap; tap = null;
    if (!e || lastPointerType === "mouse" || !t0) return;
    if (t0.menuOpen) return;                       // that tap only closed the menu
    if (performance.now() - t0.t > 450 || Math.hypot(e.clientX - t0.x, e.clientY - t0.y) > 12) return;
    if ((e.target as HTMLElement).closest(TAP_OWN)) return;
    const sel = getSelection();
    if (sel && !sel.isCollapsed && sel.toString().trim()) return;   // tapping off a text selection
    // A second tap on the same message soon after: the double-tap action
    // (exteraGram). With one set, the menu waits a moment for that tap.
    if (dblPending && dblPending.id === row.id && performance.now() - dblPending.t < 320) {
      clearTimeout(dblPending.timer); dblPending = null;
      runDbl(row, "touch");
      return;
    }
    if (dblPending) { clearTimeout(dblPending.timer); dblPending = null; }
    if (dblOf(row, "touch") === "none") { openTouchMenu(row, e.clientX, e.clientY); return; }
    const x = e.clientX, y = e.clientY;
    dblPending = { id: row.id, t: performance.now(), timer: setTimeout(() => { dblPending = null; openTouchMenu(row, x, y); }, 260) };
  }
  let dblPending: { id: string; t: number; timer: ReturnType<typeof setTimeout> } | null = null;
  /** What a double tap on this message does (Settings → Chat settings). */
  function dblOf(row: Row, by: "mouse" | "touch"): DblTap {
    const v = (row.outgoing ? $settings.dblTapOut : $settings.dblTapIn) ?? "auto";
    if (v === "auto") return by === "mouse" ? "reply" : "react";
    if (v === "edit" && !row.outgoing) return "none";
    return v;
  }
  function runDbl(row: Row, by: "mouse" | "touch") {
    const a = dblOf(row, by);
    if (a !== "none") { try { navigator.vibrate?.(8); } catch { /* none */ } }
    switch (a) {
      case "react": reactTo(row, "❤️"); break;
      case "reply": replyRow(row); break;
      case "copy": void copyRow(row); break;
      case "forward": forwardRow(row); break;
      case "save": void saveToFavorites(row, true); break;
      case "edit": startEdit(row); break;
      case "delete": void deleteRow(row); break;
    }
  }
  /** Telegram Desktop: double-click a message to reply to it. */
  function onMsgDblClick(row: Row, e: MouseEvent) {
    if (lastPointerType !== "mouse" || selecting || e.shiftKey || e.ctrlKey || e.metaKey) return;
    if ((e.target as HTMLElement).closest(TAP_OWN)) return;
    getSelection()?.removeAllRanges();             // the word the double-click picked
    runDbl(row, "mouse");
  }
  function onMsgContext(e: MouseEvent, row: Row) {
    if (lastPointerType === "touch") {
      const canSelect = !protectedChat && !selecting && pointOnText(e.clientX, e.clientY);
      if (canSelect) { closeMenu(); return; }      // let the system select the words
      e.preventDefault();
      e.stopPropagation();
      closeMenu();
      if (selecting) toggleSelect(row.id); else startSelection(row);
      try { navigator.vibrate?.(12); } catch { /* no vibration */ }
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    menuQuote = selectedIn(row);
    // Clamp so the menu stays on screen (approx 190x220).
    const x = e.clientX, y = e.clientY; // keepOnScreen pulls it back inside
    const id = e.target instanceof Element ? e.target.closest<HTMLElement>("[data-album-id]")?.dataset.albumId : undefined;
    menu = { open: true, x, y, row, media: row.album?.find((item) => item.id === id) };
  }
  // ---- Quote: reply with just the selected part of a message ----
  let menuQuote = $state("");
  /** The text selected inside this message's bubble, if any. */
  function selectedIn(row: Row): string {
    const sel = getSelection();
    const txt = sel && !sel.isCollapsed ? String(sel).trim() : "";
    if (!txt || !sel?.anchorNode) return "";
    const el = (sel.anchorNode.nodeType === 1 ? sel.anchorNode as Element : sel.anchorNode.parentElement)?.closest("[data-id]");
    return el?.getAttribute("data-id") === String(row.id) ? txt.slice(0, 400) : "";
  }
  function quoteRow(row: Row, text: string) {
    replyTarget = { author: authorOf(row), text: text.slice(0, 400), who: whoOf(row) };
    getSelection()?.removeAllRanges();
    closeMenu();
    quoteChip = null;
    queueMicrotask(() => composerEl?.focus());
  }
  // Phones: selecting words in a message shows a small "Quote" button under
  // them (the system's Copy / Paste bar stays above).
  let quoteChip = $state<{ x: number; y: number; row: Row; text: string } | null>(null);
  onMount(() => {
    let t: ReturnType<typeof setTimeout> | null = null;
    const on = () => {
      if (t) clearTimeout(t);
      t = setTimeout(() => {
        const sel = getSelection();
        if (!sel || sel.isCollapsed || !sel.rangeCount || !messagesEl) { quoteChip = null; return; }
        const node = sel.anchorNode;
        const el = (node?.nodeType === 1 ? node as Element : node?.parentElement)?.closest("[data-id]");
        if (!el || !messagesEl.contains(el)) { quoteChip = null; return; }
        const row = rows.find((r) => String(r.id) === el.getAttribute("data-id"));
        const text = String(sel).trim();
        if (!row || !text || protectedChat) { quoteChip = null; return; }
        const r = sel.getRangeAt(0).getBoundingClientRect();
        quoteChip = { x: Math.min(innerWidth - 60, Math.max(60, r.left + r.width / 2)), y: Math.min(innerHeight - 120, r.bottom + 10), row, text: text.slice(0, 400) };
      }, 180);
    };
    document.addEventListener("selectionchange", on);
    return () => document.removeEventListener("selectionchange", on);
  });
  function closeMenu() { menu = { open: false, x: 0, y: 0, row: null }; }
  /** Touch screens: a long press opens the menu, so text is selected from
   *  here (Telegram's "Select text"); the system handles then adjust it. */
  function selectRowText(row: Row) {
    closeMenu();
    const bubble = messagesEl?.querySelector<HTMLElement>(`[data-id="${CSS.escape(String(row.id))}"] .bubble`);
    if (!bubble) return;
    const meta = bubble.querySelector(":scope > .bubble-meta");
    requestAnimationFrame(() => {
      const r = document.createRange();
      r.selectNodeContents(bubble);
      if (meta) r.setEndBefore(meta);   // the text, not the time / ticks
      const sel = getSelection();
      sel?.removeAllRanges();
      sel?.addRange(r);
    });
  }

  /** Extract a forwardable payload from a message, or null if it can't
   *  be forwarded (e.g. a media file that was never downloaded). */
  /** Who wrote `m`, for the "Forwarded from" header. A re-forward keeps the
   *  original author; a link to the account only if they allow it. */
  function fwdAuthorOf(m: ChatMessage): ForwardAuthor | undefined {
    const f = m.meta?.fwd;
    if (f?.name) return { from: f.from, name: f.name, at: f.at, chat: f.chat };
    const from = m.from === "me" ? myUsername : m.from;
    if (!from || from === "system") return undefined;
    const mine = from === myUsername;
    const card = $peerCards[from];
    const name = mine
      ? ($myProfile.display_name && $myProfile.display_name !== "You" ? $myProfile.display_name : myUsername)
      : (card?.display_name || (!isGroup ? $activeChat?.name : "") || from);
    const link = mine ? isPublic("forwards") : (card?.extra?.fwd_link !== false || $peerPresence[from]?.fl === true);
    const chan = isGroup && activeGroup ? activeGroup.title : undefined;
    return { from: link ? from : undefined, name, at: m.time, chat: chan };
  }

  function forwardItemOf(m: ChatMessage): ForwardItem | null {
    const k = m.kind;
    const author = fwdAuthorOf(m);
    if (k.type === "text") return { kind: "text", text: k.content.text, author };
    if (k.type === "code") return { kind: "text", text: "```" + (k.content.language || "") + "\n" + k.content.code + "\n```", author };
    if (k.type === "article") return { kind: "text", text: [k.content.title, k.content.body].filter(Boolean).join("\n\n"), author };
    if (k.type === "reply") return { kind: "text", text: k.content.text, author };
    if (k.type === "file") {
      if (canExportMedia(m) && k.content.saved_at) return { kind: "file", path: k.content.saved_at, name: k.content.name, author, category: k.content.category };
      return null; // not downloaded → can't re-send
    }
    return null;
  }

  function textOf(m: ChatMessage): string | null {
    const k = m.kind;
    if (k.type === "text") return k.content.text;
    if (k.type === "code") return k.content.code;
    if (k.type === "article") return [k.content.title, k.content.body].filter(Boolean).join("\n\n");
    if (k.type === "reply") return k.content.text;
    if (k.type === "poll") return k.content.question;
    return null;
  }

  // ---- In-chat search ----
  let searchOpen = $state(false);
  let searchQuery = $state("");
  /** Search by reaction: only reactions that occur in this chat are offered
   *  (computed while the search bar is open, from the local reaction map). */
  let searchReact = $state("");
  let chatReactions = $derived.by<{ emoji: string; n: number }[]>(() => {
    if (!searchOpen) return [];
    const count = new Map<string, number>();
    for (const m of rows) {
      if (m.kind.type === "system" || m.kind.type === "date_separator") continue;
      const r = $reactions[reactionKey(m)];
      if (!r) continue;
      for (const e of new Set([...r.mine, ...Object.keys(r.peer)])) count.set(e, (count.get(e) ?? 0) + 1);
    }
    return [...count.entries()].sort((a, b) => b[1] - a[1]).slice(0, 12).map(([emoji, n]) => ({ emoji, n }));
  });
  let searchHits = $derived.by<string[]>(() => {
    const q = searchQuery.trim().toLowerCase();
    const re = searchReact;
    if (!q && !re) return [];
    return rows
      .filter((m) => m.kind.type !== "system" && m.kind.type !== "date_separator")
      .filter((m) => !q || (textOf(m) ?? "").toLowerCase().includes(q))
      .filter((m) => { if (!re) return true; const r = $reactions[reactionKey(m)]; return !!r && (r.mine.includes(re) || !!r.peer[re]); })
      .map((m) => m.id);
  });
  let searchIdx = $state(0);
  // Keep the index in range as hits change.
  $effect(() => {
    if (searchIdx >= searchHits.length) searchIdx = Math.max(0, searchHits.length - 1);
  });
  let searchHitSet = $derived(new Set(searchHits));
  let currentHitId = $derived(searchHits[searchIdx] ?? "");

  function openSearch() {
    searchOpen = true;
    queueMicrotask(() => document.querySelector<HTMLInputElement>("#chat-search-input")?.focus());
  }
  function closeSearch() { searchOpen = false; searchQuery = ""; searchReact = ""; searchIdx = 0; }
  async function scrollToHit() {
    const id = searchHits[searchIdx];
    if (!id || !messagesEl) return;
    await ensureShown(id);
    messagesEl.querySelector(`[data-id="${id}"]`)?.scrollIntoView({ block: "center", behavior: compositedMotionMs(100) ? "smooth" : "instant" });
  }
  function searchNext() {
    if (searchHits.length === 0) return;
    searchIdx = (searchIdx + 1) % searchHits.length;
    scrollToHit();
  }
  function searchPrev() {
    if (searchHits.length === 0) return;
    searchIdx = (searchIdx - 1 + searchHits.length) % searchHits.length;
    scrollToHit();
  }
  function onSearchKey(e: KeyboardEvent) {
    if (e.key === "Enter") { e.preventDefault(); if (e.shiftKey) searchPrev(); else searchNext(); }
    else if (e.key === "Escape") { e.preventDefault(); closeSearch(); }
  }

  // ---- Quoted replies ----
  let replyTarget = $state<{ author: string; text: string; who?: string } | null>(null);
  /** The account behind a message (for its colour). */
  function whoOf(m: Row): string {
    return m.outgoing ? myUsername : isGroup ? m.from : ($activeChat?.id ?? m.from);
  }
  function authorOf(m: Row): string {
    return m.outgoing ? ($info?.username ?? "You") : isGroup ? m.from : ($activeChat?.name ?? "Peer");
  }
  /** A short snippet of any message, for the reply preview. */
  function snippetOf(m: ChatMessage): string {
    const k = m.kind;
    if (k.type === "text") return k.content.text;
    if (k.type === "code") return "code";
    if (k.type === "article") return k.content.title;
    if (k.type === "reply") return k.content.text;
    if (k.type === "poll") return `📊 ${k.content.question}`;
    if (k.type === "file") {
      const c = k.content;
      if (c.category === "sticker") return "Sticker";
      if (c.category === "voice") return "Voice message";
      return c.name;
    }
    return "Message";
  }

  function mayCopyMessageLink(row: Row): boolean {
    const chat=$activeChat;
    return !!chat?.live && (!chat.id.startsWith("__") || chat.id==="__saved__") && chatTtlKnownFor===chat.id && chatTtl===0 && !protectedChat && !activeGroup?.settings.protected_content && !$chatLocks[chat.id] && messageLinkable(row);
  }
  async function copyRowLink(row: Row) {
    const chat=$activeChat, owner=profileAccountKey();
    closeMenu();
    if(!chat||!mayCopyMessageLink(row))return;
    const url=await createMessageLink(chat,row,activeGroup);
    if(owner!==profileAccountKey()||$activeChat?.id!==chat.id||!mayCopyMessageLink(row))return;
    showToast(tr(url && await copyMessageLinkText(url) ? (parseMessageLink(url)?.account ? "Message link copied — only your account can open it" : "Message link copied — only authorized members can open it") : "This message is unavailable to the current account."));
  }

  async function copyRow(row: Row) {
    const t = textOf(row);
    if (t == null) { showToast(tr("Nothing to copy here")); closeMenu(); return; }
    try { await navigator.clipboard.writeText(t); showToast(tr("Copied")); }
    catch { showToast(tr("Copy blocked")); }
    closeMenu();
  }

  function replyRow(row: Row) {
    replyTarget = { author: authorOf(row), text: snippetOf(row).slice(0, 180), who: whoOf(row) };
    // Right in the tap (a phone shows the keyboard only for a focus made
    // inside the user's gesture), and again once the menu is gone.
    composerEl?.focus(true);
    closeMenu();
    setTimeout(() => composerEl?.focus(), 60);
  }
  function cancelReply() { replyTarget = null; }

  // ---- Edit / delete ----
  let editTarget = $state<{ old: string; id?: string } | null>(null);
  function startEdit(row: Row) {
    const t = textOf(row);
    if (t == null) { closeMenu(); return; }
    editTarget = { old: t, id: row.id };
    replyTarget = null;
    text = t;
    closeMenu();
    queueMicrotask(() => { autoresize(); composerEl?.focus(); });
  }
  $effect(() => { if ($activeId) void refreshProcessing(); });

  let translation = $state<string | null>(null);
  $effect(() => { void $activeId; translation = null; });

  async function translateRow(row: Row) {
    const source = textOf(row);
    const peer = $activeId;
    closeMenu();
    if (!source) return;
    try {
      const result = await translateSelected(source);
      if (result != null && peer === $activeId) translation = result;
    } catch (e) { showToast(tr("Translation failed: {e}", { e: String(e) })); }
  }

  function mayEditRow(row: Row): boolean {
    if (row.meta?.deleted || !["text", "reply"].includes(row.kind.type)) return false;
    if (!isChannel) return row.outgoing;
    if (row.outgoing) return true;
    return !!row.meta?.post_id && activeGroup?.settings.own_post_edits === false
      && (activeGroup.owner === myUsername ||
          activeGroup.members.some(m => m.username === myUsername && m.role === "admin" && m.rights?.edit_messages === true));
  }

  let audit = $state<ChatMessage["meta"] | null>(null);
  function focusAuditDialog(node: HTMLElement) {
    const trigger = document.activeElement;
    node.focus();
    return {
      destroy() {
        if (trigger instanceof HTMLElement && trigger.isConnected && node.contains(document.activeElement)) {
          trigger.focus();
        }
      },
    };
  }
  $effect(() => { void $activeId; audit = null; });
  const auditDate = (at: number) => new Intl.DateTimeFormat($lang, {
    dateStyle: "medium", timeStyle: "short",
  }).format(at * 1000);

  function cancelEdit() { editTarget = null; text = ""; queueMicrotask(() => autoresize()); }

  /** Deleted means deleted for everyone in the chat, every kind of message
   *  (owner's rule): in a 1:1 chat any message, in a group / channel my own
   *  or — with the right — anyone's. The group's "Recent actions" keeps a
   *  line about it. Saved Messages are only here. */
  async function deleteRows(list: Row[], ask = true) {
    closeMenu();
    const chat = $activeChat;
    if (!chat || list.length === 0) return;
    const grp = chat.id.startsWith("grp_");
    const saved = chat.id === "__saved__";
    const g = activeGroup;
    const modOk = !!g && can(g, myUsername, "delete_messages");
    // A group message of someone else without the right can't be deleted at all.
    if (grp) list = list.filter((r) => r.outgoing || modOk);
    if (!list.length) return;
    if (ask) {
      const title = list.length === 1 ? tr("Delete this message?") : tr("Delete {n} messages?", { n: list.length });
      const text = saved ? undefined : grp ? tr("It disappears for all members.") : tr("It disappears for {name} too.", { name: chat.name });
      if (!(await askConfirm({ title, text, ok: tr("Delete"), danger: true }))) return;
    }
    // They fade out while the deletion goes out (the list then closes up).
    const ids = list.map((r) => r.id);
    const fadeUntil = Date.now() + motionMs(220);
    vanishing = new Set([...vanishing, ...ids]);
    let failed = 0;
    if (!saved) {
      let keys: { id: string; key: string; author: string; preview: string; at?: number | null }[] = [];
      try { keys = await api.messageKeys(chat.id, list.map((r) => r.id)); } catch { failed++; }
      for (const k of keys) {
        // `at`: which of several same-text messages (older apps ignore it).
        try { await sendChatControl(chat.id, "[del:v1]" + JSON.stringify({ text: k.key, author: k.author, ...(k.at ? { at: k.at } : {}) })); } catch { failed++; }
      }
      if (grp && g && keys.length && isAdmin(g, myUsername)) {
        const next = JSON.parse(JSON.stringify(g)) as typeof g;
        const lines = keys.map((k) => ({ at: new Date().toLocaleString(), by: myUsername, text: `deleted a message of @${k.author}: «${k.preview.slice(0, 120)}»` }));
        next.log = [...(next.log ?? []), ...lines].slice(-200);
        void api.updateGroup(next).then(() => refreshGroups()).catch(() => {});
      }
    }
    const wait = fadeUntil - Date.now();
    if (wait > 0) await new Promise((r) => setTimeout(r, wait));
    try { await api.deleteMessagesLocal(chat.id, ids); } catch { failed++; }
    if (failed) showToast(tr("Some messages could not be deleted"));
    await loadActiveMessages();
    const left = new Set(vanishing); for (const id of ids) left.delete(id); vanishing = left;
    chats.set(await api.listChats());
  }
  /** Rows on their way out (deleteRows). */
  let vanishing = $state<Set<string>>(new Set());
  async function deleteSelection() {
    // An album is all its photos (it went one photo at a time).
    const albums = new Map(photoAlbums(rows).filter((r) => (r as Row & { album?: Row[] }).album).map((r) => [r.id, (r as Row & { album?: Row[] }).album!]));
    const list = rows.filter((r) => selected.has(r.id)).flatMap((r) => albums.get(r.id) ?? membersOf(r));
    const seen = new Set<string>();
    for (let i = list.length - 1; i >= 0; i--) { if (seen.has(list[i].id)) list.splice(i, 1); else seen.add(list[i].id); }
    clearSelection();
    await deleteRows(list);
  }

  /** One message: asks first, with "also delete for …" ticked (Telegram). */
  async function deleteRow(row: Row) {
    closeMenu();
    await deleteRows(membersOf(row));
  }

  // ---- Typing indicator ----
  let typingPeers = $state<Set<string>>(new Set());
  /** Group id → who is typing there. */
  let typingWho = $state<Record<string, string>>({});
  const typingTimers: Record<string, ReturnType<typeof setTimeout>> = {};
  let lastTypingSent = 0;
  function maybeSendTyping() {
    const chat = $activeChat;
    if (!chat || !chat.live || chat.id === "__saved__" || $ghost.noTyping) return;
    const now = Date.now();
    if (now - lastTypingSent < 3000) return;
    lastTypingSent = now;
    void sendChatControl(chat.id, "[typing:v1]{}").catch(() => {});
  }
  function onComposerInput() {
    autoresize();
    if (text.trim().length > 0) maybeSendTyping();
  }

  /** A row as the messages under it: an album row is all its photos. */
  /** The wheel scrolls a one-line strip sideways (non-passive: it must stop the page). */
  function wheelSideways(el: HTMLElement) {
    const h = (e: WheelEvent) => {
      if (el.classList.contains("expanded") || el.scrollWidth <= el.clientWidth) return;
      e.preventDefault();
      el.scrollLeft += Math.abs(e.deltaY) > Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
    };
    el.addEventListener("wheel", h, { passive: false });
    return { destroy: () => el.removeEventListener("wheel", h) };
  }

  /** "Update the app" under a message this version can't show: say what
   *  happened — it did nothing visible before. */
  async function updateFromBubble() {
    showToast(tr("Checking for updates…"));
    await checkUpdates(true);
    const st = get(updateState);
    if (st.s === "none") showToast(tr("This is the newest release. The message came from a test version — to get those, turn on “Tester” in Settings → Updates."), 7000);
    else if (st.s === "error") showToast(String(("error" in st && st.error) || tr("Couldn't check for updates")), 6000);
    else if (st.s === "available" || st.s === "downloading") showToast(tr("Downloading the update…"));
  }

  function membersOf(row: Row): Row[] {
    return (row as Row & { album?: Row[] }).album ?? [row];
  }

  function forwardRow(row: Row) {
    const items = membersOf(row).map(forwardItemOf).filter((x): x is ForwardItem => !!x);
    closeMenu();
    if (!items.length) { showToast(tr("This message can't be forwarded (not downloaded)")); return; }
    openForward(items);
  }

  function forwardSelection() {
    const items: ForwardItem[] = [];
    let skipped = 0;
    // Selected rows as shown (an album is one row, the id of its last photo):
    // every photo of it goes, not only that one.
    const albums = new Map(photoAlbums(rows).filter((r) => (r as Row & { album?: Row[] }).album).map((r) => [r.id, (r as Row & { album?: Row[] }).album!]));
    for (const r of rows) {
      if (!selected.has(r.id)) continue;
      for (const m of albums.get(r.id) ?? [r]) {
        const it = forwardItemOf(m);
        if (it) items.push(it); else skipped++;
      }
    }
    // An album's photos were listed with the album, not again on their own.
    const pathOf = (x: ForwardItem) => (x.kind === "file" ? (x as { path?: string }).path ?? "" : "");
    for (let i = items.length - 1; i > 0; i--) { const p = pathOf(items[i]); if (p && items.findIndex((x) => pathOf(x) === p) < i) items.splice(i, 1); }
    if (items.length === 0) { showToast(tr("Nothing forwardable selected")); return; }
    openForward(items);
    if (skipped) showToast(`${skipped} item(s) can't be forwarded`);
    clearSelection();
  }

  // ---- Workspace: documents and boards, also made from selected messages ----
  async function postToChat(body: string) {
    const chat = $activeChat;
    if (!chat) return;
    try {
      if (chat.id.startsWith("grp_")) await api.groupSend(chat.id, body);
      else await api.sendMessage(chat.id, body);
      await loadActiveMessages();
      chats.set(await api.listChats());
    } catch (e) { showToast(String(e)); }
  }
  async function newDoc(title = tr("Notes"), body = "") {
    const doc = { id: newWsId(), title, body: body.slice(0, 20000) };
    await postToChat("[doc:v1]" + JSON.stringify(doc));
    if ($activeChat) docEditor.set({ chat: $activeChat.id, doc });
  }
  async function newBoard(title = tr("Board"), texts: string[] = []) {
    const b = { id: newWsId(), title, cols: [tr("To do"), tr("Doing"), tr("Done")], cards: texts.slice(0, 200).map((t, i) => ({ id: String(i + 1), t: t.slice(0, 500), c: 0 })) };
    await postToChat("[board:v1]" + JSON.stringify(b));
  }
  /** One tap: the selected messages become a checklist, a document or a board. */
  async function selectionTo(kind: "tasks" | "doc" | "board") {
    const picked = rows.filter((r) => selected.has(r.id));
    const texts = picked.map((r) => (textOf(r) ?? "").replace(/^\[\w+:v1\]\{.*?\}\n?/, "").trim()).filter(Boolean);
    if (!texts.length) { showToast(tr("Nothing with text selected")); return; }
    clearSelection();
    if (kind === "tasks") {
      const tl = { id: plannerId(), title: tr("Tasks from the chat"), items: texts.slice(0, 50).map((t, i) => ({ id: String(i + 1), t: t.slice(0, 300) })), need: { mode: "all", n: 1 }, seq: false, open: true };
      await postToChat("[tasks:v1]" + JSON.stringify(tl));
    } else if (kind === "doc") {
      const lines = picked.map((r) => { const t = (textOf(r) ?? "").trim(); return t ? `**${r.outgoing ? myUsername : (isGroup ? r.from : ($activeChat?.name ?? r.from))}** (${r.time}): ${t}` : ""; }).filter(Boolean);
      await newDoc(tr("Notes from the chat"), lines.join("\n\n"));
    } else {
      await newBoard(tr("Board from the chat"), texts);
    }
  }

  async function copySelection() {
    const parts: string[] = [];
    for (const r of rows) {
      if (selected.has(r.id)) { const t = textOf(r); if (t != null) parts.push(t); }
    }
    if (parts.length === 0) { showToast(tr("No text selected")); return; }
    try { await navigator.clipboard.writeText(parts.join("\n\n")); showToast(`Copied ${parts.length} message(s)`); }
    catch { showToast(tr("Copy blocked")); }
    clearSelection();
  }

  // ---- Telegram-style drag-to-select ----
  // Press beside a message (not on the bubble text/controls) and drag up
  // or down; every message the pointer passes over joins the selection.
  // Scrolling itself is left to the webview — we don't move the viewport.
  let selectableIds = $derived(
    rows.filter((r) => r.kind.type !== "system" && r.kind.type !== "date_separator").map((r) => r.id),
  );
  // As in Telegram Desktop: dragging from an unselected message adds the
  // range to what's already selected, dragging from a selected one takes the
  // range out; the earlier picks stay. Near the top / bottom edge the chat
  // scrolls by itself and the range keeps growing. Shift+click picks a range.
  let dragging = $state(false); // a real range-drag is in progress
  let armed = false;            // pointer is down, not yet dragging
  let dragStartId: string | null = null;
  let armStartY = 0;
  let draggedMoved = false;     // true once a drag actually moved → swallow the click
  let dragMode: "add" | "remove" = "add";
  let dragBase = new Set<string>();   // the selection before this drag
  let anchorId: string | null = null; // last clicked message (Shift+click ranges)

  function rowIdFromPoint(x: number, y: number): string | null {
    const el = document.elementFromPoint(x, y) as HTMLElement | null;
    const msg = el?.closest(".msg") as HTMLElement | null;
    return msg?.getAttribute("data-id") ?? null;
  }
  let lastLo = -1, lastHi = -1;
  let moveFrame = 0;
  let lastPt: { x: number; y: number } | null = null;
  /** Membership of index i for the current drag range [lo, hi]. */
  function wantAt(i: number, lo: number, hi: number): boolean {
    const id = selectableIds[i];
    const inRange = i >= lo && i <= hi;
    return dragMode === "add" ? dragBase.has(id) || inRange : dragBase.has(id) && !inRange;
  }
  function applyRange(toId: string) {
    if (dragStartId == null) return;
    const a = selectableIds.indexOf(dragStartId);
    const b = selectableIds.indexOf(toId);
    if (a < 0 || b < 0) return;
    const [lo, hi] = a < b ? [a, b] : [b, a];
    if (lo === lastLo && hi === lastHi) return;
    // Only the rows between the old and the new range can change.
    const from = lastLo < 0 ? lo : Math.min(lo, lastLo);
    const to = lastHi < 0 ? hi : Math.max(hi, lastHi);
    for (let i = from; i <= to; i++) {
      const id = selectableIds[i];
      if (wantAt(i, lo, hi)) { if (!selected.has(id)) selected.add(id); }
      else if (selected.has(id)) selected.delete(id);
    }
    lastLo = lo; lastHi = hi;
  }
  /** Shift+click: everything between the last clicked message and this one. */
  function selectRangeTo(id: string) {
    const a = anchorId ? selectableIds.indexOf(anchorId) : -1;
    const b = selectableIds.indexOf(id);
    if (b < 0) return;
    if (a < 0) { selected.add(id); anchorId = id; selecting = true; return; }
    const [lo, hi] = a < b ? [a, b] : [b, a];
    for (let i = lo; i <= hi; i++) selected.add(selectableIds[i]);
    selecting = true;
    anchorId = id;
  }
  // ---- Phones: Telegram's swipes ----
  // A left swipe on a message replies. Swipes in empty space or in the right
  // gutter move the whole chat. The system owns the outermost screen edges.
  const SWIPE_REPLY = 64, SWIPE_BACK = 90;
  let chatRoot = $state<HTMLElement | null>(null);
  $effect(() => {
    const el = messagesEl;
    if (!el) return;
    const isPhone = () => matchMedia("(max-width: 720px)").matches;
    let g: { x0: number; y0: number; t0: number; dir: 0 | 1 | 2 | -1; backSide: -1 | 1; dx: number; rowEl: HTMLElement | null; id: string | null; buzzed: boolean } | null = null;
    const reset = (node: HTMLElement | null, prop: "transform") => {
      if (!node) return;
      node.style.transition = "transform .22s cubic-bezier(.22,1,.36,1)";
      node.style[prop] = "";
      setTimeout(() => { node.style.transition = ""; node.classList.remove("swiping"); }, 240);
    };
    const start = (e: TouchEvent) => {
      if (circleOwnsGesture(e) || e.defaultPrevented || e.touches.length !== 1 || selecting || !isPhone()) { g = null; return; }
      const t = e.touches[0];
      // The screen's side edges belong to the system (Back gesture, Xiaomi's
      // sidebar…): it takes the finger midway, and the chat stayed shifted.
      if (fromEdge(t.clientX)) { g = null; return; }
      const target = e.target as HTMLElement;
      // Sliders, players, text fields and things that scroll sideways keep the finger.
      if (target.closest("input, textarea, [contenteditable], .ctl, .reactions-row, .carousel, pre, .hscroll")) { g = null; return; }
      const rowEl = target.closest<HTMLElement>(".msg[data-id]");
      g = { x0: t.clientX, y0: t.clientY, t0: performance.now(), dir: 0, backSide: 1, dx: 0, rowEl, id: rowEl?.dataset.id ?? null, buzzed: false };
    };
    const move = (e: TouchEvent) => {
      if (circleOwnsGesture(e)) { drop(); return; }
      if (!g || g.dir === -1) return;
      const t = e.touches[0];
      const dx = t.clientX - g.x0, dy = t.clientY - g.y0;
      if (g.dir === 0) {
        if (Math.hypot(dx, dy) < 10) return;
        if (Math.abs(dx) < Math.abs(dy) * 1.4) { g.dir = -1; return; }   // a scroll
        const rightGutter = window.innerWidth - g.x0 < 58;
        g.backSide = dx < 0 ? -1 : 1;
        g.dir = dx < 0 && !rightGutter && g.rowEl && $activeChat?.live ? 1 : 2;
        getSelection()?.removeAllRanges();
      }
      e.preventDefault();
      g.dx = dx;
      if (g.dir === 1 && g.rowEl) {
        const d = Math.max(-96, Math.min(0, dx));
        g.rowEl.classList.add("swiping");
        g.rowEl.style.transform = `translateX(${d}px)`;
        g.rowEl.style.setProperty("--sw", String(Math.min(1, -d / SWIPE_REPLY)));
        if (!g.buzzed && -d >= SWIPE_REPLY) { g.buzzed = true; try { navigator.vibrate?.(10); } catch { /* none */ } }
      } else if (g.dir === 2) {
        dragChatBack(g.backSide * Math.max(0, dx * g.backSide), g.backSide);
      }
    };
    /** The system took the gesture (no touchend / touchcancel came): put things back. */
    const drop = () => {
      if (!g) return;
      const { dir, rowEl } = g;
      g = null;
      if (dir === 1) reset(rowEl, "transform");
      else if (dir === 2) cancelChatBackDrag();
    };
    const end = (e: TouchEvent) => {
      if (circleOwnsGesture(e)) { drop(); return; }
      if (!g) return;
      const { dir, dx, rowEl, id, t0, backSide } = g;
      g = null;
      if (dir === 1) {
        reset(rowEl, "transform");
        if (-dx >= SWIPE_REPLY && id) { const r = rows.find((x) => String(x.id) === id); if (r) replyRow(r); }
      } else if (dir === 2) {
        const distance = dx * backSide;
        const fast = distance > 40 && distance / Math.max(1, performance.now() - t0) > 0.6;
        if (distance >= SWIPE_BACK || fast) backToList(backSide);
        else cancelChatBackDrag();
      }
    };
    el.addEventListener("touchstart", start, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", end);
    el.addEventListener("touchcancel", drop);
    window.addEventListener("blur", drop);
    document.addEventListener("visibilitychange", drop);
    window.addEventListener("resize", drop);
    return () => {
      window.removeEventListener("blur", drop);
      document.removeEventListener("visibilitychange", drop);
      window.removeEventListener("resize", drop);
      el.removeEventListener("touchstart", start);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", end);
      el.removeEventListener("touchcancel", drop);
    };
  });

  function onRowPointerDown(e: PointerEvent, m: Row) {
    if (e.button !== 0 || e.shiftKey) return;
    const t = e.target as HTMLElement;
    // Out of selection mode the bubble's text stays copyable: the drag
    // starts beside it. In selection mode it starts anywhere but controls.
    const own = selecting
      ? "a, button, input, textarea, select, video, audio, [contenteditable], .media-img-btn, .reaction-chip"
      : ".bubble, a, button, input, textarea, img, video, .media-img-btn";
    // Fingers scroll the chat — except on the selection circles.
    if (e.pointerType === "touch" && !t.closest(".sel-check")) return;
    if (t.closest(own)) return;
    if (e.pointerType === "touch") { try { (e.currentTarget as HTMLElement)?.releasePointerCapture?.(e.pointerId); } catch { /* none */ } }
    armed = true;
    dragging = false;
    draggedMoved = false;
    dragStartId = m.id;
    armStartY = e.clientY;
  }
  function onMessagesPointerMove(e: PointerEvent) {
    if (!armed || dragStartId == null) return;
    const id = rowIdFromPoint(e.clientX, e.clientY);
    const movedFar = Math.abs(e.clientY - armStartY) > 8;
    if (!dragging) {
      if (!((id && id !== dragStartId) || movedFar)) return;
      dragging = true;
      draggedMoved = true;
      const wasSelecting = selecting;
      selecting = true;
      dragBase = wasSelecting ? new Set(selected) : new Set();
      dragMode = wasSelecting && selected.has(dragStartId) ? "remove" : "add";
      if (!wasSelecting) selected.clear();
      lastLo = lastHi = -1;
      applyRange(dragStartId);
      getSelection()?.removeAllRanges();
      edgeLoop();
    }
    e.preventDefault();
    lastPt = { x: e.clientX, y: e.clientY };
    // Hit-testing + range update once per frame, not per pointer event.
    if (!moveFrame) moveFrame = requestAnimationFrame(() => {
      moveFrame = 0;
      if (!lastPt || !dragging) return;
      const hit = rowIdFromPoint(lastPt.x, lastPt.y);
      if (hit) applyRange(hit);
    });
  }
  /** While dragging near the top or bottom edge, scroll and keep selecting. */
  function edgeLoop() {
    const el = messagesEl;
    if (!dragging || !el) return;
    if (lastPt) {
      const r = el.getBoundingClientRect();
      const zone = 56;
      const d = lastPt.y < r.top + zone ? lastPt.y - (r.top + zone) : lastPt.y > r.bottom - zone ? lastPt.y - (r.bottom - zone) : 0;
      if (d) {
        el.scrollTop += Math.sign(d) * Math.min(28, 2 + Math.abs(d) * 0.35);
        const y = Math.min(r.bottom - 4, Math.max(r.top + 4, lastPt.y));
        const hit = rowIdFromPoint(lastPt.x, y);
        if (hit) applyRange(hit);
      }
    }
    requestAnimationFrame(edgeLoop);
  }
  function endDrag() {
    armed = false;
    if (!dragging) { dragStartId = null; return; }
    dragging = false;
    anchorId = dragStartId;
    dragStartId = null;
    lastPt = null;
    if (selected.size === 0) selecting = false;
  }

  /** Username whose avatar to show for a message author. */
  function avatarKey(from: string): string {
    if (from === "me") return myUsername ?? "";
    if (isGroup) return from;
    return $activeChat?.id ?? from;
  }

  function firstLetter(from: string): string {
    const initial = (s: string | null | undefined) =>
      (s ?? "").trim().charAt(0).toUpperCase() || "?";
    // Me: my own username (was hardcoded "V" regardless of account).
    if (from === "me" || (myUsername && from === myUsername)) return initial(myUsername);
    // Group: each sender's own initial, not the group's.
    if (isGroup) return initial(from);
    return $activeChat?.letter ?? initial(from);
  }

  // ---- Polls ----
  type PollContent = Extract<ChatMessage["kind"], { type: "poll" }>["content"];
  /** Multiple-choice selections not yet submitted with "Vote". */
  let multiPick = $state<Record<string, number[]>>({});
  function sendVote(pollId: string, options: number[]) {
    const peer = $activeChat?.id;
    if (peer && $activeChat?.live) {
      void sendChatControl(peer, "[pollvote:v1]" + JSON.stringify({ poll: pollId, options, at: Date.now() })).catch(() => {});
    }
  }
  function votePoll(poll: PollContent, option: number) {
    if (poll.multi) {
      const cur = multiPick[poll.id] ?? [];
      multiPick = { ...multiPick, [poll.id]: cur.includes(option) ? cur.filter((x) => x !== option) : [...cur, option] };
      return;
    }
    const next = castVote(poll.id, option, false);
    if (next) sendVote(poll.id, next);
  }
  function submitMulti(poll: PollContent) {
    const pick = multiPick[poll.id] ?? [];
    if (!pick.length) return;
    for (const o of pick) castVote(poll.id, o, true);
    const { [poll.id]: _d, ...rest } = multiPick; multiPick = rest;
    sendVote(poll.id, pick);
  }
  function retractPoll(poll: PollContent) {
    if (retractVote(poll.id)) sendVote(poll.id, []);
  }
  function stopPoll(poll: PollContent) {
    closePoll(poll.id, POLL_ME);
    const peer = $activeChat?.id;
    if (peer && $activeChat?.live) void sendChatControl(peer, "[pollclose:v1]" + JSON.stringify({ poll: poll.id })).catch(() => {});
  }
  function pollKindLabel(poll: PollContent, pv: PollView): string {
    const base = poll.quiz ? (poll.public ? "Quiz" : "Anonymous quiz") : (poll.public ? "Public poll" : "Anonymous poll");
    const parts = [$t(base)];
    if (poll.multi) parts.push($t("multiple answers"));
    if (pv.closed) parts.unshift($t("Final results"));
    else if (poll.close_at) parts.push($t("ends {time}", { time: new Date(poll.close_at).toLocaleString([], { hour: "2-digit", minute: "2-digit", day: "numeric", month: "short" }) }));
    return parts.join(" · ");
  }
  function voterName(v: string): string {
    if (v === POLL_ME) return $t("You");
    if (v.startsWith("__old_")) return "?";
    return getContact(v)?.full_name || v;
  }

  // ---- Reactions (synced via a stable content key) ----
  /** Content that uniquely identifies a message to BOTH peers. */
  function reactionContent(m: ChatMessage): string {
    const k = m.kind;
    if (k.type === "text") return "t:" + k.content.text;
    if (k.type === "code") return "c:" + k.content.code;
    if (k.type === "article") return "a:" + k.content.title + "|" + k.content.body;
    if (k.type === "poll") return "p:" + k.content.id;
    if (k.type === "file") return "f:" + k.content.cid;
    return "x:" + m.id;
  }
  /** `<authorUsername>:<hash>` — same on both sides for one message. */
  function reactionKey(m: Row): string {
    if (m.meta?.post_legacy_key) return m.meta.post_legacy_key;
    const author = m.outgoing ? ($info?.username ?? "me") : (isGroup ? m.from : ($activeChat?.id ?? "peer"));
    return `${author}:${hashContent(reactionContent(m))}`;
  }
  let quickTarget = $state<{ row: Row; left: number; top: number } | null>(null);
  const QUICK_VISIBLE = 5;
  const QUICK_CELL = 32;
  let quickHideTimer: ReturnType<typeof setTimeout> | undefined;
  const nearReactions = $derived([...new Set(allowedReactions ?? quickReactions($reactionPack.items))].slice(0, 10));

  function cancelQuickHide() {
    clearTimeout(quickHideTimer);
    quickHideTimer = undefined;
  }

  function clearQuick() {
    cancelQuickHide();
    quickTarget = null;
  }

  function scrollQuick(node: HTMLElement) {
    const wheel = (event: WheelEvent) => {
      if (event.ctrlKey || event.metaKey || node.scrollWidth <= node.clientWidth) return;
      const delta = Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
      if (!delta) return;
      event.preventDefault();
      event.stopPropagation();
      node.scrollLeft += event.deltaMode ? Math.sign(delta) * QUICK_CELL : delta;
    };
    node.addEventListener("wheel", wheel, { passive: false });
    return { destroy: () => node.removeEventListener("wheel", wheel) };
  }

  function focusQuick(event: KeyboardEvent) {
    const button = event.currentTarget as HTMLButtonElement;
    const next = event.key === "ArrowLeft" || event.key === "ArrowUp" ? button.previousElementSibling
      : event.key === "ArrowRight" || event.key === "ArrowDown" ? button.nextElementSibling : null;
    if (!(next instanceof HTMLButtonElement)) return;
    event.preventDefault();
    next.focus({ preventScroll: true });
    next.scrollIntoView({ block: "nearest", inline: "nearest" });
  }

  function hideQuick() {
    if (!quickTarget || quickHideTimer !== undefined) return;
    quickHideTimer = setTimeout(clearQuick, 160);
  }

  function hoverMessage(e: PointerEvent) {
    if (e.pointerType !== "mouse" || IS_MOBILE || e.buttons || selecting || menu.open || !nearReactions.length) return;
    if (performance.now() < fastUntil || document.documentElement.classList.contains("autoscrolling")) return;
    const target = e.target as Element;
    if (target.closest(".quick-react")) return;
    const bubble = target.closest<HTMLElement>(".bubble, .circle-wrap, .sticker-wrap");
    const id = bubble?.closest<HTMLElement>("[data-msg-id]")?.dataset.msgId;
    if (!bubble || !id || !messagesEl || !messagesEl.contains(bubble)) {
      if (quickTarget) hideQuick();
      return;
    }
    cancelQuickHide();
    if (quickTarget?.row.id === id) return;
    const row = shownRows.find((message) => message.id === id);
    if (!row || row.kind.type === "system" || row.kind.type === "date_separator") { clearQuick(); return; }

    const rect = bubble.getBoundingClientRect();
    const room = messagesEl.getBoundingClientRect();
    const width = 8 + Math.min(QUICK_VISIBLE, nearReactions.length) * QUICK_CELL;
    const left = Math.max(room.left + 4, Math.min(rect.right - width, room.right - width - 4));
    const top = rect.top - 37 >= room.top ? rect.top - 37 : rect.bottom - 4;
    quickTarget = {
      row,
      left: left - room.left,
      top: Math.min(top, room.bottom - 38) - room.top + messagesEl.scrollTop,
    };
  }
  $effect(() => {
    void $activeChat?.id;
    if (selecting || menu.open || !nearReactions.length) clearQuick();
    return clearQuick;
  });

  /** Context menu: show the whole reaction pack instead of the quick 8. */
  let reactAll = $state(false);
  let reactionPreview = $state<{ token: string; x: number; y: number } | null>(null);
  let reactionHoldTimer: ReturnType<typeof setTimeout> | undefined;
  let reactionHeld = false;
  let reactionStart: { x: number; y: number } | null = null;
  function startReactionPreview(e: PointerEvent, token: string) {
    if (e.button !== 0) return;
    clearTimeout(reactionHoldTimer);
    reactionHeld = false;
    reactionStart = { x: e.clientX, y: e.clientY };
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    reactionHoldTimer = setTimeout(() => {
      reactionHeld = true;
      reactionPreview = {
        token,
        x: Math.max(8, Math.min(window.innerWidth - 112, rect.left + rect.width / 2 - 48)),
        y: Math.max(8, rect.top - 108),
      };
    }, 450);
  }
  function moveReactionPreview(e: PointerEvent) {
    if (reactionStart && Math.hypot(e.clientX - reactionStart.x, e.clientY - reactionStart.y) > 10)
      stopReactionPreview();
  }
  function stopReactionPreview() {
    clearTimeout(reactionHoldTimer);
    reactionStart = null;
    reactionPreview = null;
  }
  function chooseReaction(row: Row, token: string) {
    if (reactionHeld) { reactionHeld = false; return; }
    reactTo(row, token);
  }
  /** Which pack the full reaction picker shows ("" = El Taller). */
  let reactTab = $state("");
  let reactionUnicode = $state<string[]>([]);
  let reactionPage = $state(100);
  $effect(() => {
    if (reactAll && reactTab === "__unicode__" && !reactionUnicode.length)
      void import("../emojiData").then((m) => { reactionUnicode = m.EMOJI_CATS.flatMap((cat) => cat[2].map((item) => item[0])); });
  });
  $effect(() => { void reactTab; reactionPage = 100; });
  $effect(() => { if (!menu.open) { reactAll = false; reactTab = ""; stopReactionPreview(); reactionHeld = false; } });
  let reactTokens = $derived(
    !reactAll ? (allowedReactions?.slice(0, 8) ?? quickReactions($reactionPack.items))
      : reactTab === "__unicode__" ? reactionUnicode.slice(0, reactionPage)
      : reactTab ? ($emojiPacks.find((p) => p.name === reactTab)?.items.map((i) => i.token) ?? [])
      : allowedReactions ?? ($reactionPack.items.length ? $reactionPack.items.map((i) => i.token) : quickReactions()),
  );

  /** Right-click a reaction: which pack it's from, and add that pack. */
  async function reactionInfo(e: MouseEvent, emoji: string) {
    e.preventDefault();
    e.stopPropagation();
    const src = reactionSource(emoji);
    if (!src) return;
    if (src.local) { showToast(tr("This reaction is from the “{title}” pack — you have it", { title: src.title })); return; }
    const ok = await askConfirm({
      title: tr("“{title}” emoji", { title: src.title }),
      text: tr("This reaction is from the “{title}” pack. Add the whole pack to your emoji?", { title: src.title }),
      ok: tr("Add pack"),
    });
    if (!ok) return;
    try {
      const r = await api.importPackViaServer(src.pack);
      await loadEmojiPacks();
      reactionPack.update((x) => ({ ...x }));
      showToast(tr("Added “{title}” ({n})", { title: r.pack_title, n: r.imported }));
    } catch (err) { showToast(String(err), 7000); }
  }

  /** The private "save to Saved Messages" reaction (⭐ by default). */
  let favEmoji = $derived($settings.favReaction ?? "⭐");
  async function saveToFavorites(row: Row, on: boolean) {
    if (!on) { showToast(tr("Removed the mark — the copy stays in Saved Messages")); return; }
    const it = forwardItemOf(row);
    if (!it) { showToast(tr("This message can't be saved (not downloaded)")); return; }
    const h = fwdHeader(it.author);
    try {
      if (it.kind === "text") await api.sendMessage("__saved__", h ? `[fwd:v1]${h}\n${it.text}` : it.text);
      else if (h || it.category) await api.forwardFile("__saved__", it.path, h, it.category);
      else await api.attachFile("__saved__", it.path);
      chats.set(await api.listChats());
      showToast(tr("Saved to Saved Messages"));
    } catch (e) { showToast(String(e)); }
  }

  function reactTo(row: Row, emoji: string) {
    if (favEmoji && emoji === favEmoji && $activeChat?.id !== "__saved__") {
      // Private: marks the message here and copies it to Saved Messages; the
      // other side never sees this reaction.
      const added = toggleMyReaction(reactionKey(row), emoji);
      void saveToFavorites(row, added);
      closeMenu();
      return;
    }
    if (allowedReactions && !allowedReactions.includes(emoji)) { closeMenu(); return; }
    const key = reactionKey(row);
    if (reactionLimitHit(key, emoji)) { closeMenu(); return; }
    const added = toggleMyReaction(key, emoji);
    const peer = $activeChat?.id;
    if (peer && $activeChat?.live) {
      void sendChatControl(peer, "[react:v1]" + JSON.stringify({ key, emoji, add: added })).catch(() => {});
    }
    closeMenu();
  }
  /** At most 5 different reactions from me on one message. */
  const MAX_MY_REACTIONS = 5;
  function reactionLimitHit(key: string, emoji: string): boolean {
    const mine = $reactions[key]?.mine ?? [];
    if (mine.includes(emoji) || mine.length < MAX_MY_REACTIONS) return false;
    showToast(tr("Up to {n} reactions on one message", { n: MAX_MY_REACTIONS }));
    return true;
  }
  function toggleChipReaction(row: Row, emoji: string) {
    const key = reactionKey(row);
    if (reactionLimitHit(key, emoji)) return;
    const added = toggleMyReaction(key, emoji);
    if (favEmoji && emoji === favEmoji) { void saveToFavorites(row, added); return; }
    const peer = $activeChat?.id;
    if (peer && $activeChat?.live) {
      void sendChatControl(peer, "[react:v1]" + JSON.stringify({ key, emoji, add: added })).catch(() => {});
    }
  }

  // ---- Save to your collection (Telegram's "Add to stickers / Save GIF") ----
  async function saveToCollection(row: Row, target: "stickers" | "gifs") {
    closeMenu();
    if (row.kind.type !== "file" || !row.kind.content.saved_at || !canExportMedia(row)) return;
    try {
      const n = await api.addMediaFiles(target, target === "stickers" ? "Saved stickers" : null, [row.kind.content.saved_at]);
      showToast(n ? (target === "gifs" ? "Saved to your GIFs" : "Added to “Saved stickers”") : "This file type can't be saved there");
    } catch (e) { showToast(`Could not save: ${e}`); }
  }
  /** Copy the custom emoji used in a message into "My emoji" (only ones we can see). */
  async function saveEmojiFromRow(row: Row) {
    closeMenu();
    const t = textOf(row) ?? "";
    const keys = [...t.matchAll(/\[ce:([^\]\s]+)\]/g)].map((m) => m[1]);
    const paths = keys.map((k) => emojiMap[k]?.url).filter(Boolean) as string[];
    // Asset URLs map back to library files; bundled ones aren't files, skip those.
    const files = keys.map((k) => libraryPathOf(k)).filter(Boolean) as string[];
    if (!files.length) { showToast(paths.length ? "You already have these emoji" : "You don't have these emoji packs yet"); return; }
    try {
      const n = await api.addMediaFiles("emoji", null, files);
      showToast(`Added ${n} emoji to “My emoji”`);
    } catch (e) { showToast(`Could not save: ${e}`); }
  }
  function libraryPathOf(key: string): string | null {
    return emojiMap[key]?.path ?? null;
  }

  // ---- Pins ----
  // Pins of this chat — of the open room in a group with rooms.
  let pinKey = $derived($activeChat?.id ? pinScope($activeChat.id, activeRoom?.id) : "");
  /** Pinned rows shown here (newest first): ids found among this room's rows. */
  let pinnedRows = $derived.by(() => {
    if (!pinKey) return [] as Row[];
    const ids = pinnedIds(pinKey, $pins);
    const byId = new Map(rows.map((r) => [r.id, r]));
    return ids.map((id) => byId.get(id)).filter((r): r is Row => !!r);
  });
  /** Which pin the bar shows; a tap on it goes to the next one (older). */
  let pinAt = $state(0);
  let pinListOpen = $state(false);
  let pinGesture: {id:number;x:number;y:number;t:number}|null = null;
  let suppressPinTap = false;
  $effect(() => { void pinKey; pinAt = 0; pinListOpen = false; });
  $effect(() => { if (lockedNow || !$activeChat) pinListOpen = false; });
  $effect(() => { if (pinListOpen) return onBack(() => {pinListOpen=false;}); });
  function showPinList(el: HTMLDialogElement) { el.showModal(); return {destroy(){if(el.open)el.close();}}; }
  function pinDown(e: PointerEvent) {
    if (!e.isPrimary || e.button !== 0) return;
    suppressPinTap = false;
    pinGesture = {id:e.pointerId,x:e.clientX,y:e.clientY,t:e.timeStamp};
    try { (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId); } catch { /* pointer ended */ }
  }
  function pinUp(e: PointerEvent) {
    const g=pinGesture;pinGesture=null;
    if(!g || g.id!==e.pointerId)return;
    if(pinnedRows.length>1 && (e.timeStamp-g.t>350 || e.clientY-g.y>26)) {
      suppressPinTap=true;
      // Open after the pointer's click has completed; never activate a list
      // item with the same gesture that triggered the list.
      const scope = pinKey;
      setTimeout(()=> {if(scope === pinKey && !lockedNow && pinnedRows.length>1) pinListOpen=true;},0);
    }
  }
  let pinned = $derived(pinnedRows.length ? pinnedRows[Math.min(pinAt, pinnedRows.length - 1)] : null);
  let pinnedSet = $derived(new Set(pinnedRows.map((r) => r.id)));
  function pinRow(row: Row) {
    if (pinKey) pinMessage(pinKey, row.id);
    pinAt = 0;
    closeMenu();
  }
  function unpin(row?: Row | null) {
    const target = row ?? pinned;
    if (pinKey && target) unpinMessage(pinKey, target.id);
  }
  // Jump to a message (calendar, search results elsewhere…).
  onMount(() => {
    const onJump = async (e: Event) => {
      const id = (e as CustomEvent<string>).detail;
      if (!id || !messagesEl) return;
      await ensureShown(id);
      const el = messagesEl.querySelector(`[data-id="${id}"]`) as HTMLElement | null;
      el?.scrollIntoView({ behavior: compositedMotionMs(100) ? "smooth" : "instant", block: "center" });
      el?.classList.add("flash");
      setTimeout(() => el?.classList.remove("flash"), 1400);
    };
    const onMessageLink = async(e:Event) => {
      const d=(e as CustomEvent<MessageJump>).detail;
      const turn=++messageLinkSequence;
      const valid=()=>turn===messageLinkSequence&&!!d?.valid()&&d.owner===profileAccountKey()&&d.chatId===$activeChat?.id&&!lockedNow&&!protectedChat&&!activeGroup?.settings.protected_content&&!$chatLocks[d.chatId];
      if(!valid())return d?.done(false);
      // Cancel automatic bottom pin/history prepends while expanding this one
      // target. On narrow screens a newly opened pane also has a transition;
      // position the actual scroller, not the outer document.
      messageLinkPositioning=true;followsLatest=false;letGo();clearTimeout(trimTimer);cancelAnimationFrame(pinFrame);pinFrame=0;
      const frame=()=>new Promise<void>(ok=>requestAnimationFrame(()=>ok()));
      try {
        if(d.roomId){const room=textRooms.find(r=>r.id===d.roomId);if(!room)return d.done(false);if(activeRoom?.id!==room.id)pickRoom(room);}
        await tick();if(!valid())return d.done(false);
        const target=rows.find(r=>membersOf(r).some(m=>m.id===d.messageId&&messageLinkable(m)));
        if(!target||!messagesEl)return d.done(false);
        await ensureShown(target.id);await tick();await frame();await frame();
        if(!valid()||!rows.some(r=>r.id===target.id&&membersOf(r).some(m=>m.id===d.messageId&&messageLinkable(m))))return d.done(false);
        const pane=messagesEl,el=pane?.querySelector<HTMLElement>(`[data-id="${CSS.escape(target.id)}"]`);
        if(!el||!pane)return d.done(false);
        let positioned=false;
        for(let retry=0;retry<4&&valid()&&pane===messagesEl;retry++){
          const r=el.getBoundingClientRect(),p=pane.getBoundingClientRect();
          pane.scrollTo({top:pane.scrollTop+r.top-p.top-(pane.clientHeight-r.height)/2,behavior:"instant"});
          await frame();const rr=el.getBoundingClientRect(),pp=pane.getBoundingClientRect();
          if(rr.bottom>pp.top+1&&rr.top<pp.bottom-1){positioned=true;break;}
        }
        if(!positioned||!valid()||pane!==messagesEl)return d.done(false);
        scrolledUp=pane.scrollHeight-pane.scrollTop-pane.clientHeight>pane.clientHeight*.9;
        el.classList.remove("flash");void el.offsetWidth;el.classList.add("flash");setTimeout(()=>el.classList.remove("flash"),1400);
        d.done(true);
      } finally {if(turn===messageLinkSequence){messageLinkPositioning=false;followsLatest=false;letGo();clearTimeout(trimTimer);}}
    };
    window.addEventListener("aqua:jump", onJump);
    window.addEventListener("aqua:message-link",onMessageLink);
    return () => {window.removeEventListener("aqua:jump", onJump);window.removeEventListener("aqua:message-link",onMessageLink);};
  });

  async function scrollToPinned(row: Row | null = pinned, cycle = true) {
    if (!row || !messagesEl || lockedNow) return;
    const id = row.id, scope = pinKey;
    await ensureShown(id);
    if (scope !== pinKey || lockedNow) return;
    const el = messagesEl.querySelector(`[data-id="${CSS.escape(id)}"]`);
    el?.scrollIntoView({ behavior: compositedMotionMs(100) ? "smooth" : "instant", block: "center" });
    el?.classList.remove("flash");
    void (el as HTMLElement | null)?.offsetWidth;
    el?.classList.add("flash");
    setTimeout(() => el?.classList.remove("flash"), 1400);
    if (cycle && pinnedRows.length > 1) pinAt = (pinnedRows.findIndex(p=>p.id===id) + 1) % pinnedRows.length;
  }

  /** One readable line for a message: the pinned bar, quotes, previews.
   *  Boards, events, docs… are shown by their titles, not as their JSON. */
  function previewLine(m: ChatMessage): string {
    const k = m.kind;
    if (k.type === "file") {
      const c = k.content;
      const cap = c.caption?.split("\n")[0]?.trim();
      const rk = renderKind(c);
      if (rk === "once") return `① ${tr("View-once media")}`;
      const icon = rk === "image" ? "🖼️" : rk === "video" ? "📹" : rk === "gif" ? "🎞️" : rk === "sticker" ? "🎨" : rk === "voice" ? "🎙️" : rk === "circle" ? "⏺️" : "📎";
      if (rk === "sticker") return `${icon} ${tr("Sticker")}`;
      return `${icon} ${cap || (rk === "image" ? tr("Photo") : rk === "video" ? tr("Video") : rk === "voice" ? tr("Voice message") : rk === "circle" ? tr("Video message") : c.name)}`;
    }
    if (k.type === "poll") return `📊 ${k.content.question}`;
    const t = textOf(m) ?? "";
    const sp = /^\[([a-z]+):v\d+\](\{.*)$/s.exec(t);
    if (sp) {
      const icons: Record<string, string> = { board: "🗂️", event: "📅", tasks: "☑️", doc: "📄", capsule: "✉️", poll: "📊", game: "🎮", status: "•" };
      let title = "";
      try { const j = JSON.parse(sp[2]); title = String(j.title ?? j.t ?? j.q ?? ""); } catch { /* not ours */ }
      return `${icons[sp[1]] ?? "▫️"} ${title || tr(sp[1] === "capsule" ? "Sealed message" : sp[1] === "board" ? "Board" : sp[1] === "event" ? "Event" : sp[1] === "tasks" ? "Checklist" : sp[1] === "doc" ? "Document" : "Message")}`;
    }
    return t.split("\n")[0].replace(/:[a-z0-9_]+\/[^\s:]+:/gi, "◆").slice(0, 200) || tr("Message");
  }

  // ---- Read receipts (chat-level "seen") ----
  // Which of my messages the peer has seen: the last one of mine that was
  // there when their "seen" came (chat → message id; "*" = everything up to
  // then, for a chat that wasn't open). Kept, so the double ticks don't go
  // back to single after my next message or a restart.
  const SEEN_MARK = "aqua.seenMark.v1";
  let seenMark = $state<Record<string, string>>((() => { try { return JSON.parse(localStorage.getItem(SEEN_MARK) || "{}"); } catch { return {}; } })());
  function setSeenMark(chat: string, id: string) {
    seenMark = { ...seenMark, [chat]: id };
    try { localStorage.setItem(SEEN_MARK, JSON.stringify(seenMark)); } catch { /* storage blocked */ }
  }
  function lastMineId(): string | undefined {
    for (let i = rows.length - 1; i >= 0; i--) if (rows[i].outgoing && rows[i].id) return rows[i].id;
    return undefined;
  }
  // A "seen" that came while the chat was closed: pin it to my last message now.
  $effect(() => {
    const id = $activeChat?.id;
    if (!id || untrack(() => seenMark[id]) !== "*") return;
    const last = lastMineId();
    if (last) untrack(() => setSeenMark(id, last));
  });
  /** Position of the seen mark among the rows (-1: none / older than these). */
  let seenIdx = $derived.by(() => {
    const mark = seenMark[$activeChat?.id ?? ""];
    if (!mark) return -1;
    if (mark === "*") return rows.length;
    return rows.findIndex((r) => r.id === mark);
  });
  let seenIds = $derived.by(() => {
    const out = new Set<string>();
    for (let i = 0; i <= Math.min(seenIdx, rows.length - 1); i++) if (rows[i].outgoing && rows[i].id) out.add(rows[i].id!);
    return out;
  });
  /** My messages followed by a message of theirs: they've seen those, even
   *  with read receipts off on their side (a reply means "read"). */
  let answeredIds = $derived.by(() => {
    const out = new Set<string>();
    const list = rows;
    let answered = false;
    for (let i = list.length - 1; i >= 0; i--) {
      const m = list[i];
      if (!m.outgoing) answered = true;
      else if (answered) out.add(m.id);
    }
    return out;
  });

  // Tell the peer we've seen their messages when we open/scroll a live
  // chat that has incoming messages.
  $effect(() => {
    const chat = $activeChat;
    void $activeMessages.length;
    if (chat?.live && !chat.id.startsWith("grp_") && !$ghost.noReadReceipts && !$noReceiptChats.has(chat.id) && !lockedNow && $activeMessages.some((m) => m.from !== "me")) {
      void api.sendControl(chat.id, "[seen:v1]{}");
    }
  });

  // Insert custom-emoji tokens pushed from the emoji picker.
  $effect(() => {
    const tok = $insertToComposer;
    if (tok) untrack(() => {
      // Insert at the caret (Telegram behaviour), shown as a picture.
      if (tok.startsWith("[ce:") && !emojiMap[tok.slice(4, -1)]) void loadEmojiMap();
      if (composerEl) composerEl.insert(tok); else text += tok;
    });
  });

  // Share our presence (status / now-playing) with a chat when we open it.
  let presenceSentFor = "";
  $effect(() => {
    const chat = $activeChat;
    if (chat?.live && chat.id !== presenceSentFor) {
      presenceSentFor = chat.id;
      broadcastPresenceTo(chat.id);
    }
  });
</script>

{#snippet msgFlags(m: ChatMessage)}
  {#if m.meta?.via}<span class="mflag via" title={$t(m.meta.via === "bt" ? "Came over Bluetooth, without the internet" : "Came over the local network, without the internet")}>{m.meta.via === "bt" ? "BT" : "LAN"}</span>{/if}
  {#if m.meta?.deleted}<span class="mflag del" title={$t("Deleted by the sender — kept on this device")}>{$t("deleted")}</span>{/if}
  {#if !isChannel && m.meta?.edits?.length}<span class="mflag pen" role="img" aria-label={$t("edited")} title={$t("Earlier versions:") + "\n" + m.meta.edits.join("\n— ")}><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg></span>{/if}
{/snippet}

{#snippet statusTick(outgoing: boolean, id?: string, m?: Row)}
  {#if isChannel && m}
    <!-- Telegram's channel post: "👁 14  author, 22:29" in one line, inside
         the post. The time comes first in the markup, so these go before it. -->
    {@const vk = reactionKey(m)}
    {@const nv = Math.max($viewCounts[$activeChat?.id ?? ""]?.[vk] ?? 0, $channelStats[$activeChat?.id ?? ""]?.[vk]?.n ?? 0)}
    <span class="pm-views"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M1 12s4-7 11-7 11 7 11 7-4 7-11 7S1 12 1 12z"/><circle cx="12" cy="12" r="3"/></svg>{nv}</span>
    {@const signed = activeGroup?.settings.sign_messages && m.from}
    {@const editors = m.meta?.editor_signatures ?? []}
    {@const details = isAdmin(activeGroup, myUsername) && m.meta?.edit_audit?.some(e => Date.now() - e.at * 1000 < 86_400_000)}
    {#if signed || details}
      <span class="pm-sign">
        {#if signed}
          {@const account = m.from === "me" ? myUsername : m.from}
          {@const name = $peerCards[account]?.display_name || account}
          {#if activeGroup?.settings.show_authors}
            <button class="signature-link signature-name" title={name} onclick={() => openProfile(account)}>{name}</button>
          {:else}<span class="signature-name" title={name}>{name}</span>{/if}
          {#if editors.length || details}·{/if}
        {/if}
        {#if details}
          <button type="button" class="edit-audit" title={$t("Edit details")} aria-label={$t("Edit details")} onclick={() => audit = m.meta ?? null}>{$t("edited")}</button>
        {:else if signed && editors.length}
          {$t("edited")}
        {/if}
        {#if signed}
          {#each editors as editor (editor)}
            {@const name = $peerCards[editor]?.display_name || editor}
            {#if activeGroup?.settings.show_authors}<button class="signature-link signature-name" title={name} onclick={() => openProfile(editor)}>{name}</button>
            {:else}<span class="signature-name" title={name}>{name}</span>{/if}
          {/each}
        {/if}
      </span>
    {/if}
  {/if}
  {#if outgoing}
    {@const rd = id !== undefined && (seenIds.has(id) || answeredIds.has(id))}
    {#key rd}<span class="rr" class:read={rd} in:scaleIn={{ start: 0.5, duration: motionMs(240), easing: backOut }}>{@html rd ? icons.checkDouble : icons.tick}</span>{/key}
  {/if}
{/snippet}

{#snippet msgBody(str: string)}
  {#if hasMarkup(str)}
    <Markup src={str} resolveEmoji={(k) => emojiMap[k]} compact />
    {#if $settings.linkPreviews}
      {@const link = linksIn(str)[0]}
      {#if link}<LinkPreview url={link} />{/if}
    {/if}
  {:else}
    {@render richText(str)}
  {/if}
{/snippet}

{#snippet richText(str: string)}
  {#each richParts(str) as part}
    {#if part.t === "text"}{#if $emojiStyle === "system"}{part.v}{:else}{#each emojiRuns(part.v) as run}{#if run.emoji}<span class="styled-emoji"><EmojiArt token={run.text} /></span>{:else}{run.text}{/if}{/each}{/if}{:else if emojiMap[part.key]}<span class="inline-emoji" title={ceFallback(part.key)}><AnimatedMedia emoji src={emojiMap[part.key].url} mime={emojiMap[part.key].mime} alt={ceFallback(part.key)} play="auto" /></span>{:else}{ceFallback(part.key)}{/if}
  {/each}
{/snippet}

{#snippet roomIcon(r: Room)}
  {#if r.emoji}<span class="room-ic">{r.emoji}</span>
  {:else if r.color}<span class="room-ic tint" style:--tint={r.color}>{r.name.charAt(0).toUpperCase()}</span>
  {:else}<span class="room-ic">{r.kind === "voice" ? "🔊" : "#"}</span>{/if}
{/snippet}

<main class="active-chat" bind:this={chatRoot} class:phone={IS_MOBILE} class:themed={!!chatLook} style={chatLook} class:with-rooms={rooms.length > 0} class:voice-on={fullVoice} class:voice-chat={fullVoice && voiceChat}>
  {#if !$activeChat}
    <Welcome />
  {:else}
    {#if $statsFor === $activeChat.id && amChanAdmin && activeGroup}
      <ChannelStats gid={$activeChat.id} subscribers={activeGroup.members.length} posts={statPosts} />
    {/if}
    {#if lockedNow}
      <div class="lock-gate">
        <div class="lg-card">
          <div class="lg-ic">{@html icons.lock}</div>
          <b>{$t("This chat is locked")}</b>
          <span class="lg-sub">{$t("Enter its password to open it.")}</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input class="lg-in" class:err={lockErr} type="password" autocomplete="off" autofocus placeholder={$t("Password")}
            bind:value={lockPass} oninput={() => (lockErr = false)} onkeydown={(e) => { if (e.key === "Enter") void tryUnlock(); }} />
          {#if lockErr}<span class="lg-err">{$t("Wrong password")}</span>{/if}
          {#if $chatLocks[$activeChat.id]?.hint}<span class="lg-hint">{$t("Hint")}: {$chatLocks[$activeChat.id].hint}</span>{/if}
          <button class="lg-btn" onclick={tryUnlock} disabled={lockBusy || !lockPass}>{lockBusy ? "…" : $t("Unlock")}</button>
          {#if bioForChat}
            <button class="lg-bio" onclick={bioUnlock} aria-label={$t("Unlock with fingerprint")}>
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M12 11v3a8 8 0 0 1-1.5 4.7M8.5 7.7A5 5 0 0 1 17 11v1.5M7 11a5 5 0 0 1 .3-1.7M14.6 20.4A12 12 0 0 0 16 15M4 15.5A12 12 0 0 0 5 11a7 7 0 0 1 12.2-4.7M20 13a19 19 0 0 1-.7 4.5M9.7 21a12 12 0 0 1 .3-1.5"/></svg>
              {$t("Fingerprint")}
            </button>
          {/if}
        </div>
      </div>
    {/if}
    {#if rooms.length && activeGroup}
      {#if roomsOpen}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="rooms-veil" onclick={() => (roomsOpen = false)}></div>
      {/if}
      <nav class="rooms" class:open={roomsOpen} inert={!roomsOpen && !!roomOverlayNow} aria-label={$t("Rooms")}>
        <button class="rooms-head" onclick={() => { roomsOpen = false; openChatInfo(); }} title={$t("Group settings")}>
          {#if $avatars[activeGroup.id]}<ProfileMedia class="rh-ava" url={$avatars[activeGroup.id]} />{:else}<span class="rh-ava" style:background={activeGroup.gradient}>{activeGroup.title.charAt(0).toUpperCase()}</span>{/if}
          <span class="rh-name">{activeGroup.title}</span>
          <span class="rh-chev">⌄</span>
        </button>
        <div class="rooms-list">
          <div class="rooms-cat">{$t("Text rooms")}</div>
          {#each textRooms as r (r.id)}
            {@const n = roomUnread(r)}
            <button class="room" class:active={activeRoom?.id === r.id} class:unread={n > 0} class:muted={isRoomMuted(r)} onclick={() => { pickRoom(r); roomsOpen = false; }} oncontextmenu={(e) => openRoomMenu(e, r)} title={r.topic ?? ""}>
              {@render roomIcon(r)}<span class="room-name">{r.name}</span>
              {#if r.readonly}<span class="room-lock" title={$t("Only admins write here")}>🔒</span>{/if}
              {#if n > 0}<span class="room-badge">{n > 99 ? "99+" : n}</span>{/if}
            </button>
          {/each}
          {#if rooms.some((r) => r.kind === "voice")}
            <div class="rooms-cat">{$t("Voice rooms")}</div>
            {#each rooms.filter((r) => r.kind === "voice") as r (r.id)}
              {@const live = $activeGroupCalls[activeGroup.id]}
              <button class="room voice" class:active={fullVoice && voiceView[activeGroup.id] === r.id} onclick={() => { pickRoom(r); roomsOpen = false; }} oncontextmenu={(e) => openRoomMenu(e, r)} title={r.topic ?? ""}>
                <span class="room-ic">{r.emoji ?? "🔊"}</span><span class="room-name">{r.name}</span>
              </button>
              {#if live?.users?.length}
                <div class="room-people">
                  {#each live.users.slice(0, 8) as u (u)}<span class="rp">{#if $avatars[u]}<img src={$avatars[u]} alt="" />{:else}<b class="rp-l">{u.charAt(0).toUpperCase()}</b>{/if}<i>{u}</i></span>{/each}
                </div>
              {/if}
            {/each}
          {/if}
        </div>
      </nav>
      {#each roomMenu ? [roomMenu] : [] as rm (rm)}
        {@const r = rm.r}
        <div class="room-menu" role="menu" style:left="{rm.x}px" style:top="{rm.y}px">
          <div class="rm-head">{@render roomIcon(r)}<b>{r.name}</b></div>
          {#if r.kind === "text"}
            <button role="menuitem" onclick={() => { markRoomRead(r); roomMenu = null; }}>✓ {$t("Mark as read")}</button>
          {/if}
          <button role="menuitem" onclick={() => { toggleRoomMute(r); roomMenu = null; }}>{isRoomMuted(r) ? "🔔" : "🔕"} {$t(isRoomMuted(r) ? "Unmute room" : "Mute room")}</button>
          <button role="menuitem" onclick={() => { void navigator.clipboard?.writeText(r.name); roomMenu = null; showToast(tr("Copied")); }}>⧉ {$t("Copy name")}</button>
          {#if canEditRooms}
            <div class="rm-sep"></div>
            <button role="menuitem" onclick={() => { const g = activeGroup!.id; roomMenu = null; openGroupPanel(g, { page: "room-edit", room: r.id }); }}>⚙ {$t("Room settings")}</button>
            {#if rolesOn(activeGroup)}
              <button role="menuitem" onclick={() => { const g = activeGroup!.id; roomMenu = null; openGroupPanel(g, { page: "room-perms", room: r.id }); }}>🛡 {$t("Room permissions")}</button>
            {/if}
            <button role="menuitem" class="danger" onclick={() => { roomMenu = null; void deleteRoomQuick(r); }}>🗑 {$t("Delete room")}</button>
          {/if}
        </div>
      {/each}
    {/if}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    {#snippet ttlPanel(cid: string)}
      <div class="ttl-h">{$t("Auto-delete messages")}</div>
      <div class="ttl-opts">
        {#each TTL_PRESETS as v (v)}
          <button role="menuitemradio" aria-checked={chatTtl === v} class:on={chatTtl === v} disabled={!ttlEditable} onclick={() => setTtl(v)}>{ttlLabel(v)}</button>
        {/each}
      </div>
      <div class="ttl-note">{ttlEditable ? $t("New messages disappear for everyone in the chat after this time. Messages already here stay.") : $t("Only admins can change the timer.")}</div>
      {#if !isGroup}
        <div class="ttl-sep"></div>
        <button class="ttl-toggle" role="menuitemcheckbox" aria-checked={!$noReceiptChats.has(cid)} onclick={() => setReceipts(cid, $noReceiptChats.has(cid))}>
          <span class="ttl-tt"><b>{$t("Read receipts")}</b><span>{$noReceiptChats.has(cid) ? $t("Off — they won't see when you've read their messages") : $t("On — they see ✓✓ when you open the chat")}</span></span>
          <span class="ttl-sw" class:on={!$noReceiptChats.has(cid) && !$ghost.noReadReceipts}></span>
        </button>
        {#if $ghost.noReadReceipts}<div class="ttl-note">{$t("Ghost mode is on: no read receipts are sent anywhere.")}</div>{/if}
      {/if}
    {/snippet}
    <header
      bind:this={headerEl}
      class="chat-header"
      class:under-sel={selecting}
      class:clickable={$activeChat.id !== "__saved__" && $activeChat.id !== "__replies__"}
      onclick={(e) => {
        // The whole bar opens the chat / channel / profile info, except
        // the action buttons on the right and other real controls.
        const t = e.target as HTMLElement;
        if (t.closest(".chat-actions, .hm-drop, .back-btn, .verified-btn, .e2ee-btn, a")) return;
        openChatInfo();
      }}
      title={$t(isGroup || $activeChat.id.startsWith("__") ? "Info & settings" : "Profile & privacy")}
    >
      <button class="back-btn" onclick={() => backToList()} title={$t("Back")} aria-label={$t("Back to chats")}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"/></svg>
      </button>
      <div class="chat-identity">
      {#if isGroup && activeGroup}
        <button class="avatar sz-40 avatar-btn" class:ava-grp={!$activeChat.channel} class:ava-chan={$activeChat.channel} style="--gradient: {$activeChat.gradient}" title="Group info & settings">
          {$activeChat.letter}
          {#if $avatars[$activeChat.id]}<ProfileMedia class="ava-img" url={$avatars[$activeChat.id]} />{/if}
        </button>
      {:else}
        <button type="button" class="avatar sz-40 avatar-btn" aria-label={$t("Info & settings")} class:online={chatOnline($activeChat, $peerPresence, $presenceNow)} style="--gradient: {$activeChat.gradient}">
          {$activeChat.letter}
          {#if $avatars[$activeChat.id]}<ProfileMedia class="ava-img" url={$avatars[$activeChat.id]} />{/if}
        </button>
      {/if}
      <div class="peer-info">
        <h1 class="peer-name">
          {#if isGroup && activeGroup}
            {#if activeRoom}
              <button class="room-switch" aria-expanded={roomOverlayNow ? roomsOpen : undefined} onclick={(e) => { e.stopPropagation(); roomsOpen = !roomsOpen; }} oncontextmenu={(e) => { e.stopPropagation(); openRoomMenu(e, activeRoom!); }} title={activeRoom.topic ?? $t("Rooms")}>{activeRoom.emoji ?? "#"} {activeRoom.name}</button>
            {/if}
            <span class="group-name-btn" class:dim={!!activeRoom}>{$activeChat.name}</span>
          {:else}
            <span class="pn-text">{$activeChat.name}</span>{#if $peerCards[$activeChat.id]?.verified}<OfficialMark size={17} />{/if}{#if $peerCards[$activeChat.id]?.star != null}<StarMark kind={$peerCards[$activeChat.id]?.star ?? 0} size={17} />{/if}<EmojiStatus token={emojiStatusOf($peerCards, $activeChat.id)} size={18} zoom />
            {#if $clans[$activeChat.id]}<span class="hdr-clan"><ClanTag tag={$clans[$activeChat.id]} /></span>{/if}
          {/if}
          {#if e2eePeer}
            <button class="verified-btn key-sun sun-{sun}" onclick={openPeerFingerprint}
              title={$t(sun === "both" ? "Key verified by both of you" : sun === "mine" ? "You verified the key — waiting for {name}" : sun === "changed" ? "Key changed — check again" : "Verify key", { name: $activeChat.name })}
              aria-label={$t("Verify key")}>
              {#if sun === "both"}
                <!-- Whole sun: both compared the code. -->
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="12" cy="12" r="4.6" fill="currentColor"/><path d="M12 2.5v2.4M12 19.1v2.4M2.5 12h2.4M19.1 12h2.4M5.3 5.3l1.7 1.7M17 17l1.7 1.7M5.3 18.7 7 17M17 7l1.7-1.7"/></svg>
              {:else}
                <!-- Half a sun rising: compare the code (filled once I did). -->
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M7 17a5 5 0 0 1 10 0z" fill={sun === "mine" ? "currentColor" : "none"}/><path d="M3 20h18M12 6.5v2.4M4.6 10.6l1.7 1.7M19.4 10.6l-1.7 1.7M2.5 17h1.8M19.7 17h1.8"/>{#if sun === "changed"}<path d="M12 12.6v1.6"/>{/if}</svg>
              {/if}
            </button>
          {:else if $activeChat.verified}
            <span class="verified-badge" title={$t("Official")}>{@html icons.verified}</span>
          {/if}
        </h1>
        {#if $peerPresence[$activeChat.id]?.listening?.title}
          {@const np = $peerPresence[$activeChat.id].listening}
          <a class="now-playing" href={np?.url || undefined} target="_blank" rel="noopener" title={np?.url ? "Open" : ""}>
            <span class="np-note">♪</span>
            <span class="np-text">{np?.title}{#if np?.artist} — {np?.artist}{/if}</span>
          </a>
        {:else if $peerPresence[$activeChat.id]?.status}
          <div class="peer-custom-status">{$peerPresence[$activeChat.id].status}</div>
        {/if}
        <div class="peer-status">
          {#if isGroup && activeGroup}
            {#if typingPeers.has($activeChat.id) && typingWho[$activeChat.id]}
              <span class="typing-ind" in:fade={{ duration: motionMs(160) }}>{typingWho[$activeChat.id]} {$t("typing")}<span class="tdots" aria-hidden="true"><i></i><i></i><i></i></span></span>
              <span class="sep">·</span>
            {/if}
            {#if activeRoom}<span class="grp-title-m">{$activeChat.name}</span>{/if}
            {#if activeRoom?.topic}
              <span class="room-topic" title={activeRoom.topic}>{activeRoom.topic}</span>
              <span class="sep">·</span>
            {/if}
            <span class="group-sub">
              {$tn(activeGroup.members.length, activeGroup.kind === "channel" ? "subscriber" : "member")}
            </span>
            {#if activeGroup.settings.ends_at}
              {@const left = activeGroup.settings.ends_at - Date.now()}
              <span class="sep">·</span>
              <span class="event-room" class:ended={left <= 0}>⏳ {left <= 0 ? $t("event over") : left < 3_600_000 ? tr("ends in {n} min", { n: Math.max(1, Math.round(left / 60_000)) }) : left < 86_400_000 ? tr("ends in {n} h", { n: Math.round(left / 3_600_000) }) : tr("ends in {n} d", { n: Math.round(left / 86_400_000) })}</span>
            {/if}
            <span class="sep">·</span>
            <span class="e2ee">{@html icons.lock} encrypted</span>
          {:else}
          {#if typingPeers.has($activeChat.id)}
            <span class="typing-ind" in:fade={{ duration: motionMs(160) }}>{$t("typing")}<span class="tdots" aria-hidden="true"><i></i><i></i><i></i></span></span>
            <span class="sep">·</span>
          {:else if $peerPresence[$activeChat.id]?.activity?.[0] && peerStatus($peerPresence[$activeChat.id], $presenceNow) !== "offline"}
            {@const a = $peerPresence[$activeChat.id].activity![0]}
            <span class="activity-ind" title={a.details ? `${a.details}${a.state ? " — " + a.state : ""}` : a.name}>{activityVerb(a)} <b>{a.name}</b>{#if a.details}: {a.details}{/if}</span>
            <span class="sep">·</span>
          {:else if chatOnline($activeChat, $peerPresence, $presenceNow)}
            {@const st = peerStatus($peerPresence[$activeChat.id], $presenceNow)}
            <!-- The avatar already has the status dot: words only here. -->
            <span>{$t(st === "idle" ? "away" : st === "dnd" ? "do not disturb" : "online")}</span>
            <span class="sep">·</span>
          {/if}
          {#if nearbyVia($meshStatus, $activeChat.id)}
            {@const nv = nearbyVia($meshStatus, $activeChat.id)}
            <span class="near-badge" title={$t("Nearby: messages go directly, without the internet")}>{nv === "bt" ? "BT" : "LAN"}</span>
            <span class="sep">·</span>
          {/if}
          {#if $activeChat.live && !$activeChat.has_lock}
            <span class="bot-badge">{$t("🤖 bot · not encrypted")}</span>
          {:else}
            <button class="e2ee e2ee-btn" onclick={openPeerFingerprint} title={$t("Verify key")}>{@html icons.lock} {$t(keyCheck === "verified" ? "encrypted · key verified" : "end-to-end encrypted")}</button>
          {/if}
          {#if $contacts && $activeChat && getContact($activeChat.id)?.phone}
            <span class="sep">·</span>
            <span class="phone" title={$t("Phone from your contact book")}>{getContact($activeChat.id)?.phone}</span>
          {/if}
          {#if $contacts && $activeChat && getContact($activeChat.id)?.full_name}
            <span class="sep">·</span>
            <span class="username" title={$t("Server username")}>@{$activeChat.id}</span>
          {/if}
          {/if}
        </div>
      </div>
      </div>
      <div class="chat-actions">
        {#if feedAllowed && $activeChat && !phoneUI}
          <!-- Feed / chat view of a channel in one tap (exteraGram's "Feed"); phones, subscribers only. -->
          <button class="icon-btn" class:active={feedView} title={$t(feedView ? "Chat view" : "Feed view")} aria-pressed={feedView}
            onclick={() => $activeChat && setFeedView($activeChat.id, !feedView)}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{#if feedView}<path d="M4 6h10M4 12h16M4 18h12"/>{:else}<rect x="3" y="3" width="18" height="8" rx="2"/><rect x="3" y="13" width="18" height="8" rx="2"/>{/if}</svg>
          </button>
        {/if}
        {#if !phoneUI}
          <button class="icon-btn" class:active={searchOpen} title={$t("Search in chat")} onclick={() => (searchOpen ? closeSearch() : openSearch())}>{@html icons.search}</button>
        {/if}
        {#if callChoices.length}
          <div class="ttl-wrap hdr-menu">
            <button class="icon-btn call-btn" class:active={callMenu} class:live={callChoices.some((c) => c.on)} title={$t("Call")} aria-label={$t("Call")} aria-haspopup="menu" aria-expanded={callMenu}
              onclick={() => { callMenu = !callMenu; toolsMenu = false; ttlMenu = false; }}>{@html icons.phone}{#if !phoneUI}<span class="hm-caret"></span>{/if}</button>
            {#if callMenu && !phoneUI}
              <div class="ttl-pop hm-pop" role="menu" tabindex="-1">
                {#each callChoices as c (c.id)}
                  <button class="hm-item" class:on={c.on} role="menuitem" onclick={() => { callMenu = false; c.run(); }}><span class="hm-ic">{@html c.icon}</span><span class="hm-tx"><b>{c.label}</b>{#if c.sub}<small>{c.sub}</small>{/if}</span></button>
                {/each}
              </div>
            {/if}
          </div>
        {/if}
        {#if toolItems.length}
          {@const cid = $activeChat.id}
          <div class="ttl-wrap hdr-menu">
            <button class="icon-btn ttl-btn" class:active={toolsMenu || ttlMenu} class:on={chatTtl > 0} title={$t(phoneUI ? "More" : "Tools")} aria-label={$t(phoneUI ? "More" : "Tools")} aria-haspopup="menu" aria-expanded={toolsMenu}
              onclick={() => { if (ttlMenu) { ttlMenu = false; return; } toolsMenu = !toolsMenu; callMenu = false; }}>
              {#if phoneUI}
                <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><circle cx="12" cy="5" r="1.7"/><circle cx="12" cy="12" r="1.7"/><circle cx="12" cy="19" r="1.7"/></svg>
              {:else}
                {@html IC.tools}
              {/if}
              {#if chatTtl}<span class="ttl-badge">{ttlShort(chatTtl)}</span>{/if}
            </button>
            {#if toolsMenu && !phoneUI}
              <div class="ttl-pop hm-pop" role="menu" tabindex="-1">
                {#each toolItems as it (it.id)}
                  <button class="hm-item" class:on={it.on} role="menuitem" onclick={() => { toolsMenu = false; it.run(); }}><span class="hm-ic">{@html it.icon}</span><span class="hm-tx"><b>{it.label}</b>{#if it.sub}<small>{it.sub}</small>{/if}</span></button>
                {/each}
              </div>
            {/if}
            {#if ttlMenu && !phoneUI}
              <div class="ttl-pop" role="menu" tabindex="-1">
                {@render ttlPanel(cid)}
              </div>
            {/if}
          </div>
        {/if}
        {#if !phoneUI}
          <!-- Phones: the header itself opens the chat info (and its media). -->
          <button class="icon-btn" title={$t("Shared media & files")} onclick={toggleSharedMedia}>{@html icons.info}</button>
        {/if}
      </div>
      {#if phoneUI && (callMenu || toolsMenu || ttlMenu)}
        <div class="ttl-wrap hm-drop" role="menu" tabindex="-1" data-motion transition:fade={{ duration: compositedMotionMs(120) }}>
          {#if ttlMenu}
            <div class="hm-drop-ttl">{@render ttlPanel($activeChat.id)}</div>
          {:else}
            {#each callMenu ? callChoices : toolItems as it (it.id)}
              <button class="hm-item" class:on={it.on} role="menuitem" onclick={() => { callMenu = false; toolsMenu = false; it.run(); }}><span class="hm-ic">{@html it.icon}</span><span class="hm-tx"><b>{it.label}</b>{#if it.sub}<small>{it.sub}</small>{/if}</span></button>
            {/each}
          {/if}
        </div>
      {/if}
    </header>
    {#if thread && !lockedNow}
      {@const th = thread}
      {#key th.root.id}
      <ThreadPanel
        title={th.kind === "comments" ? $t("Comments") : $t("Thread")}
        rootAuthor={th.linked?.author ?? (th.root.outgoing ? $t("You") : (isGroup ? th.root.from : $activeChat.name))}
        rootText={snippetOf(th.root)}
        rootTime={th.root.time}
        items={threadItems}
        canWrite={$activeChat.live && (th.kind === "replies" ? canPost : commentsAllowed)}
        onSend={sendThread}
        onRootJump={th.linked ? backToPost : undefined}
        onClose={() => void closeComments()}
        onJump={th.kind === "replies" ? (id) => window.dispatchEvent(new CustomEvent("aqua:jump", { detail: id })) : undefined}
        asChoices={asChoices.map((g) => ({ id: g.id, title: g.title, gradient: g.gradient }))}
        asPick={$sendAsPick[$activeChat.id] ?? ""}
        onAs={(gid) => { if ($activeChat) setSendAs($activeChat.id, gid); }}
      />
      {/key}
    {/if}
    {#if phoneUI && rooms.length > 1 && activeGroup}
      <!-- Phones: every room of the server as tabs under the header (like
           Telegram's topics), not hidden behind the room switch. -->
      <div class="room-tabs" data-hscroll role="tablist" aria-label={$t("Rooms")}>
        {#each textRooms as r (r.id)}
          {@const n = roomUnread(r)}
          <button class="rt" class:on={activeRoom?.id === r.id && !fullVoice} role="tab" aria-selected={activeRoom?.id === r.id}
            onclick={() => pickRoom(r)} oncontextmenu={(e) => openRoomMenu(e, r)}>
            <span class="rt-ic">{r.emoji ?? "#"}</span>{r.name}{#if n > 0}<b>{n > 99 ? "99+" : n}</b>{/if}
          </button>
        {/each}
        {#each rooms.filter((r) => r.kind === "voice") as r (r.id)}
          {@const live = $activeGroupCalls[activeGroup.id]}
          <button class="rt voice" class:on={fullVoice && voiceView[activeGroup.id] === r.id} role="tab" onclick={() => pickRoom(r)} oncontextmenu={(e) => openRoomMenu(e, r)}>
            <span class="rt-ic">{r.emoji ?? "🔊"}</span>{r.name}{#if live?.users?.length}<i>{live.users.length}</i>{/if}
          </button>
        {/each}
      </div>
    {/if}
    {#if isGroup && activeGroup && !fullVoice}<GroupCallPanel gid={activeGroup.id} onExpand={rooms.length ? openVoiceFull : undefined} />{/if}
    {#if fullVoice && activeGroup}
      <div class="voice-full" class:with-chat={voiceChat} style:top="{headerH}px">
        <GroupCallPanel gid={activeGroup.id} mode="full" roomName={voiceRoomName} chatOpen={voiceChat} onToggleChat={() => (voiceChat = !voiceChat)} />
      </div>
    {/if}

    {#if searchOpen}
      <div class="search-bar">
        <span class="sb-ic">{@html icons.search}</span>
        <input
          id="chat-search-input"
          class="sb-input"
          placeholder={$t("Search in this chat…")}
          bind:value={searchQuery}
          onkeydown={onSearchKey}
        />
        <span class="sb-count">{searchHits.length > 0 ? `${searchIdx + 1}/${searchHits.length}` : (searchQuery.trim() ? "0/0" : "")}</span>
        <button class="sb-btn" title={$t("Previous (Shift+Enter)")} onclick={searchPrev} disabled={searchHits.length === 0}>↑</button>
        <button class="sb-btn" title={$t("Next (Enter)")} onclick={searchNext} disabled={searchHits.length === 0}>↓</button>
        <button class="sb-btn" title={$t("Close (Esc)")} onclick={closeSearch}>×</button>
      </div>
      {#if chatReactions.length}
        <div class="sb-reacts" role="toolbar" aria-label={$t("Find by reaction")}>
          <span class="sb-rl">{$t("By reaction")}</span>
          {#each chatReactions as r (r.emoji)}
            {@const ru = reactionUrl(r.emoji, $reactionPack.items, $emojiStyle)}
            <button class="sb-react" class:on={searchReact === r.emoji} title={parseReaction(r.emoji).emoji}
              onclick={() => { searchReact = searchReact === r.emoji ? "" : r.emoji; searchIdx = Math.max(0, searchHits.length - 1); void tick().then(scrollToHit); }}>
              {#if ru}<span class="sbr-media"><AnimatedMedia src={ru.url} mime={ru.mime} alt={parseReaction(r.emoji).emoji} play="hover" /></span>{:else}<span style:font-family={emojiFonts[$emojiStyle]}>{parseReaction(r.emoji).emoji}</span>{/if}
              <i>{r.n}</i>
            </button>
          {/each}
        </div>
      {/if}
    {/if}

    {#snippet missingPhoto(id: string, cid: string, url: string | null, albumCell: boolean)}
      {#if cid.startsWith("local-")}
        <div class="missing-photo" class:alb-cell={albumCell} data-album-id={albumCell ? id : undefined}>{$t("Photo unavailable")}</div>
      {:else}
        <button class="missing-photo" class:alb-cell={albumCell} data-album-id={albumCell ? id : undefined} disabled={loadingInlineMedia.has(id)} onclick={() => retryPhoto(id, url)}>
          {@html icons.download}
          <span>{$t(loadingInlineMedia.has(id) ? "Downloading…" : "Download photo")}</span>
        </button>
      {/if}
    {/snippet}

    {#if pinned}
      {@const pv = previewLine(pinned)}
      {@const photo = pinned.kind.type === "file" && renderKind(pinned.kind.content) === "image" ? pinned.kind.content : null}
      {@const thumb = photo && !coverMedia(pinned, photo.saved_at) ? inlineUrl(photo.saved_at, photo.mime) : null}
      <div class="pin-bar">
        <button class="pin-main" onpointerdown={pinDown} onpointerup={pinUp} onpointercancel={()=>{pinGesture=null;suppressPinTap=true;}} oncontextmenu={(e)=>{e.preventDefault();if(!pinGesture&&pinnedRows.length>1){suppressPinTap=true;pinListOpen=true;}}} onclick={()=>{if(suppressPinTap){suppressPinTap=false;return;}void scrollToPinned();}} title={$t("Go to pinned message")}>
          {#if thumb && !failedPhotos.has(photoKey(pinned.id, thumb))}
            {@const key = photoKey(pinned.id, thumb)}
            <img class="pin-thumb" src={thumb} alt="" onerror={() => failedPhotos.add(key)} />
          {:else}
          <svg class="pin-ic" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="12" y1="17" x2="12" y2="22"/><path d="M5 17h14l-1.5-5V5a2 2 0 0 0-2-2h-7a2 2 0 0 0-2 2v7z"/></svg>
          {/if}
          <div class="pin-text">
            <div class="pin-title">{$t("Pinned message")}{#if pinnedRows.length > 1}&nbsp;· {Math.min(pinAt, pinnedRows.length - 1) + 1}/{pinnedRows.length}{/if}</div>
            <div class="pin-preview">{pv}</div>
          </div>
        </button>
        {#if pinnedRows.length > 1}<button class="pin-x pin-all" onclick={()=>{pinListOpen=true;}} aria-label={$t("Pinned messages")} title={$t("Pinned messages")}>≡</button>{/if}
        <button class="pin-x" onclick={() => unpin()} title={$t("Unpin")}>×</button>
      </div>
    {/if}

    {#if pinListOpen && !lockedNow}
      <dialog class="pin-dialog" use:showPinList data-own-back aria-label={$t("Pinned messages")}
        oncancel={(e)=>{e.preventDefault();pinListOpen=false;}} onkeydown={(e)=>{if(e.key==="Escape"){e.preventDefault();e.stopImmediatePropagation();pinListOpen=false;}}}>
        <header><b>{$t("Pinned messages")} · {pinnedRows.length}</b><button class="pin-x" onclick={()=>{pinListOpen=false;}} aria-label={$t("Close")}>×</button></header>
        <div class="pin-list">
          {#each pinnedRows as row (row.id)}
            <button class="pin-list-row" onclick={()=>{pinListOpen=false;void scrollToPinned(row,false);}}>
              <small>{row.outgoing ? $t("You") : row.from} · {row.time}</small><span>{previewLine(row)}</span>
            </button>
          {/each}
        </div>
      </dialog>
    {/if}
    {#if IS_MOBILE}<MiniPlayer inChat />{/if}

    {#if dmNoShare || activeGroup?.settings.protected_content}
      <!-- Like Telegram's pinned strip: thin, see-through, just a note. -->
      <div class="noshare-bar" role="note">
        {@html icons.lock}<span>{$t("Forwarding, copying and saving are off in this chat")}</span>
      </div>
    {/if}

    {#if rulesNote}
      <div class="rules-bar" style:--acc={activeGroup?.accent ?? "var(--accent)"}>
        <div class="rb-text">
          {#if rulesNote.welcome}<div class="rb-welcome">👋 {rulesNote.welcome}</div>{/if}
          {#if rulesNote.rules}<details><summary>📜 {$t("Rules of this chat")}</summary><p>{rulesNote.rules}</p></details>{/if}
        </div>
        <button class="rb-ok" onclick={dismissRules}>{$t("Got it")}</button>
      </div>
    {/if}

    {#if selecting}
      <!-- On phones it takes the header's place, actions as icons (new Telegram). -->
      <div class="sel-bar">
        <button class="sel-x" onclick={clearSelection} title={$t("Cancel (Esc)")} aria-label={$t("Cancel")}>
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M6 6l12 12M18 6 6 18"/></svg>
        </button>
        <span class="sel-count"><b>{selectedCount()}</b><span class="sel-word">{$t("Selected")}</span></span>
        <div class="sel-actions">
          {#if selOne && selOne.outgoing && textOf(selOne) != null && $activeChat?.live}
            <!-- One message of mine: edit (Telegram's pencil). -->
            <button class="sel-act" onclick={() => { const r = selOne; clearSelection(); if (r) startEdit(r); }} title={$t("Edit")} aria-label={$t("Edit")}>
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 20h4L19 9a2.8 2.8 0 0 0-4-4L4 16z"/></svg><span>{$t("Edit")}</span>
            </button>
          {/if}
          {#if selectedCount() === 1 && $activeChat?.live}
            <button class="sel-act sel-top-reply" onclick={() => { const r = rows.find((x) => selected.has(x.id)); clearSelection(); if (r) replyRow(r); }} title={$t("Reply")} aria-label={$t("Reply")}>
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 14 4 9l5-5"/><path d="M4 9h10a6 6 0 0 1 6 6v5"/></svg><span>{$t("Reply")}</span>
            </button>
          {/if}
          {#if !protectedChat}
            <button class="sel-act" onclick={copySelection} title={$t("Copy")} aria-label={$t("Copy")}>
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="12" height="12" rx="2.5"/><path d="M5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1"/></svg><span>{$t("Copy")}</span>
            </button>
            <button class="sel-act sel-top-fwd" onclick={forwardSelection} title={$t("Forward")} aria-label={$t("Forward")}>
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 14 5-5-5-5"/><path d="M20 9H10a6 6 0 0 0-6 6v5"/></svg><span>{$t("Forward")}</span>
            </button>
          {/if}
          <button class="sel-act danger" onclick={() => void deleteSelection()} title={$t("Delete (Del)")} aria-label={$t("Delete")}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M8 6V4h8v2"/><path d="M6 6l1 14h10l1-14"/></svg><span>{$t("Delete")}</span>
          </button>
          {#if !protectedChat}
            <div class="sel-more-wrap">
              <button class="sel-act" onclick={() => (selMore = !selMore)} title={$t("More")} aria-label={$t("More")}>
                <svg viewBox="0 0 24 24" fill="currentColor"><circle cx="12" cy="5" r="2"/><circle cx="12" cy="12" r="2"/><circle cx="12" cy="19" r="2"/></svg>
              </button>
              {#if selMore}
                <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
                <div class="sel-more-veil" onclick={() => (selMore = false)}></div>
                <div class="sel-more" role="menu">
                  <button role="menuitem" onclick={() => { selMore = false; void selectionTo("tasks"); }}><span class="ci-ic">{@html icons.tasks}</span>{$t("Tasks")}</button>
                  <button role="menuitem" onclick={() => { selMore = false; void selectionTo("doc"); }}><span class="ci-ic">{@html icons.doc}</span>{$t("Doc")}</button>
                  <button role="menuitem" onclick={() => { selMore = false; void selectionTo("board"); }}><span class="ci-ic">{@html icons.board}</span>{$t("Board")}</button>
                </div>
              {/if}
            </div>
          {/if}
        </div>
      </div>
      <!-- Phones: Reply and Forward as two big buttons at the bottom, over
           the message field (Telegram); the top keeps edit / copy / delete. -->
      <div class="sel-bottom">
        {#if selectedCount() === 1 && $activeChat?.live}
          <button class="sel-big" onclick={() => { const r = rows.find((x) => selected.has(x.id)); clearSelection(); if (r) replyRow(r); }}>{$t("Reply")}
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 14 4 9l5-5"/><path d="M4 9h10a6 6 0 0 1 6 6v5"/></svg></button>
        {/if}
        {#if !protectedChat}
          <button class="sel-big" onclick={forwardSelection}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 14 5-5-5-5"/><path d="M20 9H10a6 6 0 0 0-6 6v5"/></svg>{$t("Forward")}</button>
        {/if}
      </div>
    {/if}

{#snippet chipRow(m: any, chips: ReturnType<typeof reactionChips>)}
  {#each chips as chip (chip.emoji)}
                      {@const ru = reactionUrl(chip.emoji, $reactionPack.items, $emojiStyle)}
                      {@const src = reactionSource(chip.emoji)}
                      <button class="reaction-chip" class:mine={chip.mine} onclick={() => toggleChipReaction(m, chip.emoji)} oncontextmenu={(e) => reactionInfo(e, chip.emoji)} title={src ? tr("From “{title}” — right-click for the pack", { title: src.title }) : parseReaction(chip.emoji).emoji} in:scaleIn={{ start: 0.3, duration: motionMs(280), easing: backOut }}>
                        {#if ru}<span class="rc-media"><AnimatedMedia src={ru.url} mime={ru.mime} alt={parseReaction(chip.emoji).emoji} play="auto" /></span>{:else}<span style:font-family={emojiFonts[$emojiStyle]}>{parseReaction(chip.emoji).emoji}</span>{/if}{#if chip.count > 1}{#key chip.count}<span class="rc-count" in:scaleIn={{ start: 0.5, duration: motionMs(220), easing: backOut }}>{chip.count}</span>{/key}{/if}
                      </button>
                    {/each}
{/snippet}

    <div class="msg-stage">
    <div class="chat-wall" aria-hidden="true"></div>
    {#if $settings.snow}<Snow count={12} pile={snowPile} />{/if}
    <div
      class="messages"
      role="region"
      aria-label={$t("Messages")}
      class:feed={feedView}
      class:dm={!isGroup}
      class:chan={isChannel}
      class:protected={protectedChat}
      class:drag-over={draggingOver}
      class:selecting
      class:dragging
      bind:this={messagesEl}
      onscroll={(event) => { if (event.target === event.currentTarget) { onMessagesScroll(); if (quickTarget) clearQuick(); } }}
      onpointerover={hoverMessage}
      onpointerleave={hideQuick}
      onpointermove={onMessagesPointerMove}
      ontouchmove={() => { if ($settings.hideKbOnScroll) { const el = document.activeElement as HTMLElement | null; if (el && el.closest(".composer")) el.blur(); } }}
    >
      {#if draggingOver}
        <div class="drop-hint">
          <div class="drop-hint-inner">
            {@html icons.attach}
            <div>{$t("Drop files to send")}</div>
            <div class="drop-sub">{$t("Images, videos, documents — anything")}</div>
          </div>
        </div>
      {/if}
      {#each shownRows as m (m.id)}
        {#if m.kind.type === "date_separator"}
          <div class="date-sep">{m.kind.content.label}</div>
        {:else if m.kind.type === "system" && m.kind.content.text.startsWith("[call:v1]")}
          {@const cl = callLine(m.kind.content.text)}
          <div class="call-line" class:out={cl.out}>
            <button class="cl-pill" class:missed={cl.missed} onclick={() => startVoiceCall(false)} title={$t("Call back")}>
              <span class="cl-ic">{@html icons.phone}</span>
              <span class="cl-txt"><b>{$t(cl.label)}</b><small>{m.time}{cl.dur ? ` · ${cl.dur}` : ""}</small></span>
            </button>
          </div>
        {:else if m.kind.type === "system"}
          {@const tn2 = ttlNote(m.kind.content.text)}
          <div class="sys" class:ttl={!!tn2}>{@html icons.lock}<span>{@html tn2 ?? m.kind.content.text}</span></div>
        {:else}
          {@const sa = isGroup && !m.outgoing ? shownAs(m.meta, m.from, $asVerified) : null}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            class="msg {m.outgoing && !isChannel ? 'out' : 'in'}"
            data-msg-id={m.id}
            data-vkey={isChannel ? reactionKey(m) : undefined}
            class:first={m.first}
            class:last={m.last}
            class:fresh={fresh.has(m.id)}
            class:vanishing={vanishing.has(m.id)}
            class:selected={selected.has(m.id)}
            class:search-hit={searchOpen && searchHitSet.has(m.id)}
            class:search-current={searchOpen && m.id === currentHitId}
            data-id={m.id}
            class:menu-target={menu.open && menu.touch && menu.row?.id === m.id}
            onclick={(e) => onMsgClick(m, e)}
            ondblclick={(e) => onMsgDblClick(m, e)}
            oncontextmenu={(e) => onMsgContext(e, m)}
            onpointerdown={(e) => { notePointer(e); onRowPointerDown(e, m); }}
          >
            {#if selecting}
              <span class="sel-check" class:on={selected.has(m.id)}>
                {#if selected.has(m.id)}{@html icons.check}{/if}
              </span>
            {/if}
            {#if isGroup && !isChannel && !m.outgoing}
              {#if sa}
                <!-- Sent as a group / channel (checked, sendAs.ts): its face, not the person's. -->
                <div class="avatar sz-34 msg-avatar" style="--gradient: {$groupMap[sa.gid]?.gradient ?? chatGradient(sa.gid)}">
                  {(sa.title || "?").charAt(0).toUpperCase()}
                  {#if $avatars[sa.gid]}<img class="ava-img" src={$avatars[sa.gid]} alt="" loading="lazy" />{/if}
                </div>
              {:else}
              <div class="avatar sz-34 msg-avatar" style="--gradient: {chatGradient(m.from)}">
                {firstLetter(m.from)}
                {#if $avatars[avatarKey(m.from)]}<img class="ava-img" src={$avatars[avatarKey(m.from)]} alt="" loading="lazy" />{/if}
              </div>
              {/if}
            {/if}
            <div class="msg-col" class:post={isGroup && commentsAllowed && activeGroup?.kind === "channel"}>
              <!-- A chat of two: whose message it is goes without saying (Telegram) — no name, no avatar. -->
              {#if m.first && !m.outgoing && $activeChat && !isChannel && isGroup && sa}
                <div class="msg-header">
                  <span class="msg-author as-author">{sa.title}</span>
                  <span class="msg-time">{m.time}</span>
                </div>
              {:else if m.first && !m.outgoing && $activeChat && !isChannel && isGroup}
                {@const mt = isGroup ? tagOf(activeGroup, m.from) : null}
                <div class="msg-header">
                  <span class="msg-author" style:color={isGroup ? roleColor(activeGroup, m.from) || peerColor(m.from) : null}>{isGroup ? m.from : $activeChat.name.split(' ')[0]}</span>{#if $peerCards[m.from]?.verified}<OfficialMark size={13} />{/if}{#if $peerCards[m.from]?.star != null}<StarMark kind={$peerCards[m.from]?.star ?? 0} size={13} />{/if}
                  {#if $clans[m.from]}<ClanTag tag={$clans[m.from]} />{/if}
                  {#if mt?.tag}<span class="member-tag" class:admin={mt.admin}>{mt.tag}</span>{/if}
                  {#if mt?.title}<span class="admin-title">{mt.title}</span>{/if}
                  <span class="msg-time">{m.time}</span>
                </div>
              {/if}
              {#if m.outgoing && m.meta?.as?.title && isGroup && !isChannel}
                <!-- Mine, sent as a group / channel: say so on my side too. -->
                <div class="as-own">{m.meta.as.title}</div>
              {/if}
              {#if m.meta?.fwd?.name}
                {@const fw = m.meta.fwd}
                <button class="fwd-tag" class:out={m.outgoing && !isChannel} disabled={!fw.from} onclick={() => fw.from && openProfile(fw.from)}
                  title={fw.from ? `@${fw.from}${fw.at ? " · " + fw.at : ""}` : $t("The author doesn't allow linking to their account")}>
                  <span class="fwd-av" style:background-image={fw.from && $avatars[fw.from] ? `url("${$avatars[fw.from]}")` : undefined}>{fw.from && $avatars[fw.from] ? "" : fw.name.slice(0, 1).toUpperCase()}</span>
                  <span class="fwd-txt"><i>{$t("Forwarded from")}</i> <b>{fw.name}</b>{#if fw.chat}<span class="fwd-chat"> · {fw.chat}</span>{/if}</span>
                </button>
              {/if}
              {#if m.kind.type === "code"}
                <div class="bubble code"><pre>{m.kind.content.code}</pre></div>
              {:else if m.kind.type === "file"}
                {@const content = m.kind.content}
                {@const rk = renderKind(content)}
                {@const url = inlineUrl(content.saved_at, content.mime)}
                {#if rk === "once"}
                  {@const seen = content.category === "once-seen"}
                  {@const vid = (content.mime ?? "").startsWith("video/")}
                  <div class="bubble once-bubble">
                    <button class="once-btn" class:seen disabled={seen || m.outgoing} onclick={() => openOnce(m, content)}>
                      <span class="once-ic">{#if seen}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12l5 5 9-10"/></svg>{:else}<b>1</b>{/if}</span>
                      <span class="once-tx">
                        <b>{$t(vid ? "Video" : "Photo")}</b>
                        <small>{seen ? $t("Opened") : content.view_seconds ? $t("{n} s", { n: content.view_seconds }) : m.outgoing ? $t("View once") : $t("View once — tap to open")}</small>
                      </span>
                    </button>
                    {#if content.caption}<div class="once-cap">{content.caption}</div>{/if}
                    <span class="once-meta">{m.time}{@render statusTick(m.outgoing, m.id, m)}</span>
                  </div>
                {:else if rk === "sticker"}
                  {@const verdict = $stickerVerdict(content.pack, content.name)}
                  <div class="sticker-wrap">
                    {#if verdict === "gone"}
                      <!-- The relay's admin removed this sticker / banned its pack. -->
                      <div class="sticker-gone">{$t("Sticker removed by the server")}</div>
                    {:else if ((verdict === "adult" || verdict === "teen") && !adultShown.has(m.id)) || (verdict === "ok" && url && coverMedia(m, content.saved_at))}
                      <button class="sticker-btn sticker-18" title={$t(verdict === "teen" ? "16+ — tap to show" : "18+ — tap to show")} onclick={() => revealAdult(m.id, verdict === "teen")}>
                        {#if url}<span class="sticker-img blur18"><AnimatedMedia src={url} mime={stickerMime(content)} alt="" play="never" /></span>{:else}<span class="sticker-placeholder"></span>{/if}
                        <span class="b18">{verdict === "teen" ? "16+" : "18+"}</span>
                      </button>
                    {:else if url}
                      <button class="sticker-btn" title={$t("Show the pack")}
                        onclick={() => { if (peekHeld) { peekHeld = false; return; } openPackSheet(content.pack ?? "own:-", m.outgoing ? undefined : m.from, content.saved_at); }}
                        onpointerdown={(e) => peekStart(e, url, stickerMime(content))} onpointerup={peekEnd} onpointerleave={peekEnd} onpointercancel={peekEnd}>
                        <!-- .tgs (Lottie) and .webm stickers play; plain images stay images. -->
                        <span class="sticker-img"><AnimatedMedia src={url} mime={stickerMime(content)} alt={$t("Sticker")} play="auto" /></span>
                      </button>
                    {:else}
                      <div class="sticker-placeholder"></div>
                    {/if}
                    <span class="sticker-meta">
                      {m.time}
                      {@render statusTick(m.outgoing, m.id, m)}
                    </span>
                  </div>
                {:else if m.album}
                  {@const caption = albumCaption(m.album[0])}
                  <div class="bubble media-bubble album" class:a2={m.album.length === 2} class:a3={m.album.length === 3 || m.album.length >= 5}>
                    {#each m.album as a (a.id)}
                      {#if a.kind.type === "file"}
                        {@const ac = a.kind.content}
                        {@const au = inlineUrl(ac.saved_at, ac.mime)}
                        {@const key = photoKey(a.id, au)}
                        {#if failedPhotos.has(key) || !au}
                          {@render missingPhoto(a.id, ac.cid, au, true)}
                        {:else if coverMedia(a, ac.saved_at)}
                          <button class="media-img-btn media-18 alb-cell" data-album-id={a.id} onclick={() => { if ($nsfwOf(ac.saved_at) !== "pending") revealAdult(a.id, false); }} title={$t("Sensitive content — tap to show")}>
                            <img class="media-img" src={au} alt="" onerror={() => failedPhotos.add(key)} />
                            {#if $nsfwOf(ac.saved_at) === "explicit"}<span class="m18"><b>18+</b></span>{/if}
                          </button>
                        {:else}
                          <button class="media-img-btn alb-cell" data-album-id={a.id} onclick={() => openInGallery(ac.saved_at, a.id)} title={$t("Open")}><img class="media-img" src={au} alt={ac.name} onerror={() => failedPhotos.add(key)} /></button>
                        {/if}
                      {/if}
                    {/each}
                    {#if caption}
                      <div class="media-caption"><Markup src={caption} resolveEmoji={(k) => emojiMap[k]} compact />
                        <span class="bubble-meta inline-meta">{m.time}{@render statusTick(m.outgoing, m.id, m)}</span>
                      </div>
                    {:else}
                      <span class="photo-meta">{m.time}{@render statusTick(m.outgoing, m.id, m)}</span>
                    {/if}
                  </div>
                {:else if rk === "gif" || rk === "image"}
                  {@const key = photoKey(m.id, url)}
                  <div class="bubble media-bubble">
                    {#if !url || failedPhotos.has(key)}
                      {@render missingPhoto(m.id, content.cid, url, false)}
                    {:else if coverMedia(m, content.saved_at)}
                      <!-- Explicit (or still being looked at): blurred until tapped. -->
                      <button class="media-img-btn media-18" onclick={() => { if ($nsfwOf(content.saved_at) !== "pending") revealAdult(m.id, false); }}
                        title={$t("Sensitive content — tap to show")}>
                        <img class="media-img" src={url} alt="" onerror={() => failedPhotos.add(key)} />
                        {#if $nsfwOf(content.saved_at) === "explicit"}<span class="m18"><b>18+</b><small>{$t("Sensitive content — tap to show")}</small></span>{/if}
                      </button>
                    {:else}
                      {#if rk === "gif" && content.mime?.startsWith("video/")}
                        {#if $power.gifs || gifPlaying.has(m.id)}
                          <button class="media-img-btn" onclick={() => openInGallery(content.saved_at, m.id)} title={$t("Open")}>
                            <video class="media-img" use:streamSrc={url} autoplay playsinline muted loop></video>
                          </button>
                        {:else}
                          <button class="media-img-btn gif-still" onclick={() => gifPlaying.add(m.id)} title={$t("Play GIF")}>
                            <span>GIF ▶</span>
                          </button>
                        {/if}
                      {:else if rk === "gif" && !$power.gifs && !gifPlaying.has(m.id)}
                        <!-- Autoplay off: a still frame until clicked. -->
                        <button class="media-img-btn gif-still" onclick={() => gifPlaying.add(m.id)} title={$t("Play GIF")}>
                          {#await gifStill(url) then still}<img class="media-img" src={still} alt={content.name} onerror={() => failedPhotos.add(key)} />{/await}
                          <span class="gif-badge">GIF ▶</span>
                        </button>
                      {:else}
                        <button class="media-img-btn" onclick={() => openInGallery(content.saved_at, m.id)} title={$t("Open")}>
                          <img class="media-img" src={url} alt={content.name} onerror={() => failedPhotos.add(key)} />
                        </button>
                      {/if}
                    {/if}
                    <!-- Like Telegram: no file name under a photo; the time sits on
                         the picture, or after the caption when there is one. -->
                    {#if content.caption}
                      <div class="media-caption"><Markup src={content.caption} resolveEmoji={(k) => emojiMap[k]} compact />
                        <span class="bubble-meta inline-meta">{m.time}{@render statusTick(m.outgoing, m.id, m)}</span></div>
                    {:else}
                      <span class="photo-meta">{m.time}{@render statusTick(m.outgoing, m.id, m)}</span>
                    {/if}
                  </div>
                {:else if rk === "live"}
                  <!-- Live photo: a muted clip that plays like a photo. -->
                  <div class="bubble media-bubble live-bubble">
                    {#if url}
                      <!-- svelte-ignore a11y_media_has_caption -->
                      <video class="media-img live-vid" use:streamSrc={url} use:livePlay={content.category ?? "live"} playsinline autoplay={$power.videos} muted></video>
                      <span class="live-badge" title={$t("Live photo")}>◎ LIVE</span>
                    {:else}
                      <div class="media-placeholder" style="aspect-ratio: 4/3;"></div>
                    {/if}
                    {#if content.caption}
                      <div class="media-caption"><Markup src={content.caption} resolveEmoji={(k) => emojiMap[k]} compact />
                        <span class="bubble-meta inline-meta">{m.time}{@render statusTick(m.outgoing, m.id, m)}</span></div>
                    {:else}
                      <span class="photo-meta">{m.time}{@render statusTick(m.outgoing, m.id, m)}</span>
                    {/if}
                  </div>
                {:else if rk === "circle"}
                  <div class="circle-wrap">
                    {#if url}
                      <CircleVideo src={url} chatId={$activeChat.id} messageId={m.id} outgoing={m.outgoing && !isChannel} transcript={content.transcript} allowFloat={chatTtlKnownFor === $activeChat.id && chatTtl === 0 && !protectedChat && !activeGroup?.settings.protected_content && !$chatLocks[$activeChat.id]} />
                    {:else}
                      <div class="circle-placeholder"></div>
                    {/if}
                    <span class="sticker-meta">
                      {m.time}
                      {@render statusTick(m.outgoing, m.id, m)}
                    </span>
                    {#if !url && content.transcript}<div class="circle-tr"><Transcript src={url} id={m.id} shared={content.transcript} compact /></div>{/if}
                  </div>
                {:else if rk === "voice" || rk === "audio"}
                  <div class="bubble audio-bubble">
                    {#if rk !== "voice" || !url}<div class="audio-icon">{$t(rk === "voice" ? "🎙" : "🎵")}</div>{/if}
                    <div class="audio-body">
                      {#if url && rk === "voice"}
                        <MediaPlayer src={url} kind="voice" resumeKey={resumeFor(m)} />
                      {:else if url}
                        <button class="bg-play" onclick={() => playChatAudio(content.saved_at)} title={$t("Play in background")}>
                          <svg viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>
                          {$t("Play")}
                        </button>
                      {:else if !m.outgoing}
                        <button class="file-dl" onclick={() => downloadAttachment(m.id)}>
                          Download &amp; decrypt
                        </button>
                      {:else}
                        <div class="audio-placeholder">{$t("Uploading…")}</div>
                      {/if}
                      <div class="audio-meta">
                        <span class="media-name" title={content.name}>{rk === "voice" ? "Voice message" : content.name}</span>
                        <span class="media-sub">{fmtSize(content.size)}</span>
                        <span class="bubble-meta inline-meta">
                          {m.time}
                          {@render statusTick(m.outgoing, m.id, m)}
                        </span>
                      </div>
                      {#if url}<Transcript src={url} id={m.id} />{/if}
                    </div>
                  </div>
                {:else if rk === "video"}
                  <div class="bubble media-bubble">
                    {#if streamUrls[m.id]}
                      <!-- Plays while it downloads; kept until the chat changes so the position isn't lost. -->
                      <MediaPlayer src={streamUrls[m.id]} kind="video" resumeKey={resumeFor(m)} name={content.name} size={content.size} autoplay={streamTapped.includes(m.id)} onFirstPlay={() => {streamTapped=streamTapped.filter(id=>id!==m.id)}} onExpand={(play) => content.saved_at && openInGallery(content.saved_at, m.id, play)}
                        onRetry={() => { if ($activeChat) void streamFallback($activeChat.id, m.id); }} />
                    {:else if url}
                      <MediaPlayer src={url} kind="video" resumeKey={resumeFor(m)} name={content.name} size={content.size} onExpand={(play) => openInGallery(content.saved_at, m.id, play)} />
                    {:else if loadingInlineMedia.has(m.id)}
                      <div class="media-placeholder" role="status" style="aspect-ratio:16/9">{$t("Downloading…")}</div>
                    {:else if content.chunk && !m.outgoing && $activeChat}
                      {@const cid = $activeChat.id}
                      <button class="media-placeholder stream-play" style="aspect-ratio: 16/9;" onclick={() => { streamTapped = [...streamTapped, m.id]; void startStream(cid, m.id); }} title={$t("Play")}>
                        <span class="sp-ic"><svg viewBox="0 0 24 24" fill="currentColor"><path d="M8 5.5v13l11-6.5z"/></svg></span>
                      </button>
                    {:else if content.saved_at}
                      <div class="media-placeholder" style="aspect-ratio: 16/9;"></div>
                    {:else}
                      <div class="media-placeholder" style="aspect-ratio: 16/9;">
                        {#if !m.outgoing}
                          <button class="file-dl" onclick={() => downloadAttachment(m.id)}>
                            {$t("Download video")}
                          </button>
                        {/if}
                      </div>
                    {/if}
                    {#if content.caption}<div class="media-caption"><Markup src={content.caption} resolveEmoji={(k) => emojiMap[k]} compact /></div>{/if}
                    <div class="media-footer">
                      <span class="media-name" title={content.name}>{content.name}</span>
                      <span class="media-sub">{fmtSize(content.size)}</span>
                      <span class="bubble-meta inline-meta">
                        {m.time}
                        {@render statusTick(m.outgoing, m.id, m)}
                      </span>
                    </div>
                  </div>
                {:else}
                  {@const ext = (content.name.split(".").pop() ?? "").toUpperCase().slice(0, 4)}
                  {@const dm = docMedia(content)}
                  <div class="bubble file-bubble">
                    {#if dm === "image" && content.saved_at}
                      <button class="file-thumb" onclick={() => openDoc(m, content)} title={$t("Open")}><img src={assetUrl(content.saved_at)} alt="" loading="lazy" /></button>
                    {:else}
                      <button class="file-badge" onclick={() => openDoc(m, content)} title={$t("Open")}>{dm === "video" ? "▶" : ext || "FILE"}</button>
                    {/if}
                    <div class="file-meta">
                      <div class="file-name" title={content.name}>{content.name}</div>
                      {#if content.caption}<div class="file-caption"><Markup src={content.caption} resolveEmoji={(k) => emojiMap[k]} compact /></div>{/if}
                      <div class="file-sub">
                        {fmtSize(content.size)}
                        {#if content.mime}· {content.mime}{/if}
                      </div>
                      {#if content.saved_at && /\.aq(?:ua)?theme$/i.test(content.name)}
                        <div class="file-btns">
                          <button class="file-dl primary" onclick={() => applyThemeFile(content.saved_at)}>🎨 {$t("Apply theme")}</button>
                          <button class="file-dl" onclick={() => saveFileAs(content.saved_at, content.name)}>{$t("Save as…")}</button>
                        </div>
                      {:else if content.saved_at}
                        <div class="file-btns">
                          <button class="file-dl primary" onclick={() => openDoc(m, content)}>{$t("Open")}</button>
                          <!-- "Save as" moved to the message menu; here — where the file already is. -->
                          {#if DESKTOP_APP && content.saved_at}<button class="file-dl" onclick={() => api.showInFolder(content.saved_at!).catch((e) => showToast(String(e)))}>{$t("Show in folder")}</button>{/if}
                        </div>
                      {:else if dm}
                        <button class="file-dl" onclick={() => openDoc(m, content)}>{$t(dm === "image" ? "Show photo" : "Watch video")}</button>
                      {:else}
                        <button class="file-dl" onclick={() => downloadAttachment(m.id)}>
                          {$t("Download")}
                        </button>
                      {/if}
                    </div>
                    <span class="bubble-meta">
                      {m.time}
                      {@render statusTick(m.outgoing, m.id, m)}
                    </span>
                  </div>
                {/if}
              {:else if m.kind.type === "article"}
                {@const art = m.kind.content}
                {@const card = articleCard(art)}
                {@const openIt = () => openArticleReader(art, { author: m.outgoing ? $t("You") : m.from, time: m.time, resumePrefix:resumeFor(m), restricted:resumeFor(m)===false })}
                <div class="bubble article-bubble">
                  {#if art.cover_data_url}
                    <button class="art-cover" style={`background-image: url(${objectUrl(art.cover_data_url)});`} onclick={openIt} aria-label={$t("Read article")}></button>
                  {:else if card.slides.length}
                    <div class="art-carousel"><Carousel items={card.slides.map(x=>({...x,resumeKey:articleMediaPositionKey(resumeFor(m),x.mediaId??"")}))} restricted={resumeFor(m)===false} aspect={16 / 10} onopen={(i) => openCardPhotos(card.slides, i, resumeFor(m)===false)} /></div>
                  {/if}
                  <!-- svelte-ignore a11y_click_events_have_key_events -->
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <div class="art-body" onclick={openIt}>
                    <div class="art-tag">📰 {$t("Article")} · {$t("{n} min read", { n: card.readMin })}{card.photos ? ` · ${$t("{n} photos", { n: card.photos })}` : ""}{card.videos ? ` · ${$t("{n} videos", { n: card.videos })}` : ""}</div>
                    {#if art.title}<h3 class="art-title">{art.title}</h3>{/if}
                    {#if art.subtitle}<div class="art-sub">{art.subtitle}</div>{/if}
                    {#if card.excerpt}<p class="art-excerpt">{card.excerpt}</p>{/if}
                  </div>
                  {#if card.tracks.length}
                    <div class="art-music"><ArticleMusic tracks={card.tracks} resumePrefix={resumeFor(m)} restricted={resumeFor(m)===false} title={art.title} cover={art.cover_data_url ? objectUrl(art.cover_data_url) : undefined} compact /></div>
                  {/if}
                  <div class="art-foot">
                    <button class="art-read" onclick={openIt}>⚡ {$t("Read article")}</button>
                    <span class="bubble-meta inline-meta">
                      {m.time}
                      {@render statusTick(m.outgoing, m.id, m)}
                    </span>
                  </div>
                </div>
              {:else if m.kind.type === "poll"}
                {@const poll = m.kind.content}
                {@const pv = viewPoll($pollStates, poll.id, poll.options.length, m.outgoing ? POLL_ME : m.from, poll.close_at)}
                {@const voted = pv.mine.length > 0}
                {@const showRes = voted || pv.closed}
                {@const pick = multiPick[poll.id] ?? []}
                {@const top = Math.max(0, ...pv.counts)}
                <div class="bubble poll-bubble" class:quiz={poll.quiz}>
                  <div class="poll-q">{poll.question}</div>
                  <div class="poll-sub">{pollKindLabel(poll, pv)}</div>
                  <div class="poll-opts">
                    {#each poll.options as opt, i}
                      {@const c = pv.counts[i]}
                      {@const mine = pv.mine.includes(i)}
                      {@const pct = pv.voters > 0 ? Math.round((c / pv.voters) * 100) : 0}
                      {@const right = poll.quiz && showRes && poll.correct === i}
                      {@const wrong = poll.quiz && showRes && mine && poll.correct !== i}
                      <button
                        class="poll-opt"
                        class:mine class:right class:wrong class:results={showRes} class:lead={showRes && c > 0 && c === top}
                        disabled={pv.closed || (showRes && poll.quiz) || (showRes && poll.multi)}
                        onclick={() => votePoll(poll, i)}
                      >
                        <div class="poll-opt-top">
                          {#if showRes}
                            <span class="poll-pct">{pct}%</span>
                          {:else}
                            <span class="poll-mark" class:sq={poll.multi} class:on={pick.includes(i)}></span>
                          {/if}
                          <span class="poll-label">{opt}</span>
                          {#if right}<span class="poll-ic ok">✓</span>{:else if wrong}<span class="poll-ic bad">✕</span>{:else if mine && showRes}<span class="poll-ic">✓</span>{/if}
                        </div>
                        {#if showRes}<div class="poll-bar"><div class="poll-fill" style={`width:${pct}%`}></div></div>{/if}
                        {#if poll.public && showRes && pv.who[i].length}
                          <div class="poll-who">
                            {#each pv.who[i].slice(0, 6) as w (w.voter)}
                              <span class="pw" title={w.at ? `${voterName(w.voter)} · ${new Date(w.at).toLocaleString()}` : voterName(w.voter)}>{voterName(w.voter)}</span>
                            {/each}
                            {#if pv.who[i].length > 6}<span class="pw more">+{pv.who[i].length - 6}</span>{/if}
                          </div>
                        {/if}
                      </button>
                    {/each}
                  </div>
                  {#if poll.quiz && showRes && poll.explanation}
                    <div class="poll-expl"><span>💡</span>{poll.explanation}</div>
                  {/if}
                  {#if poll.multi && !showRes && !pv.closed}
                    <button class="poll-submit" disabled={!pick.length} onclick={() => submitMulti(poll)}>{$t("Vote")}</button>
                  {/if}
                  <div class="poll-foot">
                    <span>{$tn(pv.voters, "vote")}</span>
                    <span class="poll-acts">
                      {#if voted && !pv.closed && !poll.quiz}<button onclick={() => retractPoll(poll)}>{$t("Retract vote")}</button>{/if}
                      {#if m.outgoing && !pv.closed}<button onclick={() => stopPoll(poll)}>{$t("Stop poll")}</button>{/if}
                    </span>
                    <span class="bubble-meta inline-meta">{m.time} {@render statusTick(m.outgoing, m.id, m)}</span>
                  </div>
                </div>
              {:else if m.kind.type === "reply"}
                {@const qa = m.kind.content.quoted_author}
                {@const qt = m.kind.content.quoted_text}
                <div class="bubble">
                  <!-- Telegram's quote: the author's colour, a bar, tap → to the original. -->
                  <button class="reply-quote" style:--rq={peerColor(quoteUser(qa))} style:--rq-bar={nameColorBar(peerColors(quoteUser(qa)))} onclick={(e) => { e.stopPropagation(); jumpToQuoted(m.id, qt, qa); }}>
                    <span class="rq-author">{qa === myUsername ? $t("You") : !isGroup && qa === $activeChat?.id ? $activeChat.name : qa}</span>
                    <span class="rq-text">{@render richText(qt)}</span>
                  </button>
                  {@render msgBody(m.kind.content.text)}
                  <span class="bubble-meta">
                    {@render msgFlags(m)}
                    {m.time}
                    {@render statusTick(m.outgoing, m.id, m)}
                  </span>
                </div>
              {:else if m.kind.type === "text" && m.kind.content.text.startsWith("[track:v1]") && parseTrack(m.kind.content.text)}
                <TrackCardView card={parseTrack(m.kind.content.text)!} outgoing={m.outgoing} chat={$activeChat?.id ?? ""} from={m.outgoing ? myUsername : ($activeChat?.id ?? "")} />
                <span class="card-meta">{m.time}</span>
              {:else if m.kind.type === "text" && m.kind.content.text.startsWith("[doc:v1]") && parseDoc(m.kind.content.text) && $activeChat}
                <DocCard doc={parseDoc(m.kind.content.text)!} chat={$activeChat.id} outgoing={m.outgoing} />
                <span class="card-meta">{m.time}</span>
              {:else if m.kind.type === "text" && m.kind.content.text.startsWith("[capsule:v1]") && parseCapsule(m.kind.content.text)}
                <CapsuleCard c={parseCapsule(m.kind.content.text)!} outgoing={m.outgoing} />
                <span class="card-meta">{m.time}</span>
              {:else if m.kind.type === "text" && m.kind.content.text.startsWith("[board:v1]") && parseBoard(m.kind.content.text) && $activeChat}
                <BoardCard board={parseBoard(m.kind.content.text)!} chat={$activeChat.id} outgoing={m.outgoing} />
                <span class="card-meta">{m.time}</span>
              {:else if m.kind.type === "text" && (m.kind.content.text.startsWith("[event:v1]") || m.kind.content.text.startsWith("[tasks:v1]") || m.kind.content.text.startsWith("[daily:v1]")) && parseSpecial(m.kind.content.text) && $activeChat}
                {@const sp = parseSpecial(m.kind.content.text)!}
                {#if sp.kind === "event"}
                  <EventCard ev={sp.ev} chat={$activeChat.id} outgoing={m.outgoing} />
                {:else if sp.kind==="daily"}
                  <DailyCard plan={sp.plan} chat={$activeChat.id} outgoing={m.outgoing}/>
                {:else}
                  <TasksCard tl={sp.tl} chat={$activeChat.id} members={isGroup && activeGroup ? activeGroup.members.length : 2} outgoing={m.outgoing} />
                {/if}
                <span class="card-meta">{m.time}</span>
              {:else if m.kind.type === "text" && isBotChat && m.kind.content.text.startsWith("[kb:v1]")}
                {@const pb = parseBotText(m.kind.content.text)}
                <div class="bubble">
                  {@render msgBody(pb.body)}
                  <span class="bubble-meta">
                    {@render msgFlags(m)}
                    {m.time}
                  </span>
                </div>
                {#if pb.kb?.kind === "inline" && pb.kb.rows?.length}
                  {@const kb = pb.kb}
                  <div class="ikb">
                    {#each kb.rows ?? [] as row, ri (ri)}
                      <div class="ikb-row">
                        {#each row as b, bi (bi)}
                          <button class="ikb-btn" class:busy={kbBusy === `${kb.m}:${b.cb}`} onclick={() => pressKb(b, kb)} title={b.url ?? b.wa ?? ""}>
                            <span>{b.t}</span>
                            {#if b.url}<i class="ikb-ic">↗</i>{:else if b.wa}<i class="ikb-ic">◫</i>{/if}
                          </button>
                        {/each}
                      </div>
                    {/each}
                  </div>
                {/if}
              {:else if m.kind.type === "text" && unsupportedKind(m.kind.content.text)}
                <!-- Sent by a newer app: say so instead of showing raw JSON. -->
                <div class="bubble unsupported">
                  <span class="uns-ic">⬆</span>
                  <span class="uns-body"><b>{$t("This message isn't supported by your version of Aquamarine")}</b>
                    <button class="uns-up" onclick={() => void updateFromBubble()}>{$t("Update the app")}</button></span>
                  <span class="bubble-meta">{m.time}</span>
                </div>
              {:else if m.kind.type === "text"}
                <div class="bubble text-bubble">
                  {@render msgBody(m.kind.content.text)}
                  <span class="bubble-meta">
                    {@render msgFlags(m)}
                    {m.time}
                    {@render statusTick(m.outgoing, m.id, m)}
                  </span>
                </div>
              {/if}

              {#if (isGroup && commentsAllowed && (activeGroup?.kind === "channel" || commentCount.get(reactionKey(m)))) || isChannel}
                {@const nc = isGroup ? (commentCount.get(reactionKey(m)) ?? 0) : 0}
                {@const vk = reactionKey(m)}
                {#if isGroup && commentsAllowed && activeGroup?.kind === "channel"}
                  <!-- Telegram X: reactions inside the post card, under its content… -->
                  {@const pchips = $activeChat ? reactionChips($reactions[vk]) : []}
                  {#if pchips.length > 0}<div class="reaction-row post-reacts">{@render chipRow(m, pchips)}</div>{/if}
                  <!-- …then the comments line closing the card: who commented, how many, "Leave a comment". -->
                  <button class="cmt-bar" class:out={m.outgoing && !isChannel}
                    onclick={() => { if (cmtHeld) { cmtHeld = false; return; } openThread(m, "comments"); }}
                    onpointerdown={(e) => cmtDown(e, m)} onpointerup={cmtUp} onpointerleave={cmtUp} onpointercancel={cmtUp}
                    oncontextmenu={(e) => { if (cmtPeek) e.preventDefault(); }}>
                    {#if nc}
                      <span class="cmt-avas">
                        {#each commentAuthors.get(vk) ?? [] as a (a)}
                          <span class="cmt-av" style:background-image={$avatars[a] ? `url("${$avatars[a]}")` : undefined}>{$avatars[a] ? "" : a.slice(0, 1).toUpperCase()}</span>
                        {/each}
                      </span>
                    {:else}
                      <svg class="cmt-ic" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a8 8 0 0 1-11.6 7.1L4 20l1.1-4.6A8 8 0 1 1 21 12z"/></svg>
                    {/if}
                    <span class="cmt-label">{nc ? $tn(nc, "comment") : $t("Leave a comment")}</span>
                    <span class="tc-arrow">›</span>
                  </button>
                {/if}
                <div class="post-foot" class:out={m.outgoing && !isChannel}>
                  {#if isGroup && commentsAllowed && activeGroup?.kind !== "channel" && nc}
                    <button class="thread-chip" onclick={() => openThread(m, "comments")}>
                      💬 {$tn(nc, "comment")}
                      <span class="tc-arrow">›</span>
                    </button>
                  {/if}
                  {#if false}
                    {@const n = Math.max($viewCounts[$activeChat?.id ?? ""]?.[vk] ?? 0, $channelStats[$activeChat?.id ?? ""]?.[vk]?.n ?? 0)}
                    <span class="views-chip" title={$t("Views")}>👁 {n}</span>
                  {/if}
                </div>
              {/if}
              {#if $activeChat && !(isGroup && commentsAllowed && activeGroup?.kind === "channel")}
                {@const chips = reactionChips($reactions[reactionKey(m)])}
                {#if chips.length > 0}
                  <div class="reaction-row">{@render chipRow(m, chips)}</div>
                {/if}
              {/if}
            </div>
          </div>
        {/if}
      {/each}

    {#if quickTarget && !menu.open && nearReactions.length}
      {@const target = quickTarget}
      {@const playback = calm() ? "never" : "hover"}
      <div class="quick-react" role="group" aria-label={$t("Reactions")}
        style:left="{target.left}px" style:top="{target.top}px"
        onpointerenter={cancelQuickHide} onpointerleave={hideQuick}
        onfocusin={cancelQuickHide} onfocusout={(event) => {
          if (!(event.currentTarget as HTMLElement).contains(event.relatedTarget as Node | null)) hideQuick();
        }}>
        {#key target.row.id}
          <div class="quick-reaction-scroll" style:width="{Math.min(QUICK_VISIBLE, nearReactions.length) * QUICK_CELL}px" use:scrollQuick>
            {#each nearReactions as reaction (reaction)}
              {@const emoji = parseReaction(reaction).emoji}
              <button aria-label={$t("React with {emoji}", { emoji })} title={emoji} onkeydown={focusQuick}
                onclick={() => { reactTo(target.row, reaction); clearQuick(); }}>
                <EmojiArt token={reaction} play={playback} />
              </button>
            {/each}
          </div>
        {/key}
      </div>
    {/if}
    </div>
    </div>

    {#if scrolledUp}
      <button class="jump-btn" style:bottom="{jumpBottom}px" onclick={jumpToBottom} title={$t("Jump to latest")} aria-label={$t("Scroll to bottom")}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
          <polyline points="6 9 12 15 18 9"/>
        </svg>
      </button>
    {/if}

    {#if menu.open && menu.row}
      {@const row = menu.row}
      {@const mediaRow = menu.media ?? row}
      {@const mediaTarget = (!row.album || !!menu.media) && canExportMedia(mediaRow)}
      {@const canFwd = !protectedChat && membersOf(row).every((m) => m.kind.type !== "file" || canExportMedia(m))}
      {@const canCopy = textOf(row) != null && !protectedChat}
      {@const canDel = row.outgoing || !isGroup || can(activeGroup, myUsername, "delete_messages")}
      {@const mstyle = $settings.msgMenu ?? "auto"}
      {@const compact = mstyle === "compact" || (mstyle === "auto" && !IS_MOBILE)}
      {#if menu.touch}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div class="ctx-veil" onclick={closeMenu}></div>
      {/if}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="ctx-menu" bind:this={menuEl} class:touch={menu.touch} class:compact use:keepOnScreen style={`left:${menu.x}px; top:${menu.y}px`} role="menu" tabindex="-1" onmousedown={(e) => e.stopPropagation()}>
        <!-- The mouse wheel scrolls the reaction strip sideways (PC had no way to). -->
        <div class="ctx-reactions" class:expanded={reactAll}>
          {#if reactAll}
            <div class="react-tabs">
              <button class:on={!reactTab} onclick={() => (reactTab = "")}>El Taller</button>
              {#if allowedReactions === null}<button class:on={reactTab === "__unicode__"} onclick={() => (reactTab = "__unicode__")}>{$t("Emoji")}</button>{/if}
              {#each $emojiPacks.filter((p, i, all) => all.findIndex((q) => q.name === p.name) === i) as p (p.name)}<button class:on={reactTab === p.name} onclick={() => (reactTab = p.name)} title={p.title}>{p.title}</button>{/each}
            </div>
          {/if}
          {#key reactAll ? reactTab : null}
          <div class="ctx-reaction-scroll" class:expanded={reactAll} use:wheelSideways
            onscroll={(e) => {
              const el = e.currentTarget;
              if (reactAll && reactTab === "__unicode__" && el.scrollTop + el.clientHeight >= el.scrollHeight - 100)
                reactionPage = Math.min(reactionPage + 100, reactionUnicode.length);
            }}>
          {#if favEmoji && !reactAll && $activeChat?.id !== "__saved__"}
            <button class="ctx-emoji fav" onclick={() => reactTo(row, favEmoji)} title={$t("Save to Saved Messages (only you see this mark)")}><EmojiArt token={favEmoji} /></button>
          {/if}
          {#each [...new Set(filterReactions(reactTokens))].filter((r) => r !== favEmoji) as r (r)}
            {@const ru = reactionUrl(r, $reactionPack.items, $emojiStyle)}
            <button class="ctx-emoji" class:pack={!!ru} onclick={() => chooseReaction(row, r)}
              onpointerdown={(e) => startReactionPreview(e, r)} onpointermove={moveReactionPreview}
              onpointerup={stopReactionPreview} onpointercancel={stopReactionPreview} onpointerleave={stopReactionPreview}
              title={`React ${parseReaction(r).emoji}`}>
              {#if ru}<AnimatedMedia emoji lazy src={ru.url} mime={ru.mime} alt={parseReaction(r).emoji} play="hover" />{:else}<span style:font-family={emojiFonts[$emojiStyle]}>{parseReaction(r).emoji}</span>{/if}
            </button>
          {/each}
          </div>
          {/key}
          {#if allowedReactions === null || (allowedReactions?.length ?? 0) > 8}
            <button class="ctx-emoji more" onclick={() => (reactAll = !reactAll)} aria-label={$t(reactAll ? "Fewer" : "All reactions")} title={$t(reactAll ? "Fewer" : "All reactions")}>{reactAll ? "−" : "+"}</button>
          {/if}
        </div>
        {#if reactionPreview}
          {@const media = reactionUrl(reactionPreview.token, $reactionPack.items, $emojiStyle)}
          <div class="reaction-preview" style:left={`${reactionPreview.x}px`} style:top={`${reactionPreview.y}px`} aria-hidden="true">
            {#if media}<AnimatedMedia src={media.url} mime={media.mime} alt="" play="auto" />{:else}<span style:font-family={emojiFonts[$emojiStyle]}>{parseReaction(reactionPreview.token).emoji}</span>{/if}
          </div>
        {/if}
        {#snippet item(ic: string, label: string, fn: () => void, danger = false)}
          <button class={["ctx-item", danger && "danger"]} role="menuitem" onclick={fn}><span class="ci-ic">{@html ic}</span><span class="ci-tx">{label}</span></button>
        {/snippet}
        <div class="ctx-card">
        <!-- Compact: one plate, the everyday four as lines (no icon row). -->
        {#if compact}{@render item(icons.reply, $t("Reply"), () => replyRow(row))}{/if}
        {#if menuQuote}{@render item(icons.quote, $t("Quote"), () => quoteRow(row, menuQuote))}{/if}
        {#if isGroup && commentsAllowed}{@render item(icons.thread, $t("Comments"), () => openThread(row, "comments"))}{/if}
        {#if compact && canFwd}{@render item(icons.forward, $t("Forward"), () => forwardRow(row))}{/if}
        {#if compact && canCopy}{@render item(icons.copy, $t("Copy text"), () => copyRow(row))}{/if}
        {#if mayCopyMessageLink(mediaRow)}{@render item(icons.copy, $t("Copy message link"), () => void copyRowLink(mediaRow))}{/if}
        <!-- My own GIFs and pictures too (it was others' only). -->
        {#if mediaTarget && mediaRow.kind.type === "file"}
          {@const rk = renderKind(mediaRow.kind.content)}
          {#if rk === "sticker"}
            {@render item(icons.sticker, $t("Add to my stickers"), () => saveToCollection(mediaRow, "stickers"))}
          {:else if rk === "gif" || (rk === "video" && (mediaRow.kind.content.size ?? 0) < 25 * 1024 * 1024)}
            {@render item(icons.download, $t("Save GIF"), () => saveToCollection(mediaRow, "gifs"))}
          {:else if rk === "image"}
            {@render item(icons.sticker, $t("Add as sticker"), () => saveToCollection(mediaRow, "stickers"))}
          {/if}
        {/if}
        {#if textOf(row) != null && /\[ce:[^\]]+\]/.test(textOf(row) ?? "")}
          {@render item(icons.smile, $t("Add these emoji to my collection"), () => saveEmojiFromRow(row))}
        {/if}
        {#if mediaTarget && mediaRow.kind.type === "file"}
          {@const fc = mediaRow.kind.content}
          {#if renderKind(fc) === "image"}
            {@render item(icons.copy, $t("Copy image"), () => void copyPhoto(mediaRow))}
          {/if}
          {@render item(icons.download, $t("Save as…"), () => { closeMenu(); if (canExportMedia(mediaRow)) void saveFileAs(fc.saved_at, fc.name); })}
        {/if}
        {#if DESKTOP_APP && mediaTarget && mediaRow.kind.type === "file" && mediaRow.kind.content.saved_at}
          {@const bp = mediaRow.kind.content.saved_at}
          {@render item(icons.bluetooth, $t("Send via Bluetooth"), () => { closeMenu(); if (canExportMedia(mediaRow)) btSheet.set([bp]); })}
        {/if}
        {#if $processing.translation && !protectedChat && textOf(row)}
          {@render item(icons.globe, $t("Translate on server"), () => translateRow(row))}
        {/if}
        {#if canCopy}{@render item(icons.textSel, $t("Select text"), () => selectRowText(row))}{/if}
        {#if compact && canDel}{@render item(icons.trash, $t("Delete"), () => deleteRow(row), true)}{/if}
        {#if mayEditRow(row)}
          {@render item(icons.edit, $t("Edit"), () => startEdit(row))}
        {/if}
        {#if pinnedSet.has(row.id)}
          {@render item(icons.pin, $t("Unpin"), () => { unpin(row); closeMenu(); })}
        {:else}
          {@render item(icons.pin, $t("Pin"), () => pinRow(row))}
        {/if}
        {@render item(icons.select, $t("Select"), () => { startSelection(row); closeMenu(); })}
        {#if row.at || row.time}
          <div class="ctx-meta"><span>{row.at ? auditDate(row.at) : row.time}</span>
            {#if isAdmin(activeGroup, myUsername) && row.meta?.edit_audit?.some(e => Date.now() - e.at * 1000 < 86_400_000)}
              <button class="edit-audit" onclick={() => { audit = row.meta ?? null; closeMenu(); }}>{$t("Edit details")}</button>
            {/if}
          </div>
        {/if}
        </div>
        <!-- The everyday four as one row of icons (Telegram / AyuGram). -->
        {#if !compact}
        <div class="ctx-card ctx-quick">
          <button role="menuitem" onclick={() => replyRow(row)} title={$t("Reply")} aria-label={$t("Reply")}>{@html icons.reply}</button>
          {#if canCopy}<button role="menuitem" onclick={() => copyRow(row)} title={$t("Copy text")} aria-label={$t("Copy text")}>{@html icons.copy}</button>{/if}
          {#if canFwd}<button role="menuitem" onclick={() => forwardRow(row)} title={$t("Forward")} aria-label={$t("Forward")}>{@html icons.forward}</button>{/if}
          {#if canDel}<button class="danger" role="menuitem" onclick={() => deleteRow(row)} title={$t("Delete")} aria-label={$t("Delete")}>{@html icons.trash}</button>{/if}
        </div>
        {/if}
      </div>
    {/if}

    {@const liveChat = $activeChat?.live === true}

    <!-- Replies has its own note in the composer (only a feed of answers to you). -->
    {#if !liveChat && $activeChat?.id !== "__replies__"}
      <div class="not-live-banner">
        <div class="nlb-title">{$t("You can't send messages here")}</div>
        <div class="nlb-sub">
          {$t("“{name}” isn't a real conversation — it's just the welcome placeholder.", { name: $activeChat.name })}
          {$t("Click")} <b>{$t("+ Start new chat")}</b> {$t("at the top of the sidebar (or type a username in the search bar) to open a real E2EE chat with another user on the server.")}
        </div>
      </div>
    {/if}

    {#if replyTarget}
      <div class="reply-bar" style:--rq={replyTarget.who ? peerColor(replyTarget.who) : null}>
        <div class="rb-line" style:background={replyTarget.who ? nameColorBar(peerColors(replyTarget.who)) : null}></div>
        <div class="rb-body">
          <div class="rb-author">{$t("Reply to {name}", { name: replyTarget.author })}</div>
          <div class="rb-text">{replyTarget.text}</div>
        </div>
        <button class="rb-x" onclick={cancelReply} title={$t("Cancel reply")}>×</button>
      </div>
    {/if}

    {#if editTarget}
      <div class="reply-bar">
        <div class="rb-line"></div>
        <div class="rb-body">
          <div class="rb-author">{$t("Editing message")}</div>
          <div class="rb-text">{editTarget.old}</div>
        </div>
        <button class="rb-x" onclick={cancelEdit} title={$t("Cancel edit")}>×</button>
      </div>
    {/if}

    {#if recording}
      <div class="rec-bar">
        <button class="rec-trash" onclick={cancelRecord} title={$t("Delete recording")}>
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/><path d="M10 11v6M14 11v6"/><path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2"/></svg>
        </button>
        <span class="rec-dot" class:paused={recordPaused}></span>
        <span class="rec-label">{$t(recordPaused ? "Paused" : "Recording")} · {fmtRecord(recordElapsed)}</span>
        <button class="rec-pause" onclick={togglePauseRecord} title={$t(recordPaused ? "Resume" : "Pause")}>
          {#if recordPaused}
            <svg viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>
          {:else}
            <svg viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="5" width="4" height="14" rx="1"/><rect x="14" y="5" width="4" height="14" rx="1"/></svg>
          {/if}
        </button>
        <button class="rec-review" onclick={stopToText} title={$t("Turn into text")} aria-label={$t("Turn into text")}>Tₜ</button>
        <button class="rec-review" onclick={stopToReview} title={$t("Stop to listen or turn into text")} aria-label={$t("Stop to listen or turn into text")}>
          <svg viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="6" width="12" height="12" rx="2"/></svg>
        </button>
        <button class="rec-send" onclick={toggleRecord} title={$t("Send voice message")} aria-label={$t("Send voice message")}>
          {@html icons.send}
        </button>
      </div>
    {/if}

    {#if voiceDraft && !recording}
      <div class="rec-bar voice-draft" class:has-text={draftText != null}>
        <button class="rec-trash" onclick={closeVoiceDraft} title={$t("Delete recording")}>
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/><path d="M10 11v6M14 11v6"/><path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2"/></svg>
        </button>
        {#if draftText == null}
          <div class="vd-player"><MediaPlayer src={voiceDraft.url} kind="voice" resumeKey={false} /></div>
          <button class="vd-tt" onclick={draftToText} disabled={draftBusy} title={$t("Turn into text")}>
            {#if draftBusy}<span class="vd-spin"></span>{#if $sttProgress != null}<span class="vd-pct">{Math.round($sttProgress * 100)}%</span>{/if}{:else}{$t("To text")}{/if}
          </button>
          <button class="rec-send" onclick={sendDraftVoice} disabled={draftBusy} title={$t("Send voice message")}>
            {@html icons.send}
          </button>
        {:else}
          <textarea class="vd-text" bind:value={draftText} rows="3" placeholder={$t("No speech recognized.")}></textarea>
          <div class="vd-acts">
            <button class="vd-back" onclick={() => (draftText = null)} title={$t("Back to the voice message")}>{$t("Voice")}</button>
            <button class="rec-send" onclick={sendDraftText} disabled={!draftText.trim()} title={$t("Send as text")}>
              {@html icons.send}
            </button>
          </div>
        {/if}
      </div>
    {/if}

    {#if isRequest && $activeChat && !peerBlocked}
      {@const cid = $activeChat.id}
      <div class="req-bar">
        <span>{$t("Not on your list of who can write to you — no notifications from this chat.")}</span>
        <div class="req-acts">
          <button onclick={() => allowWriter(cid)}>{$t("Allow")}</button>
          <button class="danger-txt" onclick={() => setBlocked(cid, true)}>{$t("Block")}</button>
        </div>
      </div>
    {:else if !canPost}
      {#if $activeChat?.id === "__replies__"}
        <div class="channel-locked">{$t("Answers to you, comments on your comments and @mentions from groups and channels.")}</div>
      {:else if peerBlocked && $activeChat}
        {@const cid = $activeChat.id}
        <button class="channel-mute danger-txt" onclick={() => setBlocked(cid, false)}>{$t("Unblock")}</button>
      {:else if postBlocked === "channel" && $activeChat}
        {@const cid = $activeChat.id}
        <div class="chan-foot">
          <button class="channel-mute" onclick={() => setMuted(cid)}>
            {$t($mutedChats.has(cid) ? "Unmute" : "Mute")}
          </button>
          {#if activeGroup?.settings.direct === true}
            <!-- Telegram's channel direct messages: privately to the admins. -->
            <button class="chan-dm" title={$t("Message the channel")} aria-label={$t("Message the channel")}
              onclick={async () => { try { const id = await api.channelDmOpen(cid); chats.set(await api.listChats()); activeId.set(id); } catch (e) { showToast(String(e)); } }}>
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a8 8 0 0 1-11.6 7.1L4 20l1-4.6A8 8 0 1 1 21 12Z"/></svg>
            </button>
          {/if}
        </div>
      {:else}
        <div class="channel-locked">
          {@html icons.lock}
          {postBlocked}
        </div>
      {/if}
    {:else}
    {#if replyKb && !replyKbHidden}
      <div class="rkb" class:many={(replyKb.rows?.length ?? 0) > 3}>
        {#each replyKb.rows ?? [] as row, ri (ri)}
          <div class="rkb-row">
            {#each row as b, bi (bi)}
              <button class="rkb-btn" onclick={() => pressKb(b, replyKb!)}>{b.t}{#if b.wa}<i class="ikb-ic">◫</i>{/if}</button>
            {/each}
          </div>
        {/each}
      </div>
    {/if}
    {#if $activeChat && !$info?.connected && ($meshStatus?.per_chat?.[$activeChat.id] ?? 0) > 0}
      {@const n = $meshStatus?.per_chat?.[$activeChat.id] ?? 0}
      <div class="mesh-bar">
        <span class="mesh-ic"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 7l10 10-5 5V2l5 5L7 17"/></svg></span>
        <span class="mesh-tx">{$t("No server — {n} waiting. They go over Wi-Fi or Bluetooth when {name} is nearby, or via the server once it's back.", { n, name: $activeChat.name.split(" ")[0] })}</span>
        {#if $meshStatus?.supported}
          <button class="mesh-go" disabled={$meshStatus?.syncing} onclick={async () => { const e = await meshSyncNow(); if (e) showToast(tr(e.replace(/^Error: /, ""))); }}>{$t($meshStatus?.syncing ? "Searching…" : "Find nearby")}</button>
        {/if}
      </div>
    {/if}
    <div class="composer" class:disabled={!liveChat} class:chan-bar={isChannel && liveChat && IS_MOBILE} bind:this={composerBox}>
      {#if isChannel && liveChat}
        <!-- A channel on a phone (Telegram): one bar — who posts, 📎, the text,
             stickers, the round button. The PC keeps its usual field (the
             owner's call), with only the 🔔 added. -->
        <!-- 🔔: subscribers get a sound / a notification; off — a silent post. -->
        <button class="cb-bell" class:off={!!$silentChans[$activeChat?.id ?? ""]} aria-pressed={!!$silentChans[$activeChat?.id ?? ""]}
          title={$t($silentChans[$activeChat?.id ?? ""] ? "Silent: subscribers get no sound" : "Subscribers get a notification")}
          onclick={() => { const id = $activeChat?.id; if (!id) return; const off = !$silentChans[id]; silentChans.update((m) => ({ ...m, [id]: off })); showToast(tr(off ? "Posts go out silent" : "Posts notify subscribers")); }}>
          {#if $silentChans[$activeChat?.id ?? ""]}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M13.7 21a2 2 0 0 1-3.4 0"/><path d="M18.6 13A17.9 17.9 0 0 1 18 8"/><path d="M6.3 6.3A5.9 5.9 0 0 0 6 8c0 7-3 9-3 9h14"/><path d="M18 8a6 6 0 0 0-9.3-5"/><path d="M2 2l20 20"/></svg>{:else}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9"/><path d="M13.7 21a2 2 0 0 1-3.4 0"/></svg>{/if}
        </button>
      {/if}
      {#if isGroup && liveChat && asChoices.length && $activeChat}
        {@const photo = asPicked ? $avatars[asPicked.id] : $ownAvatar}
        {@const initial = (asPicked?.title || $myProfile.display_name || myUsername || "?").charAt(0).toUpperCase()}
        <button class="as-btn" onclick={() => openIdentity($activeChat!.id)} title={$t("Send message as…")}
          aria-label={$t("Send message as…")} aria-haspopup="dialog" style:--gradient={asPicked?.gradient}>
          {#if photo}<ProfileMedia url={photo} />{:else}{initial}{/if}
        </button>
      {/if}
      {#if botMenu}
        <button class="bot-menu-btn" onclick={() => { if ($activeChat && botMenu) openMiniApp({ bot: $activeChat.id, url: botMenu.url, from: "menu" }); }} title={botMenu.url}>
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><line x1="4" y1="7" x2="20" y2="7"/><line x1="4" y1="12" x2="20" y2="12"/><line x1="4" y1="17" x2="14" y2="17"/></svg>
          <span>{botMenu.text}</span>
        </button>
      {/if}
      {#if replyKb}
        <button class="icon-btn rkb-toggle" class:on={!replyKbHidden} onclick={() => (replyKbHidden = !replyKbHidden)} title={$t("Bot keyboard")} aria-label={$t("Bot keyboard")}>
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="6" width="20" height="12" rx="2"/><line x1="6" y1="10" x2="6.01" y2="10"/><line x1="10" y1="10" x2="10.01" y2="10"/><line x1="14" y1="10" x2="14.01" y2="10"/><line x1="18" y1="10" x2="18.01" y2="10"/><line x1="7" y1="14" x2="17" y2="14"/></svg>
        </button>
      {/if}
      <!-- Attach popup (Media / Article / Poll) -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="attach-wrap" onpointerenter={(e) => { if (e.pointerType === "mouse" && liveChat) attachHover(true); }} onpointerleave={() => attachHover(false)} onmousedown={(e) => e.stopPropagation()}>
        {#if attachMenuOpen}
          {#if phoneUI}
            <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
            <div class="ap-scrim" class:closing={sheetClosing} class:above={sheetAbove && !sheetFull} style:--cmp-h="{cmpH}px" onclick={closeSheet}></div>
          {/if}
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <div class="attach-pop" class:sheet={phoneUI} class:full={sheetFull} class:above={sheetAbove && !sheetFull} class:dragging={!!sheetDrag} class:closing={sheetClosing}
            style:--dy={phoneUI ? `${sheetDy}px` : undefined} style:--cmp-h="{cmpH}px"
            role="menu" tabindex="-1" onmousedown={(e) => e.stopPropagation()}>
            {#if phoneUI}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="ap-head" onpointerdown={sheetDown} onpointermove={sheetMove} onpointerup={sheetUp} onpointercancel={sheetUp}>
                <div class="ap-grab"></div>
                <div class="ap-bar">
                  <button class="ap-close" onclick={closeSheet} aria-label={$t("Close")}>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M6 6l12 12M18 6 6 18"/></svg>
                  </button>
                  {#if attachmentMedia}
                  <button class="ap-album" class:open={albumMenu} disabled={gallery.state !== "ok"} onclick={toggleAlbums}>
                    <span>{albumName(album)}</span>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>
                  </button>
                  {#if gallerySel.length}<span class="ap-count">{$t("{n} selected", { n: gallerySel.length })}</span>{/if}
                  {:else}
                    <span class="ap-section-title">{attachSectionLabel(attachSection)}</span>
                  {/if}
                </div>
              </div>
              {#if albumMenu}
                <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
                <div class="ap-albums-veil" onclick={() => (albumMenu = false)}></div>
                <div class="ap-albums" role="listbox" aria-label={$t("Albums")}>
                  {#each albums as a (a.id)}
                    <button class="ap-alb" class:on={a.id === album} role="option" aria-selected={a.id === album} onclick={() => pickAlbum(a.id)}>
                      <span class="ap-alb-cover">{#if a.cover}<img src={a.cover} alt="" />{/if}</span>
                      <span class="ap-alb-name">{albumName(a.id)}</span>
                      <span class="ap-alb-n">{a.count}</span>
                    </button>
                  {/each}
                </div>
              {/if}
              {#if attachmentMedia}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="ap-gallery" bind:this={galleryEl} ontouchstart={gallerySwipeStart} ontouchend={gallerySwipeEnd} ontouchcancel={() => (galleryStart = null)}>
                <button class="ap-tile ap-pick ap-cam" class:live={!!camPeek} onclick={() => void shoot()}>
                  {#if camPeek}<video class="ap-cam-live" muted playsinline use:camVideo={camPeek}></video>{/if}
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M20 7h-3l-2-3H9L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2z"/><circle cx="12" cy="13" r="3.6"/></svg>
                  <span>{$t("Camera")}</span>
                </button>
                <button class="ap-tile ap-pick" onclick={() => { attachMenuOpen = false; pickAndSendFile("media"); }}>
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="3"/><circle cx="9" cy="10" r="2"/><path d="M21 16l-5-5-9 9"/></svg>
                  <span>{$t("Gallery")}</span>
                </button>
                {#if gallery.state === "denied"}
                  <button class="ap-tile ap-allow" disabled={galleryBusy} onclick={galleryAsk}><span>{$t("Allow access to photos")}</span></button>
                {:else if galleryBusy && !gallery.items.length}
                  <p class="ap-gallery-note" role="status">{$t("Loading…")}</p>
                {:else if !gallery.items.length && gallery.state === "ok"}
                  <p class="ap-gallery-note">{$t("No photos or videos here")}</p>
                {/if}
                {#if gallery.items.length}
                  <p class="ap-gallery-note">{$t("Tap a photo to preview. Tap its circle to select.")}</p>
                {/if}
                {#each gallery.items as g, gi (g.uri)}
                  {@const n = gallerySel.indexOf(g.uri)}
                  <div class="ap-tile" class:on={n >= 0}>
                    <button type="button" class="ap-preview-tile" aria-label={$t(g.video ? "Preview video" : "Preview photo")}
                      onclick={() => galleryPeek(gi)}>
                      {#if g.thumb}<img src={g.thumb} alt="" loading={gi < firstPage ? "eager" : "lazy"} decoding="async" />{/if}
                      {#if g.video}<span class="ap-dur">{fmtDur(g.duration)}</span>{/if}
                    </button>
                    <button type="button" class="ap-check-hit" aria-label={$t(g.video ? "Select video" : "Select photo")}
                      aria-pressed={n >= 0} onclick={() => galleryToggle(g.uri)}>
                      {@render selectionMark(n)}
                    </button>
                  </div>
                {/each}
                {#if gallery.state === "ok" && galleryMore && !galleryBusy}
                  <div use:morePhotos aria-hidden="true" style="height:1px;grid-column:1/-1"></div>
                {/if}
              </div>
              {:else if attachSection === "file"}
                <div class="ap-section">
                  {#if androidFiles}
                    <button class="ap-section-action" disabled={pickingStorage} onclick={() => browseAttachmentStorage("primary")}>
                      {@render attachIcon("file")}{$t("Internal storage")}
                    </button>
                    {#each attachmentVolumes.filter((volume) => !volume.primary) as volume (volume.id)}
                      <button class="ap-file-row" disabled={pickingStorage} onclick={() => browseAttachmentStorage(volume.id)}>
                        {@render attachIcon("file")}<span>{volume.label}</span>
                      </button>
                    {/each}
                  {/if}
                  <button class="ap-file-row" disabled={pickingStorage} onclick={() => browseAttachmentStorage()}>
                    {@html icons.attach}{$t("Browse device files")}
                  </button>
                  {#if recentAttachFiles.length}
                    <div class="ap-editor">
                      <label>{$t("Files from this chat")}<input type="search" bind:value={attachmentFileQuery} placeholder={$t("Search")} /></label>
                    </div>
                    {#each filteredAttachFiles as file (file.path)}
                      <button class="ap-file-row" onclick={() => pickRecentFile(file.path)}>{@render attachIcon("document")}<span>{file.name}</span></button>
                    {:else}
                      <p>{$t("Nothing found")}</p>
                    {/each}
                  {/if}
                </div>
              {:else if attachSection === "poll"}
                <div class="ap-section ap-poll">
                  {#if canSendKind(activeGroup, myUsername, "poll")}
                    <PollComposer inline onclose={closeSheet} />
                  {:else}
                    <p>{$t("Only admins can create polls here")}</p>
                  {/if}
                </div>
              {:else if (attachSection === "event" || attachSection === "checklist") && $activeChat}
                <div class="ap-section ap-poll">
                  {#key attachSection}
                    <PlannerComposer embedded={{ kind: attachSection === "event" ? "event" : "tasks", chat: $activeChat.id }} onclose={closeSheet} />
                  {/key}
                </div>
              {:else if attachSection === "sealed" && $activeChat}
                <div class="ap-section ap-poll"><CapsuleComposer embeddedPeer={$activeChat.id} onclose={closeSheet} /></div>
              {:else if attachSection === "article" && $activeChat}
                <div class="ap-section ap-poll">
                  <button class="ap-section-action" onclick={expandArticle}>{$t("Open full editor")}</button>
                  {#await import("./ArticleComposer.svelte") then { default: ArticleEditor }}
                    <ArticleEditor embedded={{ peerId: $activeChat.id }} onclose={closeSheet} />
                  {:catch}
                    <button class="ap-section-action" onclick={() => runAttach("article")}>{$t("Write an article")}</button>
                  {/await}
                </div>
              {:else if attachSection === "document" || attachSection === "board"}
                {@const kind = attachSection}
                <div class="ap-section">
                  <form class="ap-editor" onsubmit={(e) => { e.preventDefault(); void sendWorkspaceAttachment(kind); }}>
                    {#if kind === "document"}
                      <label>{$t("Title")}<input bind:value={documentDraft.title} required maxlength={120} /></label>
                      <label>{$t("Document")}<textarea bind:value={documentDraft.body} rows={8} maxlength={20000}></textarea></label>
                    {:else}
                      <label>{$t("Title")}<input bind:value={boardDraft.title} required maxlength={120} /></label>
                      {#each ["To do", "Doing", "Done"] as placeholder, i (i)}
                        <label>{$t("Column {n}", { n: i + 1 })}<input bind:value={boardDraft.columns[i]} placeholder={$t(placeholder)} maxlength={60} /></label>
                      {/each}
                      <label>{$t("One card per line")}<textarea bind:value={boardDraft.cards} rows={4}></textarea></label>
                    {/if}
                    <button type="submit" class="ap-section-action" disabled={attachmentSending}>{$t("Send")}</button>
                  </form>
                </div>
              {:else if attachSection === "music"}
                <div class="ap-section">
                  <button class="ap-section-action" disabled={pickingStorage} onclick={() => browseAttachmentStorage("", true)}>
                    {@render attachIcon("music")}{$t("Audio files on this device")}
                  </button>
                  {#if $musicOn}
                    <button class="ap-file-row" onclick={() => runAttach("music")}>{$t("Open music library")}</button>
                    <form class="ap-editor" onsubmit={(e) => { e.preventDefault(); void findAttachmentMusic(); }}>
                    <label>{$t("Search music")}<input type="search" bind:value={attachmentMusicQuery} required /></label>
                    {#if $musicSources.length > 1}
                      <label>{$t("Source")}<Select label={$t("Source")} bind:value={attachmentMusicSource} options={$musicSources.map(source => ({value:source,label:$t(source === "own" ? "Your library" : "Server")}))} /></label>
                    {/if}
                    <button type="submit" class="ap-section-action" disabled={attachmentMusicBusy || !$musicSources.length}>{$t("Search")}</button>
                  </form>
                  {#if attachmentMusicSearched && !attachmentSongs.length}<p>{$t("Nothing found")}</p>{/if}
                  {#each attachmentSongs as song (song.src + ":" + song.id + ":" + (song.nd ?? ""))}
                    <button class="ap-file-row" disabled={attachmentSending} onclick={() => sendAttachmentMusic(song)}>
                      {@render attachIcon("music")}<span>{song.title}{song.artist ? ` · ${song.artist}` : ""}</span>
                    </button>
                  {/each}
                  {/if}
                </div>
              {:else}
                <div class="ap-section">
                  <button class="ap-section-action" onclick={() => openAttachSection(attachSection)}>{$t("Open")} · {attachSectionLabel(attachSection)}</button>
                </div>
              {/if}
              <div class="ap-bottom">
                {#if attachmentMedia && gallerySel.length}{@render galBar()}{/if}
                <div class="ap-dock" class:floating={IS_MOBILE && $attachDock}>{@render attachActions()}</div>
              </div>
            {:else}
              {@render attachActions()}
            {/if}
          </div>
        {/if}
        {#snippet galBar()}
          <!-- Picked in the gallery: a caption and the send button, like Telegram. -->
          <div class="ap-capbar">
            <input class="ap-cap" placeholder={$t("Add a caption…")} bind:value={galCap}
              onkeydown={e => { if (!IS_MOBILE && e.key === "Enter" && !e.isComposing) { e.preventDefault(); void reviewGallery(); } }} />
            <button class="ap-go" disabled={reviewing} onclick={reviewGallery}>
              {$t("Next")} <span class="ap-go-n">{gallerySel.length}</span>
            </button>
          </div>
        {/snippet}
        {#snippet attachIcon(id: string)}
          {#if id === "camera"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M20 7h-3l-2-3H9L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2z"/><circle cx="12" cy="13" r="3.6"/></svg>
          {:else if id === "media"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="3"/><circle cx="9" cy="10" r="2"/><path d="M21 16l-5-5-9 9"/></svg>
          {:else if id === "file"}{@html icons.attach}
          {:else if id === "music"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>
          {:else if id === "bluetooth"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="7 7 17 17 12 22 12 2 17 7 7 17"/></svg>
          {:else if id === "article"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 4h12a3 3 0 0 1 3 3v14H7a3 3 0 0 1-3-3V4z"/><path d="M19 7v14"/><line x1="7" y1="9" x2="15" y2="9"/><line x1="7" y1="13" x2="15" y2="13"/></svg>
          {:else if id === "poll"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><line x1="6" y1="20" x2="6" y2="12"/><line x1="12" y1="20" x2="12" y2="4"/><line x1="18" y1="20" x2="18" y2="9"/></svg>
          {:else if id === "event"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="5" width="18" height="16" rx="3"/><line x1="3" y1="10" x2="21" y2="10"/><line x1="8" y1="3" x2="8" y2="7"/><line x1="16" y1="3" x2="16" y2="7"/></svg>
          {:else if id === "document"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/><line x1="8" y1="13" x2="16" y2="13"/><line x1="8" y1="17" x2="13" y2="17"/></svg>
          {:else if id === "board"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><line x1="9" y1="3" x2="9" y2="21"/><line x1="15" y1="3" x2="15" y2="21"/></svg>
          {:else if id === "checklist"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 7 6 9 10 5"/><line x1="13" y1="7" x2="20" y2="7"/><polyline points="4 15 6 17 10 13"/><line x1="13" y1="15" x2="20" y2="15"/></svg>
          {:else if id === "sealed"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="5" width="18" height="14" rx="2"/><polyline points="3 7 12 13 21 7"/><circle cx="18" cy="17" r="3" fill="var(--bg-shell)"/><path d="M18 15.5v1.6l1 .7"/></svg>
          {/if}
        {/snippet}
        {#snippet attachActions()}
            <!-- A few actions right away, the rest under "More" (what goes
                 where: Settings → Chat settings → Attach menu). -->
            {@const avail = ATTACH_ITEMS.filter((it) => attachAvailable(it.id) && !$attachHidden.includes(it.id))}
            {@const front = $attachFront.map((id) => avail.find((it) => it.id === id)).filter((it) => !!it)}
            {@const rest = avail.filter((it) => !$attachFront.includes(it.id))}
            <div class="ap-items" data-hscroll={phoneUI ? "" : undefined} use:attachCarousel>
            {#each (phoneUI ? [-1, 0, 1] : [0]) as copy (copy)}
            {#each (attachMore ? [...front, ...rest] : front) as it (it.id)}
              <button tabindex={copy === 0 ? undefined : -1} aria-hidden={copy === 0 ? undefined : true} class="ap-item" data-section={it.id} style:--ap-color={phoneUI ? $settings.customColors?.[attachColorKey(it.id)] : undefined} onclick={(e) => phoneUI ? attachTab(e, it.id) : runAttach(it.id)}>{@render attachIcon(it.id)}<span>{$t(it.label)}</span></button>
            {/each}
            {#each $attachBots as b (b.bot)}
                <!-- A bot's mini app (added from its chat), like Telegram's attachment-menu bots. -->
                <button tabindex={copy === 0 ? undefined : -1} aria-hidden={copy === 0 ? undefined : true} class="ap-item ap-bot" data-section={`bot:${b.bot}`} title={"@" + b.bot} onclick={(e) => phoneUI ? attachTab(e, `bot:${b.bot}`) : openAttachSection(`bot:${b.bot}`)}>
                  <span class="ap-bot-ava" style:background-image={$avatars[b.bot] ? `url("${$avatars[b.bot]}")` : undefined}>{$avatars[b.bot] ? "" : (b.title || b.bot).charAt(0).toUpperCase()}</span>
                  <span>{b.title || b.bot}</span>
                </button>
            {/each}
            {#each $pluginButtons as pb (pb.plugin + ":" + pb.id)}
                <!-- A plugin's own item (aqua.button, lib/plugins.ts). -->
                <button tabindex={copy === 0 ? undefined : -1} aria-hidden={copy === 0 ? undefined : true} class="ap-item" data-section={`plugin:${pb.plugin}:${pb.id}`} title={"🧩 " + pb.plugin} onclick={(e) => phoneUI ? attachTab(e, `plugin:${pb.plugin}:${pb.id}`) : openAttachSection(`plugin:${pb.plugin}:${pb.id}`)}>
                  <span class="ap-emoji">{pb.icon}</span><span>{pb.label}</span>
                </button>
            {/each}
            {#if rest.length && !attachMore}
              <button tabindex={copy === 0 ? undefined : -1} aria-hidden={copy === 0 ? undefined : true} class="ap-item more" onclick={() => (attachMore = true)}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="5" cy="12" r="1.2"/><circle cx="12" cy="12" r="1.2"/><circle cx="19" cy="12" r="1.2"/></svg>
                <span>{$t("More")} · {rest.length}</span>
              </button>
            {/if}
            {/each}
            </div>
        {/snippet}
        <button
          class="attach-btn"
          class:dm-hide={$activeChat?.id.startsWith("dm~")}
          class:disabled={!liveChat}
          class:open={attachMenuOpen}
          title={$t(liveChat ? "Attach — media, article, poll" : "Start a real chat first")}
          onclick={() => liveChat && toggleAttachmentSheet()}
        >{@html icons.attach}</button>
      </div>
      <div class="input-wrap">
        {#if atMatches.length}
          <div class="slash-pop" role="listbox" aria-label={$t("Mention")}>
            {#each atMatches as p, i (p.user)}
              <button class="slash-item" class:on={i === atIdx} role="option" aria-selected={i === atIdx}
                onmousedown={(e) => e.preventDefault()} onmouseenter={() => (atIdx = i)} onclick={() => pickAt(p.user)}>
                <span class="slash-cmd">{p.name}</span>
                <span class="slash-desc">@{p.user}</span>
              </button>
            {/each}
          </div>
        {/if}
        {#if slashMatches.length}
          <div class="slash-pop" role="listbox" aria-label={$t("Commands")}>
            {#each slashMatches as c, i (c.cmd)}
              <button class="slash-item" class:on={i === slashIdx} role="option" aria-selected={i === slashIdx}
                onmousedown={(e) => e.preventDefault()} onmouseenter={() => (slashIdx = i)} onclick={() => runSlash(c)}>
                <span class="slash-cmd">/{c.cmd}</span>
                <span class="slash-desc">{c.desc}</span>
              </button>
            {/each}
          </div>
        {/if}
        <RichComposer
          bind:this={composerEl}
          bind:value={text}
          placeholder={liveChat ? (isChannel && IS_MOBILE ? $t("Broadcast") : activeRoom ? $t("Message #{room}…", { room: activeRoom.name }) : $t("Message {name}…", { name: $activeChat.name.split(" ")[0] })) : $t("Start a real chat first — see the banner above")}
          resolve={(k) => emojiMap[k]}
          oninput={onComposerInput}
          onkeydown={onKey}
          onpastefiles={(f, p) => void pasteFiles(f, p)}
        />
        {#if liveChat && $activeChat && !isChannel && (text.split("\n").length >= 3 || text.length > 160)}
          <!-- Telegram: a long text opens in the full editor (an article). -->
          <button class="compose-expand" title={$t("Expand into an article")} aria-label={$t("Expand into an article")}
            onmousedown={(e) => e.preventDefault()}
            onclick={() => { if (!$activeChat) return; const body = text; text = ""; openArticleComposer($activeChat.id, body); }}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 4h6v6M20 4l-7 7M10 20H4v-6M4 20l7-7"/></svg>
          </button>
        {/if}
        <button
          class="emoji-in"
          class:disabled={!liveChat}
          title={$t(liveChat ? "Emoji, stickers & GIFs (Ctrl+E)" : "Start a real chat first")}
          data-emoji-anchor
          onmouseenter={emojiHoverIn}
          onmouseleave={emojiHoverOut}
          onclick={() => {
            hoverOpened = false;
            if ($pickerState.open) {
              closeMediaPicker();
              // Phones: back to the keyboard, like Telegram's ⌨ button.
              if (matchMedia("(max-width: 720px)").matches) composerEl?.focus?.();
            } else if (liveChat && $activeChat) openMediaPicker($activeChat.id);
          }}
        >{#if $pickerState.open}<span class="kb-ico">{@html KEYBOARD_ICON}</span>{:else}{@html $pickerTab === "stickers" ? STICKER_ICON : $pickerTab === "gifs" ? GIF_ICON : SMILE_ICON}{/if}</button>
      </div>
      {#if text.trim().length === 0 && liveChat}
        <!-- One button: tap switches mic↔camera, hold to record -->
        <button
          class="send-btn media-btn"
          class:recording
          title={$t(mediaMode === "voice" ? "Hold to record voice · tap to switch to video" : "Hold for a round video · tap to switch to voice")}
          onpointerdown={mediaDown}
          onpointermove={mediaMove}
          onpointerup={mediaUp}
        >
          {#if mediaMode === "voice"}
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <path d="M12 1a3 3 0 0 0-3 3v8a3 3 0 0 0 6 0V4a3 3 0 0 0-3-3z"/>
              <path d="M19 10v2a7 7 0 0 1-14 0v-2"/>
              <line x1="12" y1="19" x2="12" y2="23"/>
              <line x1="8" y1="23" x2="16" y2="23"/>
            </svg>
          {:else}
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <path d="M23 7l-7 5 7 5V7z"/>
              <rect x="1" y="5" width="15" height="14" rx="2" ry="2"/>
            </svg>
          {/if}
        </button>
      {:else}
        <!-- pointerdown doesn't take the focus: the field keeps it, the phone's
             keyboard stays open after sending (it closed after every message). -->
        <button class="send-btn" class:ready={text.trim().length > 0 && slowLeft <= 0} onpointerdown={(e) => e.preventDefault()} onclick={submit} title={slowLeft > 0 ? `Slow mode: ${slowLeft}s` : "Send"}>
          {#if slowLeft > 0}<span class="slow-left">{slowLeft}</span>{:else}{@html icons.send}{/if}
        </button>
      {/if}
    </div>
    {/if}
  {/if}
  {#snippet selectionMark(index: number)}
          <span class="ap-check" class:chosen={index >= 0} aria-hidden="true">
            {#if index >= 0}
              {#if gallerySel.length === 1}{@html icons.check}{:else}{index + 1}{/if}
            {/if}
          </span>
        {/snippet}
  {#if pickedPreview}
    {@const preview = pickedPreview}
    <div class="picked-preview" data-own-back
      ontouchstart={e => previewTouch = e.touches.length === 1 && !(e.target as Element).closest("button,input,[role=slider]") ? e.touches[0] : undefined}
      ontouchend={previewSwipe} ontouchcancel={() => previewTouch = undefined} role="dialog" aria-modal="true" aria-label={$t(preview.video ? "Video" : "Photo")} tabindex="-1"
      onmousedown={(event) => event.stopPropagation()}>
      <header><button data-x data-keep-x onclick={closePickedPreview} aria-label={$t("Back")}>←</button>
        {#if preview.video || (preview.mime.startsWith("image/") && preview.mime !== "image/gif")}
          <button onclick={() => void editGalleryMedia(preview)}>{$t("Edit")}</button>
        {/if}
        <button class="preview-selection" onclick={() => galleryToggle(preview.uri)}
          aria-label={$t(preview.video ? "Select video" : "Select photo")} aria-pressed={gallerySel.includes(preview.uri)}>
          {@render selectionMark(gallerySel.indexOf(preview.uri))}
        </button></header>
      {#if preview.video && preview.url}
        <div class="picked-player"><MediaPlayer src={preview.url} kind="video" resumeKey={false} autoplay /></div>
      {:else if preview.url || preview.thumb}
        <img src={preview.url || preview.thumb} alt="" />
      {/if}
      {#if preview.loading}<span role="status">{$t("Loading…")}</span>{/if}
    </div>
  {/if}
  {#if cmtPeek}
    {@const root = cmtPeek}
    <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
    <div class="cp-veil" onclick={() => (cmtPeek = null)}>
      <div class="cp-card" onclick={(e) => e.stopPropagation()}>
        <div class="cp-head"><b>{$t("Comments")}</b><small>{cmtPeekItems.length}</small></div>
        <div class="cp-root">{previewLine(root)}</div>
        <div class="cp-list">
          {#each cmtPeekItems as c (c.id)}
            <div class="cp-row" class:mine={c.outgoing}>
              <span class="cp-av" style:background-image={$avatars[c.from] ? `url("${$avatars[c.from]}")` : undefined}>{$avatars[c.from] ? "" : c.from.slice(0, 1).toUpperCase()}</span>
              <div class="cp-b"><b>{c.from}</b><span>{c.t}</span><small>{c.time}</small></div>
            </div>
          {:else}
            <div class="cp-empty">{$t("No comments yet")}</div>
          {/each}
        </div>
        <button class="cp-open" onclick={() => { const r = root; cmtPeek = null; openThread(r, "comments"); }}>{$t("Open comments")}</button>
      </div>
    </div>
  {/if}
  {#if quoteChip && !menu.open}
    {@const qc = quoteChip}
    <button class="quote-chip" style:left="{qc.x}px" style:top="{qc.y}px"
      onpointerdown={(e) => e.preventDefault()} onclick={() => quoteRow(qc.row, qc.text)}>
      <svg viewBox="0 0 24 24" fill="currentColor"><path d="M10 7H6a2 2 0 0 0-2 2v4a2 2 0 0 0 2 2h2v2a2 2 0 0 1-2 2v1a3 3 0 0 0 3-3v-8a2 2 0 0 0 0-2Zm9 0h-4a2 2 0 0 0-2 2v4a2 2 0 0 0 2 2h2v2a2 2 0 0 1-2 2v1a3 3 0 0 0 3-3V9a2 2 0 0 0 1-2Z"/></svg>
      {$t("Quote")}
    </button>
  {/if}
  {#if peek}
    <div class="sticker-peek" aria-hidden="true">
      <div class="sp-media"><AnimatedMedia src={peek.url} mime={peek.mime} play="auto" /></div>
    </div>
  {/if}
  {#if onceView}
    {@const ov = onceView}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="once-view" tabindex="-1" data-phone-full role="dialog" aria-modal="true" data-own-back aria-label={$t("View once")} onclick={() => void closeOnce()} oncontextmenu={(e) => e.preventDefault()}>
      {#if ov.video}
        <!-- svelte-ignore a11y_media_has_caption -->
        <video use:streamSrc={ov.url} autoplay playsinline controlslist="nodownload noplaybackrate" disablepictureinpicture onended={() => void closeOnce()} onclick={(e) => e.stopPropagation()}></video>
      {:else}
        <img src={ov.url} alt="" draggable="false" onload={startOnceTimer} onerror={() => void closeOnce()} />
      {/if}
      <div class="once-hint">① {$t("View once — tap to close; it's gone after that")}</div>
    </div>
  {/if}
  {#if systemInfo && $activeChat?.id === systemInfo}
    <div class="system-details" data-phone-full data-own-back tabindex="-1" role="dialog" aria-modal="true" aria-label={$activeChat.name}>
      <header>
        <button onclick={() => (systemInfo = "")} aria-label={$t("Back")}>{@html icons.back}</button>
        <strong>{$activeChat.name}</strong>
      </header>
      <div class="system-details-body">
        <div class="system-hero"><span class="avatar" style:--gradient={$activeChat.gradient}>{$activeChat.letter}</span><h2>{$activeChat.name}</h2></div>
        <ChatDetailActions actions={detailActions(systemInfo)} onchoose={(action) => { systemInfo = ""; action.run(); }} />
        <SharedMedia peerId={systemInfo} title={$activeChat.name} />
      </div>
    </div>
  {/if}
  {#if themeFor}<ChatThemeSheet chat={themeFor} name={$activeChat?.name ?? ""} onclose={() => (themeFor = null)} />{/if}
</main>

<svelte:window onmousedown={(e) => { if ((ttlMenu || callMenu || toolsMenu) && !(e.target as HTMLElement).closest?.(".ttl-wrap")) { ttlMenu = false; callMenu = false; toolsMenu = false; } }} />

<dialog class="as-dialog" bind:this={asDialog} onclose={() => (identityOpen = false)} aria-labelledby="send-as-title">
  <form class="as-form" onsubmit={(e) => { e.preventDefault(); confirmIdentity(); }}>
    <header>
      <h2 id="send-as-title">{$t("Send message as…")}</h2>
      <p>{$t("Choose the name shown on your messages in this chat.")}</p>
    </header>
    <div class="as-options">
      <label class="as-option">
        <span class="as-av" aria-hidden="true">
          {#if $ownAvatar}<img src={$ownAvatar} alt="" />{:else}{($myProfile.display_name || myUsername || "?").charAt(0).toUpperCase()}{/if}
        </span>
        <span class="as-tx"><b>{$myProfile.display_name || myUsername}</b><small>{$t("personal account")}</small></span>
        <input type="radio" name="identity" value="" bind:group={asDraft} />
      </label>
      {#each asChoices as group (group.id)}
        <label class="as-option">
          <span class="as-av" aria-hidden="true" style:--gradient={group.gradient}>
            {#if $avatars[group.id]}<img src={$avatars[group.id]} alt="" />{:else}{group.title.charAt(0).toUpperCase()}{/if}
          </span>
          <span class="as-tx"><b>{group.title}</b><small>{$tn(group.members.length, group.kind === "channel" ? "subscriber" : "member")}{#if asNote(group)} · {asNote(group)}{/if}</small></span>
          <input type="radio" name="identity" value={group.id} bind:group={asDraft} />
        </label>
      {/each}
    </div>
    <footer>
      <button type="button" data-x onclick={() => asDialog?.close()}>{$t("Cancel")}</button>
      <button type="submit">{$t("Done")}</button>
    </footer>
  </form>
</dialog>

{#if (audit && audit.edit_audit?.length && isAdmin(activeGroup, myUsername)) || translation !== null}
  <div class="audit-shade">
    <button class="audit-dismiss" aria-label={$t("Close")} tabindex="-1" onclick={() => { audit = null; translation = null; }}></button>
    <div class="audit-card" role="dialog" aria-modal="true" aria-label={$t(translation !== null ? "Translation" : "Edit details")} tabindex="-1" use:focusAuditDialog
      onkeydown={e => {
        if (e.key === "Escape") { e.stopPropagation(); audit = null; translation = null; }
        if (e.key === "Tab") { e.preventDefault(); e.currentTarget.querySelector<HTMLButtonElement>("header button")?.focus(); }
      }}>
      <header><strong>{$t(translation !== null ? "Translation" : "Edit details")}</strong><button aria-label={$t("Close")} onclick={() => { audit = null; translation = null; }}>×</button></header>
      {#if translation !== null}
        <div class="audit-entry"><p>{translation}</p></div>
      {:else}
      {#each [...(audit?.edit_audit ?? [])].reverse().filter(e => Date.now() - e.at * 1000 < 86_400_000) as edit, i (i)}
        <div class="audit-entry"><span>@{edit.editor} · {auditDate(edit.at)}</span><p>{edit.previous}</p></div>
      {/each}
      {/if}
    </div>
  </div>
{/if}

<style>
  .ctx-meta { border-top: 1px solid var(--border); margin-top: 4px; padding: 7px 12px 3px; color: var(--fg-muted); font-size: 11px; display: flex; flex-wrap: wrap; gap: 8px; justify-content: space-between; }

  .signature-link, button.edit-audit { border: 0; background: transparent; padding: 0; color: inherit; font: inherit; cursor: pointer; }
  .signature-link:hover, button.edit-audit:hover { text-decoration: underline; }
  .edit-audit { color: var(--fg-muted); font-size: 11px; }
  .audit-shade { position: fixed; inset: 0; display: grid; place-items: center; z-index: 400; padding: 16px; }
  .audit-dismiss { position: absolute; inset: 0; background: #0007; border: 0; cursor: default; }
  .audit-card { position: relative; background: var(--bg-surface); width: min(400px, 100%); max-height: min(68vh, 540px); overflow: auto; color: var(--fg); border: 1px solid var(--border); border-radius: 14px; box-shadow: var(--shadow-lift); }
  .audit-card header { display: flex; justify-content: space-between; align-items: center; padding: 12px 16px; border-bottom: 1px solid var(--border); }
  .audit-card header button { border: 0; background: transparent; color: inherit; font-size: 20px; cursor: pointer; }
  .audit-entry { padding: 10px 16px; }
  .audit-entry span { font-size: 12px; color: var(--fg-muted); }
  .audit-entry p { margin: 4px 0; user-select: text; white-space: pre-wrap; overflow-wrap: anywhere; }

  .post-foot { display: flex; align-items: center; gap: 8px; margin-top: 3px; }
  .post-foot.out { align-self: flex-end; }
  .post-foot .thread-chip { margin-top: 0; }
  .views-chip { font-size: 11.5px; color: var(--fg-dim); font-variant-numeric: tabular-nums; }
  .pm-views, .pm-sign { order: -1; display: inline-flex; align-items: center; gap: 3px; white-space: nowrap; }
  .pm-sign { min-width: 0; max-width: min(52vw, 240px); flex-wrap: wrap; }
  .signature-name { max-width: 100%; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pm-views { margin-right: 4px; }
  .pm-views svg { width: 13px; height: 13px; }
  .event-room { color: var(--accent); font-weight: 600; }
  .event-room.ended { color: var(--fg-dim); }
  .thread-chip { display: inline-flex; align-items: center; gap: 6px; margin-top: 3px; padding: 4px 10px; border-radius: 999px; border: 1px solid var(--border); background: var(--bg-bubble-in); color: var(--accent); font: inherit; font-size: 12px; font-weight: 700; cursor: pointer; transition: border-color 0.12s, background 0.12s; }
  .thread-chip.out { align-self: flex-end; }
  .thread-chip:hover { border-color: var(--accent); }
  .tc-arrow { color: var(--fg-dim); font-size: 14px; line-height: 1; }
  .lock-gate { position: absolute; inset: 0; z-index: 30; display: grid; place-items: center; background: var(--bg-shell); animation: ttl-pop 0.18s ease-out; }
  .lg-card { width: min(320px, calc(100% - 32px)); display: flex; flex-direction: column; align-items: center; gap: 8px; text-align: center; }
  .lg-ic { width: 64px; height: 64px; border-radius: 50%; display: grid; place-items: center; background: var(--accent-soft); color: var(--accent); margin-bottom: 6px; }
  .lg-ic :global(svg) { width: 28px; height: 28px; }
  .lg-card b { font-size: 17px; }
  .lg-sub, .lg-hint { font-size: 13px; color: var(--fg-muted); }
  .lg-in { width: 100%; box-sizing: border-box; margin-top: 6px; padding: 11px 14px; border-radius: calc(12px * var(--rk, 1)); border: 1px solid var(--border-strong); background: var(--bg-input); color: var(--fg); font: inherit; font-size: 15px; text-align: center; outline: none; }
  .lg-in:focus { border-color: var(--accent); }
  .lg-in.err { border-color: #ff5c5c; animation: lg-shake 0.3s; }
  .lg-err { font-size: 12.5px; color: #ff5c5c; }
  .lg-bio { display: inline-flex; align-items: center; gap: 8px; margin-top: 4px; border: none; background: none; color: var(--accent); font: 600 14px var(--font-ui); cursor: pointer; padding: 8px; }
  .lg-bio svg { width: 26px; height: 26px; }
  .lg-btn { width: 100%; border: none; border-radius: calc(12px * var(--rk, 1)); padding: 11px; background: var(--accent); color: #06070C; font: inherit; font-weight: 800; cursor: pointer; }
  .lg-btn:disabled { opacity: 0.6; }
  @keyframes lg-shake { 25% { transform: translateX(-6px); } 75% { transform: translateX(6px); } }
  .ctx-emoji.fav { position: relative; }
  .ctx-emoji.fav::after { content: ""; position: absolute; right: -3px; top: 20%; bottom: 20%; width: 1px; background: var(--border-strong); }
  .sb-reacts { display: flex; align-items: center; gap: 5px; padding: 4px 14px 8px; overflow-x: auto; scrollbar-width: none; animation: ttl-pop 0.14s ease-out; }
  .sb-rl { font-size: 11px; font-weight: 700; color: var(--fg-dim); text-transform: uppercase; letter-spacing: 0.04em; margin-right: 4px; white-space: nowrap; }
  .sb-react { display: inline-flex; align-items: center; gap: 4px; padding: 3px 9px; border-radius: 999px; border: 1px solid var(--border); background: var(--bg-input); color: var(--fg); font: inherit; font-size: 14px; cursor: pointer; flex-shrink: 0; }
  .sb-react i { font-style: normal; font-size: 11px; color: var(--fg-dim); }
  .sb-react.on { border-color: var(--accent); background: var(--accent-soft); }
  .sbr-media { width: 18px; height: 18px; display: inline-grid; }
  .sbr-media :global(img), .sbr-media :global(video), .sbr-media :global(canvas) { width: 18px; height: 18px; object-fit: contain; }
  .card-meta { font-size: 10.5px; color: var(--fg-dim); padding: 2px 6px 0; font-variant-numeric: tabular-nums; }
  :global(.flash) .bubble, :global(.flash) .ev, :global(.flash) .tl { animation: msg-flash 1.3s ease-out; }
  /* The whole row lights up too (boards, documents, stickers have no bubble). */
  :global(.msg.flash) { animation: row-flash 1.4s ease-out; border-radius: calc(12px * var(--rk, 1)); }
  @keyframes row-flash { 0%, 35% { background: color-mix(in srgb, var(--accent) 22%, transparent); } 100% { background: transparent; } }
  @keyframes msg-flash { 0%, 30% { box-shadow: 0 0 0 3px var(--accent); } 100% { box-shadow: 0 0 0 0 transparent; } }
  /* "Forwarded from" — the author's avatar in the corner. */
  /* Forwarded: one quiet line over the bubble (no pill, no avatar) — the
     pills stacked over every message looked heavy. */
  .fwd-tag {
    display: inline-flex; align-items: center; gap: 5px; max-width: min(100%, 420px);
    margin: 0 4px 1px; padding: 0; border: none; background: none;
    color: var(--accent); font: inherit; font-size: 12px; font-weight: 600; cursor: pointer; text-align: left;
  }
  .fwd-tag::before { content: "↪"; font-size: 13px; }
  .fwd-tag.out { align-self: flex-end; }
  .fwd-tag:disabled { cursor: default; }
  .fwd-tag:not(:disabled):hover .fwd-txt b { text-decoration: underline; }
  .fwd-av { display: none; }
  .fwd-txt { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .fwd-txt i { font-style: normal; color: var(--fg-dim); }
  .fwd-txt b { color: var(--accent); }
  .fwd-chat { color: var(--fg-dim); }
  /* Bot keyboards */
  .ikb { display: flex; flex-direction: column; gap: 4px; margin-top: 4px; width: min(100%, 420px); }
  .ikb-row { display: flex; gap: 4px; }
  .ikb-btn {
    flex: 1; min-width: 0; position: relative; display: flex; align-items: center; justify-content: center; gap: 6px;
    padding: 8px 10px; border-radius: calc(10px * var(--rk, 1)); border: 1px solid color-mix(in srgb, var(--accent) 25%, transparent);
    background: color-mix(in srgb, var(--bg-bubble-in) 82%, var(--accent) 18%); color: var(--fg);
    font: inherit; font-size: 13.5px; font-weight: 600; cursor: pointer; transition: background 0.12s, transform 0.08s;
  }
  .ikb-btn span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ikb-btn:hover { background: color-mix(in srgb, var(--bg-bubble-in) 70%, var(--accent) 30%); }
  .ikb-btn:active { transform: scale(0.98); }
  .ikb-btn.busy { opacity: 0.6; }
  .ikb-btn.busy::after { content: ""; position: absolute; right: 8px; width: 10px; height: 10px; border-radius: 50%; border: 2px solid var(--accent-soft); border-top-color: var(--accent); animation: ikb-rot 0.7s linear infinite; }
  @keyframes ikb-rot { to { transform: rotate(360deg); } }
  .ikb-ic { font-style: normal; font-size: 11px; color: var(--accent); margin-left: 6px; }
  .rkb { display: flex; flex-direction: column; gap: 5px; padding: 8px 12px 4px; animation: ttl-pop 0.14s ease-out; }
  .rkb.many { max-height: 190px; overflow-y: auto; }
  .rkb-row { display: flex; gap: 5px; }
  .rkb-btn { flex: 1; min-width: 0; padding: 10px 8px; border-radius: calc(10px * var(--rk, 1)); border: 1px solid var(--border); background: var(--bg-input); color: var(--fg); font: inherit; font-size: 14px; font-weight: 600; cursor: pointer; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rkb-btn:hover { background: var(--bg-hover); border-color: var(--border-strong); }
  .rkb-toggle.on { color: var(--accent); }
  .bot-menu-btn { display: inline-flex; align-items: center; gap: 6px; flex-shrink: 0; height: 36px; padding: 0 12px; border-radius: calc(10px * var(--rk, 1)); border: none; background: var(--accent); color: #06070C; font: inherit; font-size: 13px; font-weight: 700; cursor: pointer; max-width: 160px; }
  .bot-menu-btn span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .bot-menu-btn svg { width: 16px; height: 16px; flex-shrink: 0; }
  .ttl-wrap { position: relative; display: inline-flex; }
  .chat-header:has(.hm-drop) { z-index: 6; }
  .ttl-wrap.hm-drop {
    position: absolute; inset: calc(100% + 6px) 0 auto; display: flex; flex-direction: column; gap: 2px;
    max-height: 55dvh; overflow-y: auto; padding: 6px 8px; border: 1px solid var(--border);
    border-radius: calc(14px * var(--rk, 1));
    background: linear-gradient(var(--bg-surface), var(--bg-surface)), var(--bg-shell);
  }
  .hm-drop .hm-item { padding: 10px; }
  .hm-drop-ttl { padding: 6px 6px 4px; }
  .hm-pop { width: 270px; padding: 6px; display: flex; flex-direction: column; gap: 2px; }
  .hm-item { display: flex; align-items: center; gap: 11px; width: 100%; padding: 8px 10px; border: none; border-radius: calc(10px * var(--rk, 1)); background: none; color: var(--fg); font: inherit; text-align: left; cursor: pointer; transition: background 0.12s; }
  .hm-item:hover { background: var(--bg-hover); }
  .hm-item.on .hm-ic { color: var(--accent); background: var(--accent-soft); }
  .hm-ic { width: 32px; height: 32px; flex-shrink: 0; border-radius: calc(9px * var(--rk, 1)); display: grid; place-items: center; background: var(--bg-input); color: var(--fg-muted); }
  .hm-ic :global(svg) { width: 17px; height: 17px; }
  .hm-tx { min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .hm-tx b { font-size: 13.5px; font-weight: 600; }
  .hm-tx small { font-size: 11.5px; color: var(--fg-dim); }
  .call-btn { position: relative; }
  .call-btn.live { color: var(--online); }
  .hm-caret { position: absolute; right: 3px; bottom: 4px; width: 0; height: 0; border-left: 3px solid transparent; border-right: 3px solid transparent; border-top: 4px solid currentColor; opacity: 0.6; }
  .ttl-btn { position: relative; }
  .ttl-btn.on { color: var(--accent); }
  .ttl-badge { position: absolute; right: -2px; bottom: 0; font-size: 9px; font-weight: 800; line-height: 1; padding: 2px 3px; border-radius: calc(6px * var(--rk, 1)); background: var(--accent); color: #06070C; pointer-events: none; }
  .ttl-pop {
    position: absolute; top: calc(100% + 8px); right: 0; z-index: 40; width: 290px;
    background: var(--bg-shell); border: 1px solid var(--border-strong); border-radius: calc(14px * var(--rk, 1)); padding: 12px;
    box-shadow: 0 18px 40px -12px rgba(0, 0, 0, 0.55); animation: ttl-pop 0.16s cubic-bezier(.2,.9,.3,1.15); transform-origin: top right;
    cursor: default;
  }
  @keyframes ttl-pop { from { opacity: 0; transform: translateY(-6px) scale(0.97); } }
  .ttl-h { font-size: 12px; font-weight: 800; color: var(--accent); margin-bottom: 8px; }
  .ttl-opts { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; }
  .ttl-opts button { border: 1px solid var(--border); background: var(--bg-input); color: var(--fg); border-radius: calc(9px * var(--rk, 1)); padding: 7px 4px; font: inherit; font-size: 12.5px; font-weight: 600; cursor: pointer; transition: background 0.12s, border-color 0.12s; }
  .ttl-opts button:hover:not(:disabled) { background: var(--bg-hover); border-color: var(--border-strong); }
  .ttl-opts button.on { background: var(--accent-soft); border-color: var(--accent); color: var(--accent); }
  .ttl-opts button:disabled { opacity: 0.55; cursor: default; }
  .ttl-note { font-size: 11.5px; color: var(--fg-dim); line-height: 1.45; margin-top: 8px; }
  .ttl-sep { height: 1px; background: var(--border); margin: 10px -12px; }
  .ttl-toggle { width: 100%; display: flex; align-items: center; gap: 10px; border: none; background: none; color: var(--fg); padding: 2px 0; text-align: left; font: inherit; cursor: pointer; }
  .ttl-tt { flex: 1; display: flex; flex-direction: column; gap: 2px; }
  .ttl-tt b { font-size: 13px; }
  .ttl-tt span { font-size: 11.5px; color: var(--fg-dim); }
  .ttl-sw { width: 34px; height: 20px; border-radius: calc(10px * var(--rk, 1)); background: var(--bg-hover); border: 1px solid var(--border-strong); position: relative; flex-shrink: 0; transition: background 0.15s; }
  .ttl-sw::after { content: ""; position: absolute; top: 2px; left: 2px; width: 14px; height: 14px; border-radius: 50%; background: var(--fg-muted); transition: transform 0.15s, background 0.15s; }
  .ttl-sw.on { background: var(--accent); border-color: transparent; }
  .ttl-sw.on::after { transform: translateX(14px); background: #fff; }
  .active-chat {
    position: relative; /* anchor the floating jump-to-bottom button */
    display: flex;
    flex-direction: column;
    min-width: 0;
    background:
      radial-gradient(1200px 500px at 80% -20%, color-mix(in srgb, var(--accent) 4%, transparent), transparent),
      radial-gradient(900px 400px at 10% 110%, color-mix(in srgb, var(--accent-2) 4%, transparent), transparent),
      var(--bg-shell);
  }
  .empty {
    place-self: center;
    color: var(--fg-dim);
    padding: 40px;
  }

  /* Header */
  .activity-ind { color: var(--accent); max-width: 320px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .activity-ind b { font-weight: 700; }
  .chat-header.clickable { cursor: pointer; }
  .chat-header.clickable:hover .peer-name { color: var(--accent); }
  .chat-header.clickable:hover { background: color-mix(in srgb, var(--bg-hover) 55%, transparent); }
  .chat-header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 20px;
    border-bottom: 1px solid var(--border);
    background: color-mix(in srgb, var(--bg-shell) 70%, transparent);
    position: relative;
    flex-shrink: 0;
  }
  .chat-identity { display: contents; }
  /* Mobile-only back button (returns to the chat list). */
  .back-btn {
    display: none;
    width: 36px; height: 36px;
    background: transparent; border: none;
    color: var(--fg-muted); cursor: pointer;
    border-radius: calc(9px * var(--rk, 1)); flex-shrink: 0;
    align-items: center; justify-content: center;
  }
  .back-btn:hover { background: var(--bg-hover); color: var(--fg); }
  .back-btn svg { width: 22px; height: 22px; }
  @media (max-width: 720px) { .back-btn { display: inline-flex; } }
  /* Phone header: one line of status, compact action buttons. */
  @media (max-width: 720px) {
    .chat-header { gap: 6px; padding-left: 4px; padding-right: 6px; }
    .peer-status { flex-wrap: nowrap; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
    .chat-header .peer-status .e2ee, .chat-header .peer-status .sep { display: none !important; }
    .chat-actions { gap: 0; }
    .chat-actions .icon-btn { width: 34px; height: 34px; }
    .kbds { display: none; }
  }

  .peer-info { flex: 1; min-width: 0; }
  .peer-name {
    font-size: 15.5px;
    font-weight: 700;
    margin: 0;
    color: var(--fg);
    display: flex;
    align-items: center;
    gap: 5px;
    letter-spacing: -0.01em;
  }
  .e2ee-btn { background: none; border: none; padding: 0; font: inherit; color: inherit; cursor: pointer; }
  .e2ee-btn:hover { text-decoration: underline; }
  /* The CeZeOs sun: the theme's accent; dim until the code is compared. */
  .key-sun svg { width: 17px; height: 17px; display: block; }
  /* The CeZeOs sun is always its own dark green, whatever the theme (owner). */
  .key-sun { --sun: var(--cezeos-green); }
  .sun-none svg { color: var(--sun); opacity: .7; }
  .verified-btn.sun-none:hover svg { opacity: 1; }
  .sun-mine svg, .sun-both svg { color: var(--sun); }
  .sun-both svg { filter: drop-shadow(0 0 4px color-mix(in srgb, var(--sun) 55%, transparent)); }
  .sun-changed svg { color: var(--warn, #F0B232); }
  .verified-btn {
    background: transparent;
    border: none;
    padding: 0;
    cursor: pointer;
    display: inline-flex;
  }
  .verified-badge :global(svg) { width: 14px; height: 14px; color: var(--accent); filter: drop-shadow(0 0 4px var(--accent-glow)); }
  .now-playing {
    display: inline-flex; align-items: center; gap: 6px;
    margin-top: 2px; max-width: 320px;
    font-size: 12px; color: var(--accent); text-decoration: none;
  }
  .np-note { animation: np-bounce 1.4s ease-in-out infinite; }
  @keyframes np-bounce { 0%,100% { transform: translateY(0); } 50% { transform: translateY(-2px); } }
  .np-text { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .now-playing:hover .np-text { text-decoration: underline; }
  .peer-custom-status { margin-top: 2px; font-size: 12px; color: var(--fg-muted); }

  .peer-status {
    font-size: 12.5px;
    color: var(--fg-muted);
    margin-top: 2px;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .peer-status .sep { color: var(--fg-dim); }
  .peer-status .e2ee {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--accent);
    font-weight: 500;
  }
  .peer-status .e2ee :global(svg) { width: 11px; height: 11px; }

  .avatar-btn { border: none; cursor: pointer; padding: 0; font: inherit; color: #06070C; }
  .group-name-btn { background: none; border: none; padding: 0; font: inherit; color: inherit; cursor: pointer; }
  .group-name-btn:hover { color: var(--accent); }
  .group-sub { background: none; border: none; padding: 0; font: inherit; color: var(--fg-muted); cursor: pointer; }
  .group-sub:hover { color: var(--accent); }
  .channel-locked {
    display: flex; align-items: center; justify-content: center; gap: 8px;
    padding: 16px; margin: 10px 14px; border-radius: calc(12px * var(--rk, 1));
    background: var(--bg-input); border: 1px solid var(--border);
    color: var(--fg-muted); font-size: 13px;
  }
  .channel-locked :global(svg) { width: 14px; height: 14px; color: var(--fg-dim); }
  .req-bar { margin: 8px 14px 0; padding: 10px 12px; border-radius: calc(12px * var(--rk, 1)); background: var(--bg-input); border: 1px solid var(--border);
    display: flex; align-items: center; gap: 10px; flex-wrap: wrap; font-size: 13px; color: var(--fg-muted); }
  .req-bar > span { flex: 1; min-width: 180px; }
  .req-acts { display: flex; gap: 8px; }
  .req-acts button { padding: 7px 14px; border-radius: calc(10px * var(--rk, 1)); border: 1px solid var(--border-strong); background: var(--bg-surface); color: var(--accent); font: inherit; font-weight: 700; cursor: pointer; }
  .channel-mute {
    margin: 10px 14px; padding: 13px; border-radius: calc(12px * var(--rk, 1)); cursor: pointer;
    background: var(--bg-input); border: 1px solid var(--border);
    color: var(--accent); font: inherit; font-weight: 800; font-size: 14px; letter-spacing: 0.02em;
    transition: background 0.15s;
  }
  .channel-mute:hover { background: color-mix(in srgb, var(--accent) 10%, var(--bg-input)); }
  .messages.protected { user-select: none; -webkit-user-select: none; }
  .member-tag {
    font-size: 10.5px; font-weight: 700; padding: 1px 6px; border-radius: calc(5px * var(--rk, 1));
    color: var(--fg-muted); background: var(--bg-input); border: 1px solid var(--border);
  }
  .member-tag.admin { color: var(--accent); border-color: color-mix(in srgb, var(--accent) 40%, transparent); background: color-mix(in srgb, var(--accent) 12%, transparent); }
  .admin-title { font-size: 11px; color: var(--fg-dim); font-style: italic; }
  .mflag { font-size: 10.5px; font-style: italic; color: var(--fg-dim); margin-right: 4px; cursor: help; }
  .mflag.del { color: #ff8f8f; }
  .live-bubble { position: relative; }
  .live-vid { display: block; cursor: pointer; }
  .live-badge { position: absolute; left: 8px; top: 8px; font-size: 10px; font-weight: 800; letter-spacing: .05em; padding: 2px 6px; border-radius: calc(8px * var(--rk, 1)); background: rgba(0,0,0,.45); color: #fff; pointer-events: none; }
  .mflag.via, .near-badge { font-style: normal; font-size: 9.5px; font-weight: 800; letter-spacing: .04em; padding: 1px 4px; border-radius: calc(5px * var(--rk, 1)); background: color-mix(in srgb, #0A84FF 22%, transparent); color: #5AB0FF; }
  /* "Edited": a small pencil by the time instead of a word (Telegram). */
  .mflag.pen { display: inline-flex; vertical-align: -1px; font-style: normal; opacity: .75; }
  .mflag.pen svg { width: 11px; height: 11px; }
  .slow-left { font-size: 12px; font-weight: 800; color: var(--fg-muted); font-variant-numeric: tabular-nums; }
  .hdr-clan { margin-left: 6px; display: inline-flex; vertical-align: middle; }

  .chat-actions { display: flex; gap: 4px; }
  .peer-status .bot-badge {
    color: #ffb067;
    font-weight: 600;
  }
  .peer-status .phone {
    font-variant-numeric: tabular-nums;
    color: var(--fg-muted);
  }
  /* The @handle in the UI font (the mono one looked squeezed next to the name). */
  .peer-status .username {
    color: var(--fg-dim);
    font-size: inherit;
  }
  .icon-btn {
    width: 34px; height: 34px;
    display: grid; place-items: center;
    background: transparent;
    border: none;
    border-radius: calc(8px * var(--rk, 1));
    color: var(--fg-muted);
    cursor: pointer;
    transition: all 0.12s ease;
  }
  .icon-btn:hover { background: var(--bg-hover); color: var(--fg); }
  .icon-btn :global(svg) { width: 18px; height: 18px; }

  /* In-chat search */
  .icon-btn.active { background: var(--accent-soft); color: var(--accent); }
  .search-bar {
    display: flex; align-items: center; gap: 8px;
    padding: 8px 14px; border-bottom: 1px solid var(--border);
    background: var(--bg-list);
  }
  .search-bar .sb-ic { display: inline-flex; color: var(--fg-dim); }
  .search-bar .sb-ic :global(svg) { width: 15px; height: 15px; }
  .sb-input {
    flex: 1; min-width: 0; background: var(--bg-input); border: 1px solid var(--border);
    border-radius: calc(9px * var(--rk, 1)); color: var(--fg); font: inherit; font-size: 13.5px; padding: 7px 11px; outline: none;
  }
  .sb-input:focus { border-color: var(--accent); }
  .sb-count { font-size: 12px; color: var(--fg-dim); font-variant-numeric: tabular-nums; min-width: 34px; text-align: center; }
  .sb-btn {
    width: 28px; height: 28px; border-radius: calc(7px * var(--rk, 1)); border: 1px solid var(--border);
    background: transparent; color: var(--fg-muted); cursor: pointer; font-size: 15px; line-height: 1;
  }
  .sb-btn:hover:not(:disabled) { color: var(--fg); border-color: var(--border-strong); }
  .sb-btn:disabled { opacity: 0.4; cursor: default; }
  .msg.search-hit .bubble { outline: 2px solid color-mix(in srgb, var(--accent) 45%, transparent); outline-offset: 1px; }
  .msg.search-current .bubble { outline: 2px solid var(--accent); box-shadow: 0 0 0 4px var(--accent-soft); }

  /* Messages */
  .messages {
    flex: 1;
    overflow-y: auto;
    overflow-x: hidden; /* no sideways scroll (its bar flashed as a light strip on phones) */
    padding: 12px 0 8px;
    display: flex;
    flex-direction: column;
    position: relative;
    z-index: 1;
    min-height: 0;
    overscroll-behavior: contain;
    overflow-anchor: none; /* History prepends restore the position explicitly. */
  }
  /* isolate: the wallpaper / messages z-order stays inside this box, so the
     composer's popups (attach menu, mentions…) still draw above the messages. */
  /* The wallpaper sits on its own composited layer behind the scroller, so
     scrolling moves only the messages (a background on the scroller itself
     with attachment:local was re-rasterised on every scroll step). */
  .msg-stage { flex: 1; min-height: 0; position: relative; display: flex; flex-direction: column; isolation: isolate; }
  /* Glass panels on phones: header and field are floating see-through
     cards; the messages scroll on under the field. */
  @media (max-width: 720px) {
    .active-chat.phone .msg-stage { margin-bottom: calc(-1 * var(--below-h, 0px)); margin-top: calc(-1 * var(--above-h, 0px)); }
    .active-chat.phone .messages { padding-bottom: calc(var(--below-h, 0px) + 10px); padding-top: calc(var(--above-h, 0px) + 10px);
      scroll-padding: var(--above-h, 0px) 0 var(--below-h, 0px); }
    .active-chat.phone > :global([data-gf]) { position: relative; z-index: 3; }
    /* Without glass (or without blur) what floats over the messages must
       hide them. */
    :global(html:is(:not(.glass), .wk-lowfx)) .active-chat.phone > :global(:is(.rec-bar, .room-tabs, .rkb, .channel-locked, .not-live-banner, .sb-reacts, .noshare-bar, .pin-bar, .mp)[data-gf]) { background-color: var(--bg-list); }
    :global(html.glass) .hm-drop {
      border-color: color-mix(in srgb, var(--fg) 16%, transparent); border-radius: calc(18px * var(--rk, 1));
      box-shadow: 0 10px 30px -16px rgba(0,0,0,.7);
    }
    :global(html.glass) .chat-header, :global(html.glass) .composer {
      margin: 6px 8px; border: 1px solid color-mix(in srgb, var(--fg) 16%, transparent);
      background: color-mix(in srgb, var(--bg-surface-solid, var(--bg-surface)) var(--glass-a, 55%), transparent);
      box-shadow: 0 10px 30px -16px rgba(0,0,0,.7);
    }
    :global(html.glass) .chat-header { border-radius: calc(22px * var(--rk, 1)); z-index: 4; }
    :global(html.glass) .composer { border-radius: calc(26px * var(--rk, 1)); margin-bottom: 6px; padding: 6px 8px; }
    /* Telegram's field: one pill — attach, text, emoji and camera sit inside
       it without boxes of their own; the send / mic button is a round accent
       button at the end. */
    :global(html.glass) .composer .input-wrap,
    :global(html.glass) .composer .input-wrap:focus-within { background: transparent; border-color: transparent; box-shadow: none; padding-left: 4px; }
    :global(html.glass) .composer .attach-btn { background: transparent; border-color: transparent; border-radius: 50%; }
    :global(html.glass) .composer .send-btn { width: 40px; height: 40px; border-radius: 50%; border: none;
      background: var(--accent); color: #fff; }
    :global(html.glass) .composer .send-btn.media-btn.recording { background: #ff4d6d; }
    :global(html.glass) .chat-header::before, :global(html.glass) .composer::before {
      border-radius: inherit; backdrop-filter: blur(var(--glass-blur, 12px)) saturate(1.5); -webkit-backdrop-filter: blur(var(--glass-blur, 12px)) saturate(1.5);
    }
    /* Square panels (Appearance → Panel shape): same floating look, small corners. */
    :global(html.glass.panels-square) .chat-header, :global(html.glass.panels-square) .composer { border-radius: calc(8px * var(--rk, 1)); }
    :global(html.panels-square) .input-wrap { border-radius: calc(6px * var(--rk, 1)); }
    :global(html.panels-square) .send-btn { border-radius: calc(8px * var(--rk, 1)); }
  }
  .chat-wall {
    position: absolute; inset: 0; z-index: 0; pointer-events: none;
    background: var(--chat-wallpaper, transparent);
    transform: translateZ(0);
    contain: strict;
  }

  .date-sep {
    align-self: center;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--fg-dim);
    text-transform: uppercase;
    letter-spacing: 0.08em;
    padding: 14px 12px 6px;
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .date-sep::before, .date-sep::after {
    content: '';
    display: block;
    width: 40px; height: 1px;
    background: var(--border);
  }

  .sys {
    align-self: center;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 6px 14px;
    margin: 12px 20px;
    font-size: 12px;
    color: var(--fg-muted);
    background: color-mix(in srgb, var(--accent) 6%, transparent);
    border: 1px solid color-mix(in srgb, var(--accent) 12%, transparent);
    border-radius: 100px;
  }
  .sys :global(svg) { width: 12px; height: 12px; color: var(--accent); }

  .msg {
    display: grid;
    grid-template-columns: 34px 1fr;
    column-gap: 10px;
    row-gap: 0;
    padding: 0 20px;
    max-width: 100%;
  }
  /* Telegram-style grouping: messages in one block nearly touch (2px);
     a new block (sender change or a new minute) gets real separation. */
  .msg + .msg { margin-top: 2px; }
  .msg.first  { margin-top: 10px; }
  .msg.last   { padding-bottom: 0; }
  /* Every grid child is pinned to ROW 1 with an explicit column. Without
     this, an outgoing row (avatar has an explicit column, bubble doesn't)
     lets the auto-placement cursor push the bubble onto a second row, leaving
     an empty 34px avatar row + row-gap above every outgoing message. */
  .msg > * { grid-row: 1; }
  .msg-avatar { grid-column: 1; align-self: end; }
  .msg-col    { grid-column: 2; }
  /* Telegram: the sender's avatar sits at the BOTTOM of a block (last
     message); own messages carry no avatar and hug the right edge. */
  .msg:not(.last) .msg-avatar { visibility: hidden; }
  .msg.out .msg-avatar { display: none; }
  /* align-items:flex-start — bubbles hug their text (Telegram), instead of
     stretching every incoming message to the max width. */
  .msg-col { min-width: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 2px; }
  .msg-header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 2px 2px;
  }
  .msg-author { font-size: 13.5px; font-weight: 700; color: var(--fg); }
  .msg-time { font-size: 11px; color: var(--fg-dim); font-variant-numeric: tabular-nums; }

  .bubble {
    /* --bubble-in / --bubble-out: a chat theme (chatTheme.ts) */
    background: var(--bubble-in, var(--bg-bubble-in));
    padding: 8px 12px;
    border-radius: 4px var(--bubble-r, 14px) var(--bubble-r, 14px) var(--bubble-r, 14px);
    max-width: 620px;
    word-wrap: break-word;
    overflow-wrap: break-word;
    font-size: calc(14.5px * var(--font-scale, 1));
    line-height: 1.45;
    color: var(--fg);
    border: 1px solid var(--border);
    box-shadow: var(--shadow-lift);
    transform-origin: bottom left;
  }
  .msg.out .bubble { transform-origin: bottom right; }
  /* Incoming while the chat is open: a soft rise. */
  .msg.fresh :is(.circle-wrap, .sticker-wrap) { animation: msg-in 0.3s cubic-bezier(.16, 1, .3, 1); }
  .msg.out.fresh :is(.circle-wrap, .sticker-wrap) { animation: msg-send 0.42s cubic-bezier(.16, 1, .3, 1); }
  .msg.fresh .bubble { animation: msg-in 0.3s cubic-bezier(.16, 1, .3, 1); }
  /* Sent: floats up out of the message field and settles — no overshoot,
     transform/opacity only (stays on the compositor, no layout jank). */
  .msg.out.fresh .bubble { animation: msg-send 0.42s cubic-bezier(.16, 1, .3, 1); }
  /* Deleted: shrinks into itself and fades (transform/opacity only). */
  .msg.vanishing { animation: msg-vanish .22s var(--ease-out) forwards; pointer-events: none; }
  .msg.out.vanishing { transform-origin: right center; }
  .msg.in.vanishing { transform-origin: left center; }
  @keyframes msg-vanish { to { opacity: 0; transform: scale(.92); } }
  @keyframes msg-in {
    from { opacity: 0; transform: translateY(10px) scale(0.98); }
    to   { opacity: 1; transform: none; }
  }
  @keyframes msg-send {
    0%   { opacity: 0; transform: translateY(56px) scale(0.92); }
    35%  { opacity: 1; }
    100% { opacity: 1; transform: none; }
  }
  .msg:not(.first) .bubble { border-top-left-radius: var(--bubble-r, 14px); }

  .msg.out { grid-template-columns: 1fr; }
  .msg.out .msg-avatar { grid-column: 2; }
  .msg.out .msg-col { grid-column: 1; align-items: flex-end; }
  .msg.out .bubble {
    background:
      linear-gradient(135deg, color-mix(in srgb, var(--accent) 16%, transparent), color-mix(in srgb, var(--accent-2) 14%, transparent)),
      var(--bg-bubble-in);
    border: 1px solid color-mix(in srgb, var(--accent) 22%, transparent);
    border-radius: var(--bubble-r, 14px) 4px var(--bubble-r, 14px) var(--bubble-r, 14px);
    color: var(--fg);
  }
  /* Own message colours — Settings → Appearance (theme.ts) or a chat theme
     (chatTheme.ts): solid, with text that picks itself. */
  .msg.out .bubble { background: var(--bubble-out, linear-gradient(135deg, color-mix(in srgb, var(--accent) 16%, transparent), color-mix(in srgb, var(--accent-2) 14%, transparent)), var(--bg-bubble-in)); color: var(--bubble-out-fg, var(--fg)); }
  .msg:not(.out) .bubble { color: var(--bubble-in-fg, var(--fg)); }
  .msg.out:not(.first) .bubble { border-top-right-radius: var(--bubble-r, 14px); }

  .messages:not(.chan) .msg .text-bubble {
    border-radius: var(--bubble-r, 14px);
  }
  .messages:not(.chan) .msg.in:not(.first) .text-bubble { border-start-start-radius: calc(6px * var(--rk, 1)); }
  .messages:not(.chan) .msg.out:not(.first) .text-bubble { border-start-end-radius: calc(6px * var(--rk, 1)); }
  .messages:not(.chan) .msg.in .text-bubble { border-end-start-radius: calc(6px * var(--rk, 1)); }
  .messages:not(.chan) .msg.out .text-bubble { border-end-end-radius: calc(6px * var(--rk, 1)); }

  .bubble-meta {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 10.5px;
    color: var(--fg-dim);
    margin-left: 8px;
    float: right;
    padding-top: 4px;
    padding-left: 8px;
    user-select: none;
    font-variant-numeric: tabular-nums;
  }
  .msg.out .bubble-meta { color: var(--accent); opacity: 0.85; }
  .bubble-meta :global(svg) { width: 12px; height: 12px; }

  .bubble.code {
    font-family: var(--font-mono);
    font-size: 12.5px;
    background: #0A0D14;
    border: 1px solid var(--border-strong);
    padding: 12px 14px;
    color: #C7D6F0;
    max-width: 560px;
    line-height: 1.5;
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 6%, transparent), 0 8px 24px -8px rgba(0,0,0,0.5);
  }
  .bubble.code pre { margin: 0; white-space: pre; overflow-x: auto; }
  .msg.out .bubble.code { border-color: color-mix(in srgb, var(--accent) 22%, transparent); }

  /* File bubble */
  .bubble.file-bubble {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 12px;
    align-items: center;
    min-width: 240px;
    max-width: 420px;
    padding: 10px 14px;
  }
  .file-thumb { width: 56px; height: 56px; border-radius: calc(10px * var(--rk, 1)); overflow: hidden; padding: 0; border: none; cursor: pointer; flex-shrink: 0; background: #000; }
  .file-thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .file-badge {
    border: none; cursor: pointer; flex-shrink: 0;
    display: grid; place-items: center;
    width: 40px; height: 40px;
    border-radius: calc(10px * var(--rk, 1));
    background: linear-gradient(135deg, var(--accent), var(--accent-2));
    color: #06070C;
    font-size: 10px;
    font-weight: 800;
    letter-spacing: 0.02em;
  }
  .file-icon {
    display: grid; place-items: center;
    width: 40px; height: 40px;
    border-radius: calc(10px * var(--rk, 1));
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    color: var(--accent);
  }
  .file-icon :global(svg) { width: 20px; height: 20px; }
  .file-meta { min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .file-name {
    font-weight: 600;
    font-size: 13.5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .file-sub {
    font-size: 11.5px;
    color: var(--fg-dim);
    font-variant-numeric: tabular-nums;
  }
  .msg.out .file-sub { color: color-mix(in srgb, var(--bubble-out-fg,var(--fg)) 72%, transparent); }
  .file-dl {
    margin-top: 4px;
    align-self: flex-start;
    padding: 4px 10px;
    font-size: 11.5px;
    font-weight: 600;
    border-radius: calc(6px * var(--rk, 1));
    border: 1px solid var(--accent-soft);
    background: var(--accent-soft);
    color: var(--accent);
    cursor: pointer;
    transition: all 0.12s ease;
  }
  .file-dl:hover {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
    box-shadow: 0 0 10px -2px var(--accent-glow);
  }
  .file-saved {
    margin-top: 4px;
    font-size: 11px;
    color: var(--fg-dim);
    font-style: italic;
  }

  /* Drag-and-drop overlay. */
  .messages.drag-over {
    outline: 2px dashed var(--accent);
    outline-offset: -8px;
    background:
      radial-gradient(600px 300px at 50% 50%, color-mix(in srgb, var(--accent) 8%, transparent), transparent),
      var(--bg-shell);
  }
  .drop-hint {
    position: sticky;
    top: 20px;
    align-self: center;
    pointer-events: none;
    z-index: 10;
  }
  .drop-hint-inner {
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    border: 1px solid color-mix(in srgb, var(--accent) 30%, transparent);
    color: var(--fg);
    padding: 14px 24px;
    border-radius: calc(14px * var(--rk, 1));
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    font-weight: 600;
    font-size: 14px;
    box-shadow: 0 8px 24px -8px rgba(0, 0, 0, 0.5);
    backdrop-filter: blur(10px);
  }
  .drop-hint-inner :global(svg) { width: 22px; height: 22px; color: var(--accent); margin-bottom: 2px; }
  .drop-sub { font-size: 11.5px; color: var(--fg-dim); font-weight: 400; }

  /* Circle video messages — small round video, no bubble. */
  .circle-wrap {
    max-width:100%; min-width:0;
    display: inline-flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
  }
  .msg.out .circle-wrap { align-items: flex-end; }
  .circle-placeholder {
    width: 220px; height: 220px;
    border-radius: 50%;
    background: linear-gradient(90deg, var(--bg-input), var(--bg-hover), var(--bg-input));
    background-size: 200% 100%;
    animation: shimmer 1.4s linear infinite;
  }

  /* Stickers — no bubble, just the image. */
  .sticker-wrap {
    display: inline-flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
  }
  .msg.out .sticker-wrap { align-items: flex-end; }
  .sticker-btn { border: none; background: transparent; padding: 0; cursor: pointer; display: block; border-radius: calc(12px * var(--rk, 1)); transition: transform 0.15s ease; }
  .sticker-btn:hover { transform: scale(1.04); }
  .sticker-btn:active { transform: scale(0.97); }
  .sticker-img {
    width: var(--sticker-size, 128px);
    height: var(--sticker-size, 128px);
    object-fit: contain;
    display: block;
    pointer-events: none;
    filter: drop-shadow(0 4px 10px rgba(0, 0, 0, 0.35));
  }
  .media-18 { position: relative; overflow: hidden; min-width: 200px; min-height: 150px; background: var(--bg-input); }
  .media-18 .media-img { filter: blur(32px) saturate(.7); transform: scale(1.1); }
  .media-18 .m18 { position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 4px;
    color: #fff; text-shadow: 0 1px 6px rgba(0,0,0,.75); text-align: center; padding: 8px; }
  .media-18 .m18 b { font: 800 18px var(--font-ui, inherit); }
  .media-18 .m18 small { font-size: 12px; opacity: .9; }
  .sticker-18 { position: relative; }
  .sticker-18 .blur18 { filter: blur(18px) saturate(.6); }
  .sticker-18 .b18 { position: absolute; inset: 0; display: grid; place-items: center; font: 800 15px var(--font-ui, inherit); color: #fff; text-shadow: 0 1px 6px rgba(0,0,0,.7); }
  .sticker-gone { width: var(--sticker-size, 128px); min-height: 48px; display: grid; place-items: center; text-align: center; padding: 8px;
    border-radius: calc(14px * var(--rk, 1)); border: 1px dashed var(--border-strong); color: var(--fg-muted); font-size: 12.5px; }
  .sticker-placeholder {
    width: var(--sticker-size, 128px); height: var(--sticker-size, 128px);
    border-radius: calc(14px * var(--rk, 1));
    background: linear-gradient(90deg, var(--bg-input), var(--bg-hover), var(--bg-input));
    background-size: 200% 100%;
    animation: shimmer 1.4s linear infinite;
  }
  @keyframes shimmer {
    from { background-position: 200% 0; }
    to   { background-position: -200% 0; }
  }
  .sticker-meta {
    font-size: 10.5px;
    color: var(--fg-dim);
    padding: 0 4px;
    font-variant-numeric: tabular-nums;
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .msg.out .sticker-meta { color: var(--accent); opacity: 0.85; }
  .gif-still { position: relative; }
  .react-tabs { flex: 1 1 0; min-width: 0; display: flex; gap: 4px; overflow-x: auto; scrollbar-width: none; }
  .react-tabs button {
    flex: 0 0 auto; max-width: 140px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
    border: 1px solid var(--border); border-radius: 999px; background: transparent; color: var(--fg-muted);
    font-size: 11.5px; font-weight: 600; padding: 3px 9px; cursor: pointer;
  }
  .react-tabs button.on { background: var(--accent-soft); color: var(--accent); border-color: transparent; }
  .file-btns { display: flex; gap: 6px; flex-wrap: wrap; }
  .file-dl.primary { background: var(--accent); color: #06070c; border-color: transparent; }
  .gif-badge {
    position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%);
    padding: 6px 12px; border-radius: 999px;
    background: rgba(0, 0, 0, 0.6); color: #fff; font-size: 12px; font-weight: 800; letter-spacing: 0.04em;
  }
  .sticker-meta :global(svg) { width: 12px; height: 12px; }

  /* Media bubble — images, GIFs, videos. */
  .file-caption { font-size: 13.5px; margin: 2px 0; white-space: pre-wrap; overflow-wrap: anywhere; }
  .call-line { display: flex; padding: 4px 16px; justify-content: flex-start; }
  .call-line.out { justify-content: flex-end; }
  .cl-pill { display: inline-flex; align-items: center; gap: 10px; padding: 8px 14px 8px 10px; border-radius: calc(16px * var(--rk, 1));
    border: 1px solid var(--border); background: var(--bg-surface); color: var(--fg); cursor: pointer; font: inherit; text-align: left; }
  .call-line.out .cl-pill { background: color-mix(in srgb, var(--accent) 14%, var(--bg-surface)); }
  .cl-ic { width: 32px; height: 32px; border-radius: 50%; display: grid; place-items: center; background: var(--accent-soft); color: var(--accent); }
  .cl-pill.missed .cl-ic { background: color-mix(in srgb, #ff4d6d 18%, transparent); color: #ff4d6d; }
  .cl-ic :global(svg) { width: 16px; height: 16px; }
  .cl-txt { display: flex; flex-direction: column; } .cl-txt b { font-size: 13.5px; } .cl-txt small { font-size: 11.5px; color: var(--fg-dim); }
  .room-tabs { display: flex; gap: 6px; overflow-x: auto; scrollbar-width: none; padding: 6px 10px 8px; border-bottom: 1px solid var(--border); flex-shrink: 0; overscroll-behavior-x: contain; }
  .room-tabs::-webkit-scrollbar { display: none; }
  .rt { flex-shrink: 0; display: inline-flex; align-items: center; gap: 5px; padding: 6px 12px; border-radius: 999px; border: 1px solid var(--border);
    background: var(--bg-input); color: var(--fg-muted); font: 600 13px var(--font-ui); white-space: nowrap; cursor: pointer; }
  .rt.on { background: var(--accent-soft); border-color: color-mix(in srgb, var(--accent) 45%, transparent); color: var(--accent); }
  .rt b { min-width: 18px; height: 18px; padding: 0 5px; border-radius: 999px; background: var(--accent); color: #06070C; font-size: 11px; display: grid; place-items: center; }
  .rt i { font-style: normal; font-size: 11px; color: #3BD671; }
  .rt-ic { opacity: .8; }
  .cp-veil { position: fixed; inset: 0; z-index: 390; display: grid; place-items: center; padding: 16px; background: rgba(0,0,0,.35);
    backdrop-filter: blur(14px); animation: sp-in .2s ease-out; }
  .cp-card { width: min(420px, 100%); max-height: min(70vh, 560px); display: flex; flex-direction: column; border-radius: calc(18px * var(--rk, 1));
    background: var(--bg-chat, var(--bg-surface)); border: 1px solid var(--border-strong); overflow: hidden; box-shadow: 0 24px 60px -18px rgba(0,0,0,.7); }
  .cp-head { display: flex; align-items: baseline; gap: 8px; padding: 12px 16px 4px; } .cp-head small { color: var(--fg-dim); }
  .cp-root { margin: 4px 16px 8px; padding: 6px 10px; border-left: 3px solid var(--accent); background: var(--accent-soft); border-radius: 6px; font-size: 13px; color: var(--fg-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .cp-list { flex: 1; overflow-y: auto; padding: 4px 12px; display: flex; flex-direction: column; gap: 8px; }
  .cp-row { display: flex; gap: 8px; align-items: flex-end; }
  .cp-av { width: 28px; height: 28px; border-radius: var(--ava-r, 50%); flex-shrink: 0; background: var(--bg-input) center/cover; display: grid; place-items: center; font-size: 12px; font-weight: 700; }
  .cp-b { display: flex; flex-direction: column; gap: 1px; padding: 6px 10px; border-radius: 12px; background: var(--bg-input); max-width: 85%; }
  .cp-row.mine .cp-b { background: color-mix(in srgb, var(--accent) 16%, var(--bg-input)); }
  .cp-b b { font-size: 12px; color: var(--accent); } .cp-b span { font-size: 14px; white-space: pre-wrap; overflow-wrap: anywhere; } .cp-b small { font-size: 10.5px; color: var(--fg-dim); align-self: flex-end; }
  .cp-empty { color: var(--fg-dim); text-align: center; padding: 20px; }
  .cp-open { margin: 8px 12px 12px; padding: 10px; border: none; border-radius: calc(12px * var(--rk, 1)); background: var(--accent); color: #06070C; font: 700 14px var(--font-ui); cursor: pointer; }
  .attach-btn.dm-hide { display: none; }
  .chan-foot { display: flex; align-items: stretch; gap: 8px; margin: 10px 14px; }
  .chan-foot .channel-mute { flex: 1; margin: 0; }
  .chan-dm { flex: none; width: 48px; border-radius: calc(12px * var(--rk, 1)); border: 1px solid var(--border); background: var(--bg-input);
    color: var(--accent); display: grid; place-items: center; cursor: pointer; }
  .chan-dm svg { width: 22px; height: 22px; }
  .quote-chip { position: fixed; z-index: 380; transform: translateX(-50%); display: inline-flex; align-items: center; gap: 6px;
    padding: 7px 14px; border-radius: 999px; border: 1px solid var(--border-strong); background: var(--bg-shell); color: var(--accent);
    font: 600 13.5px var(--font-ui); box-shadow: 0 10px 28px -10px rgba(0,0,0,.7); cursor: pointer; animation: sp-in .15s ease-out; }
  .quote-chip svg { width: 15px; height: 15px; }
  .sticker-peek { position: fixed; inset: 0; z-index: 400; display: grid; place-items: center; pointer-events: none;
    background: rgba(6, 7, 12, .55); backdrop-filter: blur(8px); animation: sp-in .18s cubic-bezier(.2,.9,.3,1.25); }
  .sp-media { width: min(70vw, 340px); aspect-ratio: 1; }
  @keyframes sp-in { from { opacity: 0; transform: scale(.85); } }
  .media-caption { padding: 6px 8px 3px; font-size: calc(14.5px * var(--font-scale, 1)); line-height: 1.4; white-space: pre-wrap; overflow-wrap: anywhere; }
  .photo-meta { position: absolute; right: 10px; bottom: 10px; display: inline-flex; align-items: center; gap: 3px; padding: 2px 7px;
    border-radius: 999px; background: rgba(0,0,0,.5); color: #fff; font-size: 11px; pointer-events: none; }
  .photo-meta :global(svg) { width: 12px; height: 12px; }
  .bubble.media-bubble {
    position: relative;
    width: fit-content;
    padding: 0; border: 0; box-shadow: none;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 0;
    max-width: var(--media-max, 360px);
    min-width: 0;
  }
  .bubble.media-bubble:not(.album):has(.media-img-btn) .media-caption {
    contain: inline-size; width: 100%; box-sizing: border-box;
  }
  .bubble.media-bubble:not(.album) .media-img-btn { align-self: center; max-width: 100%; }
  .media-img-btn {
    border: none; padding: 0; margin: 0; background: transparent;
    cursor: zoom-in; display: block; border-radius: calc(10px * var(--rk, 1)); overflow: hidden;
  }
  .media-img {
    max-width: 100%;
    max-height: 400px;
    width: auto;
    object-fit: contain;
    display: block;
    border-radius: calc(10px * var(--rk, 1));
    background: #0A0D14;
  }
  .media-video {
    max-width: 100%;
    max-height: 400px;
    width: 100%;
    display: block;
    border-radius: calc(10px * var(--rk, 1));
    background: #000;
  }
  .media-placeholder {
    width: 100%;
    border-radius: calc(10px * var(--rk, 1));
    background: linear-gradient(90deg, var(--bg-input), var(--bg-hover), var(--bg-input));
    background-size: 200% 100%;
    animation: shimmer 1.4s linear infinite;
    display: grid; place-items: center;
  }
  :global(html.wk-lowfx) :is(.circle-placeholder, .sticker-placeholder, .media-placeholder) {
    animation: none;
    background: var(--bg-input);
  }
  .picked-preview { position: fixed; inset: 0; z-index: 280; display: flex; flex-direction: column; align-items: center; background: var(--bg-shell); padding: var(--sat, 0px) 0 var(--sab, 0px); }
  .picked-preview header { align-self: stretch; display: flex; justify-content: space-between; padding: 8px; }
  .picked-preview button { min-height: 44px; padding: 8px 16px; border: 0; border-radius: calc(12px * var(--rk, 1)); color: var(--accent); background: var(--bg-input); font: inherit; }
  .picked-player { width: 100%; flex: 1; min-height: 0; display: grid; place-items: center; }
  .picked-preview img { width: 100%; flex: 1; min-height: 0; object-fit: contain; }
  .missing-photo {
    display: flex; flex-direction: column; align-items: center; justify-content: center;
    gap: 6px; width: 100%; aspect-ratio: 4/3; padding: 8px; box-sizing: border-box;
    border: 0; border-radius: calc(10px * var(--rk, 1)); background: var(--bg-input);
    color: var(--fg-muted); font: inherit; font-size: 12px; text-align: center;
  }
  button.missing-photo:not(:disabled) { cursor: pointer; color: var(--accent); }
  button.missing-photo:disabled { opacity: .7; }
  .missing-photo :global(svg) { width: 18px; height: 18px; }
  .media-footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px 2px;
    font-size: 11.5px;
    color: var(--fg-dim);
    min-width: 0;
  }
  .msg.out .media-footer { color: color-mix(in srgb, var(--bubble-out-fg,var(--fg)) 72%, transparent); }
  .media-name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .media-sub { font-variant-numeric: tabular-nums; flex-shrink: 0; }
  .inline-meta { float: none; margin-left: 4px; padding: 0; }

  /* "/" command popup */
  .input-wrap { position: relative; }
  .compose-expand { position: absolute; top: 4px; right: 4px; z-index: 2; width: 28px; height: 28px; padding: 0; border: none; border-radius: 50%;
    display: grid; place-items: center; background: transparent; color: var(--fg-muted); cursor: pointer; }
  .compose-expand:hover, .compose-expand:active { color: var(--accent); background: var(--accent-soft); }
  .compose-expand svg { width: 16px; height: 16px; }
  /* The text keeps clear of the expand button in the corner. */
  .input-wrap:has(> .compose-expand) :global(.rich) { padding-right: 30px; }
  .slash-pop {
    position: absolute; left: -6px; right: -6px; bottom: calc(100% + 10px); z-index: 30;
    max-height: 300px; overflow-y: auto;
    padding: 5px;
    background: var(--bg-surface-2, var(--bg-list));
    border: 1px solid var(--border-strong);
    border-radius: calc(12px * var(--rk, 1));
    box-shadow: 0 16px 40px -12px rgba(0, 0, 0, 0.55);
  }
  .slash-item {
    width: 100%; display: flex; align-items: baseline; gap: 12px;
    padding: 7px 10px; border: none; border-radius: calc(8px * var(--rk, 1));
    background: transparent; color: var(--fg); text-align: left; cursor: pointer;
  }
  .slash-item.on { background: var(--accent-soft); }
  .slash-cmd { font-weight: 700; color: var(--accent); font-family: var(--font-mono); font-size: 13px; min-width: 96px; }
  .slash-desc { font-size: 12.5px; color: var(--fg-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }

  /* Article bubble — Telegra.ph-style card; opens the full-screen reader. */
  .bubble.article-bubble {
    padding: 0;
    overflow: hidden;
    width: min(440px, 100%);
    display: block;
  }
  .art-cover {
    all: unset; cursor: pointer; display: block;
    width: 100%;
    aspect-ratio: 16 / 7;
    background-size: cover;
    background-position: center;
    border-bottom: 1px solid var(--border);
  }
  .art-carousel { padding: 2px 2px 0; }
  .art-carousel :global(.stage) { border-radius: calc(10px * var(--rk, 1)); }
  .art-body { padding: 9px 12px 3px; cursor: pointer; }
  .art-tag {
    font-size: 11px; font-weight: 700; color: var(--accent);
    text-transform: uppercase; letter-spacing: 0.06em; margin-bottom: 6px;
  }
  .art-title { margin: 0 0 4px; font-size: 18px; font-weight: 800; letter-spacing: -0.01em; line-height: 1.25; }
  .art-sub { font-size: 13.5px; color: var(--fg-muted); margin-bottom: 4px; }
  .art-excerpt {
    margin: 4px 0 0; font-size: 13px; line-height: 1.5; color: var(--fg-muted);
    display: -webkit-box; -webkit-line-clamp: 4; line-clamp: 4; -webkit-box-orient: vertical; overflow: hidden;
  }
  .art-music { padding: 0 8px; }
  .art-foot { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 6px 10px 10px 14px; }
  .art-read {
    padding: 6px 12px; border-radius: calc(8px * var(--rk, 1)); border: none; cursor: pointer;
    background: color-mix(in srgb, var(--accent) 16%, transparent); color: var(--accent);
    font-weight: 800; font-size: 12px; letter-spacing: 0.04em; text-transform: uppercase;
  }
  .art-read:hover { background: color-mix(in srgb, var(--accent) 26%, transparent); }

  /* Voice-recording bar — shown above the composer while mic is live. */
  .rec-bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 16px;
    margin: 0 20px 10px;
    background: linear-gradient(135deg, rgba(255, 77, 109, 0.15), rgba(255, 77, 109, 0.08));
    border: 1px solid rgba(255, 77, 109, 0.3);
    border-radius: calc(12px * var(--rk, 1));
    color: var(--fg);
    font-size: 13px;
    animation: rec-in 0.18s ease-out;
  }
  @keyframes rec-in {
    from { opacity: 0; transform: translateY(4px); }
    to   { opacity: 1; transform: translateY(0); }
  }
  .rec-dot {
    width: 10px; height: 10px;
    border-radius: 50%;
    background: var(--danger);
    box-shadow: 0 0 10px var(--danger);
    animation: rec-pulse 1s ease-in-out infinite;
  }
  @keyframes rec-pulse {
    0%, 100% { opacity: 1; transform: scale(1); }
    50%      { opacity: 0.4; transform: scale(0.7); }
  }
  .rec-dot.paused { animation: none; opacity: 0.5; }
  .rec-label { flex: 1; font-weight: 600; font-variant-numeric: tabular-nums; }
  .rec-trash, .rec-pause, .rec-send {
    width: 34px; height: 34px; flex-shrink: 0;
    display: grid; place-items: center;
    border-radius: 50%; cursor: pointer; border: none;
  }
  .rec-trash svg, .rec-pause svg, .rec-send :global(svg) { width: 17px; height: 17px; }
  .rec-trash { background: transparent; border: 1px solid var(--border-strong); color: var(--fg-muted); }
  .rec-trash:hover { color: var(--danger); border-color: var(--danger); }
  .rec-pause { background: var(--bg-input); border: 1px solid var(--border-strong); color: var(--fg); }
  .rec-pause:hover { color: var(--accent); border-color: var(--accent-soft); }
  .rec-send { background: linear-gradient(135deg, var(--accent), var(--accent-2)); color: #06070C; box-shadow: 0 4px 10px -3px var(--accent-glow); }
  .rec-send:hover { transform: scale(1.05); }

  .send-btn.media-btn { color: var(--accent); touch-action: none; }
  .send-btn.media-btn:hover { background: var(--accent-soft); border-color: var(--accent-soft); }
  .send-btn.media-btn.recording {
    color: #06070C;
    background: var(--danger);
    border-color: var(--danger);
    box-shadow: 0 0 12px -2px var(--danger);
    animation: rec-pulse 1s ease-in-out infinite;
  }

  /* Attach popup (Media / Article / Poll) */
  .attach-wrap { position: relative; display: flex; }
  .attach-btn.open { color: var(--accent); background: var(--accent-soft); }
  .attach-pop {
    position: absolute; bottom: calc(100% + 8px); left: 0;
    min-width: 180px;
    background: var(--bg-surface-2);
    border: 1px solid var(--border-strong);
    border-radius: calc(12px * var(--rk, 1)); padding: 5px;
    box-shadow: 0 16px 40px -10px rgba(0,0,0,0.6);
    z-index: 30;
    animation: ap-in 0.12s ease-out;
  }
  @keyframes ap-in { from { opacity: 0; transform: translateY(4px); } to { opacity: 1; transform: translateY(0); } }
  /* ---- Phones: a bottom sheet — gallery on top, the actions as a tab bar ---- */
  .ap-scrim { position: fixed; inset: 0; z-index: 70; background: rgba(0,0,0,.3); animation: ap-fade .25s ease; transition: opacity .26s ease; }
  .ap-scrim.closing { opacity: 0; }
  /* Text typed: the field under the sheet stays usable. */
  .ap-scrim.above { bottom: var(--cmp-h, 0px); }
  @keyframes ap-fade { from { opacity: 0; } }
  .attach-pop.sheet {
    --sheet-bottom: var(--kb, 0px);
    --h-full: max(0px, calc(100dvh - 16px - var(--sat, env(safe-area-inset-top, 0px)) - var(--sheet-bottom)));
    --h-half: min(clamp(220px, var(--kb-last, 38dvh), 54dvh), var(--h-full));
    --sheet-height: var(--h-half);
    position: fixed; left: 0; right: 0; bottom: var(--sheet-bottom); top: auto; z-index: 71;
    height: clamp(min(120px, var(--h-full)), calc(var(--sheet-height) - var(--dy, 0px)), var(--h-full));
    min-width: 0; padding: 0;
    border-radius: 26px 26px 0 0; border-left: none; border-right: none; border-bottom: none;
    display: flex; flex-direction: column; overflow: hidden;
    background: var(--bg-shell);
    transition: height var(--motion-screen) var(--ease-out), bottom var(--motion-screen) var(--ease-out), transform var(--motion-quick) var(--ease-out);
    animation: ap-up var(--motion-screen) var(--ease-out);
  }
  .attach-pop.sheet.above { --sheet-bottom: calc(var(--cmp-h, 0px) + var(--kb, 0px)); }
  .attach-pop.sheet.full { --sheet-height: var(--h-full); }
  .attach-pop.sheet.dragging { transition: none; }
  .attach-pop.sheet.closing { transform: translateY(calc(100% + var(--sheet-bottom))); }
  @keyframes ap-up { from { transform: translateY(100%); } }
  .ap-head { flex-shrink: 0; touch-action: none; cursor: grab; }
  .ap-grab { width: 40px; height: 4px; border-radius: 2px; background: var(--border-strong); margin: 8px auto 4px; }
  .ap-bar { display: flex; align-items: center; gap: 6px; padding: 0 12px 8px 8px; min-height: 44px; }
  .ap-close { width: 40px; height: 40px; border-radius: 50%; border: none; background: transparent; color: var(--fg-muted); display: grid; place-items: center; flex-shrink: 0; }
  .ap-close svg { width: 20px; height: 20px; }
  .ap-album { display: inline-flex; align-items: center; gap: 6px; border: none; background: transparent; color: var(--fg); font: 700 18px var(--font-ui); padding: 6px 10px; border-radius: calc(14px * var(--rk, 1)); min-width: 0; }
  .ap-album span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ap-album svg { width: 18px; height: 18px; flex-shrink: 0; transition: transform .25s cubic-bezier(.22,1,.36,1); color: var(--fg-muted); }
  .ap-album.open svg { transform: rotate(180deg); }
  .ap-album:disabled { opacity: 1; }
  .ap-album:disabled svg { display: none; }
  .ap-count { margin-left: auto; font-size: 14px; font-weight: 600; color: var(--accent); white-space: nowrap; }
  /* Albums: a menu under the title, like the system picker's. */
  .ap-albums-veil { position: absolute; inset: 0; z-index: 3; }
  .ap-albums { position: absolute; z-index: 4; top: 62px; left: 10px; width: min(330px, calc(100% - 20px)); max-height: min(60dvh, 480px); overflow-y: auto;
    padding: 6px; border-radius: calc(20px * var(--rk, 1)); border: 1px solid var(--border-strong);
    background: color-mix(in srgb, var(--bg-surface) 82%, transparent);
    backdrop-filter: blur(22px) saturate(1.5); -webkit-backdrop-filter: blur(22px) saturate(1.5);
    box-shadow: 0 22px 50px -18px rgba(0,0,0,.85); transform-origin: top left; animation: ap-menu .22s cubic-bezier(.22,1,.36,1); }
  @keyframes ap-menu { from { opacity: 0; transform: scale(.94) translateY(-6px); } }
  .ap-alb { display: flex; align-items: center; gap: 14px; width: 100%; padding: 7px 10px 7px 7px; border: none; border-radius: calc(14px * var(--rk, 1)); background: transparent; color: var(--fg); text-align: left; font: 500 16px var(--font-ui); }
  .ap-alb.on, .ap-alb:active { background: var(--accent-soft); }
  .ap-alb-cover { width: 46px; height: 46px; border-radius: calc(10px * var(--rk, 1)); overflow: hidden; flex-shrink: 0; background: var(--bg-surface-2); }
  .ap-alb-cover img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .ap-alb-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ap-alb-n { color: var(--fg-dim); font-size: 14px; font-variant-numeric: tabular-nums; }
  /* Square tiles. The rows are sized by the tiles (max-content): with "auto"
     rows a too-short container squeezed them into overlapping strips. */
  .ap-gallery { flex: 1; min-height: 0; overflow-y: auto; overflow-x: hidden; overscroll-behavior: contain; display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); justify-items: stretch;
    grid-auto-rows: max-content; gap: 6px; padding: 4px 8px 12px; align-content: start; touch-action: pan-y; }
  .ap-section { flex: 1 1 auto; min-height: 0; overflow-y: auto; padding: 8px 12px; overscroll-behavior: contain; }
  .ap-editor { display: grid; gap: 12px; }
  .ap-editor label { display: grid; gap: 4px; font-size: 13px; color: var(--fg-muted); }
  .ap-editor :is(input, textarea, select) {
    min-width: 0; padding: 10px; border: 1px solid var(--border); border-radius: 8px;
    background: var(--bg-surface); color: var(--fg); font: inherit; font-size: 16px;
  }
  .ap-section.ap-poll { padding: 0; }
  .ap-section:not(.ap-poll) > * + * { margin-top: 10px; }
  .ap-section > * { box-sizing: border-box; max-width: 100%; min-width: 0; }
  .ap-file-row > * { min-width: 0; }
  .ap-section button { overflow-wrap: anywhere; }
  .ap-section :is(input,textarea,select) { box-sizing: border-box; max-width: 100%; }
  .ap-section-title { flex: 1; text-align: center; font-weight: 650; }
  .ap-section-action, .ap-file-row, .ap-load {
    display: flex; align-items: center; gap: 8px; width: 100%; min-height: 40px;
    padding: 12px 14px; border: 0; border-radius: 14px; cursor: pointer;
    background: var(--bg-surface); color: var(--fg); text-align: left; font: inherit;
  }
  .ap-section-action { justify-content: center; color: var(--accent); }
  .ap-file-row span { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .ap-section :global(svg) { width: 18px; height: 18px; flex-shrink: 0; }
  .ap-load { grid-column: 1 / -1; justify-content: center; }
  .ap-tile { position: relative; aspect-ratio: 1 / 1; width: 100%; height: auto; min-height: 0; min-width: 0; box-sizing: border-box; display: block; border: none; padding: 0; overflow: hidden; background: var(--bg-surface-2); color: var(--fg-muted); border-radius: calc(4px * var(--rk, 1)); }
  .ap-preview-tile { position: absolute; inset: 0; width: 100%; padding: 0; border: 0; background: transparent; cursor: pointer; }
  .ap-tile img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; display: block; transition: transform .22s cubic-bezier(.22,1,.36,1), border-radius .22s ease; }
  .ap-tile.on img { transform: scale(.86); border-radius: calc(8px * var(--rk, 1)); }
  .ap-pick, .ap-allow { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 6px; font-size: 13px; font-weight: 600; }
  .ap-pick :global(svg) { width: 34px; height: 34px; }
  .ap-cam-live { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .ap-cam.live { justify-content: flex-start; align-items: flex-end; padding: 8px; color: #fff; }
  .ap-cam.live :global(svg) { position: relative; width: 26px; height: 26px; filter: drop-shadow(0 1px 3px rgba(0,0,0,.6)); }
  .ap-cam.live span { display: none; }
  .ap-allow { color: var(--accent); padding: 8px; text-align: center; }
  .ap-check-hit { position: absolute; top: 0; right: 0; width: 48px; height: 48px; padding: 0; border: none; background: none; cursor: pointer; touch-action: manipulation; -webkit-tap-highlight-color: transparent; }
  .ap-check { pointer-events: none; width: 24px; height: 24px; box-sizing: border-box; border-radius: 50%;
    border: 2px solid #fff; background: #1118; display: grid; place-items: center;
    color: #fff; font: 700 12px/1 var(--font-ui, inherit); box-shadow: 0 1px 4px #0006; }
  .ap-check-hit .ap-check { position: absolute; top: 7px; right: 7px; }
  .ap-check.chosen { background: var(--accent); border-color: var(--accent); color: #080c11; }
  .ap-check :global(svg) { width: 15px; height: 15px; }
  .picked-preview .preview-selection { min-width: 44px; padding: 0; display: grid; place-items: center; background: transparent; }
  .ap-dur { position: absolute; left: 6px; bottom: 6px; font-size: 11px; font-weight: 700; color: #fff; background: rgba(0,0,0,.5); padding: 1px 6px; border-radius: calc(8px * var(--rk, 1)); }
  .ap-bottom { flex: none; padding: 4px 0 var(--sab, env(safe-area-inset-bottom, 0px)); border-top: 1px solid var(--border); }
  .sheet.above .ap-bottom, :global(html.kb-open) .ap-bottom { padding-bottom: 4px; }
  .ap-capbar {
    display: flex; align-items: center; gap: 8px; margin: 0 10px 4px;
    padding: 4px 5px 4px 14px; border-radius: calc(24px * var(--rk, 1));
    border: 1px solid var(--border-strong); background: var(--bg-surface-2);
  }
  .ap-cap { flex: 1; min-width: 0; height: 40px; border: none; outline: none; background: transparent; color: var(--fg); font: 15px var(--font-ui, inherit); }
  .ap-cap::placeholder { color: var(--fg-dim); }
  .ap-go { position: relative; width: 42px; height: 42px; flex-shrink: 0; border: none; border-radius: 50%; display: grid; place-items: center; color: #06070c;
    background: linear-gradient(135deg, var(--accent), var(--accent-2)); box-shadow: 0 8px 20px -10px var(--accent-glow); transition: transform .15s ease; }
  .ap-go:active { transform: scale(.92); }
  .ap-go { width: auto; padding: 0 17px; border-radius: 22px; font: 600 14px var(--font-ui); }
  .ap-go-n { position: absolute; top: -5px; right: -5px; min-width: 19px; height: 19px; padding: 0 5px; box-sizing: border-box; border-radius: 10px;
    background: var(--bg-shell); color: var(--accent); border: 1.5px solid var(--accent); font: 800 11px/16px var(--font-ui, inherit); text-align: center; }
  .ap-bot-ava { width: 24px; height: 24px; border-radius: var(--ava-r, 50%); background: var(--accent-soft) center/cover; color: var(--accent);
    display: grid; place-items: center; font-weight: 800; font-size: 13px; }
  :global(html.phone) .ap-scrim { animation: aq-fade var(--motion-quick) var(--ease-out); transition: opacity var(--motion-quick) var(--ease-out); }
  :global(html.phone) .ap-albums { animation: aq-rise var(--motion-screen) var(--ease-out); }
  .ap-dock { --slot: clamp(72px, 23vw, 92px); position: relative; margin: 0 8px 4px; }
  .ap-dock::before {
    content: ""; position: absolute; pointer-events: none; inset-block: 3px;
    inset-inline-start: 50%; transform: translateX(-50%);
    width: var(--slot); border-radius: calc(19px * var(--rk, 1));
    background: color-mix(in srgb, #34cd78 16%, transparent);
  }
  .ap-gallery-note { grid-column: 1 / -1; margin: 14px 12px; color: var(--fg-muted); font-size: 13px; }
  .ap-dock.floating {
    border: 1px solid var(--border-strong);
    background: var(--bg-surface-2);
    border-radius: calc(24px * var(--rk, 1));
  }
  .ap-dock .ap-items {
    position: relative; display: flex; overflow: auto hidden; scrollbar-width: none;
    overscroll-behavior-x: contain; scroll-snap-type: x mandatory;
    touch-action: pan-x; padding-block: 3px; border-radius: inherit;
  }
  .ap-dock .ap-items::before, .ap-dock .ap-items::after { content: ""; flex: 0 0 calc((100% - var(--slot)) / 2); }
  .ap-dock .ap-items::-webkit-scrollbar { display: none; }
  .ap-dock .ap-item {
    flex: 0 0 var(--slot); min-width: 0; min-height: 44px; width: auto;
    flex-direction: column; justify-content: center; gap: 2px; padding: 5px 2px;
    border-radius: calc(19px * var(--rk, 1)); font-size: 10.5px; text-align: center;
    scroll-snap-align: center;
    color: color-mix(in srgb, #34cd78 calc(var(--near, 0) * 100%), var(--ap-color, var(--fg)));
    transition: none;
  }
  .ap-dock .ap-item span { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 100%; }
  .ap-dock .ap-item :global(svg) { width: 21px; height: 21px; }
  .ap-dock .ap-item:global([data-centered]), .ap-dock .ap-item:active {
    background: transparent;
  }
  .ap-dock .ap-item > :global(*) {
    transform: translateY(calc(-2px * var(--near, 0))) scale(calc(1 + .06 * var(--near, 0)));
  }
  @media (prefers-reduced-motion: reduce) {
    .ap-dock .ap-item > :global(*) { transform: none; }
  }
  .ap-dock .ap-item:hover { background: transparent; }
  .ap-item {
    display: flex; align-items: center; gap: 10px; width: 100%;
    padding: 9px 12px; border: none; background: transparent;
    color: var(--fg); font-size: 13px; font-weight: 500;
    border-radius: calc(8px * var(--rk, 1)); cursor: pointer; text-align: left;
  }
  .ap-item:hover { background: var(--accent-soft); color: var(--accent); }
  .ap-item :global(svg) { width: 18px; height: 18px; flex-shrink: 0; }

  /* Audio & voice-message bubble. */
  .bubble.audio-bubble {
    display: grid;
    grid-template-columns: 36px 1fr;
    gap: 12px;
    align-items: center;
    min-width: 280px;
    max-width: 380px;
    padding: 10px 14px;
  }
  .audio-icon {
    width: 36px; height: 36px;
    border-radius: 50%;
    background: linear-gradient(135deg, var(--accent) 0%, var(--accent-2) 100%);
    display: grid; place-items: center;
    font-size: 17px;
    color: #06070C;
    box-shadow: 0 4px 10px -3px var(--accent-glow);
  }
  .audio-body:only-child { grid-column: 1 / -1; }
  .audio-body { display: flex; flex-direction: column; gap: 6px; min-width: 0; }
  .bg-play {
    display: inline-flex; align-items: center; gap: 6px;
    align-self: flex-start;
    padding: 6px 14px 6px 10px;
    border-radius: 100px;
    border: none;
    background: linear-gradient(135deg, var(--accent), var(--accent-2));
    color: #06070C; font-weight: 700; font-size: 12.5px; cursor: pointer;
  }
  .bg-play svg { width: 15px; height: 15px; }
  .bg-play:hover { filter: brightness(1.07); }
  .audio-player {
    width: 100%;
    height: 32px;
  }
  .audio-placeholder {
    font-size: 11.5px;
    color: var(--fg-dim);
    font-style: italic;
    padding: 6px 0;
  }
  .audio-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11px;
    color: var(--fg-dim);
    min-width: 0;
  }

  /* Floating "jump to latest" button, shown while the user has
     scrolled a viewport+ away from the bottom of the chat. */
  .jump-btn {
    position: absolute;
    right: 20px;
    bottom: 160px;
    width: 42px; height: 42px;
    display: grid; place-items: center;
    background: var(--bg-surface-2);
    color: var(--accent);
    border: 1px solid var(--border-strong);
    border-radius: 50%;
    cursor: pointer;
    box-shadow: 0 8px 24px -6px rgba(0, 0, 0, 0.45);
    backdrop-filter: blur(8px);
    animation: jump-in 0.18s ease-out;
    z-index: 5;
    transition: transform 0.15s ease, color 0.15s ease, border-color 0.15s ease;
  }
  .jump-btn:hover {
    transform: translateY(-2px);
    color: var(--fg);
    border-color: var(--accent);
    box-shadow: 0 10px 28px -4px var(--accent-glow);
  }
  .jump-btn svg { width: 20px; height: 20px; }

  /* --- Selection bar --- */
  .sel-bar {
    display: flex; align-items: center; gap: 10px;
    padding: 8px 12px;
    background: var(--bg-list);
    border-bottom: 1px solid var(--border);
    z-index: 6;
    animation: sel-in .18s ease-out;
  }
  @keyframes sel-in { from { opacity: 0; transform: translateY(-6px); } }
  .sel-x {
    width: 34px; height: 34px; flex-shrink: 0; display: grid; place-items: center;
    background: transparent; border: none; border-radius: 50%; color: var(--fg-muted); cursor: pointer;
  }
  .sel-x svg { width: 18px; height: 18px; }
  .sel-x:hover { color: var(--fg); background: var(--bg-hover); }
  .sel-count { flex: 1; font-size: 16px; font-weight: 700; color: var(--fg); font-variant-numeric: tabular-nums; }
  .sel-actions { display: flex; align-items: center; gap: 4px; min-width: 0; }
  .sel-act {
    display: inline-flex; align-items: center; gap: 6px; flex-shrink: 0;
    padding: 7px 10px; border-radius: calc(10px * var(--rk, 1)); border: none; background: transparent;
    color: var(--fg-muted); font-size: 12.5px; font-weight: 600; cursor: pointer;
  }
  .sel-act svg { width: 19px; height: 19px; }
  .sel-act:hover { color: var(--fg); background: var(--bg-hover); }
  .sel-act.danger { color: var(--danger); }
  .sel-act.danger:hover { background: color-mix(in srgb, var(--danger) 14%, transparent); }
  .sel-more-wrap { position: relative; }
  .sel-more-veil { position: fixed; inset: 0; z-index: 30; }
  /* Telegram's ⋮ menu: a blurred card, icon + label rows. */
  /* PC: a compact menu like the others (it was phone-sized there too); phones below. */
  .sel-more { position: absolute; right: 0; top: calc(100% + 6px); z-index: 31; min-width: 168px; padding: 4px 0; display: flex; flex-direction: column;
    background: color-mix(in srgb, var(--bg-surface-2) 94%, transparent); backdrop-filter: blur(18px); -webkit-backdrop-filter: blur(18px);
    border: 1px solid var(--border); border-radius: calc(16px * var(--rk, 1)); box-shadow: 0 14px 36px -12px rgba(0,0,0,.55);
    transform-origin: top right; animation: ctx-pop 0.2s cubic-bezier(0.2, 0.9, 0.25, 1.12); }
  .sel-more { border-radius: calc(12px * var(--rk, 1)); }
  .sel-more button { display: flex; align-items: center; gap: 10px; min-height: 32px; padding: 0 14px 0 12px; text-align: left; border: none; background: transparent; color: var(--fg); font: inherit; font-size: 13.5px; font-weight: 600; cursor: pointer; }
  .sel-more :global(.ci-ic), .sel-more :global(.ci-ic svg) { width: 16px; height: 16px; }
  @media (max-width: 720px) {
    .sel-more { min-width: 220px; border-radius: calc(16px * var(--rk, 1)); }
    .sel-more button { gap: 18px; min-height: 48px; padding: 0 20px 0 18px; font-size: 16px; font-weight: 500; }
    .sel-more :global(.ci-ic), .sel-more :global(.ci-ic svg) { width: 22px; height: 22px; }
  }
  .sel-more button:hover { background: color-mix(in srgb, var(--fg) 8%, transparent); }
  /* Phones: the bar replaces the chat header; icons only, big targets. */
  @media (max-width: 720px) {
    .chat-header.under-sel { display: none; }
    .sel-bar { min-height: 56px; box-sizing: border-box; padding: calc(6px + 0px) 6px 6px 8px; gap: 6px; }
    .sel-act span { display: none; }
    .sel-act { width: 44px; height: 44px; padding: 0; justify-content: center; border-radius: 50%; color: var(--fg); }
    .sel-act svg { width: 22px; height: 22px; }
    .sel-act.danger { color: var(--danger); }
    /* Telegram: floating pills — ×, "N Selected", the actions — over the chat. */
    .sel-bar { background: transparent; border-bottom: none; padding: 6px 8px; }
    .sel-x, .sel-count, .sel-actions {
      background: color-mix(in srgb, var(--bg-surface-2) 82%, transparent); backdrop-filter: blur(18px) saturate(1.4); -webkit-backdrop-filter: blur(18px) saturate(1.4);
      border: 1px solid var(--border); box-shadow: 0 10px 26px -14px rgba(0,0,0,.7);
    }
    .sel-x { width: 48px; height: 48px; color: var(--fg); }
    .sel-x svg { width: 22px; height: 22px; }
    .sel-count { display: flex; align-items: center; gap: 8px; height: 48px; padding: 0 18px; border-radius: calc(24px * var(--rk, 1)); font-size: 18px; min-width: 0; }
    .sel-word { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .sel-actions { height: 48px; padding: 0 4px; border-radius: calc(24px * var(--rk, 1)); gap: 0; }
    .sel-top-reply, .sel-top-fwd { display: none; }
    .sel-bottom { position: fixed; left: 10px; right: 10px; bottom: calc(10px + var(--sab, env(safe-area-inset-bottom, 0px))); z-index: 40; display: flex; gap: 10px; animation: sel-up .2s ease-out; }
    .sel-big { flex: 1; height: 54px; display: flex; align-items: center; justify-content: center; gap: 10px; border-radius: calc(27px * var(--rk, 1)); border: 1px solid var(--border);
      background: color-mix(in srgb, var(--bg-surface-2) 82%, transparent); backdrop-filter: blur(18px) saturate(1.4); -webkit-backdrop-filter: blur(18px) saturate(1.4);
      color: var(--fg); font: 600 17px var(--font-ui, inherit); cursor: pointer; box-shadow: 0 10px 26px -14px rgba(0,0,0,.7); }
    .sel-big svg { width: 22px; height: 22px; }
    .sel-big:active { background: var(--accent-soft); color: var(--accent); }
  }
  /* Desktop: no bottom buttons (the bar has them). */
  @media (min-width: 721px) { .sel-bottom { display: none; } .sel-word { display: none; } }
  @keyframes sel-up { from { opacity: 0; transform: translateY(14px); } }

  /* Swipe to reply: an arrow fades in at the right edge as the message slides. */
  .msg:global(.swiping) { position: relative; }
  .msg:global(.swiping)::after {
    content: ""; position: absolute; right: -40px; top: 50%; width: 30px; height: 30px; margin-top: -15px; border-radius: 50%;
    opacity: var(--sw, 0); transform: scale(calc(.6 + .4 * var(--sw, 0)));
    background: var(--accent-soft) center / 18px no-repeat url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%2300E5C7' stroke-width='2.4' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M9 14 4 9l5-5'/%3E%3Cpath d='M4 9h10a6 6 0 0 1 6 6v5'/%3E%3C/svg%3E");
  }

  /* --- Per-message selection --- */
  .messages.selecting .msg { cursor: pointer; }
  /* Selection adds a checkbox as a 3rd grid child. Widen the template to a
     real 3-column grid so the bubble never wraps to a new row (which is what
     was blowing the vertical spacing wide open). */
  /* The check sits in the row's left gutter — entering selection mode
     must not re-flow the whole list (that was the jerk). */
  .msg { position: relative; }
  .sel-check { position: absolute; left: 0; top: 50%; transform: translateY(-50%); }
  .msg { transition: background-color .14s ease; }
  .msg.selected { background: var(--accent-soft); border-radius: calc(10px * var(--rk, 1)); }
  .messages.dragging { cursor: default; }
  .sel-check {
    align-self: center;
    width: 20px; height: 20px; flex-shrink: 0;
    border-radius: 50%;
    border: 2px solid var(--border-strong);
    display: grid; place-items: center;
  }
  .sel-check { transition: background-color .14s ease, border-color .14s ease, scale .18s cubic-bezier(.2,.9,.25,1.3); }
  .sel-check.on { background: var(--accent); border-color: var(--accent); scale: 1.08; }
  /* Touch: slide a finger down the column of circles to pick a range (as in
     Telegram); the circles don't scroll the chat, so the drag selects. */
  .sel-check { touch-action: none; }
  .sel-check::after { content: ""; position: absolute; inset: -14px -10px; }
  .sel-check :global(svg) { width: 12px; height: 12px; color: #06070C; }

  /* --- Custom (non-Chromium) context menu --- */
  /* Telegram / AyuGram: three separate cards of one width — the reaction
     strip, the actions, then reply/copy/forward/delete as icons. */
  .ctx-menu {
    position: fixed;
    z-index: 120;
    width: min(254px, calc(100vw - 24px));
    display: flex; flex-direction: column; gap: 8px;
    animation: ctx-in 0.1s ease-out;
  }
  .ctx-menu.touch { width: min(320px, calc(100vw - 24px)); }
  .quick-react {
    position: absolute; z-index: 25; display: flex; padding: 3px;
    background: var(--bg-surface-2); border: 1px solid var(--border-strong);
    border-radius: 999px; box-shadow: 0 4px 14px #0004;
    animation: quick-in 160ms var(--ease-out);
  }
  .quick-reaction-scroll { display: flex; overflow: auto hidden; overscroll-behavior: contain; scrollbar-width: none; }
  .quick-reaction-scroll::-webkit-scrollbar { display: none; }
  .quick-react button {
    display: grid; place-items: center; flex: 0 0 32px; width: 32px; height: 30px; padding: 4px;
    border: 0; background: transparent; color: var(--fg); border-radius: 50%;
    cursor: pointer; font-size: 19px; transition: background-color 150ms ease, transform 170ms var(--ease-out);
  }
  .quick-react button:hover, .quick-react button:focus-visible { background: var(--bg-hover); transform: scale(1.08); }
  .quick-react button > :global(span) { animation: quick-in 140ms var(--ease-out); }
  :global(html.wk-lowfx) .quick-react, :global(html.wk-lowfx) .quick-react button > :global(span) { animation: none; }
  :global(html.phone.wk-lowfx) .quick-react { animation: aq-rise var(--motion-quick) var(--ease-out); }
  @keyframes quick-in { from { opacity: 0; transform: translateY(3px); } }
  .ctx-card, .ctx-reactions {
    background: color-mix(in srgb, var(--bg-surface-2) 94%, transparent);
    backdrop-filter: blur(18px); -webkit-backdrop-filter: blur(18px);
    border: 1px solid var(--border);
    border-radius: calc(16px * var(--rk, 1));
    box-shadow: 0 14px 36px -12px rgba(0,0,0,0.55);
  }
  .ctx-card { padding: 4px 0; display: flex; flex-direction: column; }
  .ctx-quick { flex-direction: row; justify-content: space-around; padding: 4px; }
  .ctx-quick button {
    flex: 1; height: 46px; display: grid; place-items: center; border: none; background: transparent;
    color: var(--fg); border-radius: calc(12px * var(--rk, 1)); cursor: pointer;
  }
  .ctx-quick button :global(svg) { width: 23px; height: 23px; }
  .ctx-quick button:hover { background: color-mix(in srgb, var(--fg) 8%, transparent); }
  .ctx-quick button.danger { color: var(--danger); }
  @keyframes ctx-in { from { opacity: 0; transform: scale(0.97); } to { opacity: 1; transform: scale(1); } }
  /* Touch: Telegram-style pop with a soft spring, over a dimmed chat. */
  .ctx-menu.touch {
    transform-origin: top left;
    animation: ctx-pop 0.22s cubic-bezier(0.2, 0.9, 0.25, 1.12);
  }
  .ctx-menu.touch :global(.ctx-item) { min-height: 50px; font-size: 16px; }
  /* Compact: one small plate — the reaction strip on top as wide as it, a
     hairline, then short text lines (no icons). */
  .ctx-menu.compact { width: min(244px, calc(100vw - 24px)); gap: 0; }
  .ctx-menu.compact.touch { width: min(320px, calc(100vw - 24px)); }
  .ctx-menu.compact .ctx-reactions { border-radius: calc(12px * var(--rk, 1)) calc(12px * var(--rk, 1)) 0 0; border-bottom: none; box-shadow: none; padding: 4px 6px; }
  .ctx-menu.compact .ctx-reactions.expanded { border-radius: calc(12px * var(--rk, 1)) calc(12px * var(--rk, 1)) 0 0; }
  .ctx-menu.compact .ctx-card { border-radius: 0 0 calc(12px * var(--rk, 1)) calc(12px * var(--rk, 1)); padding: 3px 0 5px; }
  .ctx-menu.compact :global(.ci-ic) { display: none; }
  .ctx-menu.compact :global(.ctx-item) { min-height: 31px; padding: 0 14px; gap: 0; font-size: 13.5px; font-weight: 600; }
  .ctx-menu.compact.touch :global(.ctx-item) { min-height: 40px; font-size: 15px; }
  @keyframes ctx-pop {
    from { opacity: 0; transform: scale(0.82) translateY(-6px); }
    60% { opacity: 1; }
    to { opacity: 1; transform: scale(1) translateY(0); }
  }
  .mesh-bar {
    display: flex; align-items: center; gap: 10px; margin: 0 12px 6px; padding: 8px 10px 8px 12px;
    border-radius: calc(12px * var(--rk, 1)); font-size: 12.5px; line-height: 1.35; color: var(--fg-muted);
    background: color-mix(in srgb, #0A84FF 12%, var(--bg-surface)); border: 1px solid color-mix(in srgb, #0A84FF 35%, transparent);
    animation: veil-in .2s ease-out;
  }
  .mesh-ic { width: 18px; height: 18px; color: #0A84FF; flex-shrink: 0; }
  .mesh-ic svg { width: 100%; height: 100%; }
  .mesh-tx { flex: 1; min-width: 0; }
  .mesh-go { border: none; border-radius: calc(9px * var(--rk, 1)); padding: 6px 11px; background: #0A84FF; color: #fff; font: inherit; font-size: 12px; font-weight: 700; cursor: pointer; white-space: nowrap; }
  .mesh-go:disabled { opacity: .6; }
  .ctx-veil {
    position: fixed; inset: 0; z-index: 119;
    background: rgba(0, 0, 0, 0.28);
    animation: veil-in 0.18s ease-out;
  }
  @keyframes veil-in { from { opacity: 0; } }
  .msg.menu-target { position: relative; z-index: 120; }
  .msg.menu-target :global(.bubble) { animation: bubble-lift 0.22s cubic-bezier(0.2, 0.9, 0.25, 1.12) both; }
  @keyframes bubble-lift { from { transform: scale(1); } 50% { transform: scale(0.97); } to { transform: scale(1); } }
  .ctx-item {
    display: flex; align-items: center; gap: 18px; width: 100%; text-align: left;
    min-height: 42px; padding: 0 16px 0 18px; border: none; background: transparent;
    color: var(--fg); font: inherit; font-size: 14.5px; font-weight: 500; cursor: pointer;
  }
  .ci-ic { width: 22px; height: 22px; flex-shrink: 0; color: var(--fg-muted); display: grid; place-items: center; }
  .ci-ic :global(svg) { width: 22px; height: 22px; }
  .ci-tx { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ctx-item:hover { background: color-mix(in srgb, var(--fg) 8%, transparent); }
  .ctx-item.danger, .ctx-item.danger .ci-ic { color: var(--danger); }
  .typing-ind { color: var(--accent); font-weight: 600; display: inline-flex; align-items: baseline; }
  /* "typing" + three dots that rise in turn (Telegram). */
  .tdots { display: inline-flex; gap: 2px; margin-left: 3px; }
  .tdots i { width: 3.5px; height: 3.5px; border-radius: 50%; background: currentColor; animation: tdot 1.2s ease-in-out infinite; }
  .tdots i:nth-child(2) { animation-delay: .15s; }
  .tdots i:nth-child(3) { animation-delay: .3s; }
  @keyframes tdot { 0%, 60%, 100% { opacity: .35; transform: translateY(0); } 30% { opacity: 1; transform: translateY(-3px); } }
  /* One line as wide as the menu; the rest scrolls sideways. */
  .ctx-reactions {
    display: flex; gap: 2px; padding: 6px 8px; align-items: center;
    min-width: 0; border-radius: calc(26px * var(--rk, 1));
  }
  .ctx-reaction-scroll { display: flex; align-items: center; gap: 2px; min-width: 0; flex: 1; overflow-x: auto; scrollbar-width: none; overscroll-behavior: contain; scroll-snap-type: x proximity; }
  .ctx-reaction-scroll::-webkit-scrollbar { display: none; }
  .ctx-emoji {
    flex-shrink: 0; width: 32px; height: 32px; border: none; background: transparent;
    border-radius: 8px; font-size: 22px; cursor: pointer; line-height: 1; padding: 0; display: grid; place-items: center;
    transition: background-color var(--motion-quick) var(--ease-out);
  }
  .ctx-emoji:hover { background: var(--bg-hover); }
  .ctx-emoji.pack > :global(.am) { width: 24px; height: 24px; max-width: 100%; }
  .ctx-reaction-scroll > .ctx-emoji { flex-basis: calc((100% - 8px) / 5); width: auto; min-width: 0; scroll-snap-align: start; }
  .ctx-emoji.more { font-size: 18px; color: var(--fg-muted); font-weight: 700; }
  .ctx-reactions.expanded { flex-wrap: wrap; border-radius: calc(16px * var(--rk, 1)); }
  .ctx-reactions.expanded > .more { order: 1; }
  .ctx-reaction-scroll.expanded {
    order: 2; flex: 1 0 100%; display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); grid-auto-rows: 32px;
    max-height: min(26vh, 134px); overflow-y: auto; overflow-x: hidden; align-content: start; scroll-snap-type: none;
  }
  .reaction-preview { position: fixed; z-index: 150; width: 96px; height: 96px; display: grid; place-items: center; pointer-events: none; background: var(--bg-surface-2); border: 1px solid var(--border-strong); border-radius: calc(20px * var(--rk, 1)); box-shadow: 0 8px 24px #0006; font-size: 68px; }
  .reaction-preview :global(.am) { width: 80px; height: 80px; }
  .rc-media { width: 18px; height: 18px; display: inline-block; vertical-align: middle; }

  /* Reaction chips under a bubble */
  /* Quoted reply inside a bubble */
  .reply-quote {
    --rq: var(--accent);
    display: block; width: 100%; box-sizing: border-box; text-align: left; font: inherit; color: inherit; cursor: pointer;
    border: none; position: relative; overflow: hidden;
    padding: 4px 10px 5px 12px; margin-bottom: 6px;
    background: color-mix(in srgb, var(--rq) 13%, transparent);
    border-radius: 5px 9px 9px 5px; max-width: 100%;
    transition: background-color .12s;
  }
  /* The bar: the author's colour, or their 2–3 colours in stripes (Telegram). */
  .reply-quote::before { content: ""; position: absolute; left: 0; top: 0; bottom: 0; width: 3px; background: var(--rq-bar, var(--rq)); }
  .reply-quote:hover { background: color-mix(in srgb, var(--rq) 20%, transparent); }
  .rq-author { display: block; font-size: 13px; font-weight: 700; color: var(--rq); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rq-text { display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; font-size: 13.5px; line-height: 1.3; color: var(--fg); opacity: .88; overflow: hidden; }

  .ce-preview {
    position: absolute; left: 0; right: 0; bottom: calc(100% + 6px);
    max-height: 96px; overflow: auto;
    padding: 6px 10px; border-radius: calc(10px * var(--rk, 1));
    background: var(--bg-surface); border: 1px solid var(--border);
    font-size: 14px; line-height: 1.45; color: var(--fg);
    white-space: pre-wrap; word-break: break-word; pointer-events: none;
    box-shadow: 0 8px 20px -10px rgba(0, 0, 0, 0.6);
  }
  /* Inline custom emoji inside message text */
  :global(.inline-emoji) {
    height: 1.3em;
    width: 1.3em;
    vertical-align: -0.28em;
    object-fit: contain;
    margin: 0 1px;
    display: inline-block;
  }

  /* Reply composer bar */
  /* Same width as the composer below and its input's surface: it was a
     darker, narrower block that looked foreign. */
  /* Album: photos sent together, in a grid like Telegram's. */
  .media-bubble.album { display: grid; grid-template-columns: 1fr 1fr; gap: 2px; width: min(var(--media-max, 360px), 100%); }
  .media-bubble.album.a3 { grid-template-columns: 1fr 1fr 1fr; }
  .media-bubble.album .media-caption { grid-column: 1 / -1; }
  .media-bubble.album .alb-cell { position: relative; aspect-ratio: 1; overflow: hidden; padding: 0; border: none; background: var(--bg-input); }
  /* Pinned to the whole cell: "height: 100%" against an aspect-ratio box
     resolved to the picture's own height in WebKit, and it came out squashed. */
  .media-bubble.album .alb-cell .media-img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; max-width: none; max-height: none; border-radius: 0; }
  /* A channel (Telegram): every post on one side, in one colour — mine too
     (the row is "in" for them); no avatars, the posts take the width. */
  .messages.chan .msg { grid-template-columns: 1fr; }
  .messages.chan .msg-avatar { display: none; }
  /* A channel has no avatar gutter for the selection circle: the posts step
     aside (Telegram), or the circle sat on top of them. */
  .messages.chan .msg { transition: padding-left .18s ease, background-color .14s ease; }
  .messages.chan.selecting .msg { padding-left: 34px; }
  .messages.chan .msg-col { grid-column: 1; }
  /* A chat of two: no avatar column — the bubbles take the room. */
  .messages.dm .msg { display: block; }
  /* Feed view of a channel: one centred column of full-width posts. */
  .messages.feed .msg-avatar { display: none; }
  .messages.feed .msg { display: flex; justify-content: center; }
  .messages.feed .msg-col { width: min(860px, 100%); max-width: none; margin: 0 auto; align-items: stretch; }
  .messages.feed .msg-col > .bubble, .messages.feed .msg-col > .media-bubble { max-width: none; width: 100%; box-sizing: border-box; }
  .reply-bar {
    display: flex; align-items: center; gap: 10px;
    padding: 8px 12px; margin: 0 16px 8px;
    background: var(--bg-input); border: 1px solid var(--border);
    border-radius: calc(12px * var(--rk, 1));
  }
  .rb-line { width: 3px; align-self: stretch; background: var(--accent); border-radius: 3px; flex-shrink: 0; }
  .rb-body { flex: 1; min-width: 0; }
  .rb-author { font-size: 12.5px; font-weight: 700; color: var(--rq, var(--accent)); }
  .rb-text { font-size: 13.5px; color: var(--fg-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rb-x { width: 28px; height: 28px; background: transparent; border: 1px solid var(--border); border-radius: calc(8px * var(--rk, 1)); color: var(--fg-dim); font-size: 16px; cursor: pointer; flex-shrink: 0; }
  .rb-x:hover { color: var(--fg); background: var(--bg-hover); }

  .reaction-row { display: flex; gap: 4px; margin-top: 4px; flex-wrap: wrap; }
  .msg.out .reaction-row { justify-content: flex-end; }
  .reaction-chip {
    display: inline-flex; align-items: center; gap: 3px;
    padding: 2px 8px; border-radius: 100px;
    background: var(--bg-input); border: 1px solid var(--border);
    font-size: 13px; cursor: pointer; line-height: 1.3;
  }
  .reaction-chip:hover { border-color: var(--border-strong); }
  .reaction-chip.mine { background: var(--accent-soft); border-color: var(--accent); }
  .rc-count { font-size: 11px; font-weight: 700; color: var(--fg-muted); font-variant-numeric: tabular-nums; }
  .reaction-chip.mine .rc-count { color: var(--accent); }

  /* Read-receipt tick */
  .rr { display: inline-flex; align-items: center; }
  /* Delivered: one tick; read: two ticks in the accent colour — one size,
     like Telegram. */
  /* Wins over ".bubble-meta svg" (12px), which squeezed the pair into one. */
  .rr.rr :global(svg) { width: 21px; height: 15px; color: color-mix(in srgb, var(--fg) 85%, transparent); }
  .rr.rr.read :global(svg) { color: var(--accent); }

  /* Pinned-message bar */
  .plain-note { color: #f5b14c; }
  /* ---- voice room full screen ---- */
  .voice-full { position: absolute; left: 0; right: 0; bottom: 0; z-index: 4; animation: vf-in .35s cubic-bezier(.2,.8,.2,1); }
  @keyframes vf-in { from { opacity: 0; transform: scale(.985); } }
  .active-chat.with-rooms .voice-full { left: 232px; }
  .voice-full.with-chat { right: 380px; border-right: 1px solid var(--border); }
  .active-chat.voice-chat > :not(.chat-header):not(.rooms):not(.voice-full) { align-self: flex-end; width: 380px; max-width: 380px; box-sizing: border-box; }
  .active-chat.voice-on:not(.voice-chat) .composer-note { visibility: hidden; }
  .active-chat.voice-chat .kbds { display: none; }
  .rp-l { width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; font-size: 10px; background: linear-gradient(135deg, var(--accent), var(--accent-2)); color: #06070c; }
  @media (max-width: 760px) { .active-chat.with-rooms .voice-full { left: 0; } .voice-full.with-chat { right: 0; top: auto !important; height: 45%; } }
  /* ---- rooms sidebar ---- */
  .active-chat.with-rooms { padding-left: 232px; }
  .rooms { position: absolute; left: 0; top: 0; bottom: 0; width: 232px; display: flex; flex-direction: column;
    background: color-mix(in srgb, var(--bg-list) 92%, transparent); border-right: 1px solid var(--border); z-index: 5;
    animation: rooms-in .3s var(--ease-out, ease-out); }
  @keyframes rooms-in { from { opacity: 0; transform: translateX(-8px); } }
  .rooms-head { display: flex; align-items: center; gap: 10px; height: 64px; padding: 0 14px; border: none; border-bottom: 1px solid var(--border);
    background: transparent; color: var(--fg); cursor: pointer; text-align: left; }
  .rooms-head:hover { background: var(--bg-hover); }
  .rooms-head :global(.rh-ava), .rh-ava { width: 30px; height: 30px; border-radius: calc(9px * var(--rk, 1)); object-fit: cover; display: grid; place-items: center; font-weight: 800; color: #06070c; flex-shrink: 0; }
  .rh-name { flex: 1; font-weight: 800; font-size: 14px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rh-chev { color: var(--fg-dim); }
  .rooms-list { flex: 1; overflow-y: auto; padding: 8px; }
  .rooms-cat { font-size: 11px; font-weight: 800; letter-spacing: .06em; text-transform: uppercase; color: var(--fg-dim); padding: 12px 8px 6px; }
  .room { width: 100%; display: flex; align-items: center; gap: 8px; padding: 7px 10px; border: none; border-radius: calc(8px * var(--rk, 1)); background: transparent;
    color: var(--fg-muted); font-size: 14px; cursor: pointer; text-align: left; transition: background .15s, color .15s, transform .15s; }
  .room:hover { background: var(--bg-hover); color: var(--fg); }
  .room:active { transform: scale(.98); }
  .room.active { background: var(--bg-active); color: var(--fg); box-shadow: inset 3px 0 0 var(--accent); }
  .room.unread { color: var(--fg); font-weight: 700; }
  .room-ic { width: 18px; text-align: center; color: var(--fg-dim); font-weight: 700; flex-shrink: 0; }
  .room-ic.tint { width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; font-size: 10.5px; font-weight: 800; color: #fff;
    background: var(--tint); box-shadow: 0 2px 6px -2px var(--tint); }
  .room.muted { opacity: .55; }
  .room-topic { max-width: 320px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--fg-muted); }
  .room-menu { position: fixed; z-index: 400; width: 220px; padding: 6px; border-radius: calc(12px * var(--rk, 1)); background: var(--bg-shell);
    border: 1px solid var(--border-strong); box-shadow: 0 18px 50px -12px rgba(0,0,0,.7); display: flex; flex-direction: column; gap: 1px;
    animation: rm-in .16s cubic-bezier(.2,.9,.25,1.1); transform-origin: top left; }
  @keyframes rm-in { from { opacity: 0; transform: scale(.95); } }
  .rm-head { display: flex; align-items: center; gap: 8px; padding: 6px 8px 8px; font-size: 13px; border-bottom: 1px solid var(--border); margin-bottom: 4px; }
  .rm-head b { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .room-menu button { text-align: left; border: none; background: transparent; color: var(--fg); font: inherit; font-size: 13px; padding: 7px 10px; border-radius: calc(8px * var(--rk, 1)); cursor: pointer; }
  .room-menu button:hover { background: var(--bg-hover, var(--bg-input)); }
  .room-menu button.danger { color: #ff6b6b; }
  .rm-sep { height: 1px; background: var(--border); margin: 4px 2px; }
  .room-name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .room-lock { font-size: 11px; opacity: .7; }
  .room-badge { min-width: 18px; padding: 0 6px; height: 18px; border-radius: calc(9px * var(--rk, 1)); background: var(--accent); color: #06070c; font-size: 11px; font-weight: 800; display: grid; place-items: center; }
  .room-people { display: flex; flex-direction: column; gap: 4px; padding: 2px 0 6px 34px; }
  .rp { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--fg-muted); }
  .rp img, .rp { --s: 20px; }
  .rp img { width: 20px; height: 20px; border-radius: 50%; }
  .rp i { font-style: normal; }
  .room-switch { border: none; background: var(--accent-soft); color: var(--accent); border-radius: calc(8px * var(--rk, 1)); padding: 1px 8px; font: inherit; font-weight: 800; cursor: pointer; margin-right: 6px;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; max-width: 62%; flex-shrink: 1; }
  .group-name-btn.dim { color: var(--fg-muted); font-weight: 600; font-size: .85em; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; flex-shrink: 1; }
  .peer-name { min-width: 0; }
  .rooms-veil { display: none; }
  .grp-title-m { display: none; }
  /* Phone: the room gets the whole title line; the group name moves to the
     status line ("Aqua Lab · 4 members"). */
  @media (max-width: 720px) {
    .group-name-btn.dim { display: none; }
    .room-switch { max-width: 100%; }
    .grp-title-m { display: inline; color: var(--fg); font-weight: 600; margin-right: 6px; min-width: 0; flex-shrink: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .grp-title-m::after { content: "·"; margin-left: 6px; color: var(--fg-dim); }
    /* "Group · 3 members" always fits: the group name gives way first. */
    .peer-status { min-width: 0; overflow: hidden; white-space: nowrap; }
    .peer-status .group-sub { flex-shrink: 0; white-space: nowrap; }
  }
  @media (min-width: 761px) { .room-switch { pointer-events: none; } }
  @media (max-width: 760px) {
    .active-chat.with-rooms { padding-left: 0; }
    .rooms { left: auto; right: 0; width: min(280px, 82vw); transform: translateX(102%);
      visibility: hidden; transition: transform var(--motion-quick, 180ms) var(--ease-out, ease), visibility 0s linear var(--motion-quick, 180ms);
      box-shadow: -8px 0 32px #0006; z-index: 30; animation: none; }
    .rooms.open { transform: none; visibility: visible; transition-delay: 0s; }
    /* Tap anywhere outside the drawer to close it. */
    .rooms-veil { display: block; position: absolute; inset: 0; z-index: 29; background: rgba(4, 6, 12, .45); animation: rv-in .2s ease-out; }
  }
  @keyframes rv-in { from { opacity: 0; } }
  .rules-bar { display: flex; gap: 10px; align-items: flex-start; padding: 10px 14px; border-bottom: 1px solid var(--border);
    background: color-mix(in srgb, var(--acc) 12%, var(--bg-shell)); animation: rb-in .35s cubic-bezier(.2,.8,.2,1); }
  .rb-text { flex: 1; min-width: 0; font-size: 13px; }
  .rb-welcome { font-weight: 600; margin-bottom: 4px; }
  .rules-bar summary { cursor: pointer; color: var(--acc); font-weight: 700; }
  .rules-bar summary::marker { color: var(--acc); }
  .rules-bar p { margin: 6px 0 0; white-space: pre-wrap; line-height: 1.45; max-height: 30vh; overflow-y: auto; }
  .rb-ok { border: none; border-radius: calc(8px * var(--rk, 1)); padding: 6px 12px; background: var(--acc); color: #06070c; font-weight: 700; cursor: pointer; }
  @keyframes rb-in { from { opacity: 0; transform: translateY(-6px); } to { opacity: 1; transform: none; } }
  .noshare-bar {
    display: flex; align-items: center; justify-content: center; gap: 6px; flex-shrink: 0;
    padding: 4px 12px; font-size: 11.5px; line-height: 1.3; color: var(--fg-muted);
    background: color-mix(in srgb, var(--bg-list) 60%, transparent); border-bottom: 1px solid var(--border);
    backdrop-filter: blur(10px); -webkit-backdrop-filter: blur(10px);
  }
  .noshare-bar span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .noshare-bar :global(svg) { width: 12px; height: 12px; flex-shrink: 0; opacity: .8; }
  @media (max-width: 720px) {
    :global(html.glass) .noshare-bar { margin: -2px auto 4px; max-width: calc(100% - 32px); border: 1px solid color-mix(in srgb, var(--fg) 12%, transparent);
      border-radius: calc(12px * var(--rk, 1)); background: color-mix(in srgb, var(--bg-surface, #12151d) 45%, transparent); }
  }
  .pin-bar {
    display: flex; align-items: center; gap: 6px;
    padding: 8px 14px; border-bottom: 1px solid var(--border);
    background: var(--bg-list); flex-shrink: 0;
  }
  .pin-main {
    flex: 1; display: flex; align-items: center; gap: 10px;
    background: transparent; border: none; cursor: pointer;
    text-align: left; color: inherit; min-width: 0;
    border-left: 2px solid var(--accent); padding: 2px 0 2px 10px;
  }
  .pin-ic { width: 16px; height: 16px; color: var(--accent); flex-shrink: 0; }
  .pin-thumb { width: 32px; height: 32px; object-fit: cover; flex-shrink: 0; border-radius: calc(6px * var(--rk, 1)); }
  .pin-main {touch-action:none;user-select:none;}
  .pin-dialog {box-sizing:border-box;width:min(540px,95vw);max-height:min(80dvh,660px);padding:0;margin:auto;border:1px solid var(--border);border-radius:calc(18px * var(--rk,1));background:var(--bg-shell);color:var(--fg);}
  .pin-dialog::backdrop {background:#0009;}
  .pin-dialog header {display:flex;align-items:center;justify-content:space-between;padding:14px 16px;border-bottom:1px solid var(--border);}
  .pin-list {max-height:65dvh;overflow:auto;padding:6px;}
  .pin-list-row {width:100%;display:flex;flex-direction:column;gap:4px;min-height:54px;text-align:left;border:0;border-radius:calc(9px * var(--rk,1));padding:8px 12px;background:transparent;color:var(--fg);font:inherit;border-left:2px solid var(--accent);}
  .pin-list-row:focus-visible,.pin-list-row:hover {background:var(--bg-hover);}
  .pin-list-row small {color:var(--accent);}
  .pin-list-row span {max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;}
  .pin-text { min-width: 0; }
  .pin-title { font-size: 11px; font-weight: 700; color: var(--accent); }
  .pin-preview { font-size: 12.5px; color: var(--fg-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pin-x { width: 28px; height: 28px; background: transparent; border: 1px solid var(--border); border-radius: calc(8px * var(--rk, 1)); color: var(--fg-dim); font-size: 16px; cursor: pointer; flex-shrink: 0; }
  .pin-x:hover { color: var(--fg); background: var(--bg-hover); }

  .phone .chat-header { gap: 6px; padding: 6px 8px; }
  .phone .back-btn { display: inline-flex; }
  .phone .chat-identity { display: flex; flex: 1; min-width: 0; align-items: center; gap: 8px; }
  .phone .chat-actions { gap: 0; flex-shrink: 0; }
  /* A long name ends in "…" on one line — it used to wrap and grow the
     header over the messages. */
  .phone .peer-name { white-space: nowrap; overflow: hidden; }
  .phone .peer-name :is(.pn-text, .group-name-btn, .room-switch) { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .phone .peer-name > :global(:not(.pn-text):not(.group-name-btn):not(.room-switch)) { flex-shrink: 0; }
  @media (max-width: 720px) {
    .active-chat .chat-identity { display: flex; flex: 1; min-width: 0; align-items: center; gap: 8px; }
  }
  .active-chat.phone .chat-header {
    margin: 0; padding: 4px 8px 4px 4px; gap: 4px;
    background: var(--bg-surface); border: 0; border-bottom: 1px solid var(--border);
    border-radius: 0; box-shadow: none;
    backdrop-filter: none; -webkit-backdrop-filter: none;
  }
  .active-chat.phone .chat-header::before { display: none; }
  .active-chat.phone .chat-header.clickable:hover { background: var(--bg-surface); }
  .active-chat.phone .chat-header.clickable:hover .peer-name { color: var(--fg); }
  .active-chat.phone .chat-header .back-btn,
  .active-chat.phone .chat-header .chat-actions .icon-btn {
    box-sizing: border-box; width: 44px; height: 44px; color: var(--fg-muted);
    border: 0; background: transparent; border-radius: 8px;
  }
  .active-chat.phone .chat-header :is(.back-btn, .icon-btn):is(:active, :focus-visible, .active) {
    color: var(--accent); background: var(--bg-hover);
  }
  .active-chat.phone .chat-header .chat-actions .call-btn.live { color: var(--accent); }
  .active-chat.phone .chat-header .chat-identity { min-height: 44px; overflow: hidden; }
  .active-chat.phone .chat-header .chat-identity .avatar { width: 36px; height: 36px; flex: 0 0 36px; }
  .active-chat.phone .chat-header .chat-actions { align-items: center; }
  .active-chat.phone .peer-info > :is(.now-playing, .peer-custom-status, .peer-status) {
    margin-top: 1px; max-width: 100%; line-height: 16px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
  .active-chat.phone .peer-info > .now-playing { display: flex; }
  .active-chat.phone .peer-status .activity-ind { min-width: 0; }
  /* One status line only: "typing" wins, then music, then the person's status. */
  .active-chat.phone .peer-info:has(.typing-ind) > :is(.now-playing, .peer-custom-status) { display: none; }
  .active-chat.phone .peer-info:has(> .now-playing) > .peer-custom-status { display: none; }
  .active-chat.phone .peer-info:not(:has(.typing-ind)):has(> :is(.now-playing, .peer-custom-status)) > .peer-status { display: none; }
  :global(html.glass) .phone .pin-bar {
    border: 1px solid var(--border);
    background: color-mix(in srgb, var(--bg-surface) 84%, transparent);
    border-radius: calc(14px * var(--rk, 1));
  }
  :global(html.glass) .phone .pin-bar { margin: 0 8px 6px; padding: 5px 8px; }
  :global(html.glass.panels-square) .phone .pin-bar { border-radius: calc(8px * var(--rk, 1)); }
  /* The tools and growing field share one surface across mobile chat types. */
  .active-chat.phone .composer {
    background: var(--bg-surface); border: 1px solid var(--border); box-shadow: none;
    border-radius: calc(14px * var(--rk, 1)); margin: 0 8px 8px; padding: 3px 6px;
    gap: 2px; align-items: flex-end;
  }
  .active-chat.phone .composer::before { display: none; }
  /* The later phone layout keeps its exact geometry, but must not silently
     replace the configured glass fill with an always-opaque surface. */
  :global(html.glass) .active-chat.phone .chat-header,
  :global(html.glass) .active-chat.phone .chat-header.clickable:hover,
  :global(html.glass) .active-chat.phone .composer {
    background: color-mix(in srgb, var(--bg-surface-solid, var(--bg-surface)) var(--glass-a,55%), transparent);
    border-color: color-mix(in srgb,var(--fg) 16%,transparent);
    backdrop-filter: blur(var(--glass-blur,12px)); -webkit-backdrop-filter: blur(var(--glass-blur,12px));
  }

  .active-chat.phone .composer :is(.attach-wrap, .input-wrap, .as-btn, .cb-bell, .send-btn) { order: initial; }
  .active-chat.phone .composer :is(.attach-btn, .cb-bell, .send-btn, .as-btn) {
    box-sizing: border-box; width: 40px; height: 40px; margin: 0;
    flex-shrink: 0; align-self: flex-end; border: 0; border-radius: 10px; background: transparent; box-shadow: none;
  }
  .active-chat.phone .composer :is(.attach-btn, .cb-bell, .send-btn.media-btn) { color: var(--fg-muted); }
  .active-chat.phone .composer .attach-btn.open { color: var(--accent); background: var(--accent-soft); }
  .active-chat.phone .composer .send-btn:not(.media-btn) { background: var(--accent); color: var(--accent-fg, #10141a); }
  .active-chat.phone .composer .send-btn.ready:hover { background: var(--accent); transform: none; }
  .active-chat.phone .composer .send-btn.media-btn.recording { background: var(--danger); color: white; }
  .active-chat.phone .composer :is(.input-wrap, .input-wrap:focus-within) {
    min-height: 40px; min-width: 0; align-items: flex-end; background: transparent; border: 0; box-shadow: none !important;
    padding: 0;
  }
  .active-chat.phone .composer .input-wrap :global(.rich) { min-height: 40px; padding-block: 10px; }
  .active-chat.phone .composer .emoji-in { width: 40px; height: 40px; margin: 0; color: var(--fg-muted); }
  .active-chat.phone .composer .attach-btn :global(svg),
  .active-chat.phone .composer .emoji-in :global(svg),
  .active-chat.phone .composer .send-btn :global(svg) { width: 20px; height: 20px; }
  .active-chat.phone .composer .compose-expand { position: static; flex-shrink: 0; align-self: flex-end; margin-block-end: 4px; }
  .active-chat.phone .composer .input-wrap:has(> .compose-expand) :global(.rich) { padding-right: 4px; }
  .active-chat.phone .composer .as-btn { width: 32px; height: 32px; margin-bottom: 4px; }
  :global(html.panels-square) .active-chat.phone .composer { border-radius: calc(8px * var(--rk, 1)); }
  @media (max-width: 360px) {
    .active-chat.phone .composer :is(.cb-bell, .attach-btn, .send-btn) { width: 36px; }
  }
  :global(html.classic-chat) .active-chat { background: var(--bg-shell); }
  :global(html.classic-chat:not(.glass)) .chat-header { background: var(--bg-surface); }
  :global(html.classic-chat) .msg .bubble { box-shadow: none; border-color: transparent; }
  :global(html.classic-chat) .msg.out .bubble {
    background: var(--bubble-out, color-mix(in srgb, var(--accent) 22%, var(--bg-bubble-in)));
  }
  /* The "to the bottom" button sits above everything that floats below. */
  .active-chat.phone .jump-btn { bottom: calc(var(--below-h, 0px) + 10px) !important; }

  /* Poll bubble */
  .bubble.poll-bubble { display: flex; flex-direction: column; gap: 4px; min-width: 240px; max-width: 360px; }
  .poll-q { font-size: 14.5px; font-weight: 700; color: var(--fg); }
  .poll-sub { font-size: 11px; color: var(--fg-dim); margin-bottom: 6px; }
  .poll-opts { display: flex; flex-direction: column; gap: 7px; }
  .poll-opt {
    background: transparent; border: none; cursor: pointer; text-align: left;
    padding: 2px 0; display: flex; flex-direction: column; gap: 4px; color: inherit;
  }
  .poll-opt-top { display: flex; align-items: center; gap: 8px; font-size: 13px; }
  .poll-mark {
    width: 16px; height: 16px; border-radius: 50%; flex-shrink: 0;
    border: 2px solid var(--border-strong);
  }
  .poll-mark.on { background: var(--accent); border-color: var(--accent); box-shadow: inset 0 0 0 3px var(--bg-bubble-in); }
  .poll-mark.sq { border-radius: calc(5px * var(--rk, 1)); }
  .poll-opt:disabled { cursor: default; }
  .poll-opt.results .poll-pct { min-width: 34px; font-weight: 800; color: var(--fg); }
  .poll-opt.lead .poll-fill { box-shadow: 0 0 10px var(--accent-glow); }
  .poll-opt.right .poll-fill { background: linear-gradient(90deg, #3ddc84, #2bbf6f); }
  .poll-opt.wrong .poll-fill { background: linear-gradient(90deg, #ff6b6b, #ff4d6d); }
  .poll-ic { font-weight: 900; font-size: 12px; color: var(--accent); }
  .poll-ic.ok { color: #3ddc84; }
  .poll-ic.bad { color: #ff6b6b; }
  .poll-who { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 5px; }
  .pw { font-size: 10.5px; padding: 1px 6px; border-radius: 100px; background: var(--bg-input); color: var(--fg-muted); border: 1px solid var(--border); }
  .pw.more { color: var(--fg-dim); }
  .poll-expl { display: flex; gap: 7px; font-size: 12.5px; color: var(--fg-muted); background: var(--bg-input); border-radius: calc(9px * var(--rk, 1)); padding: 8px 10px; margin-top: 8px; line-height: 1.45; }
  .poll-submit {
    margin-top: 8px; border: none; border-radius: calc(9px * var(--rk, 1)); padding: 8px; font: inherit; font-weight: 800; font-size: 13px; cursor: pointer;
    background: linear-gradient(135deg, var(--accent), var(--accent-2)); color: #06070C;
  }
  .poll-submit:disabled { opacity: 0.45; cursor: default; }
  .poll-acts { display: flex; gap: 10px; margin-left: auto; margin-right: 10px; }
  .poll-bubble .poll-foot { flex-wrap: wrap; gap: 6px 12px; }
  .poll-acts button { background: none; border: none; padding: 0; font: inherit; font-size: 11.5px; font-weight: 700; color: var(--accent); cursor: pointer; }
  .poll-acts button:hover { text-decoration: underline; }
  .poll-label { flex: 1; min-width: 0; }
  .poll-opt.mine .poll-label { color: var(--accent); font-weight: 600; }
  .poll-pct { font-variant-numeric: tabular-nums; color: var(--fg-muted); font-size: 12px; }
  .poll-bar { height: 5px; border-radius: 3px; background: var(--border-strong); overflow: hidden; }
  .poll-fill { height: 100%; background: linear-gradient(90deg, var(--accent), var(--accent-2)); border-radius: 3px; transition: width 0.25s ease; }
  .poll-foot { display: flex; justify-content: space-between; align-items: center; margin-top: 8px; font-size: 11.5px; color: var(--fg-dim); }

  /* While drag-selecting, suppress text selection so the drag reads as
     a message range-select, not a text highlight. */
  .messages.dragging :global(.bubble),
  .messages.dragging :global(.msg-col),
  .messages.selecting :global(.bubble),
  .messages.selecting :global(.msg-col) {
    user-select: none;
    -webkit-user-select: none;
  }
  @keyframes jump-in {
    from { opacity: 0; transform: translateY(6px); }
    to   { opacity: 1; transform: translateY(0); }
  }

  /* Banner shown above the composer when the active chat is a stub
     (e.g. the Welcome placeholder) and messages can't be sent. */
  .not-live-banner {
    margin: 0 20px 10px;
    padding: 12px 16px;
    border-radius: calc(12px * var(--rk, 1));
    background: linear-gradient(135deg, color-mix(in srgb, var(--accent) 10%, transparent), color-mix(in srgb, var(--accent-2) 8%, transparent));
    border: 1px solid color-mix(in srgb, var(--accent) 30%, transparent);
    color: var(--fg);
  }
  .nlb-title {
    font-size: 13.5px;
    font-weight: 700;
    color: var(--accent);
    margin-bottom: 4px;
  }
  .nlb-sub {
    font-size: 12.5px;
    color: var(--fg-muted);
    line-height: 1.5;
  }
  .nlb-sub :global(b) { color: var(--fg); }

  /* Composer */
  .composer {
    display: flex;
    align-items: flex-end;
    gap: 8px;
    padding: 8px 16px 10px;
    border-top: 1px solid var(--border);
    background: color-mix(in srgb, var(--bg-shell) 70%, transparent);
    position: relative;
    flex-shrink: 0;
  }
  /* Computers: the account card (UserPanel, 54px + 8px margin) sits to the
     left of this bar — the field on the card's middle line (it sat 7px
     lower, bottoms matched instead). */
  @media (min-width: 721px) {
    :global(html:not(.glass)) .composer { box-sizing: border-box; min-height: 62px; padding: 7px 16px 16px; }
  }
  /* The blur lives on a pseudo-layer: a backdrop-filter on the bar itself would make it a
     "backdrop root", and popups inside it (attach menu, room list) couldn't blur the chat. */
  /* A channel's bar (Telegram): one pill — my avatar, 📎, the text, stickers,
     the round mic / send button; no separate boxes. */
  .composer.chan-bar { align-items: center; gap: 2px; margin: 6px 10px 8px; padding: 4px; border: 1px solid var(--border);
    border-radius: 999px; background: var(--bg-input); }
  .composer.chan-bar::before { border-radius: 999px; }
  .as-btn, .as-av {
    border-radius: var(--ava-r, 50%); flex-shrink: 0; display: grid; place-items: center; overflow: hidden;
    font-weight: 700; color: var(--fg); background: var(--gradient, var(--accent-soft));
  }
  .as-btn { align-self: center; width: 34px; height: 34px; padding: 0; border: 1px solid var(--border-strong); cursor: pointer; }
  .chan-bar .as-btn { order: 0; margin-inline: 2px; }
  .as-av img { width: 100%; height: 100%; object-fit: cover; }
  .as-dialog {
    width: min(360px, calc(100% - 32px)); max-height: min(520px, calc(100dvh - 32px));
    box-sizing: border-box; padding: 0; border: 1px solid var(--border-strong);
    border-radius: calc(18px * var(--rk, 1)); background: var(--bg-surface-2); color: var(--fg);
    box-shadow: 0 16px 42px #0005;
  }
  .as-dialog[open] { animation: identity-in .16s ease-out; }
  .as-dialog::backdrop { background: #0008; }
  @keyframes identity-in { from { opacity: 0; transform: translateY(6px); } }
  .as-form { display: flex; flex-direction: column; max-height: inherit; }
  .as-form header { padding: 18px 18px 10px; }
  .as-form h2 { margin: 0 0 6px; font-size: 17px; }
  .as-form p { margin: 0; color: var(--fg-muted); font-size: 13px; line-height: 1.4; }
  .as-options { min-height: 0; padding: 3px 8px; overflow-y: auto; overscroll-behavior: contain; }
  .as-option {
    display: flex; align-items: center; gap: 11px; min-height: 57px; padding: 6px 10px;
    box-sizing: border-box; border-radius: calc(10px * var(--rk, 1)); cursor: pointer;
  }
  .as-option:hover { background: var(--bg-hover); }
  .as-option:has(input:checked) { background: var(--accent-soft); }
  .as-option:has(input:focus-visible) { outline: 2px solid var(--accent); outline-offset: -2px; }
  .as-av { height: 38px; width: 38px; }
  .as-option input { margin-inline-start: auto; flex: 0 0 auto; accent-color: var(--accent); }
  .as-tx { min-width: 0; flex: 1; display: grid; gap: 2px; }
  .as-tx b, .as-tx small { overflow: hidden; text-overflow: ellipsis; }
  .as-tx b { font-size: 14px; white-space: nowrap; }
  .as-tx small { font-size: 12px; color: var(--fg-muted); }
  .as-form footer { display: flex; justify-content: flex-end; gap: 8px; padding: 10px; border-top: 1px solid var(--border); }
  .as-form footer button { min-height: 36px; padding: 0 14px; border: 0; border-radius: 999px; background: transparent; color: var(--fg); font: inherit; cursor: pointer; }
  .as-form footer button[type="submit"] { background: var(--accent-soft); color: var(--accent); font-weight: 650; }
  @media (prefers-reduced-motion: reduce) { .as-dialog[open] { animation: none; } }
  .as-author { color: var(--accent); }
  .as-own { align-self: flex-end; font-size: 12.5px; font-weight: 600; color: var(--accent); margin: 0 4px 2px; }
  .chan-bar .input-wrap { order: 1; background: transparent; border: none; box-shadow: none !important; padding-left: 8px; align-items: center; }
  .chan-bar .attach-wrap { order: 1; }
  .cb-bell { width: 38px; height: 38px; flex-shrink: 0; align-self: center; border: none; background: transparent; color: var(--fg-muted); border-radius: 50%; display: grid; place-items: center; cursor: pointer; }
  .cb-bell.off { color: var(--fg-dim); }
  .cb-bell :global(svg) { width: 21px; height: 21px; }
  .chan-bar .cb-bell { order: 1; width: 38px; height: 38px; border: none; background: transparent; color: var(--fg-muted); border-radius: 50%; display: grid; place-items: center; cursor: pointer; flex-shrink: 0; }
  .chan-bar .cb-bell.off { color: var(--fg-dim); }
  .chan-bar .cb-bell :global(svg) { width: 21px; height: 21px; }
  .chan-bar .attach-btn { background: transparent; border: none; border-radius: 50%; }
  .chan-bar .send-btn { order: 3; border-radius: 50%; }
  .composer::before, .chat-header::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    pointer-events: none;
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
  }
  /* 📎 and 🎤/➤ — the same square as the message field is tall (39px), so
     the bar's three parts line up like Telegram's. */
  .attach-btn {
    width: 39px; height: 39px;
    display: grid; place-items: center;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: calc(10px * var(--rk, 1));
    color: var(--fg-muted);
    cursor: pointer;
    transition: all 0.12s ease;
    flex-shrink: 0;
  }
  .attach-btn:hover { color: var(--accent); border-color: var(--accent-soft); }
  .attach-btn :global(svg) { width: 18px; height: 18px; }
  /* When there's no live chat, dim the attach + sticker buttons so
     the user understands they can't be used yet. Clicking still fires
     a toast telling them exactly which button to click to fix it. */
  .attach-btn.disabled {
    opacity: 0.4;
    cursor: help;
  }
  .attach-btn.disabled:hover {
    color: var(--fg-dim);
    border-color: var(--border);
  }
  .input-wrap {
    position: relative;
    flex: 1;
    display: flex;
    align-items: flex-end;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: calc(12px * var(--rk, 1));
    padding: 2px 4px 2px 12px;
    transition: border-color 0.15s ease, box-shadow 0.15s ease;
    min-width: 0;
  }
  .input-wrap:focus-within {
    border-color: var(--accent-soft);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .composer-input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    color: var(--fg);
    font-family: inherit;
    font-size: 14.5px;
    resize: none;
    /* border-box: autoresize sets height = scrollHeight, which already
       includes padding. With content-box the padding was added twice and
       the field jumped ~12px taller on the first keystroke. */
    box-sizing: border-box;
    padding: 6px 4px;
    max-height: 160px;
    min-height: 32px;
    line-height: 1.35;
    min-width: 0;
  }
  .composer-input::placeholder { color: var(--fg-dim); }

  /* Telegram-like: a round button; with text in the field, a paper plane
     in the accent colour that pops in. */
  .send-btn {
    width: 39px; height: 39px;
    display: grid; place-items: center;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: calc(10px * var(--rk, 1));
    color: var(--fg-muted);
    cursor: pointer;
    transition: color 0.15s ease, background 0.15s ease, transform 0.15s ease;
    flex-shrink: 0;
  }
  .send-btn:hover { background: var(--bg-hover); }
  .send-btn.ready { color: var(--accent); animation: send-pop .22s cubic-bezier(.2,.9,.3,1.4); }
  :global(html.phone) .send-btn.ready { animation: aq-reveal var(--motion-quick) var(--ease-out); }
  .send-btn.ready:hover { background: var(--accent-soft); transform: translateX(1px); }
  @keyframes send-pop { from { transform: scale(.5) rotate(-25deg); opacity: 0; } }
  .send-btn :global(svg) { width: 22px; height: 22px; }
  .send-btn.media-btn :global(svg) { width: 20px; height: 20px; }
  .emoji-in {
    width: 32px; height: 32px; margin: 0 0 1px 2px; flex-shrink: 0;
    display: grid; place-items: center; border: none; background: transparent; border-radius: 50%;
    color: var(--fg-dim); cursor: pointer; transition: color .15s, background .15s;
  }
  .emoji-in:hover { color: var(--accent); background: var(--accent-soft); }
  .emoji-in.disabled { opacity: .4; cursor: help; }
  .emoji-in :global(svg) { width: 21px; height: 21px; }
  .stream-play { display: grid; place-items: center; width: 100%; border: none; cursor: pointer; }
  .sp-ic { width: 56px; height: 56px; border-radius: 50%; display: grid; place-items: center; color: #fff; background: rgba(0,0,0,.5); }
  .sp-ic svg { width: 26px; height: 26px; margin-left: 3px; }
  .once-bubble { display: flex; flex-direction: column; gap: 4px; padding: 8px 10px 6px; min-width: 190px; }
  .once-btn { display: flex; align-items: center; gap: 10px; border: none; background: transparent; color: inherit; padding: 0; text-align: left; font: inherit; cursor: pointer; }
  .once-btn:disabled { cursor: default; }
  .once-ic { width: 42px; height: 42px; flex-shrink: 0; border-radius: 50%; display: grid; place-items: center; color: var(--accent);
    border: 2px dashed currentColor; background: var(--accent-soft); }
  .once-ic b { font-size: 17px; font-weight: 800; }
  .once-ic svg { width: 20px; height: 20px; }
  .once-btn.seen .once-ic { color: var(--fg-dim); border-style: solid; background: transparent; }
  .once-tx { display: flex; flex-direction: column; gap: 1px; }
  .once-tx b { font-size: 14px; }
  .once-tx small { font-size: 12px; color: var(--fg-muted); }
  .once-cap { font-size: 14px; white-space: pre-wrap; overflow-wrap: anywhere; }
  .once-meta { align-self: flex-end; display: inline-flex; align-items: center; gap: 3px; font-size: 11px; color: var(--fg-dim); }
  .system-details { position: fixed; inset: 0; z-index: 125; display: flex; flex-direction: column; background: var(--bg-shell); color: var(--fg);
    padding: var(--sat, 0px) 0 var(--sab, 0px); box-sizing: border-box; }
  .system-details header { display: flex; align-items: center; gap: 10px; padding: 4px 12px; border-bottom: 1px solid var(--border); }
  .system-details header button { width: 44px; height: 44px; display: grid; place-items: center; background: transparent; border: 0; color: inherit; }
  .system-details header :global(svg) { width: 22px; height: 22px; }
  .system-details-body { width: min(560px, 100%); align-self: center; overflow: auto; overscroll-behavior: contain; padding: 16px; box-sizing: border-box; }
  .system-hero { display: grid; justify-items: center; margin-bottom: 16px; }
  .system-hero .avatar { width: 84px; height: 84px; font-size: 32px; }
  .system-hero h2 { margin: 10px 0 0; }
  .once-view { position: fixed; inset: 0; z-index: 10096; background: #000; display: grid; place-items: center; user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; }
  .once-view img, .once-view video { max-width: 100vw; max-height: 100dvh; object-fit: contain; pointer-events: none; }
  .once-view video { pointer-events: auto; }
  .once-hint { position: absolute; left: 50%; bottom: calc(22px + var(--sab, env(safe-area-inset-bottom, 0px))); transform: translateX(-50%); padding: 7px 14px; border-radius: calc(16px * var(--rk, 1));
    background: rgba(0,0,0,.6); color: #fff; font-size: 13px; white-space: nowrap; }

  .composer-note {
    padding: 0 20px 12px;
    font-size: 11px;
    color: var(--fg-dim);
    display: flex;
    align-items: center;
    gap: 6px;
    background: color-mix(in srgb, var(--bg-shell) 70%, transparent);
    margin-top: -8px;
    backdrop-filter: blur(12px);
  }
  .composer-note :global(svg) { width: 11px; height: 11px; color: var(--accent); }
  .kbds { margin-left: auto; }
  .channel-mute.danger-txt { color: var(--danger, #FF4D6D); }
  /* A channel post and its comment bar are one block, as wide as the wider of the two. */
  /* Telegram X: one card — the content, its reactions, a hairline, the
     comments line. Nothing between them, one background, one border. */
  .msg-col.post { display: grid; justify-items: stretch; width: fit-content; max-width: 100%; gap: 0; }
  .msg.out .msg-col.post { justify-self: end; }
  .msg-col.post > :is(.bubble, .media-bubble) { border-bottom-left-radius: 0; border-bottom-right-radius: 0; border-bottom-width: 0; box-shadow: none; }
  .post-reacts { width: 0; min-width: 100%; box-sizing: border-box; margin: 0; padding: 2px 10px 8px;
    background: var(--bubble-in, var(--bg-bubble-in)); border: 1px solid var(--border); border-top: none; border-bottom: none; }
  .msg-col.post > .media-bubble + .post-reacts { padding-top: 8px; }
  .msg-col.post > .post-foot.out { justify-self: end; }
  /* Never wider than the post above it (text, photo, video, circle…): it
     adds nothing to the column's width (width 0) and stretches to it. */
  .cmt-bar { display: flex; align-items: center; gap: 8px; width: 0; min-width: 100%; box-sizing: border-box; margin-top: 0; padding: 9px 12px; overflow: hidden;
    border: 1px solid var(--border); border-top-color: color-mix(in srgb, var(--fg) 9%, transparent); border-radius: 0 0 var(--bubble-r, 14px) var(--bubble-r, 14px);
    background: var(--bubble-in, var(--bg-bubble-in)); box-shadow: var(--shadow-lift); color: var(--accent); font: inherit; font-size: 14px; font-weight: 600; cursor: pointer; text-align: left; transition: background-color .12s; }
  .cmt-bar.out { align-self: flex-end; background: var(--bg-bubble-out, var(--bg-bubble-in)); }
  .cmt-bar:hover { background: color-mix(in srgb, var(--accent) 8%, var(--bubble-in, var(--bg-bubble-in))); }
  .cmt-bar .cmt-label { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 13px; }
  .cmt-ic { width: 20px; height: 20px; flex-shrink: 0; }
  .cmt-avas { display: flex; flex-shrink: 0; }
  .cmt-av { width: 22px; height: 22px; border-radius: 50%; margin-left: -6px; border: 2px solid var(--bg-bubble-in); display: grid; place-items: center; font-size: 10px; font-weight: 800; color: #06070C;
    background: linear-gradient(135deg, var(--accent), var(--accent-2)); background-size: cover; background-position: center; }
  .cmt-av:first-child { margin-left: 0; }
  .bubble.unsupported { display: flex; align-items: flex-start; gap: 10px; font-style: normal; }
  .uns-ic { width: 30px; height: 30px; flex-shrink: 0; border-radius: 50%; display: grid; place-items: center; font-size: 15px; color: #06070C; background: linear-gradient(135deg, var(--accent), var(--accent-2)); }
  .uns-body { display: flex; flex-direction: column; gap: 4px; align-items: flex-start; }
  .uns-body b { font-weight: 600; font-size: 14px; }
  .uns-up { border: none; padding: 0; background: none; color: var(--accent); font: inherit; font-size: 13.5px; font-weight: 700; cursor: pointer; }
  .uns-up:hover { text-decoration: underline; }
  .ap-emoji { font-size: 20px; line-height: 1; width: 22px; text-align: center; }
  .circle-tr { margin-top: 6px; max-width: 260px; }
  .rec-review { display: grid; place-items: center; width: 34px; height: 34px; border: none; border-radius: 50%; background: var(--bg-hover); color: var(--fg); cursor: pointer; }
  .rec-review svg { width: 14px; height: 14px; }
  .voice-draft { gap: 8px; }
  .voice-draft.has-text { align-items: flex-end; }
  @media (max-width: 720px) {
    .active-chat .rec-bar { margin: 0 6px 6px; padding: 6px; gap: 4px; }
    .active-chat .rec-label { min-width: 0; font-size: 12px; }
    .active-chat .rec-dot { display: none; }
    .active-chat .rec-send { width: 38px; height: 38px; border-radius: 12px; background: var(--accent); box-shadow: none; }
    .active-chat .rec-send :global(svg) { width: 20px; height: 20px; }
    .active-chat .voice-draft:not(.has-text) { display:grid; grid-template-columns:auto minmax(0,1fr) auto; }
    .voice-draft .vd-player { grid-column:1/-1; grid-row:1; }
    .active-chat .bubble.audio-bubble { min-width: min(260px, 72vw); max-width: min(380px, 79vw); box-sizing: border-box; }
  }
  .vd-player { flex: 1; min-width: 0; }
  .vd-tt { height: 32px; padding: 0 12px; border: none; border-radius: calc(16px * var(--rk, 1)); background: var(--accent-soft); color: var(--accent); font-weight: 600; cursor: pointer; display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; }
  .vd-tt:disabled { cursor: progress; }
  .vd-pct { font-size: 12px; font-variant-numeric: tabular-nums; }
  .vd-spin { width: 12px; height: 12px; border-radius: 50%; border: 2px solid currentColor; border-right-color: transparent; animation: vd-sp 0.8s linear infinite; }
  @keyframes vd-sp { to { transform: rotate(1turn); } }
  .vd-text { flex: 1; min-width: 0; resize: vertical; max-height: 40vh; padding: 8px 10px; border: 1px solid var(--border); border-radius: calc(12px * var(--rk, 1)); background: var(--bg-input); color: var(--fg); font: inherit; }
  .vd-acts { display: flex; flex-direction: column; gap: 6px; align-items: center; }
  .vd-back { height: 28px; padding: 0 10px; border: none; border-radius: calc(14px * var(--rk, 1)); background: var(--bg-hover); color: var(--fg); cursor: pointer; font-size: 12px; }
</style>

