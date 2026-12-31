<script lang="ts">
  import { untrack, onMount } from "svelte";
  import { onBack, onScreenBack } from "../back";
  import { closeManager } from "../systemManagers";
  import { managerSwipe } from "../managerSwipe";
  import { icons } from "../icons";
  import { api } from "../tauri";
  import { info } from "../stores";
  import { locked } from "../lock";
  import { t, tr } from "../i18n";
  type StickerPack = {id:string;title:string;kind:string;editable:boolean;source:string|null;item_count:number};
  import { openPackManager } from "./PackManager.svelte";
  import { stickerLibraryTick } from "../panels/stickerEditor";
  import { openSettings } from "../panels/settings";
  import { copyText } from "../clipboard";

  // The system entry is a local manager, never a remote bot or an admin token.
  let page = $state<HTMLElement>();
  let opened = $state(false);
  let packs = $state<StickerPack[]>([]);
  let loading = $state(false);
  let loaded = $state(false);
  let busy = $state(false);
  let error = $state("");
  let kind = $state<"sticker" | "emoji" | null>(null);
  let name = $state("");
  type PublicPack = { name: string; title: string; type: string; rev: number; files: unknown[]; share_url: string };
  let publicPacks = $state<PublicPack[]>([]);
  let publicState = $state<"loading" | "ready" | "unavailable">("loading");
  let publicError = $state("");
  let localChoice = $state<StickerPack | null>(null);
  let pending = $state<{ kind: "publish"; local: StickerPack; target?: PublicPack } | { kind: "unpublish"; target: PublicPack } | null>(null);
  let importLink = $state("");
  let publicMessage = $state("");
  let generation = 0;
  let request = 0;
  let publicRequest = 0;
  const account = $derived($info?.registered && !$locked ? `${$info.username ?? ""}|${$info.server_url ?? ""}|${$info.data_dir ?? ""}` : "");
  const publicationScope = $derived($info?.registered && !$locked && $info.username && $info.data_dir && $info.server_url ? {username:$info.username,data_dir:$info.data_dir,server_url:$info.server_url} : null);
  const owned = $derived(packs.filter(p => !p.source && p.editable === true));
  const imported = $derived(packs.filter(p => !!p.source || p.editable === false));

  function clear() {
    request++; publicRequest++;
    loading = false; loaded = false; packs = []; error = "";
    busy = false; kind = null; name = ""; publicPacks = []; publicState = "loading"; publicError = ""; localChoice = null; pending = null; importLink = ""; publicMessage = "";
  }
  function close() {
    opened = false;
    clear();
    closeManager("stickers");
  }
  let previousOwner = "";
  $effect(() => {
    const current = account;
    untrack(() => { if (!current || previousOwner && previousOwner !== current) {generation++;close();} previousOwner = current; });
  });
  $effect(()=>{if(opened)return onScreenBack(()=>page ?? null,close);});
  $effect(()=>{if(opened&&kind)return onBack(()=>{kind=null;name="";error="";});});
  $effect(()=>{if(opened&&localChoice)return onBack(()=>localChoice=null);});
  $effect(()=>{if(opened&&pending)return onBack(()=>pending=null);});
  onMount(()=>{open();return()=>{generation++;opened=false;clear();};});
  function goBack(){if(pending)pending=null;else if(localChoice)localChoice=null;else if(kind){kind=null;name="";error="";}else close();}
  async function refresh() {
    const owner = account, gen = generation, seq = ++request, scope=publicationScope;
    if (!owner || !opened || !scope) return;
    loading = true; error = "";
    try {
      const lib = await api.listStickerPackSummaries(scope);
      if (owner !== account || gen !== generation || seq !== request || !opened) return;
      packs = Array.isArray(lib) ? lib : [];
      loaded = true;
    } catch (e) {
      if (owner === account && gen === generation && seq === request && opened) error = String(e);
    } finally {
      if (owner === account && gen === generation && seq === request && opened) loading = false;
    }
  }
  $effect(() => { void $stickerLibraryTick; if (opened && account) untrack(() => { void refresh(); }); });
  function open() {
    if (!account || opened) return;
    clear(); opened = true;
    void loadPublicPacks();
  }
  function start(k: "sticker" | "emoji") { kind = k; name = ""; error = ""; }
  function manage(p: StickerPack) {
    if (!account || busy || p.source || p.editable !== true || !owned.some(x => x.id === p.id && x.title === p.title)) return;
    close(); openPackManager(p.title);
  }
  async function create(e: SubmitEvent) {
    e.preventDefault();
    const owner = account, gen = generation, target = kind, title = name.trim();
    if (!owner || !opened || busy || !target) return;
    if (!title || [...title].length > 64 || /[\\/:*?"<>|]/.test(title) || title === "." || title === "..") {
      error = tr("Use a pack name of 1–64 characters without forbidden symbols."); return;
    }
    if (packs.some(p => p.title.toLowerCase() === title.toLowerCase())) {
      error = tr("A pack with this name already exists"); return;
    }
    busy = true; error = "";
    try {
      const result = await api.createStickerPack(title, target);
      if (owner !== account || gen !== generation || !opened) return;
      if (typeof result !== "string" || !result) throw new Error(tr("The pack could not be created."));
      close(); stickerLibraryTick.update(n => n + 1); openPackManager(result);
    } catch (e) {
      if (owner === account && gen === generation && opened) error = String(e);
    } finally {
      if (owner === account && gen === generation && opened) busy = false;
    }
  }
  async function loadPublicPacks() {
    const owner = account, gen = generation, seq=++publicRequest;
    const scope=publicationScope; if (!owner || !opened || !scope) {publicState="unavailable";return;}
    publicState = "loading"; publicError = "";
    try {
      const rows = await api.listOwnedStickerPacks(scope);
      if (owner !== account || gen !== generation || seq!==publicRequest || !opened) return;
      if (!Array.isArray(rows)) throw new Error(tr("Publishing is not available on this relay."));
      publicPacks = rows.filter(p => /^u_[a-f0-9]{32}$/.test(p.name) && Number.isInteger(p.rev) && typeof p.share_url === "string");
      publicState = "ready";
    } catch (e) {
      if (owner === account && gen === generation && seq===publicRequest && opened) { publicState = "unavailable"; publicError = String(e); }
    }
  }
  function selectPublication(p: StickerPack) {
    if (busy || publicState !== "ready" || !owned.some(x => x.id === p.id && x.title === p.title)) return;
    localChoice = p; pending = null; publicMessage = ""; publicError = "";
  }
  async function confirmPublication() {
    const decision = pending, owner = account, gen = generation;
    const scope=publicationScope; if (!decision || !owner || busy || !opened || !scope) return;
    busy = true; publicError = ""; publicMessage = "";
    try {
      if (decision.kind === "publish") {
        await api.publishOwnedStickerPack(decision.local.title, scope, decision.target?.name, decision.target?.rev);
      } else await api.unpublishOwnedStickerPack(decision.target.name, decision.target.rev, scope);
      if (owner !== account || gen !== generation || !opened) return;
      pending = null; localChoice = null;
      publicMessage = tr(decision.kind === "publish" ? "Pack published. You can now copy its public link." : "Pack unpublished. Existing downloaded copies remain.");
      await loadPublicPacks();
    } catch (e) {
      if (owner === account && gen === generation && opened) { publicError = String(e); pending = null; await loadPublicPacks(); if(owner===account&&gen===generation&&opened)publicError = String(e); }
    } finally {
      if (owner === account && gen === generation && opened) busy = false;
    }
  }
  async function copyPublic(p: PublicPack) {
    if (!account || !opened || !publicPacks.some(x => x.name === p.name && x.rev === p.rev)) return;
    const owner=account,gen=generation;const ok=await copyText(p.share_url);if(owner===account&&gen===generation&&opened)publicMessage=ok?tr("Public pack link copied"):tr("Could not copy the link");
  }
  async function importPublic(e: SubmitEvent) {
    e.preventDefault(); const owner = account, gen = generation, link = importLink.trim();
    const scope=publicationScope; if (!owner || !opened || busy || !link || !scope) return;
    busy = true; publicError = ""; publicMessage = "";
    try {
      await api.importOwnedPackLink(link, scope);
      if (owner !== account || gen !== generation || !opened) return;
      importLink = ""; publicMessage = tr("Public pack installed on this device."); stickerLibraryTick.update(n => n + 1);
    } catch (e) { if (owner === account && gen === generation && opened) publicError = String(e); }
    finally { if (owner === account && gen === generation && opened) busy = false; }
  }
  function settings() { if (!account || busy) return; close(); openSettings("stickers"); }
</script>

<section class="manager" bind:this={page} aria-label={$t("Aquamarine Stickers")} data-own-back data-phone-full use:managerSwipe>
  <header><button class="icon" onclick={goBack} aria-label={$t("Back")}>{@html icons.back}</button><span><strong>{$t("Aquamarine Stickers")}</strong><small>{$t("System · Sticker studio")}</small></span></header>
  <main>
    <section class="intro" aria-label={$t("Sticker studio")}>
      <strong>{$t("Your creative packs")}</strong>
      <p>{$t("Create a personal pack, then use the sticker studio to add pictures or animations, set emoji, reorder and rename your stickers.")}</p>
      <div class="actions"><button class="primary" disabled={busy} onclick={() => start("sticker")}>{$t("New sticker pack")}</button><button disabled={busy} onclick={() => start("emoji")}>{$t("New emoji pack")}</button></div>
    </section>
    {#if kind}
      <form onsubmit={create} class="create" aria-label={$t(kind === "emoji" ? "New emoji pack" : "New sticker pack")}>
        <label for="system-sticker-name">{$t("Pack name")}</label>
        <input id="system-sticker-name" maxlength="64" bind:value={name} disabled={busy} autocomplete="off" placeholder={$t("My stickers")} />
        <div class="actions"><button type="button" disabled={busy} onclick={() => { kind = null; name = ""; error = ""; }}>{$t("Cancel")}</button><button class="primary" type="submit" disabled={busy || !name.trim()}>{busy ? $t("Loading…") : $t("Create pack")}</button></div>
      </form>
    {/if}
    {#if error}<p class="alert" role="alert">{error}</p>{/if}
    <section class="library" aria-label={$t("Your packs")}>
      <div class="section-title"><strong>{$t("Your packs")}</strong><button class="icon" disabled={loading || busy} onclick={refresh} aria-label={$t("Refresh")} title={$t("Refresh")}>↻</button></div>
      {#if loading && !loaded}<p role="status">{$t("Loading…")}</p>
      {:else if loaded && owned.length === 0}<p>{$t("No personal packs yet. Create one above.")}</p>{/if}
      {#each owned as pack (pack.id)}
        <div class="pack-line"><button class="pack" disabled={busy} onclick={() => manage(pack)}>
          <span class="pack-symbol" aria-hidden="true">{pack.kind === "emoji" ? "☺" : "◇"}</span>
          <span class="pack-text"><strong>{pack.title}</strong><small>{pack.kind === "emoji" ? $t("Emoji pack") : $t("Sticker pack")} · {pack.item_count}</small></span><span aria-hidden="true">›</span>
        </button>{#if publicState === "ready"}<button disabled={busy || !pack.item_count} onclick={() => selectPublication(pack)}>{$t("Publish")}</button>{/if}</div>
      {/each}
      {#if imported.length}<p class="muted">{$t("Imported packs are read-only here: {n}.", { n: imported.length })}</p>{/if}
    </section>
    <section class="library" aria-label={$t("Published packs")}>
      <div class="section-title"><strong>{$t("Published packs")}</strong><button class="icon" disabled={busy || publicState === "loading"} onclick={loadPublicPacks} aria-label={$t("Refresh")}>↻</button></div>
      {#if publicState === "loading"}<p role="status">{$t("Loading…")}</p>{:else if publicState === "unavailable"}<p>{$t("Publishing is not available on this relay. Local packs still work.")}</p>{:else if !publicPacks.length}<p>{$t("No published packs yet.")}</p>{/if}
      {#each publicPacks as p (p.name)}<article class="public-pack"><strong>{p.title}</strong><small>{$t("Public revision {n}", { n: p.rev })}</small><code>{p.share_url}</code><div class="actions"><button disabled={busy} onclick={() => copyPublic(p)}>{$t("Copy link")}</button><button disabled={busy} onclick={() => { pending = {kind:"unpublish",target:p}; localChoice = null; publicMessage = ""; }}>{$t("Unpublish")}</button></div></article>{/each}
      {#if publicState === "ready" && localChoice && !pending}<div class="create"><strong>{$t("Publish “{p}”",{p:localChoice.title})}</strong><p>{$t("Choose a new public pack or replace one you already own.")}</p><div class="actions"><button disabled={busy} onclick={() => { if(localChoice) pending={kind:"publish",local:localChoice}; }}>{$t("Publish as new")}</button>{#each publicPacks.filter(x=>x.type===(localChoice?.kind==="emoji"?"custom_emoji":"regular")) as p (p.name)}<button disabled={busy} onclick={()=>{if(localChoice)pending={kind:"publish",local:localChoice,target:p};}}>{$t("Replace “{p}”",{p:p.title})}</button>{/each}<button disabled={busy} onclick={()=>localChoice=null}>{$t("Cancel")}</button></div></div>{/if}
      {#if pending}<div class="create" role="alertdialog" aria-label={$t("Confirm publication")}><strong>{pending.kind==="unpublish"?$t("Unpublish “{p}”?",{p:pending.target.title}):pending.target?$t("Replace “{p}”?",{p:pending.target.title}):$t("Publish “{p}”?",{p:pending.local.title})}</strong><p>{pending.kind==="unpublish"?$t("The public link will stop working. Existing downloaded copies cannot be revoked."):$t("This pack will be listed publicly on this relay; anyone here can install it. The relay receives its sticker images and emoji, not local paths. Publication supports PNG, static WebP and GIF; other formats remain local.")}</p><div class="actions"><button disabled={busy} onclick={()=>pending=null}>{$t("Cancel")}</button><button class="primary" disabled={busy} onclick={confirmPublication}>{busy?$t("Loading…"):$t("Confirm")}</button></div></div>{/if}
      {#if publicError}<p class="alert" role="alert">{publicError}</p>{/if}{#if publicMessage}<p role="status">{publicMessage}</p>{/if}
      {#if publicState === "ready"}<form class="create" onsubmit={importPublic}><label for="public-pack-link">{$t("Install a public pack from this relay")}</label><input id="public-pack-link" bind:value={importLink} placeholder="https://…/v1/packs/u_…" autocomplete="off" disabled={busy}/><button class="primary" disabled={busy||!importLink.trim()}>{$t("Install pack")}</button></form>{/if}
    </section>
    <section class="note"><strong>{$t("Formats and sharing")}</strong><p>{$t("The studio accepts supported images, GIF, WebM and TGS files. Animations are imported as-is; automatic conversion is not available.")}</p><p>{$t("Personal packs stay local until you explicitly publish them. Share a public link through this manager on the same relay.")}</p><button disabled={busy} onclick={settings}>{$t("Sticker and emoji settings")}</button></section>
  </main>
</section>
<style>
  .manager{box-sizing:border-box;display:flex;flex-direction:column;flex:1;min-width:0;min-height:0;height:100%;background:var(--bg-shell);color:var(--fg);overflow:hidden;position:relative;font:inherit}
  .pack-symbol{flex:0 0 42px;width:42px;height:42px;display:grid;place-items:center;color:var(--accent);background:var(--accent-soft);border-radius:50%}
  .pack-text{min-width:0;display:grid;gap:4px}.pack-text strong{font-size:14px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}small,.muted{font-size:12px;opacity:.72}
  header{display:flex;align-items:center;gap:12px;padding:12px 14px;border-bottom:1px solid var(--border);background:var(--bg-surface);flex:none}header span{display:grid;gap:3px}header .icon :global(svg){width:22px;height:22px}
  main{padding:14px;display:flex;flex-direction:column;gap:12px;overflow:auto;min-height:0;flex:1;overscroll-behavior:contain;box-sizing:border-box}
  main section,form{display:grid;gap:9px}p{margin:0;font-size:13px;line-height:1.45}.intro,.create,.note,.library{padding:13px;background:color-mix(in srgb,currentColor 5%,transparent);border-radius:var(--radius,12px)}.actions,.section-title{display:flex;align-items:center;gap:8px;flex-wrap:wrap}.section-title strong{flex:1}
  button{font:inherit;color:inherit;background:color-mix(in srgb,currentColor 8%,transparent);border:0;border-radius:var(--radius,9px);padding:9px 12px;cursor:pointer}button:hover:not(:disabled){background:color-mix(in srgb,currentColor 14%,transparent)}button:disabled{opacity:.55;cursor:default}button:focus-visible,input:focus-visible{outline:2px solid var(--accent);outline-offset:2px}.primary,.primary:hover:not(:disabled){background:var(--accent);color:var(--accent-contrast,#111)}.icon{min-width:36px;padding:7px}.pack{display:flex;align-items:center;gap:10px;text-align:left;width:100%}.pack-text{flex:1}.pack-symbol{flex-basis:34px;width:34px;height:34px;font-size:22px}.alert{color:var(--danger,#fd8d8d);padding:8px 12px}.create input{min-width:0;font:inherit;color:inherit;background:var(--surface);border:1px solid color-mix(in srgb,currentColor 23%,transparent);border-radius:var(--radius,9px);padding:10px}.note button{justify-self:start}
  .pack-line{display:flex;align-items:center;gap:6px}.pack-line .pack{flex:1;min-width:0}.public-pack{display:grid;gap:6px;padding:9px;border:1px solid color-mix(in srgb,currentColor 15%,transparent);border-radius:var(--radius,9px)}.public-pack code{font-size:12px;overflow-wrap:anywhere;user-select:text}.public-pack small{opacity:.7}
  @media(max-width:720px){main{padding:12px}}
</style>
