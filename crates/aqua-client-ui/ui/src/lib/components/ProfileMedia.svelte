<script module lang="ts">
  export function isProfileVideo(url: string): boolean {
    return /\.(webm|mp4|mov|mkv|m4v)(?:[?#]|$)/i.test(url);
  }
</script>

<script lang="ts">
  import { streamSrc } from "../media";

  let { url, class: className = "", alt = "", lazy = false }: {
    url: string;
    class?: string;
    alt?: string;
    lazy?: boolean;
  } = $props();

  function playWhileVisible(video: HTMLVideoElement) {
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    let visible = false;
    function sync() {
      if (visible && !document.hidden && !reduced.matches) void video.play().catch(() => {});
      else video.pause();
    }
    const observer = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting;
      sync();
    });
    observer.observe(video);
    video.addEventListener("canplay", sync);
    document.addEventListener("visibilitychange", sync);
    reduced.addEventListener("change", sync);
    return {
      destroy() {
        observer.disconnect();
        video.removeEventListener("canplay", sync);
        document.removeEventListener("visibilitychange", sync);
        reduced.removeEventListener("change", sync);
        video.pause();
      },
    };
  }
</script>

{#if isProfileVideo(url)}
  <!-- svelte-ignore a11y_media_has_caption -->
  <video class={className} aria-label={alt || undefined} aria-hidden={!alt}
    use:streamSrc={url} use:playWhileVisible muted loop playsinline preload="metadata"></video>
{:else}
  <img class={className} src={url} {alt} loading={lazy ? "lazy" : undefined} decoding="async" draggable="false" />
{/if}

<style>
  img, video { width: 100%; height: 100%; display: block; object-fit: cover; pointer-events: none; }
</style>
