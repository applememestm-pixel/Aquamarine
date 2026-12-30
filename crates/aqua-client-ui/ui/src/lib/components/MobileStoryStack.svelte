<script lang="ts">
  import { ownAvatar } from "../people";
  /** Compact mobile entry point for live stories. */
  import { t } from "../i18n";
  import { icons } from "../icons";
  import { profile } from "../profile";
  import { avatars, peerCards } from "../people";
  import { chats } from "../stores";
  import { myLiveStories, storyOwners } from "../storyFeed";


  let { onopen, expanded, opacity, element = $bindable(null) }: {
    onopen: () => void;
    expanded: boolean;
    opacity: number;
    element?: HTMLButtonElement | null;
  } = $props();
  const stack = $derived([
    ...$storyOwners.slice(0, $myLiveStories.length ? 2 : 3),
    ...($myLiveStories.length ? [{ user: "", unseen: false }] : []),
  ]);
  const extra = $derived(Math.max(0, $storyOwners.length + Number($myLiveStories.length > 0) - stack.length));
  const hasUnseen = $derived($storyOwners.some((owner) => owner.unseen));

  function nameOf(user: string) {
    return $chats.find((chat) => chat.id === user)?.name ?? $peerCards[user]?.display_name ?? user;
  }

</script>

<button class="story-stack" class:unseen={hasUnseen} bind:this={element} onclick={onopen}
  aria-label={$t("Stories")} aria-expanded={expanded} style:opacity>
  {#if extra}<span class="extra" class:accent={hasUnseen}>+{extra}</span>{/if}
  <span class="faces" aria-hidden="true">
    {#each stack as owner, i (owner.user)}
      {@const photo = owner.user ? $avatars[owner.user] : $ownAvatar}
      <span class="face" class:unseen={owner.unseen} class:mine={!owner.user} style:--i={i}
        style:background-image={photo ? `url("${photo}")` : undefined}>
        {photo ? "" : (owner.user ? nameOf(owner.user) : $profile.display_name || "?").charAt(0).toUpperCase()}
        {#if !owner.user}<span class="published">{@html icons.check}</span>{/if}
      </span>
    {:else}
      <span class="face empty">{@html icons.play}</span>
    {/each}
  </span>
</button>

<style>
  .published { position: absolute; right: 0; bottom: 1px; width: 15px; height: 15px; border: 2px solid var(--bg-shell); border-radius: 50%;
    display: grid; place-items: center; background: var(--accent); color: #080c11; box-sizing: border-box; }
  .published :global(svg) { width: 9px; height: 9px; }
  .story-stack { display: inline-flex; align-items: center; gap: 5px; min-width: 0; border: 0; padding: 3px 5px; background: transparent; color: var(--fg-muted); cursor: pointer; }
  .faces { display: flex; align-items: center; padding-left: 8px; }
  .face { position: relative; z-index: var(--i); display: grid; place-items: center; width: 31px; height: 31px; margin-left: -7px; border: 2px solid var(--bg-shell); border-radius: 50%; background-color: var(--bg-surface-2); background-position: center; background-size: cover; color: var(--fg); font-size: 11px; font-weight: 700; }
  .face.empty :global(svg) { width: 17px; height: 17px; }
  .face.mine { box-shadow: 0 0 0 1.5px var(--accent); }
  .face.unseen { box-shadow: 0 0 0 1.5px var(--accent); }
  .extra { font-size: 12px; font-weight: 700; white-space: nowrap; }
  .extra.accent { color: var(--accent); }
  .story-stack:active { opacity: .72; }
</style>
