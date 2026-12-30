<script module lang="ts">
  /** Chat id → when it was last open (ms). The snow pile grows with the time
   *  away from a chat (PC only; Settings → Appearance → Snow). */
  const KEY = "aqua.chatSeenAt.v1";
  function load(): Record<string, number> { try { return JSON.parse(localStorage.getItem(KEY) || "{}"); } catch { return {}; } }
  export function lastOpened(id: string): number | null { return load()[id] ?? null; }
  export function markOpened(id: string) {
    try {
      const m = load();
      m[id] = Date.now();
      const keys = Object.keys(m);
      if (keys.length > 3000) for (const k of keys.slice(0, keys.length - 3000)) delete m[k];
      localStorage.setItem(KEY, JSON.stringify(m));
    } catch { /* storage blocked: no piles */ }
  }
  /** Pile height (px) for being away `ms`: an hour ≈ a dusting, a day ≈ a
   *  drift, a week and more — knee-deep (capped). */
  export function pileFor(ms: number): number {
    const h = ms / 3_600_000;
    if (h < 1) return 0;
    return Math.round(Math.min(120, 6 + Math.log2(1 + h) * 14));
  }
</script>

<script lang="ts">
  /** exteraGram's snow: a few flakes drifting down; `pile` — a snowdrift at
   *  the bottom that melts away after a while (or at a tap). */
  import { t } from "../i18n";

  let { count = 18, pile = 0 }: { count?: number; pile?: number } = $props();
  const layers = $derived.by(() => Array.from({ length: 2 }, (_, layer) => ({
    duration: 12 + layer * 7,
    flakes: Array.from({ length: Math.ceil(count / 2) }, () => ({
      x: Math.random() * 100, y: Math.random() * 100, size: 2 + Math.random() * 3.5,
    })),
  })));
  let melting = $state(false);
  let melted = $state(false);
  $effect(() => {
    void pile;
    melting = false;
    melted = false;
    if (!pile) return;
    const t = setTimeout(() => (melting = true), 25_000);
    return () => clearTimeout(t);
  });
  // A bumpy top edge, the same for a given height.
  const bumps = $derived(Array.from({ length: 9 }, (_, i) => 30 + ((i * 37 + pile) % 23)));
</script>

<div class="snow" aria-hidden="true">
  {#each layers as layer (layer.duration)}
    <div class="flurry" style:--duration="{layer.duration}s">
      {#each [0, 1] as repeat (repeat)}
        <div class="flakes">
          {#each layer.flakes as flake, i (i)}
            <i style:left="{flake.x}%" style:top="{flake.y}%" style:--size="{flake.size}px"></i>
          {/each}
        </div>
      {/each}
    </div>
  {/each}
</div>
{#if pile > 0 && !melted}
  <div class="pile-area" style:--h="{pile}px">
    <button class="pile" class:melting disabled={melting} onclick={() => (melting = true)}
      ontransitionend={(event) => {
        if (melting && event.propertyName === "opacity") melted = true;
      }} aria-label={$t("Clear snow")}>
      <svg viewBox="0 0 100 40" preserveAspectRatio="none" aria-hidden="true">
        <path d={`M0 40 L0 ${bumps[0] / 2} ${bumps.map((b, i) => `Q ${i * 12.5 + 6} ${b / 3} ${(i + 1) * 12.5} ${b / 2}`).join(" ")} L100 40 Z`} />
      </svg>
    </button>
  </div>
{/if}

<style>
  .snow { position: absolute; inset: 0; z-index: 4; pointer-events: none; overflow: hidden; }
  .flurry { position: absolute; inset: -100% 0 0; animation: snow var(--duration) linear infinite; }
  :global(html.wk-linux.wk-lowfx) .flurry { animation: none; }
  .flakes { position: relative; height: 50%; }
  .flakes i { position: absolute; width: var(--size); height: var(--size); border-radius: 50%; background: #fff; opacity: .7; }
  @keyframes snow { to { transform: translateY(50%); } }
  .pile-area { position: absolute; inset: auto 0 0; height: var(--h); z-index: 5; overflow: hidden; pointer-events: none; }
  .pile {
    display: block; width: 100%; height: 100%; margin: 0; padding: 0; border: 0; background: none;
    cursor: pointer; pointer-events: auto;
    transition: transform 650ms var(--ease-out), opacity 650ms ease-out;
    animation: pile-in 450ms var(--ease-out);
  }
  .pile svg { width: 100%; height: 100%; display: block; }
  .pile path { fill: #f4f8ff; }
  .pile.melting { transform: translateY(100%); opacity: 0; pointer-events: none; }
  @keyframes pile-in { from { transform: translateY(100%); } }
  :global(html.reduce-motion) .snow, :global(html.reduce-motion) .pile-area,
  :global(html.ps-particles) .snow, :global(html.ps-particles) .pile-area { display: none; }
  @media (prefers-reduced-motion: reduce) { .snow, .pile-area { display: none; } }
</style>
