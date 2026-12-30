<script lang="ts">
  import AnimatedMedia from "./AnimatedMedia.svelte";
  import { emojiStyle, emojiFonts, brokenReaction, emojiPacks, parseReaction, reactionPack, reactionUrl } from "../reactionPack";

  let { token, play = "never" }: { token: string; play?: "never" | "hover" | "auto" } = $props();
  const emoji = $derived(parseReaction(token).emoji);
  const art = $derived.by(() => {
    void $emojiPacks;
    return reactionUrl(token, $reactionPack.items, $emojiStyle);
  });
</script>

{#if art}
  <span class="art"><AnimatedMedia emoji src={art.url} mime={art.mime} alt={emoji} {play} lazy onbroken={brokenReaction} /></span>
{:else}
  <span style:font-family={emojiFonts[$emojiStyle]}>{emoji}</span>
{/if}

<style>
  .art { display: grid; width: 1.15em; height: 1.15em; }
  .art :global(.am) { width: 100%; height: 100%; }
</style>
