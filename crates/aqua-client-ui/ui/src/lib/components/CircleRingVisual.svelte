<script lang="ts">
  let { played = 0, buffered = 0, bright = false, dragging = false, headRadius = 5.5 }: {
    played?: number; buffered?: number; bright?: boolean; dragging?: boolean; headRadius?: number;
  } = $props();
  const fraction = (value: number) => Math.max(0, Math.min(100, Number.isFinite(value) ? value : 0));
  const playedOffset = $derived(1000 - fraction(played) * 10);
  const bufferedOffset = $derived(1000 - fraction(buffered) * 10);
  const headAngle = $derived(fraction(played) / 100 * Math.PI * 2 - Math.PI / 2);
  const headX = $derived(120 + 114 * Math.cos(headAngle));
  const headY = $derived(120 + 114 * Math.sin(headAngle));
</script>

<g class="ring-visual" class:bright class:dragging aria-hidden="true">
  <circle class="ring-track" cx="120" cy="120" r="114" pathLength="1000" />
  <circle class="ring-buffered" cx="120" cy="120" r="114" pathLength="1000" style:stroke-dashoffset={bufferedOffset} />
  <circle class="ring-played" cx="120" cy="120" r="114" pathLength="1000" style:stroke-dashoffset={playedOffset} />
  <circle class="ring-thumb" cx={headX} cy={headY} r={headRadius} />
</g>

<style>
  .ring-visual { pointer-events:none; }
  .ring-track,.ring-buffered,.ring-played {
    fill:none; stroke-width:2;
    transform:rotate(-90deg); transform-origin:120px 120px;
    transition:opacity 150ms ease, stroke-width 150ms ease;
  }
  .ring-track { stroke:var(--fg); opacity:var(--circle-track-opacity,.08); }
  .ring-buffered,.ring-played { stroke-dasharray:1000; stroke-linecap:round; }
  .ring-buffered { stroke:var(--fg); opacity:var(--circle-buffer-opacity,.06); }
  .ring-played { stroke:var(--accent); opacity:var(--circle-played-opacity,.20);
    transition:opacity 150ms ease, stroke-width 150ms ease; }
  .ring-thumb { fill:var(--accent); stroke:var(--bg-surface); stroke-width:1.6;
    opacity:var(--circle-head-opacity,0); pointer-events:none; transition:opacity 150ms ease; }
  .bright .ring-track,.dragging .ring-track { opacity:var(--circle-track-opacity,.28); }
  .bright .ring-buffered,.dragging .ring-buffered { opacity:var(--circle-buffer-opacity,.24); }
  .bright .ring-played,.dragging .ring-played { opacity:var(--circle-played-opacity,.94); }
  .bright .ring-thumb,.dragging .ring-thumb { opacity:1; }
  .bright .ring-track,.bright .ring-buffered,.bright .ring-played,
  .dragging .ring-track,.dragging .ring-buffered,.dragging .ring-played { stroke-width:3.5; }
  @media(prefers-reduced-motion:reduce) { .ring-track,.ring-buffered,.ring-played,.ring-thumb { transition:none; } }
</style>
