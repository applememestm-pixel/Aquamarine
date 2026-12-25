<script lang="ts">
  import { ownAvatar } from "../people";
  import { avatarColors } from "../avatarDisplay";
  /**
   * Desktop keeps the section rail. Phones use a left drawer for navigation,
   * account switching, saved items, and utility actions.
   */
  import { onMount, tick } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { compositedMotionMs } from "../motion";
  import ProfileMedia from "./ProfileMedia.svelte";
  import { IS_MOBILE } from "../platform";
  import { appIconUrl } from "../appIcon";
  import { t, tr } from "../i18n";
  import { icons } from "../icons";
  import { activeTab, selectChat, type NavTab } from "../stores";
  import { openSettings, settingsOpen } from "../panels/settings";
  import { musicOn } from "../music";
  import { onBack } from "../back";
  import { ghostModeActive, toggleGhostMode } from "../presence";
  import { accounts, loadAccounts, switchAccount, accountsFull } from "../accounts";
  import { info } from "../stores";
  import { parseQr } from "../qr";
  import { prefillServerQr } from "./NetworkSettings.svelte";
  import { showToast } from "./Toast.svelte";
  import { openProfile } from "./ProfileModal.svelte";
  import { profile } from "../profile";
  import { settings as themeSettings, toggleDayNight, shownMode } from "../theme";
  import { scanQr } from "./QrScanner.svelte";
  import { openNewChat } from "./NewChatSheet.svelte";
  import { openArchivedChats } from "./ChatList.svelte";
  import { acceptMeet } from "./MeetSheet.svelte";

  import { drawerHidden } from "../drawerPrefs";
  const outline = (path: string) => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${path}"/></svg>`;
  const drawerIcons = {
    add: outline("M12 5v14M5 12h14"),
    archive: outline("M4 5h16v4H4zM5 9v10h14V9M10 13h4"),
    saved: outline("M6 4h12v16l-6-4-6 4z"),
    ghost: outline("M5 20v-8a7 7 0 0 1 14 0v8l-3-2-4 2-4-2zM9 12h.01M15 12h.01"),
    qr: outline("M3 8V3h5m8 0h5v5m0 8v5h-5m-8 0H3v-5m4-4h10"),
    light: outline("M12 3v2m0 14v2M3 12h2m14 0h2M6 6l1 1m10 10 1 1m0-12-1 1M7 17l-1 1m10-5a4 4 0 1 1-8 0 4 4 0 0 1 8 0"),
    dark: outline("M20 15a8.6 8.6 0 0 1-11-11 8.6 8.6 0 1 0 11 11z"),
  };

  let drawerOpen = $state(false);
  let drawerColors = $state<[string, string]>();
  let sampledAvatar = "";
  $effect(() => {
    const url = $profile.avatar_url || "";
    if (sampledAvatar !== url) drawerColors = undefined;
    if (!drawerOpen || $drawerHidden.includes("profile") || !url || sampledAvatar === url) return;
    let current = true;
    void avatarColors(url).then((colors) => {
      if (!current) return;
      sampledAvatar = url;
      drawerColors = colors;
    }).catch(() => {});
    return () => { current = false; };
  });
  let drawerEl = $state<HTMLElement | null>(null);
  let drawerTrigger: HTMLElement | null = null;
  let swipe: { x: number; y: number; closing: boolean } | null = null;
  function closeDrawer(restoreFocus = true) {
    if (!drawerOpen) return;
    drawerOpen = false;
    if (drawerEl) drawerEl.inert = true;
    const scrim = drawerEl?.parentElement;
    if (scrim) scrim.style.pointerEvents = "none";
    if (restoreFocus) drawerTrigger?.focus({ preventScroll: true });
    drawerTrigger = null;
  }
  $effect(() => { if (drawerOpen) return onBack(() => closeDrawer()); });
  async function openDrawer() {
    if (!phone || drawerOpen) return;
    drawerTrigger = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    drawerOpen = true;
    // Let the compositor paint the opening frame before IPC and module evaluation.
    requestAnimationFrame(() => requestAnimationFrame(() => {
      if (!drawerOpen) return;
      void loadAccounts();
    }));
    await tick();
    if (!drawerOpen || !drawerEl) return;
    drawerEl.inert = false;
    const scrim = drawerEl.parentElement;
    if (scrim) scrim.style.pointerEvents = "";
    drawerEl.focus({ preventScroll: true });
  }
  function drawerKeys(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closeDrawer();
    } else if (e.key === "Tab") {
      const items = drawerEl?.querySelectorAll<HTMLElement>("button:not(:disabled)");
      if (!items?.length) return;
      const edge = e.shiftKey ? items[0] : items[items.length - 1];
      if (document.activeElement === edge || document.activeElement === drawerEl && e.shiftKey) {
        e.preventDefault();
        (e.shiftKey ? items[items.length - 1] : items[0]).focus();
      }
    }
  }
  onMount(() => {
    const open = () => void openDrawer();
    const start = (e: TouchEvent) => {
      const touch = e.touches[0];
      const target = e.target;
      const blocked = document.body.classList.contains("chat-open") || document.body.classList.contains("settings-open")
        || document.querySelector('[aria-modal="true"], .fab-veil, .plus-pop');
      const fromDrawer = target instanceof Node && drawerEl?.contains(target);
      swipe = phone && e.touches.length === 1 && (drawerOpen ? fromDrawer : !blocked && !(target instanceof Element && target.closest(".chats[data-search], [data-hscroll], .search-tabs, .sh-freq")) && $activeTab === "chats" &&
        (touch.clientX <= 24 || (!document.querySelector(".folder-tab ~ .folder-tab.active") &&
        !(target instanceof Element && target.closest("input, textarea, .folder-tab, [contenteditable], .stories")))))
        ? { x: touch.clientX, y: touch.clientY, closing: drawerOpen } : null;
    };
    const end = (e: TouchEvent) => {
      const from = swipe;
      swipe = null;
      if (!from || from.closing !== drawerOpen) return;
      const touch = e.changedTouches[0];
      if (!touch) return;
      const travel = (touch.clientX - from.x) * (from.closing ? -1 : 1);
      if (travel < 56 || travel < Math.abs(touch.clientY - from.y) * 1.5) return;
      if (from.closing) closeDrawer();
      else void openDrawer();
    };
    const cancel = () => { swipe = null; };
    window.addEventListener("aquamarine:open-drawer", open);
    window.addEventListener("touchstart", start, { passive: true });
    window.addEventListener("touchend", end, { passive: true });
    window.addEventListener("touchcancel", cancel);
    return () => {
      window.removeEventListener("aquamarine:open-drawer", open);
      window.removeEventListener("touchstart", start);
      window.removeEventListener("touchend", end);
      window.removeEventListener("touchcancel", cancel);
    };
  });

  type Item = { id: string; label: string; svg: string; tab?: NavTab; mobileOnly?: boolean; desktopOnly?: boolean };
  const all: Item[] = [
    { id: "chats", label: "Chats", svg: icons.chats, tab: "chats" },
    { id: "calls", label: "Calls", svg: icons.phone, tab: "calls", desktopOnly: true },
    { id: "files", label: "Files", svg: icons.files, tab: "files" },
    { id: "contacts", label: "Contacts", svg: icons.contacts, tab: "contacts" },
    { id: "settings", label: "Settings", svg: icons.settings, mobileOnly: true },
  ];
  const mq = typeof window !== "undefined" ? matchMedia("(max-width: 720px)") : null;
  let phone = $state(!!mq?.matches);
  onMount(() => {
    const on = () => { phone = !!mq?.matches; if (!phone) closeDrawer(false); };
    mq?.addEventListener("change", on);
    return () => mq?.removeEventListener("change", on);
  });
  // The Navidrome add-on (lib/music.ts) adds Music while it's on — on
  // phones and in the computer's side bar (it was phones only).
  const music: Item = { id: "music", label: "Music", svg: icons.music, tab: "music" };
  const drawerItems = $derived([...all.filter((i) => i.tab), ...($musicOn ? [music] : []), all.find((i) => i.id === "settings")!]);
  async function scanFromDrawer() {
    closeDrawer(false);
    const text = await scanQr();
    if (!text) return;
    if (/^(aqua:meet\?|AQUA:M2:)/i.test(text)) {
      void acceptMeet(text).catch((error) => showToast(String(error)));
      return;
    }
    const result = parseQr(text);
    if (result?.kind === "user") {
      const activeServer = $info?.server_url?.replace(/\/+$/, "");
      if (result.server && result.server.replace(/\/+$/, "") !== activeServer) {
        prefillServerQr({ kind: "server", url: result.server });
        showToast(tr("Connect to the profile's server and scan its QR code again."));
      } else {
        openNewChat("@" + result.username);
      }
    } else if (result?.kind === "server" || result?.kind === "join") {
      prefillServerQr(result);
    } else {
      showToast(tr(result?.kind === "key" ? "Scan this code from Verify key in the contact's chat." : "Unrecognized Aquamarine QR code"));
    }
  }
  async function chooseAccount(slot: string) { try { await switchAccount(slot); closeDrawer(false); } catch { /* leave the menu open */ } }
  const items = $derived(drawerItems.filter((item) => !item.mobileOnly));
  function activate(item: Item) { if (item.tab) activeTab.set(item.tab); }
</script>

{#if phone && (!IS_MOBILE || $activeTab !== "chats")}
  <button class="drawer-page-trigger drawer-trigger" aria-label={$t("Open menu")} aria-haspopup="dialog" aria-expanded={drawerOpen} onclick={openDrawer}>
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
      <path d="M4 6h16M4 12h16M4 18h16" />
    </svg>
  </button>
{/if}

{#if drawerOpen}
  <div class="drawer-scrim" role="presentation" onclick={() => closeDrawer()} >
    <!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
    <aside bind:this={drawerEl} class="mobile-drawer" data-own-back role="dialog" tabindex="-1" aria-modal="true" aria-label={$t("Navigation menu")} onclick={(e) => e.stopPropagation()} onkeydown={drawerKeys} transition:fly={{ x: -310, opacity: 1, duration: compositedMotionMs(185), easing: cubicOut }}>
      <div class="drawer-profile" class:without-profile={$drawerHidden.includes("profile")}
        style:--drawer-a={drawerColors?.[0] ?? $profile.banner_a}
        style:--drawer-b={drawerColors?.[1] ?? $profile.banner_b}>
      <div class="drawer-header">
        <strong>{$t("Navigation menu")}</strong>
        <button onclick={() => { closeDrawer(false); openSettings("drawer"); }} aria-label={$t("Customize sidebar")} title={$t("Customize sidebar")}>{@html icons.settings}</button>
      </div>
      {#if !$drawerHidden.includes("profile")}<button class="drawer-account" onclick={() => { closeDrawer(false); openProfile(); }}>
        <span class="drawer-avatar">{#if $ownAvatar}<ProfileMedia url={$ownAvatar} />{:else}{(($profile.display_name && $profile.display_name !== "You") ? $profile.display_name : $info?.username || "?").charAt(0).toUpperCase()}{/if}</span>
        <span class="drawer-account-copy">
          <strong>{$profile.display_name && $profile.display_name !== "You" ? $profile.display_name : ($info?.username || $t("Your account"))}</strong>
          <small>@{$info?.username || ""}</small>
          {#if $profile.phone}<small class="drawer-phone">{$profile.phone}</small>{/if}
        </span>
        <span class="drawer-account-chevron" aria-hidden="true">›</span>
      </button>{/if}
      </div>
      {#if !$drawerHidden.includes("accounts") && $accounts.length > 1}<div class="drawer-accounts">{#each $accounts.filter((a) => !a.active) as account (account.slot)}<button onclick={() => chooseAccount(account.slot)}><span class="drawer-account-dot">{(account.username || "?").charAt(0).toUpperCase()}</span>{account.username || $t("Switch account")}</button>{/each}</div>{/if}
      {#if !$drawerHidden.includes("add")}<button class="drawer-item drawer-add-account" disabled={$accountsFull} onclick={() => chooseAccount("new")}>{@html drawerIcons.add}<span>{$t("Add account")}</span></button>{/if}
      <div class="drawer-divider"></div>
      <nav aria-label={$t("Sections")}>{#each drawerItems.filter((item) => !$drawerHidden.some((id) => id === item.id)) as item (item.id)}
        <button class="drawer-item" class:active={$activeTab === item.tab || (item.id === "settings" && $settingsOpen)} onclick={() => { closeDrawer(false); if (item.id === "settings") openSettings(); else if (item.tab) activeTab.set(item.tab); }}>{@html item.svg}<span>{$t(item.label)}</span></button>
      {/each}</nav>
      <div class="drawer-divider"></div>
      {#if !$drawerHidden.includes("archive")}<button class="drawer-item" onclick={() => { closeDrawer(false); activeTab.set("chats"); openArchivedChats(); }}>{@html drawerIcons.archive}<span>{$t("Archived chats")}</span></button>{/if}
      {#if !$drawerHidden.includes("saved")}<button class="drawer-item" onclick={() => { closeDrawer(false); activeTab.set("chats"); void selectChat("__saved__"); }}>{@html drawerIcons.saved}<span>{$t("Saved Messages")}</span></button>{/if}
      {#if !$drawerHidden.includes("ghost")}
        <div class="drawer-ghost">
          <button class="drawer-item" class:active={$ghostModeActive} type="button" role="switch"
            aria-label={$t("Ghost mode")} aria-checked={$ghostModeActive} onclick={toggleGhostMode}>
            {@html drawerIcons.ghost}
            <span>{$t("Ghost mode")}</span>
            <small class="ghost-state">{$t($ghostModeActive ? "On" : "Off")}</small>
          </button>
          <button class="drawer-item ghost-settings" type="button" aria-label={$t("Ghost mode settings")}
            title={$t("Ghost mode settings")} onclick={() => { closeDrawer(false); openSettings("ghost"); }}>
            {@html icons.settings}
          </button>
        </div>
      {/if}
      {#if !$drawerHidden.includes("qr")}<button class="drawer-item" onclick={scanFromDrawer}>{@html drawerIcons.qr}<span>{$t("Scan QR code")}</span></button>{/if}
      {#if !$drawerHidden.includes("theme")}<button class="drawer-item" onclick={() => toggleDayNight()}>{@html shownMode($themeSettings) === "dark" ? drawerIcons.light : drawerIcons.dark}<span>{$t(shownMode($themeSettings) === "dark" ? "Switch to light mode" : "Switch to dark mode")}</span></button>{/if}
    </aside>
  </div>
{/if}
{#if !phone}
  <aside class="rail">
    <img class="brand" src={$appIconUrl} alt={$t("Aquamarine")} title={$t("Aquamarine")} draggable="false" />
    <div class="rail-divider"></div>
    {#each items as item (item.id)}
      <button class="nav-btn" class:active={$activeTab === item.tab} aria-label={$t(item.label)}
        data-label={$t(item.label)} onclick={() => activate(item)}>
        {@html item.svg}
      </button>
      {#if item.id === "contacts"}<div class="rail-spacer"></div>{/if}
    {/each}
  </aside>
{/if}

<style>
  .rail {
    background: var(--bg-rail);
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 14px 0;
    gap: 4px;
    position: relative;
  }
  .brand {
    width: 40px; height: 40px;
    border-radius: calc(12px * var(--rk, 1));
    display: block; object-fit: cover;
    margin-bottom: 10px;
    box-shadow: 0 0 24px -4px var(--accent-glow);
  }
  .rail-divider { width: 32px; height: 1px; background: var(--border); margin: 4px 0 10px; }
  .nav-btn {
    width: 44px; height: 44px;
    display: grid; place-items: center;
    background: transparent;
    border: none;
    border-radius: calc(12px * var(--rk, 1));
    color: var(--fg-muted);
    cursor: pointer;
    transition: background-color .15s ease, color .15s ease;
    position: relative;
  }
  .nav-btn::before {
    content: '';
    position: absolute;
    left: -14px; top: 50%;
    width: 3px; height: 0;
    background: var(--accent);
    border-radius: 0 3px 3px 0;
    transform: translateY(-50%);
    transition: height 0.2s ease;
    box-shadow: 0 0 8px var(--accent-glow);
  }
  .nav-btn:hover { background: var(--bg-hover); color: var(--fg); }
  .nav-btn.active { color: var(--accent); background: var(--accent-soft); }
  .nav-btn.active::before { height: 22px; }
  .nav-btn :global(svg) { width: 20px; height: 20px; }
  .rail-spacer { flex: 1; }
  .nav-btn[data-label]:hover::after {
    content: attr(data-label);
    position: absolute;
    left: calc(100% + 14px);
    top: 50%;
    transform: translateY(-50%);
    background: var(--bg-surface-2);
    border: 1px solid var(--border-strong);
    color: var(--fg);
    padding: 6px 10px;
    border-radius: calc(8px * var(--rk, 1));
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    box-shadow: var(--shadow-lift);
    z-index: 100;
    pointer-events: none;
  }

  .drawer-trigger, .drawer-scrim { display: none; }

  /* The chat list owns its heading button. Other narrow sections use the same drawer. */
  @media (max-width: 720px) {
    .drawer-scrim { display: block; position: fixed; inset: 0; z-index: 120; }
    .drawer-scrim::before { content:""; position:absolute; inset:0; pointer-events:none; background: #0007; animation: drawer-dim 145ms ease-out; }
    .mobile-drawer { position: absolute; inset: 0 auto 0 0; width: min(304px, calc(100vw - 56px)); box-sizing: border-box; display: flex; flex-direction: column; padding: calc(var(--sat, env(safe-area-inset-top, 0px)) + 10px) 12px calc(var(--sab, env(safe-area-inset-bottom, 0px)) + 10px) calc(var(--sal, env(safe-area-inset-left, 0px)) + 12px); background: var(--bg-shell); color: var(--fg); font: 400 15px/1.35 var(--font-ui, system-ui); border-right: 1px solid var(--border); box-shadow: 4px 0 14px #0003; overflow-y: auto; overscroll-behavior: contain; touch-action: pan-y; outline: none; }
    .drawer-profile {
      flex: none;
      padding: 10px 12px 12px;
      margin: -10px -12px 6px;
      background: linear-gradient(132deg, color-mix(in srgb, var(--drawer-a) 53%, #101321),
        color-mix(in srgb, var(--drawer-b) 47%, #101321) 70%, #171a25);
      color: #fff;
    }
    .drawer-profile.without-profile { background: none; color: var(--fg); padding-bottom: 4px; }
    .drawer-account { position: relative; display: flex; flex-direction: column; align-items: stretch; gap: 9px; width: 100%; min-height: 0; font: inherit; border: 0; border-radius: 14px; padding: 10px 8px 8px; text-align: left; color: inherit; background: transparent; }
    .drawer-avatar { width: 64px; height: 64px; align-self: center; border-radius: 50%; overflow: hidden; display: grid; place-items: center; background: var(--accent-soft); color: var(--accent); font-size: 20px; font-weight: 700; flex: none; box-shadow: 0 0 0 3px color-mix(in srgb, currentColor 14%, transparent); }
    .drawer-account-chevron { position: absolute; right: 15px; top: 91px; color: inherit; opacity: .72; font-size: 22px; line-height: 1; }
    .drawer-account-copy { min-width: 0; display: grid; gap: 3px; padding: 10px 34px 10px 12px; border: 1px solid color-mix(in srgb, currentColor 12%, transparent); border-radius: calc(12px * var(--rk, 1)); background: color-mix(in srgb, var(--bg-input) 70%, transparent); }
    .drawer-account-copy strong { font-size: 15px; font-weight: 650; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
    .drawer-account-copy small { color: inherit; opacity: .83; font-size: 12.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .drawer-account-copy .drawer-phone { font-size: 12px; font-variant-numeric: tabular-nums; opacity: .72; }
    .drawer-accounts { display: grid; gap: 1px; margin: 6px 10px; padding: 4px; background: var(--bg-input); border-radius: 16px; }
    .drawer-accounts button { display: flex; align-items: center; gap: 9px; min-height: 46px; background: transparent; color: var(--fg); border: 0; text-align: left; padding: 3px 7px; font: inherit; font-size: 13px; }
    .drawer-account-dot { width: 24px; height: 24px; border-radius: 50%; display: grid; place-items: center; background: var(--bg-input); font-size: 11px; font-weight: 700; }
    .drawer-divider { height: 1px; flex: none; background: var(--border); margin: 9px 2px; }
    .mobile-drawer nav { display: grid; gap: 1px; }
    .drawer-item { display: flex; align-items: center; gap: 12px; min-height: 48px; padding: 0 12px; border: 0; border-radius: 10px; color: var(--fg-muted); background: transparent; text-align: left; font: inherit; }
    .drawer-item { flex: none; }
    @media (hover: hover) { .drawer-item:hover { background: var(--bg-hover); } }
    .drawer-item:active:not(:disabled) { background: var(--bg-hover); }
    .drawer-header button:active, .drawer-account:active { background: #ffffff20; }
    .drawer-ghost { display: grid; grid-template-columns: minmax(0, 1fr) 44px; gap: 3px; }
    .ghost-state { margin-inline-start: auto; font-size: 12px; font-weight: 650; }
    .ghost-settings { display: grid; place-items: center; padding: 0; }
    .ghost-settings :global(svg) { width: 18px; height: 18px; }
    .drawer-item:focus-visible, .drawer-account:focus-visible, .drawer-header button:focus-visible {
      outline: 2px solid currentColor; outline-offset: -2px;
    }
    .drawer-item:disabled { opacity: .5; }
    .drawer-item.active { color: var(--accent); background: var(--accent-soft); }
    .drawer-item.active:active:not(:disabled) { background: color-mix(in srgb, var(--accent) 25%, var(--bg-surface)); }
    .drawer-item :global(svg) { width: 21px; height: 21px; flex: none; }
    @media (prefers-reduced-motion: no-preference) {
      :global(html:not(.ps-ui)) .drawer-item :global(svg) { transition: transform 110ms ease-out; }
      :global(html:not(.ps-ui)) .drawer-item:active:not(:disabled) :global(svg) { transform: scale(.9); }
    }
    .drawer-header { display: flex; justify-content: space-between; align-items: center; gap: 8px; padding: 2px 6px 6px; }
    .drawer-header button { display: grid; place-items: center; width: 44px; height: 44px; border: 0; border-radius: 10px; background: transparent; color: inherit; }
    .drawer-header button :global(svg) { width: 20px; height: 20px; }

    .drawer-page-trigger {
      position: absolute; z-index: 5; left: 4px; top: 3px; width: 44px; height: 44px;
      display: grid; place-items: center; border: 0; border-radius: 8px; padding: 0;
      color: var(--fg); background: transparent; cursor: pointer;
    }
    .drawer-page-trigger svg { width: 22px; height: 22px; }
    .drawer-page-trigger:active { background: var(--bg-hover); }
    :global(body.chat-open) .drawer-page-trigger,
    :global(body.settings-open) .drawer-page-trigger { display: none; }

  }
  @keyframes drawer-dim { from { opacity: 0; } }
  @media (prefers-reduced-motion:reduce) { .drawer-scrim::before { animation:none; } }
</style>
