<script lang="ts">
  import { onBack } from "../back";
  import { api } from "../tauri";
  import { userQr } from "../qr";
  import { t, tr } from "../i18n";
  import QrCode from "./QrCode.svelte";

  let { username, server, name, onClose }: { username: string; server: string; name: string; onClose: () => void } = $props();
  let meetCode = $state("");
  let error = $state("");
  const profileCode = $derived(userQr(username, server));

  $effect(() => {
    let current = true;
    void api.meetQr(name).then((value) => { if (current) meetCode = value; }).catch((e) => { if (current) error = String(e); });
    return () => { current = false; };
  });
  $effect(() => onBack(onClose));
</script>

<div class="veil" role="presentation" onclick={(e) => { if (e.target === e.currentTarget) onClose(); }}>
  <div class="sheet" role="dialog" aria-modal="true" aria-label={$t("My QR codes")} tabindex="-1" data-own-back>
    <header><div><h2>{$t("My QR codes")}</h2><p>@{username}</p></div><button class="close" onclick={onClose} aria-label={$t("Close")}>×</button></header>
    <div class="cards">
      <article class="card"><div class="copy"><h3>{$t("Profile")}</h3><p>{$t("Scan to open this profile")}</p></div><QrCode text={profileCode} size={188} tg /><strong>@{username}</strong></article>
      <article class="card"><div class="copy"><h3>{$t("Meet nearby")}</h3><p>{$t("Scan to start a private nearby chat")}</p></div>{#if meetCode}<QrCode text={meetCode} size={188} plain />{:else if error}<p class="error">{tr("Could not create QR code")}</p>{:else}<div class="loading" aria-label={$t("Loading")}><span></span></div>{/if}<strong>{name || username}</strong></article>
    </div>
  </div>
</div>

<style>
  .veil { position: fixed; inset: 0; z-index: 1200; display: grid; place-items: center; padding: 18px; background: rgba(4,8,10,.68); backdrop-filter: blur(8px); animation: veil-in 150ms ease-out; }
  .sheet { width: min(760px, 100%); max-height: min(90dvh, 860px); overflow: auto; padding: 22px; border: 1px solid var(--border-strong); border-radius: calc(24px * var(--rk, 1)); color: var(--fg); background: var(--bg-surface); box-shadow: 0 24px 80px rgba(0,0,0,.42); animation: sheet-in 180ms cubic-bezier(.2,.8,.2,1); }
  header { display:flex; align-items:center; gap:14px; margin-bottom:18px; } h2,h3,p { margin:0; } h2 { font-size:20px; } header p { color:var(--fg-muted); margin-top:3px; }
  .close { margin-left:auto; width:38px; height:38px; border:0; border-radius:calc(12px * var(--rk, 1)); background:var(--bg-input); color:var(--fg); font:inherit; font-size:25px; cursor:pointer; }
  .cards { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:14px; }
  .card { min-width:0; display:flex; flex-direction:column; align-items:center; gap:12px; padding:18px 12px; border:1px solid var(--border); border-radius:calc(18px * var(--rk, 1)); background:var(--bg-input); text-align:center; }
  .copy h3 { font-size:16px; } .copy p { margin-top:4px; color:var(--fg-muted); font-size:13px; }
  .card strong { color:var(--accent); font-size:14px; overflow-wrap:anywhere; }
  .loading { width:188px; aspect-ratio:1; display:grid; place-items:center; color:var(--accent); } .loading span { width:24px; height:24px; border:3px solid var(--border-strong); border-top-color:var(--accent); border-radius:50%; animation:spin .7s linear infinite; }
  .error { min-height:188px; display:grid; place-items:center; color:var(--danger); font-size:13px; }
  @keyframes spin { to { transform:rotate(360deg); } } @keyframes veil-in { from { opacity:0; } } @keyframes sheet-in { from { opacity:0; transform:translateY(8px) scale(.99); } }
  @media (max-width:560px) { .veil { align-items:end; padding:0; } .sheet { width:100%; max-height:94dvh; padding:18px 14px calc(18px + env(safe-area-inset-bottom)); border-radius:calc(22px * var(--rk, 1)) calc(22px * var(--rk, 1)) 0 0; } .cards { grid-template-columns:1fr; } .card { display:grid; grid-template-columns:minmax(0,1fr) auto; text-align:left; gap:10px 14px; padding:12px; } .copy { align-self:end; } .card :global(svg) { grid-row:span 2; width:128px !important; height:128px !important; } .card strong { align-self:start; } .loading { width:128px; } .error { min-height:128px; width:128px; } }
  @media (prefers-reduced-motion:reduce) { .veil,.sheet,.loading span { animation:none; } }
</style>
