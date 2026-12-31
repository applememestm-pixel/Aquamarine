<script module lang="ts">
  import { writable } from "svelte/store";
  const archiveRequest = writable(0);
  export function openArchivedChats() { archiveRequest.update((n) => n + 1); }
</script>

<script lang="ts">
  import { ownAvatar } from "../people";
  import { aliasesOf } from "../servers";
  import Snow from "./Snow.svelte";
  import { emojiStatusOf } from "../people";
  import MiniPlayer from "./MiniPlayer.svelte";
  import ProfileMedia from "./ProfileMedia.svelte";
  import MobileStoryStack from "./MobileStoryStack.svelte";
  import EmojiStatus from "./EmojiStatus.svelte";
  import { onBack } from "../back";
  import { untrack } from "svelte";
  import { IS_MOBILE } from "../platform";
  import AnimatedMedia from "./AnimatedMedia.svelte";
  import { hasMarkup, plainText } from "../markup";
  /** Chat-list line without formatting markers (spoilers stay hidden). */
  function previewText(p: string): string {
    if (p && unsupportedKind(p)) return tr("Unsupported message — update the app");
    // "📞 Missed call" etc. come from the backend in English.
    const call = p?.match(/^📞 ((?:Outgoing|Incoming|Missed|Declined|Cancelled) call|Call)$/);
    if (call) return "📞 " + tr(call[1]);
    // [ce:pack/😏_001.webp] → 😏 (the backend does it too; old previews don't)
    const q = p ? p.replace(/\[ce:[^\]\s]*?\/([^\]\s/_]+)_[^\]\s]*\]/g, "$1").replace(/\[ce:[^\]]*$/, "…") : p;
    return q && hasMarkup(q) ? plainText(q).replace(/\s*\n\s*/g, " ") : q;
  }
  import { chatStatus, presenceNow } from "../presence";
  import { unsupportedKind } from "../compat";
  import { t, tr, lang } from "../i18n";
  import { fade, fly, scale as scaleIn } from "svelte/transition";
  import { calm, compositedMotionMs, motionMs } from "../motion";
  import { cubicOut } from "svelte/easing";
  import { avatars, peerCards, clans } from "../people";
  import ClanTag from "./ClanTag.svelte";
  import OfficialMark from "./OfficialMark.svelte";
  import StarMark from "./StarMark.svelte";
  import { keepOnScreen, scrollX } from "../actions";
  import { requestIds } from "../privacy";
  import { looksLikeProfileLink } from "../profileLink";
  import { looksLikeMessageLink, parseMessageLink, openMessageLink } from "../messageLink";
  import { archived, archiveHidden, mutedChats, setArchived, setMuted, pinnedChats, togglePin, movePin, MAX_PINS, markedUnread, setMarkedUnread } from "../chatPrefs";
  import { folders as allFolders, folderHas, updateFolder, folderTags, FOLDER_COLORS, type Folder, type ChatFacts } from "../folders";
  import { parseJoinLink, parseNameLink } from "../groupRules";
  import { groupMap, requestJoinGroup } from "../groups";
  import { roomsOf } from "../groupRules";
  import { rolesOn, hasPerm } from "../roles";
  import { activeGroupCalls } from "../groupCall";
  import { openRoomRequest } from "../roomNav";
  import { openPopout } from "../popouts";
  import type { Room } from "../types";
  import { peerPresence, activityVerb } from "../presence";
  import { icons } from "../icons";
  import { info, search, visibleChats, activeId, selectChat, startChat, chats, connect, backToList } from "../stores";
  import { askConfirm } from "./Confirm.svelte";
  import SupportChat from "./SupportChat.svelte";
  import SystemManagerEntry from "./SystemManagerEntry.svelte";
  import { managerAccount, managerPreferences, placement, systemManager, type SystemManager } from "../systemManagers";
  import { locked as managerLocked } from "../lock";
  const managerScope = $derived(managerAccount($info, $managerLocked));
  const managers: SystemManager[] = ["stickers","bots"];
  const systemSearch = $derived($search.trim().toLowerCase());
  function matchesManager(kind: SystemManager) {
    const title = tr(kind === "bots" ? "Bot Manager" : "Aquamarine Stickers");
    return [title, kind === "bots" ? "боты bots" : "стикеры stickers emoji"].some(x=>x.toLowerCase().includes(systemSearch));
  }

  import { showToast } from "./Toast.svelte";
  import { openNewChatDialog } from "../newChat";
  import { openNewChat } from "./NewChatSheet.svelte";
  import { openNewGroup } from "./NewGroupWizard.svelte";

  let plusMenuOpen = $state(false);
  $effect(() => { if (plusMenuOpen) return onBack(() => (plusMenuOpen = false)); });
  /** Phones: the pencil at the bottom (Telegram) unfolds into what to make. */
  let fabOpen = $state(false);
  function toggleFab() { fabOpen = !fabOpen; }
  /** "My story" tapped with none up: camera or gallery. */
  let storyAdd = $state(false);
  /** A tap on the story ring itself: it's a shadow outside the avatar, which
   *  takes no taps, so the row gets them — the avatar's box plus the ring. */
  function onRing(e: MouseEvent): boolean {
    const a = (e.currentTarget as Element).querySelector(".avatar");
    if (!a) return false;
    if (e.target instanceof Node && a.contains(e.target)) return true;
    const r = a.getBoundingClientRect(), pad = 10;
    return e.clientX >= r.left - pad && e.clientX <= r.right + pad && e.clientY >= r.top - pad && e.clientY <= r.bottom + pad;
  }
  function tapMine() { if ($myLiveStories.length) openStories(storyUsers(), ""); else void addStory(IS_MOBILE ? "camera" : "gallery"); }
  /** A story circle held (phone) or right-clicked: its menu (Telegram). */
  let stHold: ReturnType<typeof setTimeout> | null = null;
  let stHeld = false;
  function stDown(e: PointerEvent, user: string) {
    stHeld = false;
    if (e.pointerType !== "touch") return;
    const x = e.clientX, y = e.clientY;
    stHold = setTimeout(() => { stHold = null; stHeld = true; try { navigator.vibrate?.(10); } catch { /* none */ } storyMenu = { x, y, user }; }, 450);
  }
  function stUp() { if (stHold) { clearTimeout(stHold); stHold = null; } }
  $effect(() => { if (fabOpen) return onBack(() => (fabOpen = false)); });
  function fabPick(k: "chat" | "group" | "supergroup" | "channel" | "community") {
    fabOpen = false;
    if (k === "chat") openNewChatDialog(); else openNewGroup(k);
  }
  // Both the label and the icon activate the row on release.
  const FAB_ITEMS = [["community", "New community"], ["channel", "New channel"], ["supergroup", "New server"], ["group", "New group"], ["chat", "New chat"]] as const;
  const FAB_CELL = 46;
  let fabSel = $state<number | null>(null);
  let fabDrag: { id: number } | null = null;
  $effect(() => { if (!fabOpen) fabSel = null; });
  function fabIndexAt(el: HTMLElement, y: number) {
    const r = el.getBoundingClientRect();
    return Math.max(0, Math.min(FAB_ITEMS.length - 1, Math.floor((y - r.top - 5) / FAB_CELL)));
  }
  function fabDown(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    try { el.setPointerCapture(e.pointerId); } catch { /* fine */ }
    fabDrag = { id: e.pointerId };
    fabSel = fabIndexAt(el, e.clientY);
  }
  function fabMove(e: PointerEvent) {
    if (!fabDrag || fabDrag.id !== e.pointerId) return;
    const i = fabIndexAt(e.currentTarget as HTMLElement, e.clientY);
    if (i !== fabSel) { fabSel = i; try { navigator.vibrate?.(8); } catch { /* no vibration */ } }
  }
  function fabUp(e: PointerEvent) {
    const d = fabDrag;
    fabDrag = null;
    if (!d || d.id !== e.pointerId || fabSel == null) return;
    const el = e.currentTarget as HTMLElement;
    const r = el.getBoundingClientRect();
    const label = document.elementFromPoint(e.clientX, e.clientY)?.closest(".fab-item");
    if ((!label || !el.contains(label)) && (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom)) {
      fabSel = null;
      return;
    }
    fabPick(FAB_ITEMS[fabIndexAt(el, e.clientY)][0]);
  }
  import { contacts, displayName } from "../contacts";
  import { chatLines } from "../listLook";
  import { botMenus } from "../botMenus";
  import { settings as themeSettings, toggleDayNight, shownMode } from "../theme";
  import { storyOwners, hiddenOwners, myLiveStories, storyRing, addStory, setStoriesOff, storyUsers } from "../storyFeed";
  import { openStories, storiesOff, toggleHidden, hiddenStories, storyArchiveOpen } from "../stories";
  import { ghostModeActive } from "../presence";
  import { openSettings } from "../panels/settings";
  import { openMiniApp } from "./MiniApp.svelte";
  import { api, type PublicGroup } from "../tauri";
  import { blocked, setBlocked } from "../ghost";
  import { lockConf, lockNow } from "../lock";
  import { chatLocks, unlocked, lockNowChat } from "../chatLocks";
  import { askSetLock, askRemoveLock } from "../chatLockUi";
  import { askInput, closeInput } from "./InputPrompt.svelte";
  import type { DirProfile, ChatMessage } from "../types";
  import { assetUrl } from "../tauri";
  import { folders, activeFolder } from "../folders";
  import { chatGroups, openGroupId, createGroup, addToGroup, removeFromGroup, type ChatGroup } from "../chatGroups";
  import type { ChatSummary } from "../types";
  import { openFolderManager } from "./FolderManager.svelte";
  import { openProfile } from "./ProfileModal.svelte";
  import { profile } from "../profile";
  import { ping } from "../ping";
  import { meshStatus, offlineLink } from "../mesh";
  import ServerPicker from "./ServerPicker.svelte";
  import { accounts, loadAccounts, switchAccount, accountsFull, MAX_ACCOUNTS } from "../accounts";

  // ---- Phones: your avatar in the title row. Tap — your profile; hold —
  // the accounts on this device (switch, or add one more). ----
  const meLetter = $derived(((($profile.display_name && $profile.display_name !== "You") ? $profile.display_name : $info?.username) || "?").charAt(0).toUpperCase());
  let accountsOpen = $state(false);
  let switching = $state(false);
  let meTimer: ReturnType<typeof setTimeout> | null = null;
  let meHeld = false;
  function meDown(e: PointerEvent) {
    meHeld = false;
    if (e.button !== 0) return;
    if (meTimer) clearTimeout(meTimer);
    meTimer = setTimeout(() => { meTimer = null; meHeld = true; openAccounts(); }, 420);
  }
  function meCancel() { if (meTimer) { clearTimeout(meTimer); meTimer = null; } }
  function meClick() { meCancel(); if (meHeld) { meHeld = false; return; } openProfile(); }
  function openAccounts() {
    try { navigator.vibrate?.(12); } catch { /* no vibration */ }
    accountsOpen = true;
    void loadAccounts();
  }
  async function pickAccount(slot: string) {
    if (switching) return;
    switching = true;
    try { await switchAccount(slot); } catch (e) { switching = false; showToast(String(e)); }
  }
  async function forgetAccount(slot: string) {
    // An older logged-out slot doesn't say whose keys it holds: removing it
    // removes them — say so before.
    if (!(await askConfirm({title: tr("Remove this account slot from the phone? If an account was signed in here, its keys go too, and an account without two-step verification can't be signed into again.")}))) return;
    try { await api.accountForget(slot); await loadAccounts(); }
    catch (e) { const m = /kept-keys:(\S+)/.exec(String(e)); showToast(m ? tr("@{u}'s keys are in this slot — sign in to it instead of removing it.", { u: m[1] }) : String(e)); }
  }
  // Back closes the sheets and the preview (lib/back.ts).
  $effect(() => { if (accountsOpen) return onBack(() => (accountsOpen = false)); });
  $effect(() => { if (serversOpen) return onBack(() => (serversOpen = false)); });
  $effect(() => { if (peek) return onBack(() => (peek = null)); });
  // ---- The servers sheet: which relay we're on, the others, reconnect ----
  let serversOpen = $state(false);
  let srvUrl = $state("");
  let srvBusy = $state(false);
  let srvErr = $state<string | null>(null);
  function openServers() {
    srvUrl = $info?.server_url ?? "";
    srvErr = null;
    serversOpen = true;
  }
  async function reconnectTo() {
    const user = $info?.username;
    if (!user || !srvUrl.trim()) return;
    srvBusy = true; srvErr = null;
    let err = await connect(srvUrl.trim(), user);
    // That address doesn't lead there from here (the home relay's white IP
    // from inside the home Wi-Fi: "No route to host"): the same relay's
    // other address before giving up.
    if (err) {
      for (const alt of aliasesOf(srvUrl.trim())) {
        if (!(await connect(alt, user))) { err = null; srvUrl = alt; break; }
      }
    }
    srvBusy = false;
    if (err) srvErr = /No route to host|os error 113|Network is unreachable|os error 101/i.test(err)
      ? tr("This phone can't reach {u} from the network it's on now. On the server's own Wi-Fi use its home address; or switch Wi-Fi ↔ mobile data.", { u: hostOf(srvUrl.trim()) })
      : err;
    else serversOpen = false;
  }
  const hostOf = (u: string | null) => { try { return u ? new URL(u).host : ""; } catch { return u ?? ""; } };

  // ---- Requests: 1:1 chats from people who may not write to me (privacy →
  // "Who can write to me", the whitelist) — behind a row of their own. ----
  let showRequests = $state(false);
  let requestChats = $derived($visibleChats.filter((c) => $requestIds.has(c.id)));
  $effect(() => { if (showRequests && requestChats.length === 0) showRequests = false; });
  $effect(() => { if (showRequests) return onBack(() => (showRequests = false)); });

  // ---- Archive (Telegram): archived chats live behind one row ----
  let showArchive = $state(false);
  $effect(() => {
    if ($archiveRequest === 0) return;
    archiveRequest.set(0);
    showRequests = false;
    showArchive = true;
  });
  $effect(() => { if (showArchive) return onBack(() => (showArchive = false)); });
  let archivedChats = $derived($visibleChats.filter((c) => $archived.has(c.id)));
  let archivedUnread = $derived(archivedChats.filter((c) => c.unread > 0 && !$mutedChats.has(c.id)).length);

  /** The archive row can be here at all (not searching, not inside it, "All"). */
  let archCan = $derived(!$search.trim() && !showRequests && !showArchive && archivedChats.length > 0 && $activeFolder === "all");
  /** Hidden archive (Telegram): pulled out by dragging the list down at its
   *  top — `archPull` follows the finger, `archPeek` keeps it out until the
   *  list is scrolled past it. */
  let archPeek = $state(false);
  let archPull = $state(0);
  const ARCH_H = 72;
  let archRowH = $derived(!archCan ? 0 : !$archiveHidden || archPeek ? ARCH_H : Math.min(ARCH_H, archPull));
  let archMenu = $state<{ x: number; y: number } | null>(null);

  // ---- Search, like Telegram: tabs, frequent contacts, recent ----
  type SearchTab = "all" | "people" | "groups" | "channels";
  let searchTab = $state<SearchTab>("all");
  let searchFocused = $state(false);
  let searchInput: HTMLInputElement | undefined = $state();
  /** The search is "open": typed in, or the field has the focus. */
  const searchMode = $derived(searchFocused || !!$search.trim());
  /** Empty field with the focus: frequent contacts + recent, not the list. */
  const searchHome = $derived(searchFocused && !$search.trim());
  function kindOfChat(c: ChatSummary): SearchTab {
    if (c.channel || $groupMap[c.id]?.kind === "channel") return "channels";
    if (c.id.startsWith("grp_")) return "groups";
    return "people";
  }
  function closeSearch() {
    search.set("");
    searchTab = "all";
    searchFocused = false;
    searchInput?.blur();
  }
  // Phone: Back closes the search (it used to need the name erased by hand).
  $effect(() => { if (IS_MOBILE && searchMode) return onBack(closeSearch); });
  let recentSearch = $state<string[]>((() => { try { return JSON.parse(localStorage.getItem("aqua.recentSearch") ?? "[]"); } catch { return []; } })());
  function rememberSearch(id: string) {
    recentSearch = [id, ...recentSearch.filter((x) => x !== id)].slice(0, 12);
    try { localStorage.setItem("aqua.recentSearch", JSON.stringify(recentSearch)); } catch { /* private mode */ }
  }
  function clearRecentSearch() {
    recentSearch = [];
    try { localStorage.removeItem("aqua.recentSearch"); } catch { /* private mode */ }
  }
  // A chat opened while searching goes to "Recent".
  $effect(() => { const id = $activeId; if (id && searchMode) untrack(() => rememberSearch(id)); });
  const recentChats = $derived(recentSearch.filter(id=>!$requestIds.has(id)).map((id) => $visibleChats.find((c) => c.id === id)).filter(Boolean) as ChatSummary[]);
  /** People you write to most lately (the list is newest first). */
  const frequent = $derived($visibleChats.filter((c) => kindOfChat(c) === "people" && !c.id.startsWith("__") && !$requestIds.has(c.id)).slice(0, 12));
  /** A tab picked with nothing typed: every chat of that kind (Telegram) —
   *  the tabs changed nothing here, recent and frequent stayed mixed. */
  const tabChats = $derived(searchTab === "all" ? [] : $visibleChats.filter((c) => kindOfChat(c) === searchTab && !c.id.startsWith("__") && !$requestIds.has(c.id)));
  function openFromSearch(id: string) {
    rememberSearch(id);
    void selectChat(id);
    closeSearch();
  }

  /** What the folder rules look at (folders.ts::folderHas). */
  function factsOf(c: ChatSummary): ChatFacts {
    return { id: c.id, kind: kindOfChat(c) === "channels" ? "channels" : kindOfChat(c) === "groups" ? "groups" : "people",
      contact: !!$contacts[c.id], muted: $mutedChats.has(c.id), unread: c.unread > 0 || $markedUnread.has(c.id), archived: $archived.has(c.id) };
  }
  /** In or out of a folder from a chat's menu: by hand, and left out when a rule still takes it in. */
  function toggleInFolder(f: Folder, c: ChatSummary | undefined, id: string) {
    const facts = c ? factsOf(c) : { id, kind: "people" as const, contact: false, muted: false, unread: false, archived: false };
    if (folderHas(f, facts)) {
      const chatIds = f.chatIds.filter((x) => x !== id);
      const still = folderHas({ ...f, chatIds }, facts);
      updateFolder(f.id, { chatIds, excludeIds: still ? [...(f.excludeIds ?? []), id] : f.excludeIds });
    } else {
      updateFolder(f.id, { chatIds: [...f.chatIds, id], excludeIds: (f.excludeIds ?? []).filter((x) => x !== id) });
    }
  }
  /** Folder tags under a row in "All" (Telegram). */
  function tagsOf(c: ChatSummary): Folder[] {
    if (!$folderTags || $activeFolder !== "all" || searchMode) return [];
    const facts = factsOf(c);
    return $folders.filter((f) => f.color != null && f.color >= 0 && folderHas(f, facts)).slice(0, 3);
  }
  // Chats filtered by archive + the active folder ("all" shows everything).
  // A search looks through archived chats too.
  let shownChats = $derived.by(() => {
    const af = $activeFolder;
    let list = $visibleChats;
    if (!$search.trim() && showRequests) return list.filter((c) => $requestIds.has(c.id));
    if (!$search.trim()) list = list.filter((c) => !$requestIds.has(c.id) && (showArchive ? $archived.has(c.id) : !$archived.has(c.id)));
    // A search looks through every chat, not only the open folder's.
    if (af !== "all" && !showArchive && !$search.trim()) {
      const f = $folders.find((x) => x.id === af);
      // A folder's rules see the archive too ("exclude archived" is a rule).
      if (f) list = $visibleChats.filter((c) => !$requestIds.has(c.id) && folderHas(f, factsOf(c)));
    }
    if ($search.trim() && searchTab !== "all") list = list.filter((c) => kindOfChat(c) === searchTab);
    // Pinned chats on top, in pin order (not while searching).
    if ($search.trim() || !$pinnedChats.length) return list;
    const rank = new Map($pinnedChats.map((id, i) => [id, i]));
    const pinned = list.filter((c) => rank.has(c.id)).sort((a, b) => rank.get(a.id)! - rank.get(b.id)!);
    return [...pinned, ...list.filter((c) => !rank.has(c.id))];
  });
  // ---- Chat groups: a folded group is one row, at its newest chat's place ----
  interface Entry { key: string; c: ChatSummary; g?: ChatGroup; members?: ChatSummary[] }
  let groupByChat = $derived.by(() => {
    const m = new Map<string, ChatGroup>();
    for (const g of $chatGroups) for (const id of g.chatIds) m.set(id, g);
    return m;
  });
  let entries = $derived.by((): Entry[] => {
    if ($search.trim() || showArchive || showRequests) return shownChats.map((c) => ({ key: c.id, c }));
    const out: Entry[] = [];
    const placed = new Set<string>();
    for (const c of shownChats) {
      const g = groupByChat.get(c.id);
      if (g?.collapsed) {
        if (placed.has(g.id)) continue;
        placed.add(g.id);
        const set = new Set(g.chatIds);
        out.push({ key: g.id, c, g, members: shownChats.filter((x) => set.has(x.id)) });
      } else {
        out.push({ key: c.id, c });
      }
    }
    return out;
  });
  const pinBoundary = $derived.by(() => {
    if ($search.trim() || showArchive || showRequests || !$pinnedChats.length) return -1;
    const pins = new Set($pinnedChats);
    const firstUnpinned = entries.findIndex(({ c }) => !pins.has(c.id));
    return firstUnpinned > 0 ? firstUnpinned : -1;
  });
  const groupUnread = (e: Entry) => (e.members ?? []).reduce((n, m) => n + (m.id === $activeId ? 0 : m.unread), 0);
  /** "CeZeOs news" inside group "CeZeOs" → "news": the group name is already on the row. */
  function memberLabel(group: string, chat: string): string {
    const rest = chat.toLowerCase().startsWith(group.toLowerCase()) ? chat.slice(group.length).replace(/^[\s·:|\-–—]+/, "") : "";
    return rest || chat;
  }
  const groupMuted = (e: Entry) => (e.members ?? []).every((m) => m.channel || $mutedChats.has(m.id));

  /** Chat menu → "Add to a group…": pick one, or name a new one. */
  let groupPick = $state<{ x: number; y: number; id: string } | null>(null);
  function newGroupFor(id: string) {
    groupPick = null;
    ctx = null;
    askInput({
      title: tr("New chat group"),
      description: tr("Chats of a group can be shown as one row of the list."),
      fields: [{ label: tr("Name") }],
      submitLabel: tr("Create"),
      onSubmit: async ([n]) => {
        if (!(n ?? "").trim()) return tr("Enter a name");
        const gid = createGroup(n ?? "", [id]);
        closeInput();
        openGroupId.set(gid);
        return null;
      },
    });
  }

  function pinChat(id: string) {
    const was = $pinnedChats.includes(id);
    if (!togglePin(id)) showToast(tr("You can pin up to {n} chats", { n: MAX_PINS }));
    else showToast(was ? tr("Unpinned") : tr("Pinned to the top"));
    ctx = null;
  }

  // ---- Reorder pinned chats by dragging ----
  let dragPin = $state<{ id: string; y0: number; active: boolean; over: number } | null>(null);
  let suppressClick = false;
  function pinDown(e: PointerEvent, id: string) {
    if (e.button !== 0 || !$pinnedChats.includes(id) || $search.trim()) return;
    dragPin = { id, y0: e.clientY, active: false, over: $pinnedChats.indexOf(id) };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function pinMove(e: PointerEvent) {
    if (!dragPin) return;
    if (!dragPin.active && Math.abs(e.clientY - dragPin.y0) < 6) return;
    dragPin.active = true;
    const rows = [...document.querySelectorAll<HTMLElement>(".chat-item.pinned")];
    let over = rows.length - 1;
    for (let i = 0; i < rows.length; i++) { const r = rows[i].getBoundingClientRect(); if (e.clientY < r.top + r.height / 2) { over = i; break; } }
    dragPin.over = over;
  }
  function pinUp() {
    if (dragPin?.active) { movePin(dragPin.id, dragPin.over); suppressClick = true; setTimeout(() => (suppressClick = false), 0); }
    dragPin = null;
  }

  // ---- A server (supergroup) is open: the list shrinks to avatars, like
  // Discord's server column, and grows back for any other chat. ----
  let compactPinned = $state(false); // the user opened it wide while in a server
  const inServer = $derived(!!$activeId && $groupMap[$activeId]?.kind === "supergroup");
  // Phones show one panel at a time: the avatar column makes no sense there.
  let phone = $state(typeof window !== "undefined" && window.matchMedia("(max-width: 720px)").matches);
  $effect(() => {
    const mq = window.matchMedia("(max-width: 720px)");
    const on = () => (phone = mq.matches);
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  });
  const compact = $derived(inServer && !compactPinned && !phone);
  $effect(() => { if (!inServer) compactPinned = false; });
  // exteraGram "Hide All chats": with folders, open on the first one.
  $effect(() => { if ($themeSettings.hideAllTab && $folders.length && $activeFolder === "all") activeFolder.set($folders[0].id); });
  // Opening the archive or switching folders means browsing the list:
  // show it wide, with avatars and names.
  $effect(() => { if (showArchive && inServer) compactPinned = true; });
  let lastFolder = $activeFolder;
  $effect(() => { const f = $activeFolder; if (f !== lastFolder) { lastFolder = f; if (inServer) compactPinned = true; } });
  $effect(() => { document.documentElement.classList.toggle("list-compact", compact); });
  // Stories (Telegram): folded into a stack of small avatars in the header;
  // pulling the list down at its top (or scrolling up past it, or tapping
  // the stack) unfolds the strip, scrolling the list down folds it again.
  const haveStories = $derived($storyOwners.length > 0 || $myLiveStories.length > 0 || $hiddenOwners.length > 0);
  // Nobody has stories (me included): no strip at all, like Telegram.
  const storiesHere = $derived(!$storiesOff && !compact && !searchMode && !showArchive && haveStories);
  let storiesOpen = $state(false);
  /** How far the list is being pulled down at its top (px, follows the finger). */
  let pull = $state(0);
  let pulling = $state(false);
  const ST_H = 96;
  /** The strip's height when not following a finger: it goes 0 → full on
   *  open and back on fold, so it grows instead of popping in whole. */
  let animH = $state(0);
  let stMounted = $state(false);
  let stripSettled = $state(false);
  const stH = $derived(pulling ? pull : animH);
  const stProgress = $derived(Math.min(1, stH / ST_H));
  const showStories = $derived(storiesHere && (stMounted || pull > 0));
  let foldT: ReturnType<typeof setTimeout> | null = null;
  $effect(() => {
    if (storiesOpen) {
      const duration = compositedMotionMs(300);
      stripSettled = duration === 0;
      if (foldT) { clearTimeout(foldT); foldT = null; }
      stMounted = true;
      requestAnimationFrame(() => requestAnimationFrame(() => { if (storiesOpen) animH = ST_H; }));
      if (duration) {
        const settle = setTimeout(() => { if (storiesOpen) stripSettled = true; }, duration + 65);
        return () => clearTimeout(settle);
      }
    } else {
      stripSettled = false;
      animH = 0;
      if (foldT) clearTimeout(foldT);
      foldT = setTimeout(() => { foldT = null; if (!storiesOpen) stMounted = false; }, 340);
    }
  });
  const showStack = $derived(storiesHere && stProgress < 0.98);
  $effect(() => { if (!storiesHere) { storiesOpen = false; pull = 0; } });
  let chatsEl = $state<HTMLDivElement | null>(null);
  let folderStrip = $state<HTMLDivElement>();
  let previousFolder: string | undefined;
  let folderAnimation: Animation | undefined;
  $effect(() => {
    const current = $activeFolder;
    const previous = previousFolder;
    previousFolder = current;
    const strip = folderStrip;
    if (current === previous && !strip) return;
    const changed = previous !== undefined && current !== previous;
    const order = ["all", ...$folders.map((folder) => folder.id)];
    const dx = order.indexOf(current) > order.indexOf(previous ?? current) ? 16 : -16;
    const duration = compositedMotionMs(155);
    folderAnimation?.cancel();
    if (changed && chatsEl && duration && matchMedia("(max-width: 720px)").matches) {
      folderAnimation = chatsEl.animate(
        [{ transform: `translateX(${dx}px)`, opacity: 0.84 }, { transform: "none", opacity: 1 }],
        { duration, easing: "cubic-bezier(.2,.7,.25,1)" },
      );
    }
    const tab = folderStrip?.querySelector<HTMLElement>(".folder-tab.active");
    if (tab && folderStrip) {
      const item = tab.getBoundingClientRect();
      const strip = folderStrip.getBoundingClientRect();
      const delta = item.left < strip.left ? item.left - strip.left - 8
        : item.right > strip.right ? item.right - strip.right + 8 : 0;
      if (delta) folderStrip.scrollBy({ left: delta, behavior: duration ? "smooth" : "instant" });
    }
    return () => folderAnimation?.cancel();
  });
  let storiesEl = $state<HTMLDivElement | null>(null);
  let wheelAcc = 0, wheelT: ReturnType<typeof setTimeout> | null = null;
  function watchStoriesWheel(node: HTMLElement) {
    node.addEventListener("wheel", storiesWheel, { passive: true });
    return { destroy() {
      node.removeEventListener("wheel", storiesWheel);
      if (wheelT) clearTimeout(wheelT);
      wheelT = null;
      wheelAcc = 0;
    } };
  }
  function storiesWheel(e: WheelEvent) {
    if (e.ctrlKey || e.metaKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
    if (archPeek && $archiveHidden && e.deltaY > 0) { archPeek = false; wheelAcc = 0; return; }
    const archHid = archCan && $archiveHidden && !archPeek;
    if ((!storiesHere && !archHid) || !chatsEl || chatsEl.scrollTop > 0) { wheelAcc = 0; return; }
    wheelAcc += e.deltaY;
    if (wheelT) clearTimeout(wheelT);
    wheelT = setTimeout(() => (wheelAcc = 0), 250);
    // Up at the top: the stories first, then the hidden archive.
    if (storiesHere && !storiesOpen && wheelAcc < -60) { storiesOpen = true; wheelAcc = 0; }
    else if ((storiesOpen || !storiesHere) && archHid && wheelAcc < -60) { archPeek = true; wheelAcc = 0; }
    else if (storiesOpen && wheelAcc > 40) { storiesOpen = false; wheelAcc = 0; }
  }
  // Telegram's pull: at the list's top the strip comes out with the finger,
  // past half its height it opens on release, otherwise it slides back.
  let pullY: number | null = null;
  let pullX = 0;
  const archHidden = () => archCan && $archiveHidden && !archPeek;
  function storiesTouchStart(e: TouchEvent) {
    if (!storiesOpen) keepStack();
    pullX = e.touches[0].clientX;
    pullY = (storiesHere || archHidden() || archPeek) && chatsEl && chatsEl.scrollTop <= 0 ? e.touches[0].clientY : null;
  }
  function storiesTouchMove(e: TouchEvent) {
    if (pullY == null) return;
    const dy = e.touches[0].clientY - pullY;
    if (Math.abs(dy) < Math.abs(e.touches[0].clientX - pullX) * 1.4) return;
    if (archPeek && $archiveHidden && dy < -26) {
      archPeek = false;
      archPull = 0;
      pullY = null;
      return;
    }
    if (storiesHere && !storiesOpen) {
      if (dy <= 0) { if (pulling) pull = 0; archPull = 0; return; }
      pulling = true;
      // A little resistance past the full height.
      pull = dy <= ST_H ? dy : ST_H + (dy - ST_H) * 0.25;
      // Further down: the hidden archive comes out under the stories.
      if (archHidden()) archPull = Math.max(0, (dy - ST_H) * 0.85);
    } else if (archHidden() && dy > 0) {
      archPull = Math.min(ARCH_H + 12, dy * 0.85);
    } else if (storiesOpen && dy < -36) { storiesOpen = false; pullY = null; archPull = 0; }
  }
  function storiesTouchEnd() {
    pullY = null;
    if (archPull > 0) {
      if (archPull > ARCH_H * 0.5) { archPeek = true; try { navigator.vibrate?.(8); } catch { /* none */ } }
      archPull = 0;
    }
    if (!pulling) return;
    // Carry on from where the finger left it, open or back.
    animH = pull;
    stMounted = true;
    pulling = false;
    if (pull > ST_H * 0.5) { storiesOpen = true; try { navigator.vibrate?.(8); } catch { /* none */ } }
    else {
      requestAnimationFrame(() => { if (!storiesOpen) animH = 0; });
      if (foldT) clearTimeout(foldT);
      foldT = setTimeout(() => { foldT = null; if (!storiesOpen) stMounted = false; }, 340);
    }
    pull = 0;
  }
  function storiesScroll() {
    // The strip sits above the search now (Telegram), outside the list:
    // scrolling the list down folds it back into the stack.
    if (storiesOpen && chatsEl && chatsEl.scrollTop > 12) storiesOpen = false;
    // A pulled-out hidden archive goes back once it's scrolled out of sight
    // (the list keeps its place: the row's height comes off the scroll).
    if (archPeek && $archiveHidden && chatsEl && chatsEl.scrollTop > 12) {
      archPeek = false;
      chatsEl.scrollTop = Math.max(0, chatsEl.scrollTop - ARCH_H);
    }
  }
  let stackEl = $state<HTMLButtonElement | null>(null);
  let mobileStackEl = $state<HTMLButtonElement | null>(null);
  let wrapEl = $state<HTMLDivElement | null>(null);
  /** A tap on the stack: back to the top of the list and the strip opens
   *  (it used to open inside the list and scroll it by a couple of rows). */
  /** The stack's place, taken before it folds away (it shrinks when open). */
  let stackRect: DOMRect | null = null;
  const stackBounds = () => mobileStackEl
    ? (mobileStackEl.querySelector(".face:last-child") ?? mobileStackEl).getBoundingClientRect()
    : stackEl?.getBoundingClientRect();
  const keepStack = () => { const rect = stackBounds(); if (rect && rect.width > 4) stackRect = rect; };
  function openStrip() {
    if (storiesOpen) { storiesOpen = false; return; }
    keepStack();
    if (chatsEl && chatsEl.scrollTop > 0) chatsEl.scrollTo({ top: 0 });
    storiesOpen = true;
  }
  // Where each circle starts from: the stack in the header (Telegram — they
  // fly out of it and grow, and fly back when it folds).
  $effect(() => {
    void stackOwners; void $storyOwners; void $hiddenOwners;
    if (!showStories || !wrapEl || !storiesEl) return;
    const wrap = wrapEl, strip = storiesEl;
    requestAnimationFrame(() => {
      if (!storiesOpen && pull === 0) keepStack();
      const st = stackRect ?? stackBounds();
      const w = wrap.getBoundingClientRect();
      if (!st || !st.width) return;
      const items = strip.querySelectorAll<HTMLElement>(".st-item");
      items.forEach((it, i) => {
        const ix = w.left + it.offsetLeft - strip.scrollLeft + it.offsetWidth / 2;
        const iy = w.top + it.offsetTop + 31;
        const tx = IS_MOBILE ? st.left + st.width / 2 : st.left + 13 + Math.min(i, 2) * 17;
        const ty = st.top + st.height / 2;
        it.style.setProperty("--dx", `${Math.round(tx - ix)}px`);
        it.style.setProperty("--dy", `${Math.round(ty - iy)}px`);
      });
    });
  });
  let storyMenu = $state<{ x: number; y: number; user?: string } | null>(null);
  const stackOwners = $derived([
    ...($myLiveStories.length ? [{ user: "", unseen: false }] : []),
    ...$storyOwners.map((o) => ({ user: o.user, unseen: o.unseen })),
  ].slice(0, 3));

  // ---- Resizable list (drag the right edge) ----
  const LW_KEY = "aqua.listWidth";
  function applyListWidth(w: number) { document.documentElement.style.setProperty("--list-w", `${w}px`); }
  try { const w = +(localStorage.getItem(LW_KEY) ?? 0); if (w) applyListWidth(w); } catch { /* ignore */ }
  let resizing = $state(false);
  function startResize(e: PointerEvent) {
    const handle = e.currentTarget as HTMLElement;
    const aside = handle.parentElement!;
    handle.setPointerCapture(e.pointerId);
    resizing = true;
    const left = aside.getBoundingClientRect().left;
    const move = (ev: PointerEvent) => applyListWidth(Math.round(Math.min(600, Math.max(240, ev.clientX - left))));
    const up = () => {
      resizing = false;
      handle.removeEventListener("pointermove", move); handle.removeEventListener("pointerup", up);
      try { localStorage.setItem(LW_KEY, String(Math.round(aside.getBoundingClientRect().width))); } catch { /* ignore */ }
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
  }
  function resetWidth() { document.documentElement.style.removeProperty("--list-w"); try { localStorage.removeItem(LW_KEY); } catch { /* ignore */ } }

  // ---- Per-chat passwords (only for me): lib/chatLockUi.ts ----

  // ---- Ctrl+click (or Ctrl+right-click): the chat in its own window ----
  const DESKTOP = typeof navigator !== "undefined" && !/android|iphone|ipad/i.test(navigator.userAgent);
  function popOut(id: string, name: string) {
    ctx = null;
    void openPopout(id, name).catch((e) => showToast(String(e)));
  }

  // Lists move (a chat jumps to the top) and appear with a short glide.

  // ---- Hold an avatar: peek into the chat without opening it (Telegram) ----
  let peek = $state<{ id: string; msgs: ChatMessage[] } | null>(null);
  let peekTimer: ReturnType<typeof setTimeout> | null = null;
  let peekStart = { x: 0, y: 0 };
  let peekFired = false;
  function peekDown(e: PointerEvent, id: string) {
    if (e.button !== 0) return;
    peekFired = false;
    peekStart = { x: e.clientX, y: e.clientY };
    if (peekTimer) clearTimeout(peekTimer);
    peekTimer = setTimeout(() => { peekTimer = null; void openPeek(id); }, 380);
  }
  function peekMove(e: PointerEvent) {
    if (peekTimer && Math.hypot(e.clientX - peekStart.x, e.clientY - peekStart.y) > 8) { clearTimeout(peekTimer); peekTimer = null; }
  }
  function peekCancel() {
    if (peekTimer) { clearTimeout(peekTimer); peekTimer = null; }
  }
  // ---- A server (supergroup with rooms): holding its icon lists every
  // room you can open right now — text rooms ("chats") first, then voice.
  let roomsPop = $state<{ gid: string; x: number; y: number } | null>(null);
  const popRooms = $derived.by(() => {
    if (!roomsPop) return { text: [] as Room[], voice: [] as Room[] };
    const g = $groupMap[roomsPop.gid];
    const me = $info?.username ?? "";
    const rs = roomsOf(g).filter((r) => !rolesOn(g) || hasPerm(g, me, r.kind === "voice" ? "connect" : "view_room", r));
    return { text: rs.filter((r) => r.kind === "text"), voice: rs.filter((r) => r.kind === "voice") };
  });
  function goRoom(r: Room) {
    const gid = roomsPop?.gid;
    roomsPop = null;
    if (!gid) return;
    openRoomRequest.set({ gid, room: r.id });
    void selectChat(gid);
  }
  $effect(() => { if (roomsPop) return onBack(() => (roomsPop = null)); });

  async function openPeek(id: string) {
    if ($chatLocks[id] && !$unlocked[id]) return;            // a locked chat stays closed
    if (roomsOf($groupMap[id]).length) {
      peekFired = true;
      suppressClick = true; setTimeout(() => (suppressClick = false), 600);
      try { navigator.vibrate?.(12); } catch { /* no vibration */ }
      roomsPop = { gid: id, x: peekStart.x, y: peekStart.y };
      return;
    }
    peekFired = true;
    dragPin = null;
    suppressClick = true; setTimeout(() => (suppressClick = false), 600);
    try { navigator.vibrate?.(12); } catch { /* no vibration */ }
    let msgs: ChatMessage[] = [];
    try { msgs = await api.getMessages(id, 40); } catch { /* show the header anyway */ }
    peekAt = Date.now();
    peek = { id, msgs: msgs.filter((m) => m.kind.type !== "date_separator").slice(-30) };
  }
  // The veil appears under the finger that is still holding the avatar: the
  // long press's own contextmenu (and a stray click on release) land on it
  // and must not close the peek they opened.
  let peekAt = 0;
  const peekSettled = () => Date.now() - peekAt > 650;
  function closePeek() { peek = null; peekGroups = false; }
  function dismissPeek() { if (peekSettled()) { peek = null; peekGroups = false; } }
  // Opening from the peek: the card grows to the whole window first
  // (Telegram), then the chat is there.
  let peekGrow = $state(false);
  function openFromPeek() {
    if (!peekSettled()) return;
    const id = peek?.id;
    if (!id) return;
    if (calm()) { peek = null; void selectChat(id); return; }
    peekGrow = true;
    void selectChat(id);
    setTimeout(() => { peek = null; peekGrow = false; }, 240);
  }
  let peekFolders = $state(false);
  /** The peek menu's "Add to a group…" list (phones have no right-click menu). */
  let peekGroups = $state(false);
  // Opening a chat takes its "unread" mark off.
  $effect(() => { const id = $activeId; if (id && $markedUnread.has(id)) setMarkedUnread(id, false); });
  let peekScroll = $state<HTMLElement | null>(null);
  $effect(() => { if (peek && peekScroll) peekScroll.scrollTop = peekScroll.scrollHeight; });
  function isMine(m: ChatMessage) { return m.from === "me" || (!!$info?.username && m.from === $info.username); }
  function peekImage(m: ChatMessage): string | null {
    if (m.kind.type !== "file") return null;
    const c = m.kind.content;
    const pic = c.category === "image" || c.category === "sticker" || c.category === "gif" || /^image\//.test(c.mime ?? "");
    return pic && c.saved_at ? assetUrl(c.saved_at) : null;
  }
  function peekText(m: ChatMessage): string {
    const k = m.kind;
    switch (k.type) {
      case "text": return previewText(k.content.text);
      case "reply": return previewText(k.content.text);
      case "code": return k.content.code.split("\n").slice(0, 4).join("\n");
      case "system": return k.content.text.startsWith("[call:v1]") ? "📞 " + tr("Call") : k.content.text;
      case "article": return "📰 " + k.content.title;
      case "poll": return "📊 " + k.content.question;
      case "file": {
        const c = k.content;
        if (c.category === "voice") return "🎤 " + tr("Voice message");
        if (c.category === "sticker") return "🖼 " + tr("Sticker");
        if (c.category === "gif") return "GIF";
        if (c.category === "video") return "🎬 " + c.name;
        return "📎 " + c.name;
      }
      default: return "";
    }
  }
  function peekStatus(id: string): string {
    const c = $chats.find((x) => x.id === id);
    if (!c) return "";
    if (id.startsWith("grp_")) { const g = $groupMap[id]; return g ? `${g.members.length} ${tr("members")}` : ""; }
    const st = chatStatus(c, $peerPresence, $presenceNow);
    return st ? tr(st === "online" ? "Online" : st === "idle" ? "Idle" : st === "dnd" ? "Do not disturb" : "Offline") : "";
  }
  function markRead(id: string) {
    chats.update((cs) => cs.map((c) => (c.id === id ? { ...c, unread: 0 } : c)));
    void api.markChatRead(id).catch(() => {});
  }
  /** "Mark all as read": every chat of a folder (or all of them). */
  function markAllRead(ids?: string[]) {
    const set = ids ? new Set(ids) : null;
    const unread = $chats.filter((c) => c.unread > 0 && (!set || set.has(c.id)));
    for (const c of unread) markRead(c.id);
    if (unread.length) showToast(tr("Marked as read: {n}", { n: unread.length }));
  }
  // A folder tab held / right-clicked: its menu.
  let folderMenu = $state<{ x: number; y: number; id: string } | null>(null);
  function openFolderMenu(e: MouseEvent, id: string) {
    e.preventDefault();
    folderMenu = { x: Math.min(e.clientX, window.innerWidth - 220), y: e.clientY + 8, id };
  }
  /** Phones: holding a folder tab opens its menu ("Mark all as read", …) —
   *  the right-click menu had no way to open by touch. */
  let tabHold: ReturnType<typeof setTimeout> | null = null;
  let tabHeld = false;
  // Hold a folder tab, then drag it along the strip: the order changes as it
  // goes (folders.ts). Held still on a phone: its menu, as before.
  let dragFid = $state<string | null>(null);
  let dragMoved = false;
  let holdAt = { x: 0, y: 0, touch: false };
  function tabDown(e: PointerEvent, id: string) {
    tabHeld = false;
    if (e.button !== 0) return;
    const touch = e.pointerType === "touch";
    if (!touch && id === "all") return;
    const { clientX, clientY, pointerId } = e;
    const el = e.currentTarget as HTMLElement;
    holdAt = { x: clientX, y: clientY, touch };
    tabHold = setTimeout(() => {
      tabHold = null; tabHeld = true;
      try { navigator.vibrate?.(12); } catch { /* no vibration */ }
      if (id === "all") { folderMenu = { x: Math.min(clientX, window.innerWidth - 220), y: clientY + 8, id }; return; }
      dragFid = id; dragMoved = false;
      try { el.setPointerCapture(pointerId); } catch { /* gone */ }
    }, touch ? 450 : 350);
  }
  function tabMove(e: PointerEvent) {
    // Moved before the hold fired: it's a scroll / a click, not a drag.
    if (tabHold && Math.hypot(e.clientX - holdAt.x, e.clientY - holdAt.y) > 8) { clearTimeout(tabHold); tabHold = null; return; }
    if (!dragFid) return;
    e.preventDefault();
    const over = (document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null)?.closest<HTMLElement>("[data-fid]")?.dataset.fid;
    if (!over || over === dragFid) return;
    const id = dragFid;
    folders.update((list) => {
      const from = list.findIndex((f) => f.id === id), to = list.findIndex((f) => f.id === over);
      if (from < 0 || to < 0) return list;
      const n = [...list];
      const [it] = n.splice(from, 1);
      n.splice(to, 0, it);
      return n;
    });
    dragMoved = true;
  }
  function tabUp() {
    if (tabHold) { clearTimeout(tabHold); tabHold = null; }
    if (!dragFid) return;
    const id = dragFid;
    dragFid = null;
    if (!dragMoved && holdAt.touch) folderMenu = { x: Math.min(holdAt.x, window.innerWidth - 220), y: holdAt.y + 8, id };
  }
  /** While a tab is dragged a finger mustn't scroll the strip. */
  function noScrollWhileDragging(node: HTMLElement) {
    const stop = (e: TouchEvent) => { if (dragFid) e.preventDefault(); };
    node.addEventListener("touchmove", stop, { passive: false });
    return { destroy: () => node.removeEventListener("touchmove", stop) };
  }
  function tabClick(id: string) { if (tabHeld) { tabHeld = false; return; } activeFolder.set(id); }

  // ---- Right-click a chat: archive / mute ----
  let ctx = $state<{ x: number; y: number; id: string } | null>(null);
  // ---- Hold a row (not the avatar) on a phone: select chats, Telegram's
  // bar on top acts on all of them. Holding the avatar peeks instead. ----
  let sel = $state<string[]>([]);
  let selTimer: ReturnType<typeof setTimeout> | null = null;
  let selStart = { x: 0, y: 0 };
  let selFired = false;
  let selMore = $state(false);
  function selDown(e: PointerEvent, id: string) {
    if (e.button !== 0) return;
    selFired = false;
    selStart = { x: e.clientX, y: e.clientY };
    if (selTimer) clearTimeout(selTimer);
    selTimer = setTimeout(() => {
      selTimer = null; selFired = true; dragPin = null;
      suppressClick = true; setTimeout(() => (suppressClick = false), 600);
      try { navigator.vibrate?.(12); } catch { /* no vibration */ }
      if (!sel.includes(id)) sel = [...sel, id];
    }, 420);
  }
  function selMove(e: PointerEvent) {
    if (selTimer && Math.hypot(e.clientX - selStart.x, e.clientY - selStart.y) > 8) { clearTimeout(selTimer); selTimer = null; }
  }
  function selCancel() { if (selTimer) { clearTimeout(selTimer); selTimer = null; } }
  function toggleSel(id: string) { sel = sel.includes(id) ? sel.filter((x) => x !== id) : [...sel, id]; }
  function selDone() { sel = []; selMore = false; }
  $effect(() => { if (sel.length) return onBack(selDone); });
  const selAllMuted = $derived(sel.length > 0 && sel.every((id) => $mutedChats.has(id)));
  const selAllPinned = $derived(sel.length > 0 && sel.every((id) => $pinnedChats.includes(id)));
  function selMute() { const on = !selAllMuted; for (const id of sel) setMuted(id, on); showToast(tr(on ? "Notifications off" : "Notifications on")); selDone(); }
  function selArchive() { for (const id of sel) setArchived(id, !$archived.has(id)); showToast(tr("Done")); selDone(); }
  function selPin() {
    const on = !selAllPinned;
    for (const id of sel) if ($pinnedChats.includes(id) !== on && !togglePin(id)) { showToast(tr("You can pin up to {n} chats", { n: MAX_PINS })); break; }
    selDone();
  }
  function selRead() { markAllRead([...sel]); selDone(); }
  async function selDelete() {
    const ids = sel.filter((id) => !id.startsWith("grp_"));
    selMore = false;
    if (!ids.length) { selDone(); return; }
    const ok = await askConfirm({
      title: tr("Delete {n} chat(s)?", { n: ids.length }),
      text: tr("The messages are removed from this device. This can't be undone."),
      ok: tr("Delete"),
      danger: true,
    });
    if (!ok) return;
    for (const id of ids) {
      try { await api.deleteChat(id); setArchived(id, false); if ($activeId === id) { backToList(); activeId.set(""); } } catch (e) { showToast(String(e)); }
    }
    try { chats.set(await api.listChats()); } catch { /* next refresh */ }
    selDone();
  }

  function openCtx(e: MouseEvent, id: string) {
    e.preventDefault();
    ctx = { x: Math.min(e.clientX, window.innerWidth - 200), y: Math.min(e.clientY, window.innerHeight - 140), id };
  }
  function archiveChat(id: string) {
    const on = !$archived.has(id);
    setArchived(id, on);
    showToast(on ? "Chat archived" : "Chat moved back to the list");
    ctx = null;
  }

  /** Telegram's "Delete chat" (this device): the history goes; a new
   *  message from them starts it again. */
  async function deleteChat(id: string) {
    ctx = null;
    peek = null;
    const c = $chats.find((x) => x.id === id);
    const saved = id === "__saved__";
    const ok = await askConfirm({
      title: tr(saved ? "Clear Saved Messages?" : "Delete the chat with {name}?", { name: c?.name ?? id }),
      text: tr("The messages are removed from this device. This can't be undone."),
      ok: tr("Delete"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteChat(id);
      if ($activeId === id) { backToList(); activeId.set(""); }
      setArchived(id, false);
      chats.set(await api.listChats());
    } catch (e) { showToast(String(e)); }
  }

  // ---- Invite links pasted into the search box ----
  // The title in a link is the one it was made with: a group we know shows its name now.
  let joinLink = $derived.by(() => {
    const j = parseJoinLink($search ?? "");
    if (!j) return null;
    const known = $groupMap[j.gid]?.title || $chats.find((c) => c.id === j.gid)?.name;
    return known ? { ...j, title: known } : j;
  });
  // `aqua://join/@name`: the server says which group it is and whom to ask.
  let nameJoin = $state<{ gid: string; admin: string; title: string } | null>(null);
  $effect(() => {
    const n = parseNameLink($search ?? "");
    nameJoin = null;
    if (!n || !$info?.connected) return;
    void api.groupLookup(n).then((g) => { if (g && parseNameLink($search ?? "") === n) nameJoin = { gid: g.gid, admin: g.admin, title: g.title }; }).catch(() => {});
  });
  let joinLinkAny = $derived(joinLink ?? (nameJoin ? { ...nameJoin, title: $groupMap[nameJoin.gid]?.title || nameJoin.title } : null));
  let joinIsMember = $derived(!!joinLinkAny && !!$groupMap[joinLinkAny.gid]?.members.some((m) => m.username === $info?.username));
  let joinSent = $state("");
  async function requestJoin() {
    const j = joinLinkAny;
    if (!j) return;
    try {
      await requestJoinGroup(j.gid, j.admin, j.title, "");
      joinSent = j.gid;
      showToast(`Request sent to @${j.admin}`);
    } catch (e) {
      showToast(`Could not send request: ${e}`);
    }
  }

  // ---- Keyboard: ↑/↓ through the list from the search box, Enter opens ----
  let kbIndex = $state(-1);
  $effect(() => { void $search; kbIndex = $search ? 0 : -1; });
  function onSearchKey(e: KeyboardEvent) {
    const n = entries.length;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (!n) return;
      e.preventDefault();
      kbIndex = e.key === "ArrowDown" ? (kbIndex + 1) % n : (kbIndex - 1 + n) % n;
      document.querySelectorAll(".chat-item")[kbIndex]?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "Enter") {
      const en = entries[kbIndex >= 0 ? kbIndex : 0];
      if (!en) return;
      e.preventDefault();
      if (en.g) { openGroupId.set(en.g.id); return; }
      const c = en.c;
      void selectChat(c.id);
      search.set("");
      kbIndex = -1;
      (e.target as HTMLInputElement).blur();
      queueMicrotask(() => window.dispatchEvent(new CustomEvent("aqua:focus-composer")));
    } else if (e.key === "Escape") {
      if ($search) { search.set(""); } else (e.target as HTMLInputElement).blur();
    }
  }

  async function copyFingerprint() {
    const fp = $info?.session_fingerprint ?? "";
    try {
      await navigator.clipboard.writeText(fp);
      showToast(tr("Session fingerprint copied"));
    } catch {
      showToast(tr("Copy blocked by browser"));
    }
  }

  // Decide whether the current search term "looks like" a username we
  // could reasonably try to start a chat with: non-empty, no spaces,
  // not already the name of a visible chat.
  const profileSearchInput=(value:string)=>looksLikeProfileLink(value)||/^aqua:@/i.test(value.trim());
  function computeStartHint(term: string, chats: typeof $visibleChats): boolean {
    const t = term.trim().replace(/^@+/, "");
    if (t.length === 0) return false;
    if(profileSearchInput(t)||looksLikeMessageLink(t))return true;
    if (t.includes("://")) return false;
    if (t.includes(" ")) return false;
    const lower = t.toLowerCase();
    return !chats.some(
      (c) => c.name.toLowerCase() === lower || c.id.toLowerCase() === lower,
    );
  }
  // "@ivan" works as well as "ivan".
  let searchTerm   = $derived(($search ?? "").trim().replace(/^@+/, ""));
  let showStartHint = $derived(computeStartHint($search ?? "", $visibleChats));

  // Live server-directory search. Debounced; results shown under the
  // "Start chat with" row so you can find people you've never chatted
  // with, by username OR display name.
  let dirResults = $state<DirProfile[]>([]);
  let dirSearching = $state(false);
  let groupResults = $state<PublicGroup[]>([]);
  let groupAsked = $state("");
  async function joinPublic(g: PublicGroup) {
    try {
      await requestJoinGroup(g.gid, g.admin, g.title, "");
      groupAsked = g.gid;
      showToast(tr("Request sent to @{a}", { a: g.admin }));
    } catch (e) { showToast(String(e)); }
  }
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let directoryEpoch=0;

  $effect(() => {
    const q = $search.trim().replace(/^@+/, ""), epoch=++directoryEpoch;
    const owner=$info?.username, dataDir=$info?.data_dir;
    const current=()=>epoch===directoryEpoch&&$search.trim().replace(/^@+/,"")===q&&$info?.username===owner&&$info?.data_dir===dataDir;
    if (debounceTimer) clearTimeout(debounceTimer);
    if (q.length < 2 || !$info?.connected || profileSearchInput(q)||looksLikeMessageLink(q)) { dirResults = []; groupResults = []; dirSearching=false; return; }
    debounceTimer = setTimeout(async () => {
      if(!current())return;
      dirSearching = true;
      try {
        const [r, gs] = await Promise.all([api.searchDirectory(q), api.groupSearch(q).catch(() => [] as PublicGroup[])]);
        if(!current())return;
        // Hide people whose chat is shown above — only the rows really
        // there: a chat hidden by a filter left the person nowhere.
        const existing = new Set(shownChats.map((c) => c.id));
        dirResults = r.filter((p) => p.username!==owner && !existing.has(p.username));
        // Public groups / channels by @name: the ones I'm in are already above.
        groupResults = gs.filter((g) => !existing.has(g.gid));
      } catch {
        if(current()){dirResults = [];groupResults=[];}
      } finally {
        if(current())dirSearching = false;
      }
    }, 280);
  });

  async function startWithDir(p: DirProfile) {
    if (p.is_bot) {
      // Bots use a plaintext channel (no X3DH).
      try {
        await api.startBotChat(p.username, "/start");
        const { chats, selectChat, activeTab } = await import("../stores");
        chats.set(await api.listChats());
        activeTab.set("chats");
        await selectChat(p.username);
        search.set("");
      } catch (e) {
        showToast(`Could not start bot: ${e}`);
      }
      return;
    }
    // Their card and the first message — not an instant "Привет!".
    openNewChat(p);
    search.set("");
  }
  /** Telegram: today — the time; this week — the weekday; older — the date
   *  (the year too if it isn't this one). */
  function listTime(c: { time: string; last_at?: number | null }): string {
    if (!c.last_at) return c.time;
    const d = new Date(c.last_at * 1000), now = new Date();
    const loc = $lang === "ru" ? "ru-RU" : "en-GB";
    const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
    const days = Math.round((day(now) - day(d)) / 86_400_000);
    if (days <= 0) return c.time || d.toLocaleTimeString(loc, { hour: "2-digit", minute: "2-digit" });
    if (days < 7) return d.toLocaleDateString(loc, { weekday: "short" });
    if (d.getFullYear() === now.getFullYear()) return d.toLocaleDateString(loc, { day: "numeric", month: "short" });
    return d.toLocaleDateString(loc, { day: "2-digit", month: "2-digit", year: "numeric" });
  }
</script>

{#snippet stack()}
  {#if storiesHere}
    <button class="st-stack" bind:this={stackEl} class:gone={!showStack} style:opacity={1 - stProgress} onclick={openStrip} title={$t("Stories")} aria-label={$t("Stories")} tabindex={showStack ? 0 : -1}
      oncontextmenu={(e) => { e.preventDefault(); storyMenu = { x: e.clientX, y: e.clientY }; }}>
      {#each stackOwners as o (o.user)}
        {@const ch = o.user ? $chats.find((x) => x.id === o.user) : undefined}
        {@const pic = o.user ? $avatars[o.user] : $ownAvatar}
        <span class="ss" class:seen={!o.unseen && o.user !== ""} style:--gradient={ch?.gradient} style:background-image={pic ? `url("${pic}")` : undefined}>{pic ? "" : (o.user ? (ch?.letter ?? o.user.charAt(0).toUpperCase()) : meLetter)}</span>
      {/each}
    </button>
  {/if}
{/snippet}

{#snippet headExtras()}
  {#if $ghostModeActive}
    <button class="ghost-on" onclick={() => openSettings("ghost")} title={$t("Ghost mode is on")} aria-label={$t("Ghost mode is on")}>
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 10h.01"/><path d="M15 10h.01"/><path d="M12 2a8 8 0 0 0-8 8v12l3-3 2.5 2.5L12 19l2.5 2.5L17 19l3 3V10a8 8 0 0 0-8-8z"/></svg>
    </button>
  {/if}
{/snippet}

{#snippet composeMenu()}
    <div class="plus-wrap" class:desktop-compose={!IS_MOBILE}>
      <button
        class="plus-btn"
        aria-expanded={plusMenuOpen}
        onclick={() => (plusMenuOpen = !plusMenuOpen)}
        title={$t("New chat, group or channel")}
        aria-label={$t("New")}
      >
        <svg class="plus-glyph" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>
      </button>
      {#if plusMenuOpen}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="plus-pop" class:drawer={IS_MOBILE} role="menu" tabindex="-1" data-motion
          transition:fly={{ x: -16, duration: IS_MOBILE ? compositedMotionMs(170) : 0, easing: cubicOut }}>
          {#if IS_MOBILE}
            <div class="drawer-head">
              <button data-x onclick={() => (plusMenuOpen = false)} aria-label={$t("Close")}>×</button>
              <button class="drawer-profile" onclick={() => { plusMenuOpen = false; openAccounts(); }}>
                <span>{$profile.display_name || $info?.username || "Aquamarine"}</span>
                <small>@{$info?.username ?? ""}</small>
              </button>
            </div>
            <button onclick={() => { plusMenuOpen = false; openNewChatDialog(); }}>{$t("New chat")}</button>
            <button onclick={() => { plusMenuOpen = false; openNewGroup("group"); }}>{$t("New group")}</button>
            <button onclick={() => { plusMenuOpen = false; openNewGroup("channel"); }}>{$t("New channel")}</button>
          {/if}
          {#if !IS_MOBILE}
            <button onclick={() => { plusMenuOpen = false; openNewChatDialog(); }}>{$t("New chat")}</button>
            <button onclick={() => { plusMenuOpen = false; openNewGroup("group"); }}>{$t("New group")}</button>
            <button onclick={() => { plusMenuOpen = false; openNewGroup("supergroup"); }}>{$t("New server")}</button>
          {/if}
          {#if !$storiesOff}<button onclick={() => { plusMenuOpen = false; void addStory(IS_MOBILE ? "camera" : "gallery"); }}>{$t("Add a story")}</button>{/if}
          {#if IS_MOBILE}
            <!-- Telegram's ⋮: Saved Messages, day / night, the server. -->
            {#if storiesHere}<button onclick={() => { plusMenuOpen = false; openStrip(); }}>{$t("Stories")}</button>{/if}
            <button onclick={() => { plusMenuOpen = false; openAccounts(); }}>{$t("Accounts")}</button>
            <button onclick={() => { plusMenuOpen = false; void selectChat("__saved__"); }}>{$t("Saved Messages")}</button>
            <button onclick={() => { plusMenuOpen = false; toggleDayNight(); }}>{$t(shownMode($themeSettings) === "light" ? "Night mode" : "Day mode")}</button>
            <button onclick={() => { plusMenuOpen = false; openServers(); }}>{$t("Server")}</button>
          {/if}
          {#if !IS_MOBILE}
            <button onclick={() => { plusMenuOpen = false; openNewGroup("channel"); }}>{$t("New channel")}</button>
            <button onclick={() => { plusMenuOpen = false; openNewGroup("community"); }}>{$t("New community")}</button>
          {/if}
          {#if $chats.some((c) => c.unread > 0)}<button onclick={() => { plusMenuOpen = false; markAllRead(); }}>{$t("Mark all as read")}</button>{/if}
        </div>
        <button class="plus-scrim" aria-label={$t("Close")} onclick={() => (plusMenuOpen = false)}
          transition:fade={{ duration: IS_MOBILE ? compositedMotionMs(120) : 0 }}></button>
      {/if}
    </div>
{/snippet}

<aside class="list" class:resizing class:compact class:lines3={$chatLines === 3} class:has-active={!!$activeId} class:desktop-list={!IS_MOBILE}>
  {#if $themeSettings.snow}
    <!-- exteraGram's snow: a few flakes drifting over the list (sparser now). -->
    <Snow count={18} />
  {/if}
  {#if compact}
    <button class="compact-expand" onclick={() => (compactPinned = true)} title={$t("Show the chat list")} aria-label={$t("Show the chat list")}>
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h16"/></svg>
    </button>
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="resize-handle" onpointerdown={startResize} ondblclick={resetWidth} title={$t("Drag to resize · double-click to reset")}></div>
  <!-- Phones: a title row like Telegram's ("Aquamarine" + menu). -->
  <div class="m-title">
    {#if IS_MOBILE}
      <button class="mobile-menu-trigger drawer-trigger" aria-label={$t("Open menu")} aria-haspopup="dialog"
        onpointerdown={meDown} onpointerup={meCancel} onpointercancel={meCancel} onpointerleave={meCancel}
        oncontextmenu={e => e.preventDefault()}
        onclick={() => { meCancel(); if (meHeld) { meHeld = false; return; } window.dispatchEvent(new Event("aquamarine:open-drawer")); }}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
          <path d="M4 6h16M4 12h16M4 18h16" />
        </svg>
      </button>
      {#if $lockConf?.hash}
        <button class="mobile-menu-trigger" aria-label={$t("Lock now")} onclick={() => lockNow()}>
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><rect x="5" y="10" width="14" height="11" rx="3"/><path d="M8 10V7a4 4 0 0 1 8 0v3M12 14v3"/></svg>
        </button>
      {/if}
    {:else}
    <button class="m-me" onpointerdown={meDown} onpointerup={meCancel} onpointercancel={meCancel} onpointerleave={meCancel}
      onclick={meClick} oncontextmenu={(e) => e.preventDefault()} aria-label={$t("Profile")} title={$t("Tap — profile, hold — accounts")}>
      {#if $ownAvatar}<img src={$ownAvatar} alt="" draggable="false" />{:else}{meLetter}{/if}
    </button>
    {/if}

    <span class="m-name" class:center={$themeSettings.centerTitle}>{$themeSettings.listTitle === "name" ? ($profile.display_name && $profile.display_name !== "You" ? $profile.display_name : "Aquamarine") : $themeSettings.listTitle === "username" && $info?.username ? "@" + $info.username : "Aquamarine"}</span>
    {#if IS_MOBILE}{@render headExtras()}{/if}
    <!-- The connection: ping when connected, "connecting" otherwise; tap —
         the servers sheet (switch server, see which ones answer). -->
    {#if $info && !($themeSettings.hideNetBadge && $info.connected)}
      <button class="m-net" class:off={!$info.connected} class:slow={$info.connected && ($ping ?? 0) >= 150} class:bad={$info.connected && ($ping ?? 0) >= 400}
        onclick={openServers} title={$t("Server")} aria-label={$t("Server")}>
        {#if !$info.connected && offlineLink($meshStatus, false)}
          <!-- No relay, but contacts nearby get messages directly. -->
          <span class="m-off-link" title={$t("No internet — messages go directly to contacts nearby")}>{offlineLink($meshStatus, false) === "bt" ? "BT" : "LAN"}</span>{$t("nearby")}
        {:else if !$info.connected}<span class="m-spin"></span>{$t("Connecting…")}
        {:else if $ping != null}{$ping} {$t("ms")}
        {:else}<span class="m-dot"></span>{$t("online")}{/if}
      </button>
    {/if}
    {#if IS_MOBILE}
      {#if storiesHere}
        <div class="mobile-story-slot"><MobileStoryStack onopen={openStrip} expanded={storiesOpen}
          opacity={Math.max(.35, 1 - stProgress)} bind:element={mobileStackEl} /></div>
      {/if}
    {:else}
    <button class="m-menu" onclick={() => (plusMenuOpen = !plusMenuOpen)} aria-label={$t("Menu")} aria-expanded={plusMenuOpen}>
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h16"/></svg>
    </button>
    {/if}
  </div>
  {#if sel.length}
    <div class="sel-bar" role="toolbar">
      <button class="sel-btn" onclick={selDone} aria-label={$t("Cancel")}><svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6L6 18"/></svg></button>
      <span class="sel-n">{sel.length}</span>
      <button class="sel-btn" onclick={selMute} title={$t(selAllMuted ? "Unmute" : "Mute notifications")} aria-label={$t(selAllMuted ? "Unmute" : "Mute notifications")}>
        {#if selAllMuted}<svg viewBox="0 0 24 24"><path d="M11 5L6 9H3v6h3l5 4V5z"/><path d="M15.5 8.5a5 5 0 010 7M18.5 5.5a9 9 0 010 13"/></svg>
        {:else}<svg viewBox="0 0 24 24"><path d="M11 5L6 9H3v6h3l5 4V5z"/><path d="M22 9l-6 6M16 9l6 6"/></svg>{/if}
      </button>
      <button class="sel-btn" onclick={selArchive} title={$t("Archive")} aria-label={$t("Archive")}><svg viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="5" rx="1"/><path d="M5 9v10a1 1 0 001 1h12a1 1 0 001-1V9M10 13h4"/></svg></button>
      <button class="sel-btn" onclick={() => void selDelete()} title={$t("Delete chat")} aria-label={$t("Delete chat")}><svg viewBox="0 0 24 24"><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6"/></svg></button>
      <button class="sel-btn" onclick={() => (selMore = !selMore)} aria-label={$t("More")}><svg viewBox="0 0 24 24"><circle cx="12" cy="5" r="1.4"/><circle cx="12" cy="12" r="1.4"/><circle cx="12" cy="19" r="1.4"/></svg></button>
      {#if selMore}
        <div class="sel-more" role="menu">
          <button onclick={selPin}><span class="sm-ic">{@html icons.pin}</span>{$t(selAllPinned ? "Unpin" : "Pin to top")}</button>
          <button onclick={selRead}><span class="sm-ic">{@html icons.checkDouble}</span>{$t("Mark as read")}</button>
          <button onclick={() => { const ids = $visibleChats.map((c) => c.id).filter((id) => !id.startsWith("grp_") || !$groupMap[id]); sel = [...new Set([...sel, ...ids])]; selMore = false; }}><span class="sm-ic">{@html icons.select}</span>{$t("Select all")}</button>
        </div>
      {/if}
    </div>
  {/if}
  {#if showStories}
    <!-- Stories (Telegram): above the search, unfolded from the header's
         stack by pulling the list down (it follows the finger) or a tap on
         the stack — the circles fly out of it; scroll down — back in. -->
    <div class="stories-wrap" bind:this={wrapEl} class:anim={!pulling} class:flying={!stripSettled}
      inert={!storiesOpen && !pulling} style:height="{stH}px" style:--p={stProgress}
      ontransitionend={(event) => { if (event.target === wrapEl && event.propertyName === "height" && storiesOpen) stripSettled = true; }}>
    <div class="stories" role="list" aria-label={$t("Stories")} use:scrollX bind:this={storiesEl}
      oncontextmenu={(e) => { e.preventDefault(); storyMenu = { x: e.clientX, y: e.clientY }; }}>
      <div class="st-item" role="listitem">
        <button class="st-ava mine" class:ring={$myLiveStories.length > 0} onclick={tapMine} aria-label={$t("My story")}>
          <span class="st-pic" style:background-image={$ownAvatar ? `url("${$ownAvatar}")` : undefined}>{$ownAvatar ? "" : meLetter}</span>
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <span class="st-plus" role="button" tabindex="-1" title={$t("Add a story")} onclick={(e) => { e.stopPropagation(); storyAdd = !storyAdd; }}>+</span>
        </button>
        <span class="st-nm">{$t("My story")}</span>
        {#if storyAdd}
          <div class="st-menu" role="menu">
            <button role="menuitem" onclick={() => { storyAdd = false; void addStory("camera"); }}>{$t("Camera")}</button>
            <button role="menuitem" onclick={() => { storyAdd = false; void addStory("gallery"); }}>{$t("Photo or video")}</button>
          </div>
        {/if}
      </div>
      {#each [...$storyOwners, ...$hiddenOwners] as o (o.user)}
        {@const ch = $chats.find((x) => x.id === o.user)}
        <div class="st-item" class:hid={o.hidden} role="listitem">
          <button class="st-ava ring" class:seen={!o.unseen} class:close={o.close && o.unseen}
            onpointerdown={(e) => stDown(e, o.user)} onpointerup={stUp} onpointercancel={stUp} onpointerleave={stUp}
            onclick={() => { if (stHeld) { stHeld = false; return; } openStories(o.hidden ? [o.user] : storyUsers(), o.user); }}
            oncontextmenu={(e) => { e.preventDefault(); e.stopPropagation(); if (!stHeld) storyMenu = { x: e.clientX, y: e.clientY, user: o.user }; }}
            aria-label={ch?.name ?? o.user}>
            <span class="st-pic" style:--gradient={ch?.gradient} style:background-image={$avatars[o.user] ? `url("${$avatars[o.user]}")` : undefined}>{$avatars[o.user] ? "" : (ch?.letter ?? o.user.charAt(0).toUpperCase())}</span>
          </button>
          <span class="st-nm">{(ch?.name ?? o.user).split(" ")[0]}</span>
        </div>
      {/each}
    </div>
    </div>
  {/if}
  {#if !IS_MOBILE && compact}<div class="compact-compose">{@render composeMenu()}</div>{/if}
  <div class="list-header">
    {#if !IS_MOBILE}{@render stack()}{@render headExtras()}{/if}
    {#if inServer && !compact}
      <button class="collapse-btn" onclick={() => (compactPinned = false)} title={$t("Collapse to avatars")} aria-label={$t("Collapse to avatars")}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"/></svg>
      </button>
    {/if}
    {#if !IS_MOBILE && !compact}{@render composeMenu()}{/if}
    <label class="search">
      {@html icons.search}
      <input
        id="search"
        bind:this={searchInput}
        placeholder={$t("Search by name, phone or @username")}
        autocomplete="off"
        bind:value={$search}
        onkeydown={onSearchKey}
        onfocus={() => (searchFocused = true)}
        onblur={() => { kbIndex = -1; setTimeout(() => { if (document.activeElement !== searchInput) searchFocused = false; }, 150); }}
      />
      {#if searchMode}
        <button class="search-x" data-x onpointerdown={(e) => e.preventDefault()} onclick={closeSearch} aria-label={$t("Close search")}>
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M6 6l12 12M18 6L6 18"/></svg>
        </button>
      {/if}
    </label>
  </div>

  {#if searchMode}
    <div class="folder-strip search-tabs" role="tablist" use:scrollX>
      {#each [["all", "All"], ["people", "Chats"], ["groups", "Groups"], ["channels", "Channels"]] as [id, label] (id)}
        <button class="folder-tab" class:active={searchTab === id} role="tab" aria-selected={searchTab === id}
          onpointerdown={(e) => e.preventDefault()} onclick={() => (searchTab = id as SearchTab)}>{$t(label)}</button>
      {/each}
    </div>
  {:else if $folders.length > 0}
    <div class="folder-strip" role="group" aria-label={$t("Folders")} bind:this={folderStrip} class:fs-pills={$themeSettings.folderTabStyle === "pills"} class:fs-text={$themeSettings.folderTabStyle === "text"} class:fs-dragging={!!dragFid} use:scrollX use:noScrollWhileDragging onpointermove={tabMove}>
      {#if !$themeSettings.hideAllTab}<button class="folder-tab" class:active={$activeFolder === "all"} onclick={() => tabClick("all")} onpointerdown={(e) => tabDown(e, "all")} onpointerup={tabUp} onpointercancel={tabUp} onpointerleave={tabUp} oncontextmenu={(e) => openFolderMenu(e, "all")}>{$t("All")}</button>{/if}
      {#each $folders as f (f.id)}
        {@const unread = $visibleChats.filter((c) => (c.unread > 0) && !$mutedChats.has(c.id) && folderHas(f, factsOf(c))).length}
        <button class="folder-tab" data-fid={f.id} class:lifted={dragFid === f.id} class:active={$activeFolder === f.id} onclick={() => tabClick(f.id)} onpointerdown={(e) => tabDown(e, f.id)} onpointerup={tabUp} onpointercancel={tabUp} onpointerleave={tabUp} oncontextmenu={(e) => openFolderMenu(e, f.id)}>
          {#if f.emoji}<span class="ft-emoji">{f.emoji}</span>{/if}{f.name}{#if unread > 0 && $themeSettings.folderCounters !== false}<span class="ft-count">{unread}</span>{/if}
        </button>
      {/each}
      <button class="folder-edit" onclick={openFolderManager} title={$t("Manage folders")}>+</button>
    </div>
  {:else}
    <div class="folder-strip empty-strip">
      <button class="folder-tab active" oncontextmenu={(e) => openFolderMenu(e, "all")}>{$t("All")}</button>
      <button class="folder-edit" onclick={openFolderManager} title={$t("Create folders")}>{$t("+ Folders")}</button>
    </div>
  {/if}
  {#if IS_MOBILE && !searchMode}<MiniPlayer />{/if}
  {#if folderMenu}
    {@const fm = folderMenu}
    <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
    <div class="ctx-scrim" onclick={() => (folderMenu = null)} oncontextmenu={(e) => { e.preventDefault(); folderMenu = null; }}></div>
    <div class="chat-ctx" use:keepOnScreen style:left="{fm.x}px" style:top="{fm.y}px" role="menu">
      <button onclick={() => { const f = $folders.find((x) => x.id === fm.id); markAllRead(fm.id === "all" ? undefined : f ? $chats.filter((c) => folderHas(f, factsOf(c))).map((c) => c.id) : []); folderMenu = null; }}>{$t("Mark all as read")}</button>
      {#if fm.id !== "all"}<button onclick={() => { const id = fm.id; folderMenu = null; openFolderManager(id); }}>{$t("Edit folder")}</button>{/if}
      <button onclick={() => { folderMenu = null; openFolderManager(); }}>{$t("Manage folders")}</button>
    </div>
  {/if}

  <div class="chats" data-search={searchMode ? "" : undefined} role="group" class:home={searchHome} bind:this={chatsEl} onscroll={storiesScroll} use:watchStoriesWheel
    ontouchstart={storiesTouchStart} ontouchmove={storiesTouchMove} ontouchend={storiesTouchEnd} ontouchcancel={storiesTouchEnd}>
    {#if storyMenu}
      {@const sm = storyMenu}
      {@const smUser = sm.user}
      <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
      <div class="ctx-scrim" onclick={() => (storyMenu = null)} oncontextmenu={(e) => { e.preventDefault(); storyMenu = null; }}></div>
      <div class="chat-ctx" use:keepOnScreen style:left="{sm.x}px" style:top="{sm.y}px" role="menu">
        {#if smUser}
          <button onclick={() => { storyMenu = null; void selectChat(smUser); }}>{$t("Send message")}</button>
          <button onclick={() => { storyMenu = null; openStories([smUser], smUser); }}>{$t("Open stories")}</button>
          <button onclick={() => { storyMenu = null; const was = $hiddenStories.includes(smUser); toggleHidden(smUser); showToast(tr(was ? "Stories are shown again" : "Stories hidden — they're now at the end of the strip")); }}>{$t($hiddenStories.includes(smUser) ? "Show stories" : "Hide stories")}</button>
        {:else}
          <button onclick={() => { storyMenu = null; void addStory(IS_MOBILE ? "camera" : "gallery"); }}>{$t("Add a story")}</button>
          <button onclick={() => { storyMenu = null; storyArchiveOpen.set(true); }}>{$t("Story archive")}</button>
          {#if storiesOpen}<button onclick={() => { storyMenu = null; storiesOpen = false; }}>{$t("Hide stories")}</button>{/if}
          <button class="danger" onclick={() => { storyMenu = null; void setStoriesOff(true); showToast(tr("Stories are off. Turn them back on in Settings → Chat settings.")); }}>{$t("Turn off stories")}</button>
        {/if}
      </div>
    {/if}
    {#if searchHome}
      <div class="search-home" role="presentation" onpointerdown={(e) => e.preventDefault()}>
        {#if searchTab !== "all"}
          {#each tabChats as c (c.id)}
            <button class="sh-recent" onclick={() => openFromSearch(c.id)}>
              <span class="avatar sz-40" class:ava-grp={c.id.startsWith("grp_") && !c.channel} class:ava-chan={c.channel} style="--gradient: {c.gradient}">{c.letter}{#if $avatars[c.id]}<ProfileMedia class="ava-img" url={$avatars[c.id]} lazy />{/if}</span>
              <span class="sh-txt"><b>{c.name}</b><span>{peekStatus(c.id) || (c.id.startsWith("grp_") ? "" : "@" + c.id)}</span></span>
            </button>
          {:else}
            <div class="sh-title">{$t("Nothing here yet.")}</div>
          {/each}
        {:else}
        {#if frequent.length}
          <div class="sh-title">{$t("Frequent contacts")}</div>
          <div class="sh-freq" data-hscroll use:scrollX>
            {#each frequent as c (c.id)}
              <button class="sh-person" onclick={() => openFromSearch(c.id)}>
                <span class="avatar sz-44" style="--gradient: {c.gradient}">{c.letter}{#if $avatars[c.id]}<ProfileMedia class="ava-img" url={$avatars[c.id]} lazy />{/if}</span>
                <span class="sh-name">{c.name.split(" ")[0]}</span>
              </button>
            {/each}
          </div>
        {/if}
        {#if recentChats.length}
          <div class="sh-title sh-row"><span>{$t("Recent")}</span><button class="sh-clear" onclick={clearRecentSearch}>{$t("Clear")}</button></div>
          {#each recentChats as c (c.id)}
            <button class="sh-recent" onclick={() => openFromSearch(c.id)}>
              <span class="avatar sz-40" class:ava-grp={c.id.startsWith("grp_") && !c.channel} class:ava-chan={c.channel} style="--gradient: {c.gradient}">{c.letter}{#if $avatars[c.id]}<ProfileMedia class="ava-img" url={$avatars[c.id]} lazy />{/if}</span>
              <span class="sh-txt"><b>{c.name}</b><span>{peekStatus(c.id) || (c.id.startsWith("grp_") ? "" : "@" + c.id)}</span></span>
            </button>
          {/each}
        {/if}
        {#if !frequent.length && !recentChats.length}
          <div class="sh-title">{$t("Type a name, @username or paste an invite link")}</div>
        {/if}
        {/if}
      </div>
    {/if}
    {#if joinLinkAny}
      <div class="join-card">
        <div class="jc-ava">{joinLinkAny.title.charAt(0).toUpperCase()}</div>
        <div class="jc-body">
          <div class="jc-title">{joinLinkAny.title}</div>
          <div class="jc-sub">{$t("Invite link · admin @{admin}", { admin: joinLinkAny.admin })}</div>
        </div>
        {#if joinIsMember}
          <button class="jc-btn" onclick={() => { const id = joinLinkAny!.gid; search.set(""); void selectChat(id); }}>{$t("Open")}</button>
        {:else if joinSent === joinLinkAny.gid}
          <span class="jc-done">{$t("Requested")}</span>
        {:else}
          <button class="jc-btn" onclick={requestJoin}>{$t("Request to join")}</button>
        {/if}
      </div>
    {/if}
    {#if !$search.trim() && !showRequests && !showArchive && $activeFolder === "all"}<SupportChat />{/if}

    {#if !$search.trim() && showRequests}
      <button class="arch-back" onclick={() => (showRequests = false)}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"/></svg>
        {$t("Message requests")}
      </button>
    {:else if !$search.trim() && !showArchive && requestChats.length > 0 && $activeFolder === "all"}
      <button class="chat-item arch-row" onclick={() => (showRequests = true)}>
        <div class="arch-ic">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 4h16v12H8l-4 4z"/><path d="M12 8v3M12 13.5v.01"/></svg>
        </div>
        <div class="chat-body">
          <div class="chat-row-1"><span class="chat-name">{$t("Message requests")}</span></div>
          <div class="chat-row-2">
            <span class="chat-preview">{requestChats.map((c) => c.name).slice(0, 4).join(", ")}</span>
            <span class="chat-badge muted">{requestChats.length}</span>
          </div>
        </div>
      </button>
    {/if}
    {#if !$search.trim() && showArchive}
      <button class="arch-back" onclick={() => (showArchive = false)}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"/></svg>
        {$t("Archived chats")}
      </button>
      {#if !archivedChats.length}<p class="archive-empty">{$t("Archive is empty")}</p>{/if}
    {:else if archCan && archRowH > 0}
      <div class="arch-slot" class:anim={archPull === 0} style:max-height="{archRowH >= ARCH_H ? 120 : archRowH}px">
      <button class="chat-item arch-row" class:peek={$archiveHidden} onclick={() => { archPeek = false; showArchive = true; }}
        oncontextmenu={(e) => { e.preventDefault(); archMenu = { x: e.clientX, y: e.clientY }; }}>
        <div class="arch-ic">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="5" rx="1.5"/><path d="M5 9v9a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9"/><line x1="10" y1="13" x2="14" y2="13"/></svg>
        </div>
        <div class="chat-body">
          <div class="chat-row-1"><span class="chat-name">{$t("Archived chats")}</span></div>
          <div class="chat-row-2">
            <span class="chat-preview">{archivedChats.map((c) => c.name).slice(0, 4).join(", ")}</span>
            {#if archivedUnread > 0}<span class="chat-badge muted">{archivedUnread}</span>{/if}
          </div>
        </div>
      </button>
      </div>
    {/if}
    {#if groupResults.length > 0}
      <div class="dir-head">{$t("Public groups and channels")}</div>
      {#each groupResults as g (g.gid)}
        <button class="dir-row" onclick={() => joinPublic(g)} disabled={groupAsked === g.gid} title={$t("Ask to join")}>
          <div class="dir-avatar">{(g.title || g.username).charAt(0).toUpperCase()}</div>
          <div class="dir-body">
            <div class="dir-name">{g.title || g.username} <span class="bot-tag">{$t(g.kind === "channel" ? "CHANNEL" : "GROUP")}</span></div>
            <div class="dir-sub">@{g.username}</div>
          </div>
          <span class="dir-go">{groupAsked === g.gid ? "✓" : "+"}</span>
        </button>
      {/each}
    {/if}
    {#if dirResults.length > 0}
      <div class="dir-head">{$t("Found on the server")}</div>
      {#each dirResults as p (p.username)}
        <button class="dir-row" onclick={() => startWithDir(p)} title={`Start a chat with @${p.username}`}>
          <div class="dir-avatar">{(p.display_name || p.username).charAt(0).toUpperCase()}</div>
          <div class="dir-body">
            <div class="dir-name">
              {p.display_name || p.username}
              {#if p.is_bot}<span class="bot-tag">BOT</span>{/if}
            </div>
            <div class="dir-sub">@{p.username}{#if p.about} · {p.about}{/if}</div>
          </div>
          <span class="dir-go">+</span>
        </button>
      {/each}
    {/if}
    {#if showStartHint && dirResults.length === 0 && !dirSearching}
      <button
        class="start-row"
        onclick={() => {if(looksLikeMessageLink(searchTerm)){const ref=parseMessageLink(searchTerm);if(ref)void openMessageLink(ref);else showToast(tr("Invalid Aquamarine message link"));}else openNewChatDialog(searchTerm);}}
        title={looksLikeMessageLink(searchTerm)?$t("Open message link"):`Start a new chat with "${searchTerm}" on the server`}
      >
        <div class="start-icon">{@html icons.edit}</div>
        <div class="start-body">
          {#if looksLikeMessageLink(searchTerm)}<div class="start-title">{$t("Open message link")}</div>{:else if profileSearchInput(searchTerm)}<div class="start-title">{$t("Open profile link")}</div>{:else}<div class="start-title">{$t("Start chat with")} <b>“{searchTerm}”</b></div><div class="start-sub">{$t("No directory match — click to open a chat with that exact username")}</div>{/if}
        </div>
      </button>
    {/if}
    {#if managerScope && !showArchive && !showRequests && (systemSearch || $activeFolder === "all")}
      {#each managers as kind (kind)}
        {#if systemSearch ? matchesManager(kind) : placement($managerPreferences,managerScope,kind)==="pinned"}
          <SystemManagerEntry {kind} account={managerScope} {compact} connected={kind!=="bots" || !!$info?.connected}/>
        {/if}
      {/each}
    {/if}
    {#each entries as en, ci (en.key)}
      {@const c = en.c}
      {@const g = en.g}
      {@const st = g ? null : chatStatus(c, $peerPresence, $presenceNow)}
      {@const lk = !g && !!$chatLocks[c.id] && !$unlocked[c.id]}
      {@const inGroup = g ? undefined : groupByChat.get(c.id)}
      {#if ci === pinBoundary}<div class="pinned-divider" role="separator"></div>{/if}
      <button
        class="chat-item"
        class:grp={!!g}
        class:alt={ci % 2 === 1}
        title={compact ? (g ? g.name : c.name) : undefined}
        class:active={!$systemManager && !g && c.id === $activeId}
        class:kb={ci === kbIndex}
        class:pinned={!g && $pinnedChats.includes(c.id)}
        class:dragging={!g && dragPin?.active && dragPin.id === c.id}
        class:drop-before={!g && dragPin?.active && dragPin.id !== c.id && $pinnedChats.indexOf(c.id) === dragPin.over}
        class:selected={!g && sel.includes(c.id)}
        onpointerdown={(e) => { if (!g) { pinDown(e, c.id); if (e.pointerType === "touch") { if ((e.target as Element).closest?.(".avatar")) peekDown(e, c.id); else selDown(e, c.id); } } }}
        onpointermove={(e) => { peekMove(e); selMove(e); pinMove(e); }}
        onpointerup={() => { peekCancel(); selCancel(); pinUp(); }}
        onpointercancel={() => { peekCancel(); selCancel(); dragPin = null; }}
        onclick={(e) => { if (suppressClick) return; if (sel.length && !g) { toggleSel(c.id); return; } if (g) { openGroupId.set(g.id); return; } if (!lk && $storyRing[c.id] && onRing(e)) { openStories(storyUsers(), c.id); return; } if (e.altKey && DESKTOP) { e.preventDefault(); peekStart = { x: e.clientX, y: e.clientY }; void openPeek(c.id); return; } if ((e.ctrlKey || e.metaKey) && DESKTOP) { popOut(c.id, c.name); return; } void selectChat(c.id); }}
        oncontextmenu={(e) => { if (g) { e.preventDefault(); openGroupId.set(g.id); return; } if (peekFired || peek || selFired || sel.length) { e.preventDefault(); return; } if ((e.ctrlKey || e.metaKey) && DESKTOP) { e.preventDefault(); popOut(c.id, c.name); return; } openCtx(e, c.id); }}
      >
        {#if g}
          {@const n = groupUnread(en)}
          <div class="gstack">
            {#if g.photo}<img class="gemo gphoto" src={g.photo} alt="" />
            {:else if g.emoji}<span class="gemo">{g.emoji}</span>
            {:else}
              {#each (en.members ?? []).slice(0, 3) as m, k (m.id)}
                <span class="avatar gmini" style="--gradient: {m.gradient}; --k: {k}">{m.letter}{#if $avatars[m.id]}<ProfileMedia class="ava-img" url={$avatars[m.id]} lazy />{/if}</span>
              {/each}
            {/if}
            {#if compact && n > 0}<span class="cmp-badge" class:muted={groupMuted(en)}>{n > 99 ? "99+" : n}</span>{/if}
          </div>
          <div class="chat-body">
            <div class="chat-row-1">
              <span class="chat-name"><span class="cn-text">{g.name}</span><span class="g-count">{(en.members ?? []).length}</span></span>
              <span class="chat-time">{listTime(c)}</span>
            </div>
            <div class="chat-row-2">
              <span class="chat-preview"><span class="me-prefix">{memberLabel(g.name, c.name)}:</span> {previewText(c.preview)}</span>
              {#if n > 0}
                {#key n}<span class="chat-badge" class:muted={groupMuted(en)} in:scaleIn={{ start: 0.82, duration: motionMs(180), easing: cubicOut }}>{n}</span>{/key}
              {/if}
            </div>
          </div>
        {:else}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="avatar sz-44" class:lk class:ava-grp={c.id.startsWith("grp_") && !c.channel} class:ava-chan={c.channel}
          class:story-ring={!lk && !!$storyRing[c.id]} class:story-seen={$storyRing[c.id] === "seen"} class:story-close={$storyRing[c.id] === "close"}
          style="--gradient: {c.gradient}" onpointerdown={(e) => { if (e.pointerType !== "touch") peekDown(e, c.id); }}
          title={compact ? undefined : $t(DESKTOP ? "Hold or Alt+click to peek" : "Hold to peek")}>
          {#if !lk && c.id === "__saved__"}<svg width="52%" height="52%" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="M6 3h12a1 1 0 0 1 1 1v17l-7-5-7 5V4a1 1 0 0 1 1-1Z"/></svg>{:else}{lk ? "" : c.letter}{/if}
          {#if $avatars[c.id] && !lk}<ProfileMedia class="ava-img" url={$avatars[c.id]} lazy />{/if}
          {#if lk}<span class="lk-ic">{@html icons.lock}</span>{/if}
          {#if st}<span class="st-dot {st}" title={$t(st === "online" ? "Online" : st === "idle" ? "Idle" : st === "dnd" ? "Do not disturb" : "Offline")}></span>{/if}
          {#if compact && c.unread_mentions}<span class="mention-badge compact-ping" aria-label={$t("Unread mentions")}>@</span>{/if}
          {#if compact && c.unread > 0 && c.id !== $activeId}<span class="cmp-badge" class:muted={c.channel || $mutedChats.has(c.id)}>{c.unread > 99 ? "99+" : c.unread}</span>{/if}
        </div>
        <div class="chat-body">
          <div class="chat-row-1">
            <span class="chat-name">
              {#if !lk && (c.id.startsWith("grp_") || c.channel)}
                <!-- What kind of chat (Telegram): people for a group, a megaphone for a channel. -->
                <span class="type-ic" title={$t(c.channel ? "Channel" : "Group")}>{#if c.channel}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 10v4a1 1 0 0 0 1 1h3l6 4V5L7 9H4a1 1 0 0 0-1 1z"/><path d="M17 8.5a5 5 0 0 1 0 7"/></svg>{:else}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="9" cy="8" r="3.2"/><path d="M3 19c.6-3.2 3-5 6-5s5.4 1.8 6 5"/><path d="M16 5.2a3 3 0 0 1 0 5.6M18 14.2c1.6.6 2.7 2.2 3 4.8"/></svg>{/if}</span>
              {/if}
              <span class="cn-text" class:lk-blur={lk}>{lk ? "•••••••" : c.name}</span>{#if !lk && !c.id.startsWith("grp_")}<EmojiStatus token={emojiStatusOf($peerCards, c.id)} size={16} />{/if}
              {#if inGroup}<!-- svelte-ignore a11y_no_static_element_interactions --><!-- svelte-ignore a11y_click_events_have_key_events --><span class="g-tag" onclick={(e) => { e.stopPropagation(); openGroupId.set(inGroup.id); }} title={$t("Chat group")}>{inGroup.emoji ?? "▣"} {inGroup.name}</span>{/if}
              {#if c.verified}<span class="verified-badge">{@html icons.verified}</span>{/if}
              {#if !lk && $peerCards[c.id]?.verified}<OfficialMark size={15} />{/if}{#if !lk && $peerCards[c.id]?.star != null}<StarMark kind={$peerCards[c.id]?.star ?? 0} size={15} />{/if}
              {#if $clans[c.id]}<ClanTag tag={$clans[c.id]} />{/if}
              {#if !lk && $peerPresence[c.id]?.activity?.[0]}
                {@const a = $peerPresence[c.id].activity![0]}
                <!-- What they're doing sits by the name; the last message stays visible. -->
                <span class="act-tag" title={`${activityVerb(a)} ${a.name}${a.details ? " — " + a.details : ""}`}>{a.name}</span>
              {/if}
              {#if $mutedChats.has(c.id)}<span class="muted-ic" title={$t("Muted")}><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5 6 9H2v6h4l5 4V5z"/><line x1="23" y1="9" x2="17" y2="15"/><line x1="17" y1="9" x2="23" y2="15"/></svg></span>{/if}
            </span>
            <span class="chat-time">{listTime(c)}</span>
          </div>
          <div class="chat-row-2">
            {#if lk}
              <span class="chat-preview lk-prev">{$t("Locked chat")}</span>
            {:else if c.preview_is_typing}
              <span class="chat-preview typing">{c.preview}</span>
            {:else}
              <span class="chat-preview">
                {#if c.preview_by_me}<span class="me-prefix">{$t("you:")}</span>{:else if c.preview_from && !c.channel}<span class="from-prefix">{displayName(c.preview_from, c.preview_from)}<i>:</i></span>{/if}<span class="pv-t">{previewText(c.preview)}</span>
              </span>
            {/if}
            {#if $botMenus[c.id] && !lk}
              <!-- A bot's mini app, straight from the list (Telegram's "Open"). -->
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
              <span class="bot-open" role="button" tabindex="-1" title={$botMenus[c.id].url}
                onpointerdown={(e) => e.stopPropagation()}
                onclick={(e) => { e.stopPropagation(); openMiniApp({ bot: c.id, url: $botMenus[c.id].url, from: "menu" }); }}>{$botMenus[c.id].text || $t("Open")}</span>
            {/if}
            {#if c.unread_mentions}<span class="mention-badge" title={$t("Unread mentions")} aria-label={$t("Unread mentions")}>@</span>{/if}
            {#if c.unread > 0 && c.id !== $activeId}
              {#key c.unread}<span class="chat-badge" class:muted={c.channel || $mutedChats.has(c.id)} in:scaleIn={{ start: 0.82, duration: motionMs(180), easing: cubicOut }}>{c.unread}</span>{/key}
            {:else if $markedUnread.has(c.id) && c.id !== $activeId}
              <span class="chat-badge mark" title={$t("Marked as unread")}></span>
            {:else if $pinnedChats.includes(c.id)}
              <span class="pin-ic" title={$t("Pinned")}><svg viewBox="0 0 24 24" fill="currentColor"><path d="M16 3l5 5-3 1-4 4 1 5-2 2-4-4-5 5-1-1 5-5-4-4 2-2 5 1 4-4z"/></svg></span>
            {/if}
          </div>
          {#if !lk && !compact}
            {@const tags = tagsOf(c)}
            {#if tags.length}
              <!-- Which folders the chat is in, like Telegram's folder tags. -->
              <div class="ftags">{#each tags as f (f.id)}<span class="ftag" style:--fc={FOLDER_COLORS[f.color ?? 0]}>{f.name}</span>{/each}</div>
            {/if}
          {/if}
        </div>
        {/if}
      </button>
    {/each}
    {#if managerScope && !searchMode && !showArchive && !showRequests && $activeFolder === "all"}
      {#each managers as kind (kind)}
        {#if placement($managerPreferences,managerScope,kind)==="normal"}
          <SystemManagerEntry {kind} account={managerScope} {compact} connected={kind!=="bots" || !!$info?.connected}/>
        {/if}
      {/each}
    {/if}
  </div>

  {#if IS_MOBILE}{@render composeMenu()}{/if}
  {#if IS_MOBILE && !searchMode && !sel.length}
    {#if fabOpen}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="fab-veil" onclick={() => (fabOpen = false)} transition:fade={{ duration: compositedMotionMs(135) }}></div>
    {/if}
    <div class="fab-wrap" class:open={fabOpen} style:--fab-menu-height={`${FAB_ITEMS.length * FAB_CELL + 10}px`}>
      {#if !$storiesOff}
        <!-- Telegram: a small camera above the pencil — a new story; with the
             menu open it rides up above it, still its own circle. -->
        <div class="fab-cam-wrap">
          {#if fabOpen}<button class="fab-label cam-label" onclick={() => { fabOpen = false; void addStory("camera"); }}>{$t("New story")}</button>{/if}
          <button class="fab-cam" onclick={() => { fabOpen = false; void addStory("camera"); }} aria-label={$t("Add a story")} title={$t("Add a story")}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 8h3l2-2.5h6L17 8h3a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V9a1 1 0 0 1 1-1z"/><circle cx="12" cy="13" r="3.6"/></svg>
          </button>
        </div>
      {/if}
      {#if fabOpen}
        <div class="fab-panel" transition:fly={{ y: 6, duration: compositedMotionMs(120), easing: cubicOut }}>
          <div class="fab-items" role="menu" tabindex="-1" data-motion onpointerdown={fabDown} onpointermove={fabMove} onpointerup={fabUp} onpointercancel={() => (fabDrag = null)}>
            <span class="fab-thumb" class:on={fabSel != null} style:transform="translateY({(fabSel ?? 0) * FAB_CELL}px)"></span>
            {#each FAB_ITEMS as [k, label], i (k)}
              <!-- Touch is handled by the panel; a click with detail 0 is the keyboard. -->
              <button class="fab-item" class:sel={fabSel === i} role="menuitem" aria-label={$t(label)}
                onclick={(e) => { if (e.detail === 0) fabPick(k); }}>
                {#if k === "chat"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a8 8 0 0 1-11.6 7.1L4 20l1-4.6A8 8 0 1 1 21 12z"/></svg>{:else if k === "group"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="9" cy="8" r="3.2"/><path d="M3 19c.6-3.2 3-5 6-5s5.4 1.8 6 5"/><path d="M16 5.2a3 3 0 0 1 0 5.6M18 14.2c1.6.6 2.7 2.2 3 4.8"/></svg>{:else if k === "supergroup"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="3"/><path d="M8 9h8M8 13h5M3 8h0"/></svg>{:else if k === "community"}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="7" r="3"/><circle cx="5" cy="17" r="2.5"/><circle cx="19" cy="17" r="2.5"/><path d="M10 9.5 6.5 15M14 9.5l3.5 5.5M7.5 17h9"/></svg>{:else}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 10v4a1 1 0 0 0 1 1h3l6 4V5L7 9H4a1 1 0 0 0-1 1z"/><path d="M17 8.5a5 5 0 0 1 0 7"/></svg>{/if}
                <span>{$t(label)}</span>
              </button>
            {/each}
          </div>
        </div>
      {/if}
      <button class="fab" onclick={toggleFab} aria-label={$t("New chat, group or channel")} aria-expanded={fabOpen}>
        {#if fabOpen}
          <svg class="fab-x" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M6 6l12 12M18 6L6 18"/></svg>
        {:else}
          <svg class="fab-p" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path class="fab-line" d="M12 20h9"/><path class="fab-pen" d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>
        {/if}
      </button>
    </div>
  {/if}

  {#if archMenu}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="ctx-scrim" onclick={() => (archMenu = null)} oncontextmenu={(e) => { e.preventDefault(); archMenu = null; }}></div>
    <div class="chat-ctx" use:keepOnScreen style:left="{archMenu.x}px" style:top="{archMenu.y}px" role="menu">
      {#if archivedUnread > 0}<button onclick={() => { markAllRead(archivedChats.map((c) => c.id)); archMenu = null; }}>{$t("Mark all as read")}</button>{/if}
      {#if $archiveHidden}
        <button onclick={() => { archiveHidden.set(false); archPeek = false; archMenu = null; }}>{$t("Pin in the chat list")}</button>
      {:else}
        <button onclick={() => { archiveHidden.set(true); archPeek = false; archMenu = null; showToast(tr("The archive is hidden — pull the list down to see it")); }}>{$t("Hide above the list")}</button>
      {/if}
    </div>
  {/if}

  {#if ctx}
    {@const cid = ctx.id}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="ctx-scrim" onclick={() => { ctx = null; groupPick = null; }} oncontextmenu={(e) => { e.preventDefault(); ctx = null; groupPick = null; }}></div>
    <div class="chat-ctx" use:keepOnScreen style:left="{ctx.x}px" style:top="{ctx.y}px" role="menu">
      <button onclick={() => pinChat(cid)}>{$t($pinnedChats.includes(cid) ? "Unpin" : "Pin to top")}</button>
      {#if $pinnedChats.includes(cid) && $pinnedChats.length > 1}
        {@const pi = $pinnedChats.indexOf(cid)}
        {#if pi > 0}<button onclick={() => { movePin(cid, pi - 1); ctx = null; }}>{$t("Move up")}</button>{/if}
        {#if pi < $pinnedChats.length - 1}<button onclick={() => { movePin(cid, pi + 1); ctx = null; }}>{$t("Move down")}</button>{/if}
      {/if}
      {#if ($chats.find((x) => x.id === cid)?.unread ?? 0) > 0}<button onclick={() => { markRead(cid); ctx = null; }}>{$t("Mark as read")}</button>{/if}
      <button onclick={() => archiveChat(cid)}>{$t($archived.has(cid) ? "Unarchive" : "Archive")}</button>
      {#if groupByChat.get(cid)}
        {@const cg = groupByChat.get(cid)!}
        <button onclick={() => { ctx = null; openGroupId.set(cg.id); }}>{$t("Open group “{name}”", { name: cg.name })}</button>
        <button onclick={() => { removeFromGroup(cid); ctx = null; }}>{$t("Remove from the group")}</button>
      {:else}
        <button onclick={(e) => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); groupPick = groupPick ? null : { x: r.right + 4, y: r.top, id: cid }; }}>{$t("Add to a group…")} ›</button>
      {/if}
      <button onclick={() => { setMuted(cid); ctx = null; }}>{$t($mutedChats.has(cid) ? "Unmute" : "Mute notifications")}</button>
      <button onclick={() => { void selectChat(cid); ctx = null; }}>{$t("Open")}</button>
      {#if $chatLocks[cid]}
        <button onclick={() => { const id = cid; ctx = null; askRemoveLock(id); }}>{$t("Remove the password")}</button>
        {#if $unlocked[cid]}<button onclick={() => { const id = cid; ctx = null; lockNowChat(id); }}>{$t("Lock now")}</button>{/if}
      {:else}
        <button onclick={() => { const id = cid; ctx = null; askSetLock(id); }}>{$t("Set a password…")}</button>
      {/if}
      {#if DESKTOP}<button onclick={() => popOut(cid, $chats.find((x) => x.id === cid)?.name ?? cid)}>{$t("Open in a new window")} <span class="ctx-kbd">Ctrl+click</span></button>{/if}
      {#if !cid.startsWith("grp_") && cid !== "__saved__" && !$chats.find((x) => x.id === cid)?.channel}
        <button class="danger" onclick={() => { setBlocked(cid, !$blocked.has(cid)); showToast(tr($blocked.has(cid) ? "Blocked — their messages won't reach you" : "Unblocked")); ctx = null; }}>{$t($blocked.has(cid) ? "Unblock" : "Block")}</button>
      {/if}
      {#if !cid.startsWith("grp_")}<button class="danger" onclick={() => void deleteChat(cid)}>{$t(cid === "__saved__" ? "Clear history" : "Delete chat")}</button>{/if}
    </div>
  {/if}

  {#if groupPick}
    {@const gp = groupPick}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    {#if !ctx}<div class="ctx-scrim" onclick={() => (groupPick = null)} oncontextmenu={(e) => { e.preventDefault(); groupPick = null; }}></div>{/if}
    <div class="chat-ctx sub" use:keepOnScreen style:left="{gp.x}px" style:top="{gp.y}px" role="menu">
      {#each $chatGroups as cg (cg.id)}
        <button onclick={() => { addToGroup(cg.id, gp.id); groupPick = null; ctx = null; showToast(tr("Added to “{name}”", { name: cg.name })); }}>{cg.emoji ?? "▣"} {cg.name} <span class="ctx-kbd">{cg.chatIds.length}</span></button>
      {/each}
      <button onclick={() => newGroupFor(gp.id)}>＋ {$t("New group…")}</button>
    </div>
  {/if}

  {#if roomsPop}
    {@const g = $groupMap[roomsPop.gid]}
    <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
    <div class="rp-veil" onclick={() => (roomsPop = null)} oncontextmenu={(e) => e.preventDefault()}></div>
    <div class="rp" role="menu" aria-label={$t("Rooms")}
      style:left="{Math.min(roomsPop.x + 8, innerWidth - 268)}px" style:top="{Math.max(8, Math.min(roomsPop.y - 20, innerHeight - 380))}px">
      <div class="rp-title">{g?.title ?? ""}</div>
      {#if popRooms.text.length}<div class="rp-sec">{$t("Chats")}</div>{/if}
      {#each popRooms.text as r (r.id)}
        <button class="rp-row" role="menuitem" onclick={() => goRoom(r)}>
          <span class="rp-ic" style:color={r.color}>{r.emoji ?? "#"}</span>
          <span class="rp-name">{r.name}{#if r.topic}<small>{r.topic}</small>{/if}</span>
          {#if r.readonly}<span class="rp-tag">{$t("read-only")}</span>{/if}
        </button>
      {/each}
      {#if popRooms.voice.length}<div class="rp-sec">{$t("Voice")}</div>{/if}
      {#each popRooms.voice as r (r.id)}
        {@const live = $activeGroupCalls[roomsPop.gid]}
        <button class="rp-row" role="menuitem" onclick={() => goRoom(r)}>
          <span class="rp-ic">{r.emoji ?? "🔊"}</span>
          <span class="rp-name">{r.name}{#if live?.users?.length}<small>{tr("{n} in the room", { n: live.users.length })}</small>{/if}</span>
        </button>
      {/each}
      {#if !popRooms.text.length && !popRooms.voice.length}<div class="rp-empty">{$t("No rooms you can open")}</div>{/if}
    </div>
  {/if}
  {#if peek}
    {@const pc = $chats.find((x) => x.id === peek!.id)}
    {@const pid = peek.id}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="peek-veil" onclick={dismissPeek} oncontextmenu={(e) => e.preventDefault()}>
      <div class="peek" class:grow={peekGrow} onclick={(e) => { e.stopPropagation(); /* empty room beside the menu is the veil too */ if (e.target === e.currentTarget) dismissPeek(); }}>
        <button class="peek-card" onclick={openFromPeek} title={$t("Open")}>
          <div class="peek-head">
            <div class="avatar sz-40" style="--gradient: {pc?.gradient ?? ''}">
              {pc?.letter ?? "?"}
              {#if $avatars[pid]}<ProfileMedia class="ava-img" url={$avatars[pid]} lazy />{/if}
            </div>
            <div class="peek-who">
              <div class="peek-name">{pc?.name ?? pid}</div>
              <div class="peek-st">{peekStatus(pid)}</div>
            </div>
          </div>
          <div class="peek-msgs" bind:this={peekScroll}>
            {#if peek.msgs.length === 0}
              <div class="peek-empty">{$t("No messages yet")}</div>
            {/if}
            {#each peek.msgs as m (m.id)}
              {#if m.kind.type === "system"}
                <div class="peek-sys">{peekText(m)}</div>
              {:else}
                {@const img = peekImage(m)}
                <div class="peek-row" class:mine={isMine(m)}>
                  <div class="peek-bubble" class:pic={!!img}>
                    {#if img && /\.(tgs|webm)$/i.test(m.kind.type === "file" ? m.kind.content.name : "")}<span class="peek-anim"><AnimatedMedia src={img} mime={m.kind.type === "file" && /\.tgs$/i.test(m.kind.content.name) ? "application/x-tgsticker" : "video/webm"} play="auto" /></span>{:else if img}<img src={img} alt="" loading="lazy" />{:else}<span class="peek-txt" class:code={m.kind.type === "code"}>{peekText(m)}</span>{/if}
                    <span class="peek-time">{m.time}</span>
                  </div>
                </div>
              {/if}
            {/each}
          </div>
        </button>
        <div class="peek-menu" role="menu">
          {#if peekFolders}
            {#each $allFolders as f (f.id)}
              {@const fc = $chats.find((x) => x.id === pid)}
              <button onclick={() => toggleInFolder(f, fc, pid)}>{(fc ? folderHas(f, factsOf(fc)) : f.chatIds.includes(pid)) ? "✓ " : ""}{f.emoji ? f.emoji + " " : ""}{f.name}</button>
            {/each}
            <button onclick={() => { peekFolders = false; closePeek(); openFolderManager(); }}>{$t("New folder…")}</button>
            <button onclick={() => (peekFolders = false)}>‹ {$t("Back")}</button>
          {:else if peekGroups}
            {#each $chatGroups as cg (cg.id)}
              <button onclick={() => { if (groupByChat.get(pid)?.id === cg.id) removeFromGroup(pid); else { addToGroup(cg.id, pid); showToast(tr("Added to “{name}”", { name: cg.name })); } peekGroups = false; closePeek(); }}>{groupByChat.get(pid)?.id === cg.id ? "✓ " : ""}{cg.emoji ?? "▣"} {cg.name}</button>
            {/each}
            <button onclick={() => { const id = pid; peekGroups = false; closePeek(); newGroupFor(id); }}>＋ {$t("New group…")}</button>
            <button onclick={() => (peekGroups = false)}>‹ {$t("Back")}</button>
          {:else}
          <button onclick={openFromPeek}>{$t("Open")}</button>
          <button onclick={() => { if ($allFolders.length) peekFolders = true; else { closePeek(); openFolderManager(); } }}>{$t("Add to folder")}</button>
          {#if groupByChat.get(pid)}<button onclick={() => { removeFromGroup(pid); closePeek(); }}>{$t("Remove from the group")}</button>
          {:else}<button onclick={() => { if ($chatGroups.length) peekGroups = true; else { const id = pid; closePeek(); newGroupFor(id); } }}>{$t("Add to a group…")}</button>{/if}
          {#if (pc?.unread ?? 0) > 0 || $markedUnread.has(pid)}<button onclick={() => { markRead(pid); setMarkedUnread(pid, false); closePeek(); }}>{$t("Mark as read")}</button>
          {:else}<button onclick={() => { setMarkedUnread(pid, true); closePeek(); }}>{$t("Mark as unread")}</button>{/if}
          <button onclick={() => { pinChat(pid); closePeek(); }}>{$t($pinnedChats.includes(pid) ? "Unpin" : "Pin to top")}</button>
          <button onclick={() => { setMuted(pid); closePeek(); }}>{$t($mutedChats.has(pid) ? "Unmute" : "Mute notifications")}</button>
          <button onclick={() => { archiveChat(pid); closePeek(); }}>{$t($archived.has(pid) ? "Unarchive" : "Archive")}</button>
          {#if !pid.startsWith("grp_")}<button class="danger" onclick={() => void deleteChat(pid)}>{$t(pid === "__saved__" ? "Clear history" : "Delete chat")}</button>{/if}
          {/if}
        </div>
      </div>
    </div>
  {/if}
  {#if serversOpen}
    <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
    <div class="acc-scrim" onclick={() => { if (!srvBusy) serversOpen = false; }}></div>
    <div class="acc-sheet srv-sheet" role="dialog" aria-label={$t("Server")}>
      <div class="acc-grab"></div>
      <div class="acc-title">{$t("Server")}</div>
      <div class="srv-now">
        <span class="srv-dot" class:ok={$info?.connected}></span>
        <span class="srv-addr">{hostOf($info?.server_url ?? null) || "—"}</span>
        <span class="srv-st">{$info?.connected ? ($ping != null ? `${$ping} ${$t("ms")}` : $t("online")) : $t("Connecting…")}</span>
      </div>
      <div class="srv-pick"><ServerPicker bind:value={srvUrl} inline placeholder="http://…:7777" /></div>
      {#if srvErr}<div class="srv-err">{srvErr}</div>{/if}
      <button class="srv-go" disabled={srvBusy || !srvUrl.trim()} onclick={reconnectTo}>
        {srvBusy ? $t("Connecting…") : $t("Connect to this server")}
      </button>
      <div class="acc-note">{$t("Your account works on every server of the network; switching changes only the route.")}</div>
    </div>
  {/if}
  {#if accountsOpen}
    <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
    <div class="acc-scrim" onpointerdown={() => { if (!switching) accountsOpen = false; }}></div>
    <div class="acc-sheet" role="dialog" aria-label={$t("Accounts")}>
      <div class="acc-grab"></div>
      <div class="acc-title">{$t("Accounts")}</div>
      {#each $accounts as a (a.slot)}
        <div class="acc-row" class:on={a.active}>
          <button class="acc-pick" disabled={switching} onclick={() => { if (a.active) { accountsOpen = false; openProfile(); } else void pickAccount(a.slot); }}>
            <span class="acc-ava">
              {#if a.active && $ownAvatar}<img src={$ownAvatar} alt="" />{:else}{(a.username || "?").charAt(0).toUpperCase()}{/if}
            </span>
            <span class="acc-who">
              <span class="acc-name">{a.username ? "@" + a.username : a.last ? "@" + a.last : $t("Not signed in")}</span>
              <span class="acc-sub">{a.last && !a.registered ? $t("Logged out — its keys are here, tap to sign in") : hostOf(a.server_url) || $t("Sign-in not finished")}</span>
            </span>
            {#if a.active}<span class="acc-tick">{@html icons.check}</span>{/if}
          </button>
          {#if !a.active && !a.registered && !a.last && a.slot}
            <button class="acc-x" onclick={() => forgetAccount(a.slot)} aria-label={$t("Remove")} title={$t("Remove")}>×</button>
          {/if}
        </div>
      {/each}
      <button class="acc-add" disabled={switching || $accountsFull} onclick={() => pickAccount("new")}>
        <span class="acc-plus">+</span>{$accountsFull ? $t("{n} accounts at most", { n: MAX_ACCOUNTS }) : $t("Add account")}
      </button>
      {#if switching}<div class="acc-note">{$t("Opening the account…")}</div>
      {:else}<div class="acc-note">{$t("Each account keeps its own chats on this device. The app restarts to switch.")}</div>{/if}
    </div>
  {/if}
</aside>

<style>
  .mention-badge { flex: none; display: grid; place-items: center; width: 20px; height: 20px; font-size: 14px; font-weight: 750; color: var(--accent); }
  .compact-ping { position: absolute; top: -4px; right: -4px; border-radius: 50%; background: var(--bg-list); }

  .rp-veil { position: fixed; inset: 0; z-index: 140; }
  .rp { position: fixed; z-index: 141; width: 260px; max-height: 70vh; overflow-y: auto; padding: 6px;
    background: color-mix(in srgb, var(--accent) 4%, var(--bg-shell)); border: 1px solid var(--border-strong);
    border-radius: calc(14px * var(--rk, 1)); box-shadow: 0 22px 50px -16px rgba(0,0,0,.7); animation: rp-in .14s ease-out; }
  @keyframes rp-in { from { opacity: 0; transform: scale(.96); } }
  .rp-title { font-weight: 800; font-size: 14px; padding: 6px 8px 4px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rp-sec { font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: .06em; color: var(--fg-dim); padding: 8px 8px 2px; }
  .rp-row { width: 100%; display: flex; align-items: center; gap: 10px; padding: 7px 8px; border: none; background: none; color: var(--fg);
    border-radius: calc(9px * var(--rk, 1)); font: inherit; font-size: 13.5px; text-align: left; cursor: pointer; }
  .rp-row:hover, .rp-row:focus-visible { background: var(--accent-soft); outline: none; }
  .rp-ic { width: 22px; text-align: center; color: var(--fg-muted); font-weight: 700; flex-shrink: 0; }
  .rp-name { flex: 1; min-width: 0; display: flex; flex-direction: column; overflow: hidden; }
  .rp-name small { color: var(--fg-dim); font-size: 11.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rp-tag { font-size: 10.5px; color: var(--fg-dim); border: 1px solid var(--border); border-radius: 6px; padding: 0 5px; }
  .rp-empty { padding: 10px 8px; color: var(--fg-dim); font-size: 13px; }
  .avatar.lk { filter: saturate(0.3); }
  .lk-ic { position: absolute; inset: 0; display: grid; place-items: center; color: rgba(255,255,255,0.9); }
  .lk-ic :global(svg) { width: 18px; height: 18px; }
  /* Selection (hold a row on a phone): Telegram's bar over the header. */
  .sel-bar { position: absolute; top: 0; left: 0; right: 0; z-index: 30; height: 58px; display: flex; align-items: center; gap: 4px;
    /* Solid: it covers the title row (the colour it used isn't a theme colour — the title showed through). */
    padding: 0 8px; background: var(--bg-list); border-bottom: 1px solid var(--border); box-shadow: 0 6px 16px -10px rgba(0,0,0,.6); }
  .sel-n { flex: 1; font-size: 18px; font-weight: 700; color: var(--fg); padding-left: 6px; }
  .sel-btn { width: 44px; height: 44px; display: grid; place-items: center; border: none; background: transparent; color: var(--fg);
    border-radius: calc(12px * var(--rk, 1)); cursor: pointer; }
  .sel-btn:active { background: color-mix(in srgb, var(--fg) 10%, transparent); }
  .sel-btn svg { width: 22px; height: 22px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  /* Telegram's ⋮ menu: a blurred card, icon + label rows. */
  .sel-more { position: absolute; top: 54px; right: 8px; min-width: 220px; display: flex; flex-direction: column; padding: 4px 0;
    background: color-mix(in srgb, var(--bg-surface-2) 94%, transparent); backdrop-filter: blur(18px); -webkit-backdrop-filter: blur(18px);
    border: 1px solid var(--border); border-radius: calc(16px * var(--rk, 1)); box-shadow: 0 14px 36px -12px rgba(0,0,0,.55); }
  .sel-more button { display: flex; align-items: center; gap: 18px; min-height: 48px; padding: 0 20px 0 18px; text-align: left; border: none; background: transparent; color: var(--fg); font: inherit; font-size: 16px; font-weight: 500; }
  .sel-more button:active { background: color-mix(in srgb, var(--fg) 10%, transparent); }
  .sm-ic { width: 22px; height: 22px; flex-shrink: 0; color: var(--fg-muted); display: grid; place-items: center; }
  .sm-ic :global(svg) { width: 22px; height: 22px; }
  .sel-more button:active { background: color-mix(in srgb, var(--fg) 10%, transparent); }
  .chat-item.selected { background: color-mix(in srgb, var(--accent) 16%, transparent); }
  .chat-item.selected .avatar::after { content: "✓"; position: absolute; right: -2px; bottom: -2px; width: 20px; height: 20px; border-radius: 50%;
    display: grid; place-items: center; font-size: 12px; font-weight: 800; color: #fff; background: var(--accent); border: 2px solid var(--bg-list); }
  .lk-blur { filter: blur(3px); letter-spacing: 2px; user-select: none; }
  .lk-prev { color: var(--fg-dim); font-style: italic; }
  .ctx-kbd { float: right; margin-left: 12px; font-size: 11px; color: var(--fg-dim); }
  .chat-item.kb { box-shadow: inset 0 0 0 2px var(--accent); }
  .resize-handle { position: absolute; top: 0; right: -3px; width: 6px; height: 100%; cursor: col-resize; z-index: 6; }
  .resize-handle::after { content: ""; position: absolute; left: 2px; top: 0; bottom: 0; width: 2px; background: transparent; transition: background .2s; }
  .resize-handle:hover::after, .list.resizing .resize-handle::after { background: var(--accent); }
  .list.resizing { user-select: none; }
  .pin-ic { width: 14px; height: 14px; color: var(--fg-dim); flex-shrink: 0; transform: rotate(45deg); }
  .pin-ic svg { width: 100%; height: 100%; }
  .pinned-divider { flex: none; height: 1px; margin: 4px 12px; background: color-mix(in srgb, var(--fg) 19%, transparent); }
  .chat-item.pinned { background: color-mix(in srgb, var(--bg-hover) 50%, transparent); }
  .chat-item.dragging { opacity: .6; transform: scale(.98); cursor: grabbing; }
  .chat-item.drop-before { box-shadow: inset 0 3px 0 var(--accent); }
  .cn-text { overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .muted-ic { display: inline-grid; color: var(--fg-dim); flex-shrink: 0; }
  .muted-ic svg { width: 13px; height: 13px; }
  .arch-slot { overflow: hidden; flex-shrink: 0; }
  .arch-slot.anim { transition: max-height .26s cubic-bezier(.22,1,.36,1); }
  .arch-ic {
    width: 44px; height: 44px; border-radius: 50%; display: grid; place-items: center;
    background: var(--bg-input); color: var(--fg-muted); border: 1px solid var(--border);
  }
  .arch-ic svg { width: 21px; height: 21px; }
  .archive-empty { padding: 18px 14px; color: var(--fg-muted); text-align: center; }
  .arch-back {
    display: flex; align-items: center; gap: 8px; width: 100%; padding: 8px 10px 10px;
    background: none; border: none; color: var(--fg); font: inherit; font-weight: 800; font-size: 14px; cursor: pointer;
  }
  .arch-back svg { width: 18px; height: 18px; color: var(--accent); }
  .arch-back:hover { color: var(--accent); }
  .join-card {
    display: flex; align-items: center; gap: 11px; margin: 4px 6px 8px; padding: 10px;
    border-radius: calc(12px * var(--rk, 1)); border: 1px solid color-mix(in srgb, var(--accent) 35%, transparent);
    background: color-mix(in srgb, var(--accent) 7%, transparent);
  }
  .jc-ava {
    width: 40px; height: 40px; border-radius: var(--ava-r, 50%); flex-shrink: 0; display: grid; place-items: center;
    background: linear-gradient(135deg, var(--accent), var(--accent-2)); color: #06070C; font-weight: 800;
  }
  .jc-body { flex: 1; min-width: 0; }
  .jc-title { font-weight: 700; font-size: 13.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .jc-sub { font-size: 11.5px; color: var(--fg-dim); }
  .jc-btn { border: none; border-radius: calc(8px * var(--rk, 1)); padding: 7px 11px; background: var(--accent); color: #06070C; font: inherit; font-size: 12px; font-weight: 800; cursor: pointer; white-space: nowrap; }
  .jc-done { font-size: 12px; color: var(--fg-muted); font-weight: 700; }
  .ctx-scrim { position: fixed; inset: 0; z-index: 70; }
  .chat-ctx.sub { z-index: 72; }
  /* chat groups */
  .gstack { position: relative; width: 44px; height: 44px; flex-shrink: 0; }
  .gmini { position: absolute; width: 28px; height: 28px; font-size: 11px; border: 2px solid var(--bg-list);
    left: calc(var(--k) * 8px); top: calc(var(--k) * 8px); z-index: calc(3 - var(--k)); }
  .gphoto { object-fit: cover; display: block; }
  .gemo { display: grid; place-items: center; width: 44px; height: 44px; border-radius: calc(14px * var(--rk, 1)); background: var(--bg-input); font-size: 22px; }
  .g-count { flex-shrink: 0; min-width: 18px; padding: 0 6px; height: 17px; border-radius: calc(9px * var(--rk, 1)); font-size: 10.5px; font-weight: 800; line-height: 17px; text-align: center;
    color: var(--fg-muted); background: var(--bg-input); border: 1px solid var(--border); }
  .chat-item.grp .cn-text { font-weight: 700; }
  .g-tag { flex-shrink: 1; min-width: 0; max-width: 46%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding: 1px 7px; border-radius: calc(7px * var(--rk, 1));
    font-size: 10.5px; font-weight: 700; color: var(--accent); background: var(--accent-soft); cursor: pointer; }
  .g-tag:hover { filter: brightness(1.2); }
  /* Peek (hold an avatar) */
  .peek-veil {
    position: fixed; inset: 0; z-index: 90;
    display: grid; place-items: center; padding: 16px;
    background: rgba(0, 0, 0, 0.35);
    backdrop-filter: blur(14px) saturate(1.2); -webkit-backdrop-filter: blur(14px) saturate(1.2);
    animation: peek-fade 0.18s ease-out;
  }
  @keyframes acc-fade { from { opacity: 0; } }
  @keyframes m-spin { to { transform: rotate(360deg); } }
  @keyframes acc-up { from { transform: translateY(40px); opacity: 0; } }
  @keyframes peek-fade { from { opacity: 0; } }
  .peek {
    width: min(420px, 100%); max-height: calc(100vh - 32px);
    display: flex; flex-direction: column; gap: 10px;
    animation: peek-pop 0.26s cubic-bezier(0.2, 0.9, 0.25, 1.12);
  }
  @keyframes peek-pop { from { opacity: 0; transform: scale(0.88); } to { opacity: 1; transform: scale(1); } }
  .chat-badge.mark { min-width: 12px; width: 12px; height: 12px; padding: 0; }
  .peek.grow { animation: peek-grow .24s cubic-bezier(.3,.7,.2,1) forwards; }
  .peek.grow .peek-menu { opacity: 0; transition: opacity .12s; }
  @keyframes peek-grow { to { transform: scale(1.18); opacity: 0; } }
  .peek-card {
    display: flex; flex-direction: column; min-height: 0; flex: 1 1 auto;
    padding: 0; border: 1px solid var(--border-strong); border-radius: calc(18px * var(--rk, 1)); overflow: hidden;
    background: var(--bg-chat, var(--bg-surface)); color: var(--fg); font: inherit; text-align: left; cursor: pointer;
    box-shadow: 0 24px 60px -18px rgba(0, 0, 0, 0.7);
  }
  .peek-head {
    display: flex; align-items: center; gap: 10px; padding: 10px 12px;
    background: color-mix(in srgb, var(--bg-shell) 85%, transparent); border-bottom: 1px solid var(--border);
  }
  .peek-who { min-width: 0; }
  .peek-name { font-weight: 700; font-size: 15px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .peek-st { font-size: 12px; color: var(--fg-dim); }
  .peek-msgs {
    height: min(52vh, 420px); overflow-y: auto; padding: 10px 10px 12px;
    display: flex; flex-direction: column; gap: 4px; scrollbar-width: none;
  }
  .peek-empty, .peek-sys { align-self: center; font-size: 12px; color: var(--fg-dim); padding: 4px 10px; border-radius: calc(10px * var(--rk, 1)); background: var(--bg-input); }
  .peek-empty { margin: auto; }
  .peek-row { display: flex; }
  .peek-row.mine { justify-content: flex-end; }
  .peek-bubble {
    position: relative; max-width: 80%; padding: 6px 10px 6px; border-radius: calc(14px * var(--rk, 1));
    background: var(--bubble-in, var(--bg-surface-2)); font-size: 13.5px; line-height: 1.35;
    display: flex; flex-wrap: wrap; align-items: flex-end; gap: 0 8px;
  }
  .peek-row.mine .peek-bubble { background: var(--bubble-out, color-mix(in srgb, var(--accent) 30%, var(--bg-surface-2))); }
  .peek-bubble.pic { padding: 3px; flex-direction: column; align-items: stretch; }
  .peek-anim { display: block; width: 120px; height: 120px; }
  .peek-bubble.pic img { display: block; max-width: 100%; max-height: 180px; border-radius: calc(11px * var(--rk, 1)); object-fit: cover; }
  .peek-bubble.pic .peek-time { position: absolute; right: 8px; bottom: 6px; padding: 0 5px; border-radius: calc(8px * var(--rk, 1)); background: rgba(0,0,0,0.45); color: #fff; }
  .peek-txt { white-space: pre-wrap; word-break: break-word; display: -webkit-box; -webkit-line-clamp: 8; line-clamp: 8; -webkit-box-orient: vertical; overflow: hidden; }
  .peek-txt.code { font-family: var(--mono, monospace); font-size: 12px; }
  .peek-time { margin-left: auto; font-size: 10.5px; color: var(--fg-dim); }
  .peek-menu {
    align-self: flex-start; min-width: 210px; padding: 5px;
    display: flex; flex-direction: column; gap: 1px;
    background: var(--bg-shell); border: 1px solid var(--border-strong); border-radius: calc(14px * var(--rk, 1));
    box-shadow: 0 18px 44px -14px rgba(0,0,0,0.6);
    animation: peek-pop 0.3s cubic-bezier(0.2, 0.9, 0.25, 1.12) 0.03s both;
  }
  .peek-menu button {
    text-align: left; padding: 11px 14px; border-radius: calc(9px * var(--rk, 1)); border: none; background: transparent;
    color: var(--fg); font: inherit; font-size: 14px; cursor: pointer;
  }
  .peek-menu button:hover { background: var(--accent-soft); color: var(--accent); }
  .chat-ctx {
    position: fixed; z-index: 71; min-width: 180px; padding: 5px;
    background: var(--bg-shell); border: 1px solid var(--border-strong); border-radius: calc(12px * var(--rk, 1));
    box-shadow: 0 18px 44px -14px rgba(0,0,0,0.6); display: flex; flex-direction: column; gap: 2px;
  }
  .chat-ctx button {
    text-align: left; padding: 8px 12px; border-radius: calc(8px * var(--rk, 1)); border: none; background: transparent;
    color: var(--fg); font: inherit; font-size: 13.5px; cursor: pointer;
  }
  .chat-ctx button:hover { background: var(--accent-soft); color: var(--accent); }
  .chat-ctx button.danger, .peek-menu button.danger { color: var(--danger, #FF4D6D); }
  .chat-ctx button.danger:hover, .peek-menu button.danger:hover { background: color-mix(in srgb, var(--danger, #FF4D6D) 14%, transparent); color: var(--danger, #FF4D6D); }
  .chat-preview.activity { color: var(--accent); }
  .act-tag { flex: 0 1 auto; min-width: 0; max-width: 45%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 11px; font-weight: 700; color: var(--accent); padding: 1px 7px; border-radius: 999px; background: color-mix(in srgb, var(--accent) 14%, transparent); margin-left: 4px; }
  /* Compact: avatars only (a server is open). */
  .list.compact .list-header, .list.compact .folder-strip, .list.compact .chat-body,
  .list.compact .resize-handle, .list.compact .join-card { display: none; }
  .list.compact .chats { padding: 6px 0; scrollbar-width: none; }
  .list.compact .chat-item { position: relative; justify-content: center; padding: 6px 0; margin: 2px 8px; border-radius: calc(16px * var(--rk, 1)); }
  .list.compact .chat-item.active { margin: 2px 0 2px 8px; width: auto; border-radius: 16px 0 0 16px; }
  .compact-expand { margin: 12px auto 4px; width: 44px; height: 36px; border-radius: calc(12px * var(--rk, 1)); border: 1px solid var(--border); background: var(--bg-input); color: var(--fg-muted); cursor: pointer; display: grid; place-items: center; flex-shrink: 0; transition: color .15s, border-color .15s; }
  .compact-expand:hover { color: var(--accent); border-color: color-mix(in srgb, var(--accent) 40%, transparent); }
  .compact-expand svg { width: 18px; height: 18px; }
  .collapse-btn { width: 30px; height: 36px; flex-shrink: 0; border: none; border-radius: calc(10px * var(--rk, 1)); background: none; color: var(--fg-muted); cursor: pointer; display: grid; place-items: center; }
  .collapse-btn:hover { background: var(--bg-hover); color: var(--accent); }
  .collapse-btn svg { width: 16px; height: 16px; }
  .cmp-badge { position: absolute; right: -4px; bottom: -4px; z-index: 2; min-width: 18px; height: 18px; padding: 0 5px; box-sizing: border-box; border-radius: calc(9px * var(--rk, 1)); background: #F23F43; color: #fff; font-size: 11px; font-weight: 800; line-height: 18px; text-align: center; border: 2px solid var(--bg-list); }
  .cmp-badge.muted { background: var(--fg-dim); }
  .list {
    position: relative;
    background: var(--bg-list);
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .list-header {
    container-type: inline-size;
    padding: 14px 14px 10px;
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .mobile-menu-trigger { display: none; }
  .mobile-story-slot { display: none; }
  .search-x { flex: none; width: 22px; height: 22px; display: grid; place-items: center; padding: 0; border: none; border-radius: 50%; background: color-mix(in srgb, var(--fg) 10%, transparent); color: var(--fg-muted); cursor: pointer; }
  .search-x:hover { color: var(--fg); background: color-mix(in srgb, var(--fg) 18%, transparent); }
  .search-x svg { width: 12px; height: 12px; }
  .chats.home > :not(.search-home) { display: none !important; }
  .search-home { display: flex; flex-direction: column; padding: 4px 2px 12px; }
  .sh-title { font-size: 12px; font-weight: 700; color: var(--fg-muted); padding: 10px 10px 6px; }
  .sh-row { display: flex; align-items: center; justify-content: space-between; background: color-mix(in srgb, var(--fg) 4%, transparent); border-radius: calc(8px * var(--rk, 1)); }
  .sh-clear { border: none; background: none; color: var(--fg-muted); font: inherit; font-size: 12px; font-weight: 600; cursor: pointer; padding: 0; }
  .sh-clear:hover { color: var(--accent); }
  .sh-freq { display: flex; gap: 6px; overflow-x: auto; scrollbar-width: none; padding: 2px 6px 8px; }
  .sh-person { flex: 0 0 auto; width: 64px; display: flex; flex-direction: column; align-items: center; gap: 5px; border: none; background: none; color: var(--fg); cursor: pointer; padding: 4px 0; border-radius: calc(10px * var(--rk, 1)); }
  .sh-person:hover { background: var(--bg-hover); }
  .sh-name { font-size: 11.5px; max-width: 60px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sh-recent { display: flex; align-items: center; gap: 10px; width: 100%; padding: 7px 10px; border: none; background: none; color: var(--fg); text-align: left; cursor: pointer; border-radius: calc(10px * var(--rk, 1)); }
  .sh-recent:hover { background: var(--bg-hover); }
  .sh-txt { display: flex; flex-direction: column; min-width: 0; }
  .sh-txt b { font-size: 14px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sh-txt span { font-size: 12px; color: var(--fg-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .search {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: calc(10px * var(--rk, 1));
    transition: border-color 0.15s ease, box-shadow 0.15s ease;
  }
  .search:focus-within {
    border-color: var(--accent-soft);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .search :global(svg) { width: 15px; height: 15px; color: var(--fg-dim); flex-shrink: 0; }
  .search input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    color: var(--fg);
    font-family: inherit;
    font-size: 13.5px;
    min-width: 0;
  }
  .search input::placeholder { color: var(--fg-dim); }
  .search-kbd {
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--fg-dim);
    background: rgba(255,255,255,0.04);
    padding: 2px 5px;
    border-radius: calc(4px * var(--rk, 1));
    border: 1px solid var(--border);
  }
  .plus-wrap { position: relative; flex-shrink: 0; }
  .desktop-compose { z-index: 35; }
  .compact-compose { align-self: center; padding: 6px 0; }
  .desktop-compose .plus-pop { left: 0; right: auto; }
  .desktop-compose .plus-btn {
    width: 42px; height: 36px; border-radius: calc(18px * var(--rk, 1)); background: var(--bg-input); color: var(--fg-muted);
    border: 1px solid var(--border); box-shadow: none;
  }
  .desktop-compose .plus-btn:hover, .desktop-compose .plus-btn[aria-expanded="true"] {
    background: var(--accent-soft); color: var(--accent); box-shadow: none;
  }
  .plus-pop {
    position: absolute; top: 42px; right: 0; z-index: 40;
    background: var(--bg-shell); border: 1px solid var(--border-strong);
    border-radius: calc(12px * var(--rk, 1)); padding: 5px; min-width: 160px;
    box-shadow: 0 18px 44px -14px rgba(0,0,0,0.6);
    display: flex; flex-direction: column; gap: 2px;
  }
  .plus-pop button {
    text-align: left; padding: 9px 12px; border-radius: calc(8px * var(--rk, 1)); border: none;
    background: transparent; color: var(--fg); font: inherit; font-size: 13.5px; font-weight: 500; cursor: pointer;
  }
  .plus-pop button:hover { background: var(--accent-soft); color: var(--accent); }
  .plus-scrim { position: fixed; inset: 0; z-index: 30; border: 0; background: transparent; cursor: default; }
  .drawer + .plus-scrim { background: #0006; }
  .plus-pop.drawer { position: fixed; inset: 0 auto 0 0; z-index: 200; width: min(310px, 86vw); min-width: 0; box-sizing: border-box; overflow-y: auto;
    padding: calc(8px + var(--sat, env(safe-area-inset-top, 0px))) 10px calc(12px + var(--sab, env(safe-area-inset-bottom, 0px)));
    border-radius: 0 calc(18px * var(--rk, 1)) calc(18px * var(--rk, 1)) 0; }
  .plus-pop.drawer > button { min-height: 44px; }
  .drawer-head { display: flex; flex-direction: column; align-items: stretch; padding-bottom: 12px; border-bottom: 1px solid var(--border); margin-bottom: 8px; }
  .drawer-head > button:first-child { align-self: flex-end; font-size: 22px; }
  .drawer-head .drawer-profile { display: flex; flex-direction: column; gap: 4px; font-size: 18px; font-weight: 700; }
  .drawer-profile small { color: var(--fg-muted); font-size: 13px; font-weight: 400; }
  .drawer + .plus-scrim { z-index: 199; background: color-mix(in srgb, var(--bg-shell) 55%, transparent); }
  .plus-btn {
    width: 34px; height: 34px;
    display: grid; place-items: center;
    background: linear-gradient(135deg, var(--accent) 0%, var(--accent-2) 100%);
    color: #06070C;
    border: none;
    border-radius: calc(10px * var(--rk, 1));
    cursor: pointer;
    flex-shrink: 0;
    box-shadow: 0 4px 14px -6px var(--accent-glow);
    transition: background-color 160ms ease, color 160ms ease, transform 180ms var(--ease-out);
  }
  .plus-btn:hover {
    transform: translateY(-1px);
    box-shadow: 0 6px 18px -4px var(--accent-glow);
  }
  .plus-glyph { width: 18px; height: 18px; display: block; }
  .search input { min-width: 0; }
  @container (max-width: 300px) { .search-kbd { display: none; } }

  /* "Start chat with …" row shown at the top of the list when the
     search term doesn't match an existing chat. One click opens the
     new-chat dialog with the typed name pre-filled. */
  .dir-head {
    font-size: 10.5px;
    font-weight: 700;
    color: var(--fg-dim);
    text-transform: uppercase;
    letter-spacing: 0.08em;
    padding: 8px 12px 4px;
  }
  .dir-row {
    display: grid;
    grid-template-columns: 36px 1fr auto;
    gap: 11px;
    align-items: center;
    width: calc(100% - 12px);
    margin: 0 6px 2px;
    padding: 8px 10px;
    border-radius: calc(10px * var(--rk, 1));
    background: transparent;
    border: none;
    text-align: left;
    color: inherit;
    cursor: pointer;
  }
  .dir-row:hover { background: var(--bg-hover); }
  .dir-avatar {
    width: 36px; height: 36px;
    border-radius: var(--ava-r, 50%);
    background: linear-gradient(135deg, var(--accent), var(--accent-2));
    display: grid; place-items: center;
    font-weight: 800; font-size: 14px; color: #06070C;
  }
  .dir-body { min-width: 0; }
  .dir-name { font-weight: 600; font-size: 13.5px; display: flex; align-items: center; gap: 6px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .bot-tag { font-size: 9px; font-weight: 800; background: var(--accent-soft); color: var(--accent); padding: 1px 5px; border-radius: calc(4px * var(--rk, 1)); letter-spacing: 0.05em; }
  .dir-sub { font-size: 11.5px; color: var(--fg-dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dir-go { font-size: 20px; font-weight: 700; color: var(--accent); padding-right: 6px; }

  .start-row {
    display: grid;
    grid-template-columns: 44px 1fr;
    gap: 12px;
    padding: 10px 10px;
    margin: 4px 6px 8px;
    border-radius: calc(10px * var(--rk, 1));
    cursor: pointer;
    background: linear-gradient(135deg, color-mix(in srgb, var(--accent) 8%, transparent), color-mix(in srgb, var(--accent-2) 6%, transparent));
    border: 1px dashed color-mix(in srgb, var(--accent) 35%, transparent);
    text-align: left;
    color: var(--fg);
    width: calc(100% - 12px);
    transition: all 0.12s ease;
    align-items: center;
  }
  .start-row:hover {
    background: linear-gradient(135deg, color-mix(in srgb, var(--accent) 14%, transparent), color-mix(in srgb, var(--accent-2) 10%, transparent));
    border-style: solid;
  }
  .start-icon {
    width: 44px; height: 44px;
    border-radius: calc(12px * var(--rk, 1));
    background: linear-gradient(135deg, var(--accent) 0%, var(--accent-2) 100%);
    color: #06070C;
    display: grid; place-items: center;
    flex-shrink: 0;
  }
  .start-icon :global(svg) { width: 18px; height: 18px; }
  .start-title { font-size: 13.5px; font-weight: 500; color: var(--fg); }
  .start-title :global(b) { color: var(--accent); }
  .start-sub   { font-size: 11.5px; color: var(--fg-dim); margin-top: 2px; }

  /* Folder strip (Telegram-style) */
  .folder-strip {
    box-sizing: border-box; display: flex; align-items: center; gap: 4px;
    padding: 0 10px 8px;
    min-width: 0; max-width: 100%; overflow-x: auto; overflow-y: hidden; touch-action: pan-x; overscroll-behavior-x: contain;
    border-bottom: 1px solid var(--border);
  }
  .folder-strip.empty-strip { padding-bottom: 8px; }
  .folder-tab {
    display: inline-flex; align-items: center; gap: 5px;
    padding: 5px 12px; border-radius: 100px;
    background: transparent; border: 1px solid transparent;
    color: var(--fg-muted); font-size: 12.5px; font-weight: 600;
    cursor: pointer; flex-shrink: 0; white-space: nowrap;
  }
  .folder-tab:hover { color: var(--fg); background: var(--bg-hover); }
  .folder-tab.active { color: var(--accent); background: var(--accent-soft); border-color: color-mix(in srgb, var(--accent) 25%, transparent); }
  /* Chips: the open folder is a notebook tab like the open chat — it runs down
     into the strip's bottom line, which takes the accent (drawn as a background:
     the strip scrolls, and a border would sit outside the tab's reach). */
  .folder-strip:not(.fs-pills):not(.fs-text) {
    --tab: color-mix(in srgb, var(--accent) 15%, var(--bg-list));
    border-bottom: none;
    background: linear-gradient(color-mix(in srgb, var(--accent) 42%, var(--border)), color-mix(in srgb, var(--accent) 42%, var(--border))) bottom / 100% 1px no-repeat;
  }
  .folder-strip:not(.fs-pills):not(.fs-text) .folder-tab.active {
    position: relative;
    background: var(--tab); border-color: transparent;
    padding-bottom: 13px; margin-bottom: -8px;
    border-radius: calc(12px * var(--rk, 1)) calc(12px * var(--rk, 1)) 0 0;
  }
  .folder-strip:not(.fs-pills):not(.fs-text) .folder-tab.active::before,
  .folder-strip:not(.fs-pills):not(.fs-text) .folder-tab.active::after {
    content: ""; position: absolute; bottom: 0; width: 10px; height: 10px; pointer-events: none;
  }
  .folder-strip:not(.fs-pills):not(.fs-text) .folder-tab.active::before { left: -10px; background: radial-gradient(circle at 0 0, transparent 9.5px, var(--tab) 10px); }
  .folder-strip:not(.fs-pills):not(.fs-text) .folder-tab.active::after { right: -10px; background: radial-gradient(circle at 100% 0, transparent 9.5px, var(--tab) 10px); }
  .ft-emoji { margin-right: 4px; }
  /* exteraGram's tab styles: round pills, or just words with an underline. */
  .folder-strip.fs-pills .folder-tab { border-radius: 999px; }
  .folder-strip.fs-text .folder-tab { background: transparent; border-color: transparent; border-radius: 0; padding-left: 6px; padding-right: 6px; box-shadow: inset 0 -2px 0 transparent; }
  .folder-strip.fs-text .folder-tab.active { background: transparent; border-color: transparent; box-shadow: inset 0 -2.5px 0 var(--accent); }
  /* Stories strip. */
  .stories-wrap { overflow: hidden; flex-shrink: 0; }
  .stories-wrap { position: relative; z-index: 3; will-change: height; }
  /* While it opens or folds the circles travel to/from the header: nothing clips them. */
  .stories-wrap.flying, .stories-wrap.flying .stories { overflow: visible; }
  .stories-wrap.anim { transition: height .3s cubic-bezier(.2,.9,.25,1), --p .3s cubic-bezier(.2,.9,.25,1); }
  .stories { display: flex; gap: 14px; padding: 6px 12px 10px; height: 96px; box-sizing: border-box; overflow-x: auto; scrollbar-width: none; overflow-y: visible; }
  /* Each circle flies from the stack (--dx/--dy, set from the layout) and
     grows as the strip opens; the names fade in last. */
  .stories .st-item { transform: translate(calc(var(--dx, 0px) * (1 - var(--p, 1))), calc(var(--dy, 0px) * (1 - var(--p, 1)))) scale(calc(.45 + .55 * var(--p, 1)));
    transform-origin: 50% 31px; will-change: transform; }
  .stories .st-item:nth-child(n + 4) { opacity: var(--p, 1); }
  .stories .st-nm { opacity: calc(var(--p, 1) * 2 - 1); }
  .st-stack.gone { pointer-events: none; max-width: 0; padding: 0; margin: 0 -9px 0 0; }
  .m-title .st-stack:not(.gone) { max-width: 62px; }
  .stories::-webkit-scrollbar { display: none; }
  .st-item.hid { opacity: .45; }
  .st-ava.ring.mine { background: var(--accent); }
  .st-ava.ring.close { background: conic-gradient(from 210deg, #34C759, #9BE15D, #34C759); }
  /* The folded strip: up to three small avatars, overlapping (Telegram). */
  .st-stack { display: flex; align-items: center; flex-shrink: 0; border: none; background: transparent; padding: 0 4px; cursor: pointer; height: 34px; max-width: 90px; overflow: hidden;
    transition: opacity .2s, max-width .3s cubic-bezier(.2,.9,.25,1), padding .3s, margin .3s; }
  .st-stack .ss { width: 26px; height: 26px; border-radius: var(--ava-r, 50%); display: grid; place-items: center; margin-left: -9px; box-sizing: border-box;
    background: var(--gradient, var(--bg-surface-2)) center / cover; color: rgba(6,7,12,.85); font: 800 11px var(--font-ui, inherit);
    box-shadow: 0 0 0 2px var(--bg-list), 0 0 0 3.5px var(--accent); }
  .st-stack .ss:first-child { margin-left: 0; }
  .st-stack .ss.seen { box-shadow: 0 0 0 2px var(--bg-list), 0 0 0 3.5px var(--border-strong); }
  .st-stack:hover .ss { filter: brightness(1.08); }
  .ghost-on { flex-shrink: 0; width: 30px; height: 30px; border-radius: calc(10px * var(--rk, 1)); border: none; display: grid; place-items: center; cursor: pointer;
    background: color-mix(in srgb, #5E5CE6 22%, transparent); color: #8F8DFF; }
  .ghost-on svg { width: 18px; height: 18px; }
  .st-item { position: relative; display: flex; flex-direction: column; align-items: center; gap: 4px; width: 62px; flex-shrink: 0; }
  .st-ava { position: relative; width: 58px; height: 58px; border-radius: var(--ava-r, 50%); border: none; padding: 3px; background: transparent; cursor: pointer; }
  .st-ava.ring { background: conic-gradient(from 210deg, var(--accent), var(--accent-2), var(--accent)); }
  .st-ava.ring.seen { background: var(--border-strong); }
  .st-pic { display: grid; place-items: center; width: 100%; height: 100%; box-sizing: border-box; border-radius: var(--ava-r, 50%); border: 2.5px solid var(--bg-list);
    background: var(--gradient, var(--bg-surface-2)) center / cover; color: rgba(6,7,12,.85); font: 800 19px var(--font-ui, inherit); }
  .st-ava:not(.ring) .st-pic { border-color: transparent; }
  .st-plus { position: absolute; right: -1px; bottom: -1px; width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; background: var(--accent); color: #06070c;
    font: 800 15px/1 var(--font-ui, inherit); border: 2px solid var(--bg-list); }
  .st-nm { max-width: 62px; font-size: 11.5px; color: var(--fg-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .st-menu { position: absolute; top: 66px; left: 0; z-index: 20; min-width: 160px; padding: 5px; border-radius: calc(12px * var(--rk, 1)); background: var(--bg-surface); border: 1px solid var(--border-strong);
    box-shadow: 0 14px 30px -12px rgba(0,0,0,.8); display: flex; flex-direction: column; }
  .st-menu button { padding: 9px 12px; border: none; background: transparent; color: var(--fg); text-align: left; font: 500 14px var(--font-ui, inherit); border-radius: calc(8px * var(--rk, 1)); cursor: pointer; }
  .st-menu button:hover { background: var(--bg-hover); }
  /* Unseen story: a ring in the theme colour around the avatar (Telegram). */
  .avatar.story-ring { box-shadow: 0 0 0 2px var(--bg-list), 0 0 0 4px var(--accent); cursor: pointer; }
  .avatar.story-ring.story-seen { box-shadow: 0 0 0 2px var(--bg-list), 0 0 0 4px var(--border-strong); }
  .avatar.story-ring.story-close { box-shadow: 0 0 0 2px var(--bg-list), 0 0 0 4px #34C759; }
  /* Phones: the pencil (Telegram) above the bottom bar; it unfolds upwards. */
  .fab-wrap { position: fixed; right: calc(16px + env(safe-area-inset-right, 0px)); bottom: calc(14px + var(--sab, env(safe-area-inset-bottom, 0px))); z-index: 60; width: 56px; display: flex; flex-direction: column; align-items: center; gap: 12px; }
  :global(body.chat-open) .fab-wrap, :global(body.chat-open) .fab-veil { display: none; }
  /* Camera, menu and pencil share one vertical axis (their centres line up,
     open or closed — the camera used to sit 5 px off the open menu). */
  .fab-cam { position: relative; z-index: 1; box-sizing: border-box; padding: 0; width: 44px; height: 44px; border-radius: 50%; border: 1px solid var(--border-strong); display: grid; place-items: center; cursor: pointer;
    background: linear-gradient(var(--bg-surface), var(--bg-surface)), #0d0f16; color: var(--fg); box-shadow: 0 8px 20px -10px rgba(0,0,0,.6); animation: fab-cam-in .22s cubic-bezier(.2,.9,.3,1.2); }
  .fab-cam svg { width: 21px; height: 21px; }
  @keyframes fab-cam-in { from { transform: scale(.4) translateY(20px); opacity: 0; } }
  .fab { box-sizing: border-box; padding: 0; width: 56px; height: 56px; border-radius: 50%; border: none; display: grid; place-items: center; color: #06070c;
    background: linear-gradient(135deg, var(--accent), var(--accent-2)); box-shadow: 0 12px 28px -10px var(--accent-glow), 0 2px 6px rgba(0,0,0,.3);
    transition: transform 135ms ease-out; }
  .fab svg { width: 24px; height: 24px; transition: transform .25s ease; }
  .fab:active { transform: scale(.94); transition-duration: 50ms; }
  /* Open: the pencil turns, the line it writes on stays put. */
  .fab .fab-pen { transform-box: fill-box; transform-origin: center; transition: transform .25s cubic-bezier(.3,1.3,.5,1); }
  /* Open: the pencil turns into × (a turned pencil read as an "L"). */
  .fab .fab-x, .fab .fab-p { animation: fab-turn var(--motion-quick) var(--ease-out); }
  @keyframes fab-turn { from { transform: rotate(-24deg) scale(.9); opacity: .6; } }
  /* The tab bar slid away while scrolling: the buttons take its place. */
  .fab-wrap { transition: transform var(--motion-screen) var(--ease-out); }
  .fab-veil { position: fixed; inset: 0; z-index: 59; background: rgba(0,0,0,.55); }
  /* The menu floats above the compose button without changing its layout. */
  .fab-panel { position: absolute; bottom: 68px; right: 0; width: 56px; }
  .fab-items { position: relative; box-sizing: border-box; width: 56px; flex: none; display: flex; flex-direction: column; padding: 4px; border-radius: calc(26px * var(--rk, 1));
    /* Solid, whatever the theme's transparency: the list must not show through. */
    background: var(--bg-shell);
    border: 1px solid var(--border-strong); box-shadow: 0 4px 12px #0003; touch-action: none; user-select: none; -webkit-user-select: none; }
  .fab-thumb { position: absolute; box-sizing: border-box; left: 4px; top: 4px; width: 46px; height: 46px; border-radius: calc(21px * var(--rk, 1));
    background: color-mix(in srgb, var(--accent) 18%, transparent); border: 1px solid color-mix(in srgb, var(--accent) 45%, transparent);
    opacity: 0; transition: transform .24s cubic-bezier(.3,1.3,.5,1), opacity .15s ease; pointer-events: none; }
  .fab-thumb.on { opacity: 1; }
  .fab-item { position: relative; box-sizing: border-box; flex: none; width: 46px; height: 46px; display: grid; place-items: center; border: none; background: transparent; padding: 0; color: var(--fg-muted);
    transition: color .12s ease, transform .12s ease; }
  .fab-item svg { width: 22px; height: 22px; }
  .fab-item.sel { color: var(--accent); }
  /* Keep labels in the same hit target as the icon when sliding across rows. */
  .fab-panel .fab-items { border-radius:calc(29px * var(--rk, 1)); }
  .fab-panel .fab-thumb { border-radius:calc(23px * var(--rk, 1)); }
  .fab-panel .fab-item { border-radius:calc(23px * var(--rk, 1)); }
  .fab-item span {
    position:absolute; right:calc(100% + 16px); top:50%; transform:translateY(-50%);
    padding:8px 13px; max-width:calc(100vw - 115px); white-space:nowrap;
    overflow:hidden; text-overflow:ellipsis; border-radius:calc(19px * var(--rk, 1));
    border:1px solid var(--border-strong); background:var(--bg-shell); color:var(--fg);
    font:600 14px/20px var(--font-ui, system-ui); transition:color 110ms ease-out;
  }
  .fab-item.sel span, .fab-item:active span { color:var(--accent); border-color:currentColor; }
  @media (max-height: 410px) {
    .fab-wrap.open .fab-cam-wrap { visibility:hidden; }
    .fab-panel { max-height:calc(100dvh - 96px - var(--sat,0px) - var(--sab,0px));
      overflow-y:auto; overflow-x:hidden; width:calc(100vw - 36px - env(safe-area-inset-right, 0px)); display:flex; justify-content:flex-end; scrollbar-width:none; }
    .fab-panel .fab-items { height:max-content; touch-action:pan-y; }
    .fab-panel::-webkit-scrollbar { display:none; }
  }
  .fab-item svg { flex:none; }
  .fab-label { position: absolute; right: calc(100% + 10px); transform: translateY(-50%); white-space: nowrap; padding: 7px 12px;
    border-radius: calc(12px * var(--rk, 1)); background: var(--bg-surface); border: 1px solid var(--border-strong); box-shadow: 0 8px 20px -10px rgba(0,0,0,.7);
    color: var(--fg-muted); font: 600 14.5px var(--font-ui, inherit); cursor: pointer;
    transition: color .15s ease, border-color .15s ease; }
  .fab-label:active { color: var(--fg); border-color: color-mix(in srgb, var(--accent) 55%, var(--border-strong)); }
  .fab-cam-wrap { position: relative; transition: transform var(--motion-screen) var(--ease-out); }
  .fab-wrap.open .fab-cam-wrap { transform: translateY(calc(-1 * (var(--fab-menu-height) + 12px))); }
  .fab-label.cam-label { top: 50%; right:calc(100% + 17px); max-width:calc(100vw - 115px); overflow:hidden; text-overflow:ellipsis; border-radius:calc(19px * var(--rk, 1)); animation: aq-fade var(--motion-quick) var(--ease-out); }
  .fab-label.sel { color: var(--fg); border-color: color-mix(in srgb, var(--accent) 55%, var(--border-strong)); }
  .bot-open { flex-shrink: 0; max-width: 90px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding: 3px 11px; border-radius: calc(12px * var(--rk, 1));
    background: var(--accent); color: #06070c; font-size: 12px; font-weight: 700; cursor: pointer; transition: transform .12s ease, filter .12s ease; }
  .bot-open:hover { filter: brightness(1.08); }
  .bot-open:active { transform: scale(.94); }
  .ftags { display: flex; gap: 4px; margin-top: 3px; min-width: 0; overflow: hidden; }
  .ftag { font-size: calc(10.5px * var(--font-scale, 1)); font-weight: 700; line-height: 1; padding: 2px 6px 3px; border-radius: calc(5px * var(--rk, 1)); white-space: nowrap;
    color: var(--fc); background: color-mix(in srgb, var(--fc) 16%, transparent); max-width: 110px; overflow: hidden; text-overflow: ellipsis; }
  .ft-count {
    font-size: 10px; font-variant-numeric: tabular-nums;
    background: var(--bg-input); color: var(--fg-dim);
    border-radius: 100px; padding: 0 5px;
  }
  .folder-tab.active .ft-count { background: color-mix(in srgb, var(--accent) 20%, transparent); color: var(--accent); }
  .folder-edit {
    flex-shrink: 0;
    padding: 5px 10px; border-radius: 100px;
    background: transparent; border: 1px dashed var(--border-strong);
    color: var(--fg-dim); font-size: 12px; font-weight: 600; cursor: pointer;
    white-space: nowrap;
  }
  .folder-edit:hover { color: var(--accent); border-color: var(--accent-soft); }

  .chats {
    flex: 1;
    overflow-y: auto;
    padding: 4px 6px 6px;
  }

  .chat-item {
    display: grid;
    grid-template-columns: 44px 1fr;
    gap: 12px;
    padding: 10px 10px;
    border-radius: calc(10px * var(--rk, 1));
    cursor: pointer;
    transition: background-color 0.2s var(--ease-out, ease), box-shadow 0.25s var(--ease-out, ease), transform 0.2s var(--ease-out, ease);
    align-items: center;
    min-width: 0;
    width: 100%;
    background: transparent;
    border: none;
    text-align: left;
    color: inherit;
  }
  .chat-item:hover { background: var(--bg-hover); }
  /* The open chat is a notebook tab: its row runs into the list's edge,
     which becomes the spine the chat panel hangs on. */
  .list { --tab: color-mix(in srgb, var(--accent) 15%, var(--bg-list)); }
  .list.has-active { border-right-color: color-mix(in srgb, var(--accent) 42%, var(--border)); }
  .chat-item.active {
    position: relative; z-index: 1;
    background: var(--tab);
    box-shadow: 6px 0 var(--tab);
    border-radius: 12px 0 0 12px;
  }
  .chat-item.active::before, .chat-item.active::after {
    content: ""; position: absolute; right: 0; width: 12px; height: 12px; pointer-events: none;
  }
  .chat-item.active::before { top: -12px; background: radial-gradient(circle at 0 0, transparent 11.5px, var(--tab) 12px); }
  .chat-item.active::after { bottom: -12px; background: radial-gradient(circle at 0 100%, transparent 11.5px, var(--tab) 12px); }
  .chat-body { min-width: 0; }
  .chat-row-1 {
    display: flex; align-items: center; gap: 6px;
    justify-content: space-between;
  }
  .chat-name {
    font-weight: 600;
    font-size: calc(14.5px * var(--font-scale, 1));
    color: var(--fg);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .chat-time { font-size: 11.5px; color: var(--fg-dim); flex-shrink: 0; font-variant-numeric: tabular-nums; }
  .chat-item.active .chat-time { color: var(--accent); }
  /* Who wrote the last message in a group (Telegram). */
  .from-prefix { color: var(--fg); font-weight: 600; flex-shrink: 0; max-width: 45%; overflow: hidden; text-overflow: ellipsis; }
  .pv-t { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .type-ic { display: inline-grid; place-items: center; width: 15px; height: 15px; flex-shrink: 0; color: var(--fg-muted); margin-right: 1px; }
  .type-ic svg { width: 15px; height: 15px; }
  .chat-item.active .type-ic { color: currentColor; }
  /* Three lines (Settings → Appearance → Chat list): the sender on a line of
     its own, two lines of text — in the same row height and avatar size as
     two lines: the lines get tighter, the row doesn't grow. */
  .list.lines3 .chat-item { padding-top: 8px; padding-bottom: 8px; }
  .list.lines3 .chat-name { line-height: 1.2; }
  .list.lines3 .chat-row-2 { align-items: flex-start; margin-top: 1px; }
  .list.lines3 .chat-preview { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; white-space: normal;
    font-size: calc(12.5px * var(--font-scale, 1)); line-height: 1.18; overflow-wrap: anywhere; }
  .list.lines3 .chat-preview .from-prefix { display: block; max-width: none; white-space: nowrap; }
  .list.lines3 .chat-preview .from-prefix i { display: none; }
  .list.lines3 .chat-preview:has(.from-prefix) { -webkit-line-clamp: 2; line-clamp: 2; }
  .list.lines3 .chat-badge, .list.lines3 .pin-ic { margin-top: 2px; }
  .from-prefix i { font-style: normal; }
  .chat-row-2 {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 3px;
    justify-content: space-between;
  }
  .chat-preview {
    font-size: calc(13px * var(--font-scale, 1));
    color: var(--fg-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
    flex: 1;
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .lock-mini { display: inline-flex; align-items: center; }
  .lock-mini :global(svg) { width: 11px; height: 11px; color: var(--accent); opacity: 0.7; flex-shrink: 0; }
  .me-prefix { color: var(--fg-dim); flex-shrink: 0; }
  .chat-preview.typing { color: var(--accent); }
  .chat-badge {
    background: var(--accent);
    color: #06070C;
    font-weight: 700;
    font-size: 11px;
    padding: 2px 7px;
    border-radius: calc(10px * var(--rk, 1));
    min-width: 18px;
    text-align: center;
    box-shadow: 0 0 12px -2px var(--accent-glow);
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }
  .chat-badge.muted {
    background: var(--fg-dim);
    color: var(--fg);
    box-shadow: none;
  }

  .session-info {
    padding: 10px 14px;
    border-top: 1px solid var(--border);
    background: rgba(0,0,0,0.15);
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 11.5px;
    color: var(--fg-dim);
  }
  .session-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .session-fp {
    font-family: var(--font-mono);
    color: var(--fg-muted);
    letter-spacing: 0.02em;
  }
  .copy-fp {
    background: transparent;
    border: none;
    color: var(--fg-dim);
    cursor: pointer;
    padding: 2px;
    display: grid; place-items: center;
    border-radius: calc(4px * var(--rk, 1));
  }
  .copy-fp:hover { color: var(--accent); background: var(--bg-hover); }
  .copy-fp :global(svg) { width: 12px; height: 12px; }
  .accent-dot {
    width: 6px; height: 6px; border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 6px var(--accent-glow);
    display: inline-block;
    margin-right: 4px;
    animation: pulse 2s ease-in-out infinite;
  }
  @keyframes pulse {
    0%, 100% { opacity: 1; transform: scale(1); }
    50%      { opacity: 0.5; transform: scale(0.85); }
  }
  .verified-badge :global(svg) { width: 13px; height: 13px; color: var(--accent); filter: drop-shadow(0 0 4px var(--accent-glow)); }
  @media (max-width: 720px) { .search-kbd { display: none; } }

  /* ---- Phones: the main page as in the new Telegram ---- */
  .m-title, .acc-scrim, .acc-sheet { display: none; }
  @media (max-width: 720px) {
    /* One column: no edge between the list and a chat beside it (it showed
       as a teal line down the right side once a chat had been opened). */
    .list, .list.has-active { border-right: none; }
    .m-title { display: flex; align-items: center; gap: 9px; padding: 10px 10px 6px 16px; }
    .m-me { width: 30px; height: 30px; flex-shrink: 0; border-radius: 50%; border: none; padding: 0; overflow: hidden; position: relative;
      display: grid; place-items: center; font-weight: 800; font-size: 13px; color: #06070c;
      background: linear-gradient(135deg, var(--accent), var(--accent-2)); touch-action: manipulation;
      -webkit-touch-callout: none; user-select: none; -webkit-user-select: none; }
    .m-me img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; pointer-events: none; }
    .m-net { flex-shrink: 0; display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; border: none; cursor: pointer;
      font: 700 11px var(--font-ui); font-variant-numeric: tabular-nums; color: var(--online, #35D399);
      padding: 2px 8px; border-radius: calc(9px * var(--rk, 1)); background: color-mix(in srgb, currentColor 13%, transparent); align-self: center; }
    .m-net.slow { color: #F0B232; }
    .m-net.bad { color: var(--danger, #FF4D6D); }
    .m-net.off { color: var(--fg-muted); font-weight: 600; }
    .m-off-link { font-size: 10px; font-weight: 800; letter-spacing: .04em; padding: 2px 5px; border-radius: calc(6px * var(--rk, 1)); background: color-mix(in srgb, #0A84FF 22%, transparent); color: #5AB0FF; }
    .m-dot { width: 7px; height: 7px; border-radius: 50%; background: currentColor; }
    .m-spin { width: 10px; height: 10px; border-radius: 50%; border: 2px solid currentColor; border-right-color: transparent; animation: m-spin .8s linear infinite; }
    /* The servers sheet */
    .srv-sheet { max-height: calc(100dvh - 24px - var(--sat, env(safe-area-inset-top, 0px))); overflow-y: auto; }
    .srv-now { display: flex; align-items: center; gap: 10px; padding: 8px 12px; border-radius: calc(14px * var(--rk, 1)); background: var(--accent-soft); }
    .srv-dot { width: 9px; height: 9px; border-radius: 50%; background: var(--fg-dim); flex-shrink: 0; }
    .srv-dot.ok { background: var(--online, #35D399); box-shadow: 0 0 8px var(--online, #35D399); }
    .srv-addr { flex: 1; min-width: 0; font-weight: 700; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .srv-st { font-size: 13px; color: var(--fg-muted); font-variant-numeric: tabular-nums; }
    .srv-pick { padding: 8px 4px 4px; }
    .srv-err { margin: 4px 8px; padding: 8px 10px; border-radius: calc(10px * var(--rk, 1)); font-size: 13px; color: var(--danger, #FF4D6D); background: color-mix(in srgb, var(--danger, #FF4D6D) 12%, transparent); overflow-wrap: anywhere; }
    .srv-go { margin: 6px 8px 0; padding: 12px; border: none; border-radius: calc(14px * var(--rk, 1)); font: 700 15px var(--font-ui); color: #06070c;
      background: linear-gradient(135deg, var(--accent), var(--accent-2)); }
    .srv-go:disabled { opacity: .6; }
    /* Accounts: a sheet from the bottom. */
    .acc-scrim { display: block; position: fixed; inset: 0; z-index: 80; background: rgba(0,0,0,.35); animation: acc-fade .2s ease; }
    .acc-sheet { display: flex; flex-direction: column; gap: 2px; position: fixed; left: 8px; right: 8px; z-index: 81;
      bottom: calc(8px + var(--sab, env(safe-area-inset-bottom, 0px))); padding: 6px 8px 12px; border-radius: calc(26px * var(--rk, 1));
      background: var(--bg-shell);
      border: 1px solid var(--border-strong); box-shadow: 0 20px 50px -20px rgba(0,0,0,.8);
      animation: acc-up .3s cubic-bezier(.2,.8,.2,1); }
    .acc-grab { width: 38px; height: 4px; border-radius: 2px; background: var(--border-strong); margin: 4px auto 6px; }
    .acc-title { font-size: 13px; font-weight: 700; color: var(--fg-dim); text-transform: uppercase; letter-spacing: .06em; padding: 4px 12px 6px; }
    .acc-row { display: flex; align-items: center; gap: 4px; border-radius: calc(16px * var(--rk, 1)); }
    .acc-row.on { background: var(--accent-soft); }
    .acc-pick { flex: 1; min-width: 0; display: flex; align-items: center; gap: 12px; padding: 10px 12px; border: none; background: transparent; color: var(--fg); text-align: left; border-radius: calc(16px * var(--rk, 1)); }
    .acc-ava { width: 42px; height: 42px; border-radius: var(--ava-r, 50%); flex-shrink: 0; position: relative; overflow: hidden; display: grid; place-items: center;
      font-weight: 800; color: #06070c; background: linear-gradient(135deg, var(--accent), var(--accent-2)); }
    .acc-ava img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
    .acc-who { display: flex; flex-direction: column; min-width: 0; flex: 1; }
    .acc-name { font-size: 16px; font-weight: 700; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .acc-sub { font-size: 13px; color: var(--fg-dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .acc-tick { color: var(--accent); display: grid; }
    .acc-tick :global(svg) { width: 20px; height: 20px; }
    .acc-x { width: 40px; height: 40px; border: none; background: transparent; color: var(--fg-dim); font-size: 22px; border-radius: 50%; }
    .acc-add { display: flex; align-items: center; gap: 12px; padding: 10px 12px; border: none; background: transparent; color: var(--accent); font: 600 16px var(--font-ui); border-radius: calc(16px * var(--rk, 1)); text-align: left; }
    .acc-plus { width: 42px; height: 42px; border-radius: 50%; display: grid; place-items: center; font-size: 24px; background: var(--accent-soft); }
    .acc-note { font-size: 12.5px; color: var(--fg-dim); padding: 6px 12px 0; line-height: 1.4; }
    .m-name.center { flex: 1; text-align: center; }
    .m-name { font-size: 17px; font-weight: 700; letter-spacing: -0.01em; font-family: var(--font-display, inherit); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .m-menu { margin-left: auto; width: 34px; height: 34px; border-radius: 50%; border: none; background: transparent; color: var(--fg); display: grid; place-items: center; }
    .m-menu svg { width: 18px; height: 18px; }
    .m-menu:active { background: var(--bg-hover); }
    .list-header { padding: 2px 10px 8px !important; gap: 8px; }
    .mobile-menu-trigger { flex: none; width: 44px; height: 44px; display: grid; place-items: center; padding: 0; border: 0; border-radius: 8px; background: transparent; color: var(--fg); cursor: pointer; }
    .mobile-menu-trigger svg { width: 22px; height: 22px; }
    .mobile-menu-trigger:active { background: var(--bg-hover); }
    .mobile-story-slot { display: flex; align-items: center; flex: none; gap: 3px; margin-left: auto; }
    .mobile-story-slot:empty { display: none; }
    .plus-wrap:not(.desktop-compose) .plus-btn { display: none; }
    .plus-pop { position: fixed; top: calc(var(--sat, env(safe-area-inset-top, 0px)) + 46px); right: 14px; min-width: 200px; border-radius: calc(16px * var(--rk, 1)); padding: 6px; }
    .plus-pop button { padding: 12px 14px; font-size: 15px; border-radius: calc(11px * var(--rk, 1)); }
    .search { height: 36px; padding: 0 12px; border-radius: calc(18px * var(--rk, 1)); background: var(--bg-surface-2, var(--bg-input)); border-color: transparent; gap: 8px; }
    .search :global(svg) { width: 15px; height: 15px; }
    .search input { font-size: 14px; }
    /* Folders: a pill tray, the current one lit. */
    .folder-strip { margin: 0; padding: 0 14px 8px; gap: 4px; border: none; border-bottom: 1px solid var(--border); border-radius: 0;
      background: transparent; scrollbar-width: none; }
    .folder-strip.empty-strip { padding-bottom: 8px; }
    .folder-strip.empty-strip .folder-tab { flex: 0 0 auto; }
    .folder-tab { flex: 0 0 auto; justify-content: center; padding: 5px 11px; font-size: 12.5px; font-weight: 600; border: 1px solid transparent; border-radius: calc(7px * var(--rk, 1)); color: var(--fg-muted); }
    .folder-tab.active { background: var(--accent-soft); color: var(--accent); border-color: color-mix(in srgb, var(--accent) 25%, transparent); }
    .folder-edit { padding: 5px 10px; font-size: 12.5px; border: none; }
    /* Rows: big avatars, roomy text, no notebook tab (one panel at a time). */
    .chats { padding: 4px 6px calc(68px + var(--sab, env(safe-area-inset-bottom, 0px))); }
    .chat-item { grid-template-columns: 48px 1fr; gap: 12px; padding: 7px 10px; border-radius: calc(16px * var(--rk, 1)); }
    .chat-item .avatar.sz-44 { width: 48px; height: 48px; font-size: 18px; }
    .list.lines3 .chat-item { padding-top: 7px; padding-bottom: 7px; }
    .chat-item.active { background: transparent; box-shadow: none; width: 100%; margin-right: 0; border-radius: calc(16px * var(--rk, 1)); }
    .chat-item.active::before, .chat-item.active::after { display: none; }
    .chat-item.active .chat-time { color: var(--fg-dim); }
    .chat-name { font-size: calc(15px * var(--font-scale, 1)); }
    .chat-preview { font-size: calc(13.5px * var(--font-scale, 1)); }
    .chat-time { font-size: 12px; }
    .chat-row-1 { margin-bottom: 2px; }

  }
  .folder-tab.lifted { transform: scale(1.06); box-shadow: 0 6px 18px -6px rgba(0,0,0,.55); z-index: 2; position: relative; cursor: grabbing; transition: transform .12s ease; }
  .folder-strip.fs-dragging { cursor: grabbing; user-select: none; -webkit-user-select: none; }
  .fab, .plus-btn, button[aria-expanded] { touch-action: manipulation; }
  .plus-btn:active { scale: .94; }
  @media (prefers-reduced-motion: reduce) { .fab:active, .plus-btn:active { scale: 1; transform:none; } }
</style>
