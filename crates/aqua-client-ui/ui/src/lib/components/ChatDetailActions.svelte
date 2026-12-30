<script module lang="ts">
  export interface DetailAction {
    id: string;
    label: string;
    icon: string;
    sub?: string;
    on?: boolean;
    run: () => void;
  }
</script>

<script lang="ts">
  import { t } from "../i18n";
  let { actions, onchoose }: { actions: DetailAction[]; onchoose: (action: DetailAction) => void } = $props();
</script>

{#if actions.length}
  <section class="detail-tools" aria-label={$t("Chat settings")}>
    <h3>{$t("Chat settings")}</h3>
    {#each actions as action (action.id)}
      <button onclick={() => onchoose(action)}>
        <span class="tool-icon" class:on={action.on} aria-hidden="true">{@html action.icon}</span>
        <span class="tool-text"><strong>{action.label}</strong>{#if action.sub}<small>{action.sub}</small>{/if}</span>
        <span class="tool-arrow" aria-hidden="true">›</span>
      </button>
    {/each}
  </section>
{/if}

<style>
  .detail-tools { padding: 4px 12px; margin: 0 0 12px; background: var(--bg-surface); color: var(--fg); border: 1px solid var(--border); border-radius: 12px; }
  h3 { margin: 0; padding: 8px 0 4px; color: var(--accent); font-size: 12px; }
  button { display: flex; align-items: center; gap: 10px; width: 100%; min-height: 44px; padding: 7px 0; border: 0; background: transparent; color: inherit; font: inherit; text-align: start; cursor: pointer; }
  button + button { border-top: 1px solid var(--border); }
  button:hover, button:focus-visible { background: var(--bg-hover); }
  .tool-icon { display: grid; flex: 0 0 24px; place-items: center; color: var(--fg-muted); }
  .tool-icon.on { color: var(--accent); }
  .tool-icon :global(svg) { width: 19px; height: 19px; }
  .tool-text { flex: 1; min-width: 0; display: grid; gap: 2px; }
  strong { font-size: 14px; font-weight: 500; overflow-wrap: anywhere; }
  small, .tool-arrow { color: var(--fg-muted); }
</style>
