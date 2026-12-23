<script lang="ts">
  import { activeTab, incomingCard, selectChat } from "../stores";
  import { locked } from "../lock";
  import { chatLocks } from "../chatLocks";
  import { settings } from "../theme";
  import { tick } from "svelte";
  import { t } from "../i18n";
  const close = () => incomingCard.set(null);
  $effect(() => {
    const item = $incomingCard;
    if (!item) return;
    if ($locked || $chatLocks[item.peerId] || !$settings.notifyDesktop) { close(); return; }
    const timer = setTimeout(close, 5500);
    return () => clearTimeout(timer);
  });
  async function reply(peer: string) {
    close();
    if ($locked || $chatLocks[peer]) return;
    activeTab.set("chats");
    await selectChat(peer);
    await tick();
    document.querySelector<HTMLElement>('.composer [contenteditable="true"]')?.focus();
  }
</script>
<svelte:window onblur={close} />
{#if $incomingCard && !$locked && !$chatLocks[$incomingCard.peerId]}
  {@const item = $incomingCard}
  <aside aria-live="polite">
    <img src="/wave.png" alt="" />
    <button class="open" onclick={() => reply(item.peerId)}>
      <strong>{item.title}</strong>
      <span>{item.body}</span>
      <b>{$t("Reply")}</b>
    </button>
    <button class="dismiss" aria-label={$t("Close")} onclick={close}>×</button>
  </aside>
{/if}
<style>
  aside { position:fixed; z-index:1900; inset:calc(env(safe-area-inset-top,0px) + 42px) 14px auto auto; width:min(360px,calc(100vw - 28px)); box-sizing:border-box; display:grid; grid-template-columns:44px minmax(0,1fr) 32px; gap:12px; padding:16px; color:#f6fbff; background:#2b2e39; border:1px solid #ffffff13; border-radius:19px; box-shadow:0 8px 24px #0003 }
  img { width:44px }
  button { color:inherit; background:none; border:0; cursor:pointer; padding:0 }
  .open { text-align:left; display:grid; gap:5px; min-width:0 }
  strong,span { white-space:nowrap; overflow:hidden; text-overflow:ellipsis }
  span { color:#d4dee4 }
  b { color:#83e7dc; font-size:13px }
  .dismiss { background:#22252e; border-radius:50%; height:32px; font-size:20px }
  @media(prefers-reduced-motion:no-preference) { aside { animation:enter 185ms ease-out } }
  @keyframes enter { from { opacity:0; transform:translateY(-10px) } }
</style>
