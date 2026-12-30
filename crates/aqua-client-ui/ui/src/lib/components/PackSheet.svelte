<script module lang="ts">
  import { writable } from "svelte/store";
  /** Tap a sticker in a chat → its whole pack (Telegram-style sheet). */
  export const packSheet = writable<{ ref: string; from?: string; path?: string | null; publicLink?: string } | null>(null);
  export function openPackSheet(ref: string, from?: string, path?: string | null) {
    if (/^tg:u_[a-f0-9]{32}$/.test(ref)) { void import('../publicStickerLink').then(m=>m.openPublicStickerRef(ref.slice(3))); return; }
    packSheet.set({ ref, from, path });
  }
  export function openPublicPackSheet(link: string) {packSheet.set({ref:'public-link',publicLink:link});}
  // Hold a sticker: it shows big until the finger lets go; sliding the
  // finger over the others shows each of them big in turn (Telegram).
  type BigItem = { key?: string; src: Promise<string> | string; mime?: string | null; emoji?: string };
  let big = $state<BigItem | null>(null);
  let held = false;
  let holdT: ReturnType<typeof setTimeout> | null = null;
  function holdStart(e: PointerEvent, it: BigItem) {
    if (e.button !== 0 && e.pointerType === "mouse") return;
    holdT = setTimeout(() => {
      if (document.documentElement.classList.contains("pinching")) return; // two fingers: a pinch
      held = true; big = it; navigator.vibrate?.(12);
    }, 380);
  }
  /** Before the hold fires, moving away cancels it (it's a scroll). */
  function holdLeave() { if (holdT) { clearTimeout(holdT); holdT = null; } }
  function holdEnd() {
    if (holdT) { clearTimeout(holdT); holdT = null; }
    if (big && held) {
      setTimeout(() => (big = null), 0);
      // The click that follows the release must not send a sticker; later taps must.
      setTimeout(() => (held = false), 350);
    }
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { t, tr } from "../i18n";
  import { api, assetUrl } from "../tauri";
  import { activeId, loadActiveMessages, info } from "../stores";
  import { showToast } from "./Toast.svelte";
  import { stickerLibraryTick } from "../panels/stickerEditor";
  import { openPackManager } from "./PackManager.svelte";
  import { openSettings } from "../panels/settings";
  import AnimatedMedia from "./AnimatedMedia.svelte";
  import { locked } from '../lock';
  import { publicStickerScope } from '../publicStickerLink';
  import { copyText } from '../clipboard';
  import { askConfirm } from './Confirm.svelte';
  import { notePack, noteSticker } from "../stickerSync";

  interface Item { key: string; src: Promise<string> | string; mime: string; emoji: string; path?: string }
  type Preview = Awaited<ReturnType<typeof api.packPreview>>;

  let preview = $state<Preview | null>(null);
  let publicPreview = $state<Awaited<ReturnType<typeof api.inspectOwnedPackLink>> | null>(null);
  let publicEpoch=0;
  const publicAccount=$derived(JSON.stringify([$info?.username,$info?.data_dir,$info?.server_url,$info?.connected,$locked]));
  let publicOwner=$state('');
  let error = $state<string | null>(null);
  let busy = $state(false);
  let items = $state<Item[]>([]);
  let total = $derived(Array.isArray(preview?.server?.files) ? preview.server.files.length : items.length);

  $effect(() => {
    const s = $packSheet;
    preview = null; error = null; items = []; publicPreview=null; busy=false;
    const epoch=++publicEpoch;
    if (!s) return;
    if (s.publicLink) {publicOwner=untrack(()=>publicAccount);void loadPublic(s.publicLink,epoch);return;}
    void load(s.ref);
  });

  $effect(()=>{const account=publicAccount;if ($packSheet?.publicLink && publicOwner && account!==publicOwner) close();});
  async function loadPublic(link:string,epoch:number) {
    const scope=publicStickerScope(); if(!scope){error=tr('Not connected to a server');return;}
    try{const p=await api.inspectOwnedPackLink(link,scope);if(epoch!==publicEpoch||$packSheet?.publicLink!==link||publicOwner!==publicAccount)return;
      if(p.share_url!==link||p.name!==link.split("/").at(-1)||!/^u_[a-f0-9]{32}$/.test(p.name)||!Number.isInteger(p.rev)||p.rev<1||!Number.isInteger(p.count)||p.count<1)throw new Error(tr('Public sticker pack unavailable.'));
      publicPreview=p;
    }catch(e){if(epoch===publicEpoch&&$packSheet?.publicLink===link&&publicOwner===publicAccount)error=tr('Public sticker pack unavailable.');}
  }
  async function copyPublicLink(){const p=publicPreview,epoch=publicEpoch;if(!p||!publicStickerScope()||publicOwner!==publicAccount)return;const ok=await copyText(p.share_url);if(epoch===publicEpoch&&publicOwner===publicAccount)showToast(tr(ok?'Public pack link copied':'Could not copy the link'));}
  async function installPublic(){const p=publicPreview,scope=publicStickerScope(),epoch=publicEpoch;if(!p||!scope||busy||publicOwner!==publicAccount)return;busy=true;
    try{const yes=await askConfirm({title:tr('Install public sticker pack?'),text:p.title,ok:tr('Install pack')});if(!yes||epoch!==publicEpoch||publicOwner!==publicAccount||!publicStickerScope())return;
      await api.importOwnedPackLink(p.share_url,scope);if(epoch!==publicEpoch||publicOwner!==publicAccount)return;stickerLibraryTick.update(n=>n+1);showToast(tr('Public pack installed on this device.'));close();
    }catch(e){if(epoch===publicEpoch&&publicOwner===publicAccount)error=String(e);}finally{if(epoch===publicEpoch)busy=false;}}

  function slide(e: PointerEvent) {
    if (!big || !held) return;
    const cell = (document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null)?.closest<HTMLElement>("[data-pk]");
    const it = cell ? items.find((x) => x.key === cell.dataset.pk) : undefined;
    if (it && it.key !== big.key) { big = it; navigator.vibrate?.(6); }
  }
  $effect(() => {
    if (!$packSheet) return;
    const up = () => holdEnd();
    const noScroll = (e: TouchEvent) => { if (big && held) e.preventDefault(); };
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
    window.addEventListener("pointermove", slide);
    document.addEventListener("touchmove", noScroll, { passive: false });
    return () => {
      window.removeEventListener("pointerup", up); window.removeEventListener("pointercancel", up);
      window.removeEventListener("pointermove", slide); document.removeEventListener("touchmove", noScroll);
    };
  });

  async function load(ref: string) {
    try {
      const p = await api.packPreview(ref);
      if ($packSheet?.ref !== ref) return;
      preview = p;
      if (p.local) {
        items = p.local.items.map((i) => ({ key: i.path, src: assetUrl(i.path), mime: i.mime, emoji: i.emoji ?? "", path: i.path }));
      } else if (p.server) {
        const name = p.server.name as string;
        const files = p.server.files as { file: string; emoji: string; mime: string }[];
        items = (p.kind === "emoji" ? files.slice(0, 3) : files).map((f) => ({
          key: f.file, mime: f.mime, emoji: f.emoji,
          src: api.packFilePath(name, f.file).then((path) => assetUrl(path)),
        }));
      }
    } catch (e) {
      error = String(e);
    }
  }

  /** The relay can't reach Telegram (blocked in its network). */
  const tgBlocked = (e: string) => /can't reach Telegram|Telegram is blocked/i.test(e);

  function close() { packSheet.set(null); }

  async function add() {
    if (!preview?.server) return;
    busy = true;
    try {
      const r = await api.importPackViaServer(preview.server.name as string);
      notePack(preview.server.name as string);
      stickerLibraryTick.update((n) => n + 1);
      showToast(tr("Pack “{t}” added: {n} stickers", { t: r.pack_title || preview.title, n: r.imported || items.length }));
      await load(preview.ref);
    } catch (e) { showToast(String(e)); }
    finally { busy = false; }
  }

  async function send(it: Item) {
    const peer = $activeId;
    if (!it.path) { showToast(tr("Add the pack first")); return; }
    if (!peer) return;
    try {
      await api.sendSticker(peer, it.path);
      if (preview?.local) noteSticker(preview.local, it.path);
      await loadActiveMessages();
      close();
    } catch (e) { showToast(String(e)); }
  }

  async function saveThis() {
    const s = $packSheet;
    if (!s?.path) return;
    try {
      await api.addMediaFiles("stickers", null, [s.path]);
      stickerLibraryTick.update((n) => n + 1);
      showToast(tr("Sticker added to “My stickers”"));
      close();
    } catch (e) { showToast(String(e)); }
  }
</script>

<svelte:window onkeydown={(e) => { if ($packSheet && e.key === "Escape") close(); }} />

{#if $packSheet}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="ps-veil" onclick={(e) => { if (e.target === e.currentTarget) close(); }}>
    <div class="ps" role="dialog" aria-modal="true" aria-label={$t("Sticker pack")}>
      <header class="ps-head">
        <div class="ps-title">
          <b>{publicPreview?.title ?? preview?.title ?? "…"}</b>
          {#if publicPreview}<span class="ps-sub">{publicPreview.type === "custom_emoji" ? $t("Emoji pack") : $t("Sticker pack")} · {publicPreview.count}</span>
          {:else if preview}
            <span class="ps-sub">
              {preview.kind === "emoji" ? $t("Emoji pack") : $t("Sticker pack")}
              {#if total} · {total}{/if}
              {#if preview.ref.startsWith("tg:")} · Telegram{/if}
            </span>
          {/if}
        </div>
        <button data-x class="ps-x" onclick={close} aria-label={$t("Close")}>✕</button>
      </header>

      {#if error}
        <div class="ps-note">{tgBlocked(error) ? $t("Your server can't reach Telegram, so the whole pack doesn't load. This sticker can still be saved. (Server admin: Aquamarine Server → Stickers → Telegram network → proxy.)") : error}</div>
      {:else if $packSheet.publicLink}
        <div class="ps-note">{publicPreview ? $t("Public sticker pack. Install it to use its stickers.") : $t("Loading…")}</div>
      {:else if !preview}
        <div class="ps-grid">
          {#each Array(12) as _, i (i)}<div class="ps-cell skel"></div>{/each}
        </div>
      {:else if !items.length}
        <div class="ps-note">
          {$packSheet.from ? tr("This sticker is from @{u}'s own pack. Only the stickers they send can be seen.", { u: $packSheet.from }) : $t("This pack isn't available.")}
        </div>
      {:else}
        <div class="ps-grid">
          {#each items as it (it.key)}
            <button class="ps-cell" class:disabled={!it.path} title={it.emoji} data-pk={it.key}
              onclick={() => { if (held) { held = false; return; } send(it); }}
              onpointerdown={(e) => holdStart(e, it)} onpointerleave={holdLeave}
              oncontextmenu={(e) => e.preventDefault()}>
              {#await it.src}
                <span class="skel"></span>
              {:then src}
                <AnimatedMedia lazy {src} mime={it.mime} alt={it.emoji} play="hover" />
              {:catch}
                <span class="ps-miss">{it.emoji || "?"}</span>
              {/await}
            </button>
          {/each}
        </div>
      {/if}

      {#if big}
        <div class="ps-big">
          {#await big.src then src}<div class="ps-big-media"><AnimatedMedia {src} mime={big.mime} alt={big.emoji} play="auto" /></div>{/await}
          {#if big.emoji}<span class="ps-big-emoji">{big.emoji}</span>{/if}
        </div>
      {/if}

      <footer class="ps-foot">
        {#if $packSheet.publicLink && publicPreview}
          <button class="ps-btn ghost" disabled={busy} onclick={copyPublicLink}>{$t("Copy link")}</button>
          <button class="ps-btn primary" disabled={busy} onclick={installPublic}>{$t("Install pack")}</button>
        {:else if preview?.installed}
          <span class="ps-ok">✓ {$t("In your stickers")}</span>
          <button class="ps-btn ghost" onclick={() => { const tl = preview?.local?.title; close(); if (tl && !preview?.ref.startsWith("tg:")) openPackManager(tl); else openSettings("stickers"); }}>{$t("Manage packs")}</button>
        {:else if preview?.server}
          <button class="ps-btn primary" disabled={busy} onclick={add}>{busy ? "…" : tr("Add {n} stickers", { n: total })}</button>
        {:else if (preview || error) && $packSheet.path}
          <button class="ps-btn primary" onclick={saveThis}>{$t("Add this sticker")}</button>
        {/if}
      </footer>
    </div>
  </div>
{/if}

<style>
  .ps-veil { position: fixed; inset: 0; z-index: 900; display: grid; place-items: center; background: rgba(4, 6, 12, 0.5); animation: ps-fade 0.14s ease-out; }
  .ps {
    width: min(560px, calc(100vw - 24px)); max-height: min(640px, calc(100dvh - 24px));
    display: flex; flex-direction: column; background: var(--bg-shell); border: 1px solid var(--border-strong);
    border-radius: calc(18px * var(--rk, 1)); overflow: hidden; position: relative; animation: ps-pop 0.18s cubic-bezier(.2,.9,.3,1.2);
  }
  .ps-head { display: flex; align-items: center; gap: 10px; padding: 14px 16px 10px; border-bottom: 1px solid var(--border); }
  .ps-title { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .ps-title b { font-size: 16px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ps-sub { font-size: 12px; color: var(--fg-dim); }
  .ps-x { width: 30px; height: 30px; border-radius: 50%; border: none; background: var(--bg-hover); color: var(--fg-muted); cursor: pointer; }
  .ps-x:hover { color: var(--fg); }
  /* Five in a row, like Telegram; hold one to see it big. */
  .ps-grid { display: grid; grid-template-columns: repeat(5, 1fr); gap: 4px; padding: 10px; overflow-y: auto; }
  /* No pointer events: the finger under it keeps finding the stickers to slide over. */
  .ps-big { pointer-events: none; position: absolute; inset: 0; z-index: 5; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px;
    background: color-mix(in srgb, var(--bg-shell) 70%, transparent); backdrop-filter: blur(10px); animation: ps-big-in .18s cubic-bezier(.2,.9,.3,1.2); }
  .ps-big-media { width: min(72%, 320px); aspect-ratio: 1; }
  .ps-big-emoji { font-size: 30px; }
  @keyframes ps-big-in { from { opacity: 0; transform: scale(.9); } }
  .ps-cell { aspect-ratio: 1; border: none; background: transparent; border-radius: calc(12px * var(--rk, 1)); padding: 6px; cursor: pointer; display: grid; place-items: center; transition: background 0.12s, transform 0.12s; }
  .ps-cell:hover { background: var(--bg-hover); transform: scale(1.04); }
  .ps-cell.disabled { cursor: default; }
  .ps-cell :global(img), .ps-cell :global(video), .ps-cell :global(canvas) { max-width: 100%; max-height: 100%; object-fit: contain; }
  .skel { width: 100%; height: 100%; border-radius: calc(12px * var(--rk, 1)); background: linear-gradient(90deg, var(--bg-hover), color-mix(in srgb, var(--bg-hover) 40%, transparent), var(--bg-hover)); background-size: 200% 100%; animation: ps-shimmer 1.2s linear infinite; }
  .ps-cell.skel { padding: 0; }
  .ps-miss { font-size: 28px; }
  .ps-note { padding: 22px 18px; color: var(--fg-muted); font-size: 14px; line-height: 1.5; }
  .ps-foot { display: flex; align-items: center; justify-content: flex-end; gap: 10px; padding: 12px 16px; border-top: 1px solid var(--border); min-height: 24px; }
  .ps-ok { margin-right: auto; color: var(--accent); font-size: 13px; font-weight: 600; }
  .ps-btn { border-radius: calc(10px * var(--rk, 1)); padding: 9px 16px; font-weight: 600; font-size: 14px; cursor: pointer; border: 1px solid var(--border-strong); background: transparent; color: var(--fg); }
  .ps-btn.primary { flex: 1; border: none; color: #061015; background: linear-gradient(135deg, var(--accent), var(--accent-2)); }
  .ps-btn:disabled { opacity: 0.6; cursor: default; }
  @keyframes ps-fade { from { opacity: 0; } }
  @keyframes ps-pop { from { opacity: 0; transform: translateY(12px) scale(0.97); } }
  @keyframes ps-shimmer { to { background-position: -200% 0; } }
  :global(html.wk-lowfx) .skel { animation: none; }
</style>
