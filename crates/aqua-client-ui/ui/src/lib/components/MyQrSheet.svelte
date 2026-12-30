<script lang="ts">
  import { tick } from "svelte";
  import { onBack } from "../back";
  import { api } from "../tauri";
  import { userQr } from "../qr";
  import { profileShareUrl } from "../profileLink";
  import { copyText } from "../clipboard";
  import { showToast } from "./Toast.svelte";
  import { t, tr } from "../i18n";
  import QrCode from "./QrCode.svelte";

  let { username, server, uid = "", name, onClose }: { username: string; server: string; uid?: string; name: string; onClose: () => void } = $props();
  let meetCode = $state("");
  let error = $state("");
  let webLink = $state<string | null>(null);
  const profileCode = $derived(webLink ?? userQr(username));
  $effect(() => {
    const u = username, r = server, id = uid;
    let current = true; webLink = null;
    void profileShareUrl(u, r, id).then(link => { if (current) webLink = link; });
    return () => { current = false; };
  });
  async function copyProfile() {
    const link = webLink;
    if (!link) return;
    showToast(tr(await copyText(link) ? "Copied" : "Copy blocked"));
  }

  $effect(() => {
    let current = true;
    void api.meetQr(name).then((value) => { if (current) meetCode = value; }).catch((e) => { if (current) error = String(e); });
    return () => { current = false; };
  });
  let full = $state<"profile" | "nearby" | null>(null);
  let dialog: HTMLDialogElement;
  let fullBack: HTMLButtonElement;
  let opener: HTMLButtonElement | null = null;
  function mountModal(el: HTMLDialogElement) {
    el.showModal(); // Webview top layer, styled wholly in-app; siblings inert.
    return { destroy() { if (el.open) el.close(); } };
  }
  async function expand(kind: "profile"|"nearby", event: MouseEvent) {
    opener = event.currentTarget as HTMLButtonElement;
    full = kind;
    await tick();
    fullBack?.focus();
  }
  async function dismiss() {
    if (full) {
      full = null;
      await tick();
      opener?.focus();
    } else onClose();
  }
  $effect(() => {
    // backOnce consumes its registration. Each full-screen/card transition
    // must own a fresh entry, otherwise the next Back closes Settings instead.
    const expanded = full;
    return onBack(() => { if (full === expanded) void dismiss(); });
  });
  function key(e: KeyboardEvent) {
    if (e.key === "Escape") { e.preventDefault(); e.stopImmediatePropagation(); void dismiss(); }
  }
</script>

<dialog class="veil" class:expanded={!!full} use:mountModal bind:this={dialog} data-own-back aria-label={$t("My QR codes")} onkeydown={key} oncancel={(e)=>{e.preventDefault();void dismiss();}} onclick={(e)=>{if(!full && e.target===dialog) void dismiss();}}>
  {#if full}
    <div class="full-screen">
      <header><button class="close full-back" bind:this={fullBack} onclick={dismiss} aria-label={$t("Back")}>‹</button><h2>{$t(full === "profile" ? "Profile" : "Meet nearby")}</h2></header>
      <div class="full-card">
        {#if full === "profile"}<QrCode text={profileCode} size={720} tg /><strong>@{username}</strong>{#if webLink}<button class="copy-link" onclick={copyProfile}>{$t("Copy profile link")}</button>{/if}
        {:else}<QrCode text={meetCode} size={720} plain /><strong>{name || username}</strong>{/if}
      </div>
    </div>
  {:else}
    <div class="sheet">
      <header><div><h2>{$t("My QR codes")}</h2><p>@{username}</p></div><button class="close" onclick={dismiss} aria-label={$t("Close")}>×</button></header>
      <div class="cards">
        <button class="card" onclick={(e)=>expand("profile", e)}><div class="copy"><h3>{$t("Profile")}</h3><p>{$t("Scan to open this profile")}</p></div><QrCode text={profileCode} size={188} tg /><strong>@{username}</strong></button>
        <button class="card" disabled={!meetCode} onclick={(e)=>expand("nearby", e)}><div class="copy"><h3>{$t("Meet nearby")}</h3><p>{$t("Scan to start a private nearby chat")}</p></div>{#if meetCode}<QrCode text={meetCode} size={188} plain />{:else if error}<p class="error">{tr("Could not create QR code")}</p>{:else}<div class="loading" aria-label={$t("Loading")}><span></span></div>{/if}<strong>{name || username}</strong></button>
      </div>
      {#if webLink}<button class="copy-link" onclick={copyProfile}>{$t("Copy profile link")}</button>{/if}
    </div>
  {/if}
</dialog>

<style>
  .veil { position: fixed; inset: 0; width:100%; height:100%; max-width:none; max-height:none; margin:0; border:0; box-sizing:border-box; color:var(--fg); display: grid; place-items: center; padding: 18px; background: rgba(4,8,10,.68); backdrop-filter: blur(8px); animation: veil-in 150ms ease-out; }
  .veil::backdrop { background:rgba(4,8,10,.68); }
  .veil.expanded { padding:0; background:var(--bg-shell); backdrop-filter:none; align-items:stretch; justify-items:stretch; }
  .full-screen { display:flex; flex-direction:column; min-width:0; min-height:0; width:100%; height:100%; padding:calc(12px + env(safe-area-inset-top)) calc(16px + env(safe-area-inset-right)) calc(18px + env(safe-area-inset-bottom)) calc(16px + env(safe-area-inset-left)); box-sizing:border-box; }
  .full-screen header { flex:none; margin-bottom:0; } .full-back { margin-left:0; margin-right:0; }
  .full-card { flex:1; min-height:0; display:flex; flex-direction:column; align-items:center; justify-content:center; gap:16px; }
  .full-card :global(.qr) { width:min(100%,720px,calc(100dvh - 126px)) !important; height:auto !important; aspect-ratio:1; }
  .full-card :global(svg) { width:100%; height:auto; } .full-card strong { overflow-wrap:anywhere; }
  button.card { width:100%; font:inherit; color:var(--fg); cursor:pointer; } button.card:disabled {cursor:default;}
  .sheet { width: min(760px, 100%); max-height: min(90dvh, 860px); overflow: auto; padding: 22px; border: 1px solid var(--border-strong); border-radius: calc(24px * var(--rk, 1)); color: var(--fg); background: var(--bg-surface); box-shadow: 0 24px 80px rgba(0,0,0,.42); animation: sheet-in 180ms cubic-bezier(.2,.8,.2,1); }
  header { display:flex; align-items:center; gap:14px; margin-bottom:18px; } h2,h3,p { margin:0; } h2 { font-size:20px; } header p { color:var(--fg-muted); margin-top:3px; }
  .close { margin-left:auto; width:38px; height:38px; border:0; border-radius:calc(12px * var(--rk, 1)); background:var(--bg-input); color:var(--fg); font:inherit; font-size:25px; cursor:pointer; }
  .cards { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:14px; }
  .card { min-width:0; display:flex; flex-direction:column; align-items:center; gap:12px; padding:18px 12px; border:1px solid var(--border); border-radius:calc(18px * var(--rk, 1)); background:var(--bg-input); text-align:center; }
  .copy h3 { font-size:16px; } .copy p { margin-top:4px; color:var(--fg-muted); font-size:13px; }
  .copy-link { margin-top:14px; width:100%; max-width:360px; align-self:center; padding:10px 15px; border:0; border-radius:calc(12px * var(--rk, 1)); background:var(--accent-soft); color:var(--accent); font:inherit; cursor:pointer; }
  .card strong { color:var(--accent); font-size:14px; overflow-wrap:anywhere; }
  .loading { width:188px; aspect-ratio:1; display:grid; place-items:center; color:var(--accent); } .loading span { width:24px; height:24px; border:3px solid var(--border-strong); border-top-color:var(--accent); border-radius:50%; animation:spin .7s linear infinite; }
  .error { min-height:188px; display:grid; place-items:center; color:var(--danger); font-size:13px; }
  @keyframes spin { to { transform:rotate(360deg); } } @keyframes veil-in { from { opacity:0; } } @keyframes sheet-in { from { opacity:0; transform:translateY(8px) scale(.99); } }
  @media (max-width:560px) { .veil { align-items:end; padding:0; } .sheet { width:100%; max-height:94dvh; padding:18px 14px calc(18px + env(safe-area-inset-bottom)); border-radius:calc(22px * var(--rk, 1)) calc(22px * var(--rk, 1)) 0 0; } .cards { grid-template-columns:1fr; } .card { display:grid; grid-template-columns:minmax(0,1fr) auto; text-align:left; gap:10px 14px; padding:12px; } .copy { align-self:end; } .card :global(svg) { grid-row:span 2; width:128px !important; height:128px !important; } .card strong { align-self:start; } .loading { width:128px; } .error { min-height:128px; width:128px; } }
  @media (prefers-reduced-motion:reduce) { .veil,.sheet,.loading span { animation:none; } }
</style>
