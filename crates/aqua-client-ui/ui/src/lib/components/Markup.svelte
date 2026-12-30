<script lang="ts">
  import { askConfirm } from "./Confirm.svelte";
  import { emojiStyle, emojiRuns } from "../reactionPack";
  import EmojiArt from "./EmojiArt.svelte";
  /**
   * Renders formatted text (lib/markup.ts) — chat messages, articles and
   * Telegraph pages. Plain Svelte elements only (no {@html}).
   */
  import { parseBlocks, fmtDate, type Block, type Inline, type Mode, type GalleryRef } from "../markup";
  import type { ArticleMedia } from "../types";
  import { objectUrl, mediaUrl, fmtDuration } from "../media";
  import { openLink } from "../reader";
  import { openProfile } from "./ProfileModal.svelte";
  import { articleMediaPositionKey } from "../mediaPositions";
  import { openGallery } from "./Lightbox.svelte";
  import { showToast } from "./Toast.svelte";
  import { tr } from "../i18n";
  import { api } from "../tauri";

  /** @name: a public group / channel's (open it, or ask to join), else a person's profile. */
  async function openMention(name: string) {
    let g: Awaited<ReturnType<typeof api.groupLookup>> = null;
    try { g = await api.groupLookup(name); } catch { g = null; }
    if (!g) return openProfile(name);
    const [{ groupMap, requestJoinGroup }, { selectChat }, { get }] = await Promise.all([import("../groups"), import("../stores"), import("svelte/store")]);
    if (get(groupMap)[g.gid]) { await selectChat(g.gid); return; }
    if (!(await askConfirm({title: tr("Ask to join {t} (@{n})?", { t: g.title || g.username, n: g.username })}))) return;
    try { await requestJoinGroup(g.gid, g.admin, g.title, ""); showToast(tr("Request sent to @{a}", { a: g.admin })); }
    catch (e) { showToast(String(e)); }
  }
  import AnimatedMedia from "./AnimatedMedia.svelte";
  import Carousel, { type CarouselItem } from "./Carousel.svelte";
  import LinkPreview from "./LinkPreview.svelte";

  interface Props {
    /** Raw text, or pre-parsed blocks. */
    src?: string;
    blocks?: Block[];
    mode?: Mode;
    /** Display URLs for gallery blocks (indexes from the article). */
    images?: string[];
    /** Article videos referenced as `v<N>` in galleries. */
    media?: ArticleMedia[];
    /** Composer preview: local files not uploaded yet (index → path URL). */
    localMedia?: Record<number, string>;
    /** Custom emoji lookup ("pack/file" → media). */
    resolveEmoji?: (key: string) => { url: string; mime: string } | undefined;
    /** Small bubbles: tighter spacing, no thumbnails under carousels. */
    compact?: boolean;
    resumePrefix?: string | false;
    restricted?: boolean;
  }
  let { src = "", blocks, mode = "message", images = [], media = [], localMedia = {}, resolveEmoji, compact = false, resumePrefix=false, restricted=false }: Props = $props();

  /** data: URLs → blob: URLs once (re-parsing them on every render lags). */
  let imgs = $derived(images.map((u) => objectUrl(u)));

  function slideItems(refs: GalleryRef[]): CarouselItem[] {
    return refs.flatMap((r): CarouselItem[] => {
      if (r.kind === "image") return [{ kind: "image", src: imgs[r.i] ?? "" }];
      const m = media[r.i];
      if (!m || m.kind !== "video") return [];
      const local = localMedia[r.i];
      const label = [m.name.replace(/\.[a-z0-9]{2,5}$/i, ""), fmtDuration(m.duration)].filter(Boolean).join(" · ");
      return [{
        kind: "video",
        poster: m.poster ? objectUrl(m.poster) : undefined,
        src: local,
        resolve: local ? undefined : () => mediaUrl(m),
        label, mediaId:m.cid, resumeKey:local||restricted?false:articleMediaPositionKey(resumePrefix,m.cid),
      }];
    });
  }

  let tree = $derived(blocks ?? parseBlocks(src, mode));

  function emojiFallback(key: string): string {
    const f = key.split("/").pop() ?? "";
    const i = f.indexOf("_");
    return i > 0 ? f.slice(0, i) : "▫";
  }
  function click(e: MouseEvent, href: string) {
    e.preventDefault();
    e.stopPropagation();
    void openLink(href);
  }
  function reveal(e: Event) {
    e.stopPropagation();
    (e.currentTarget as HTMLElement).classList.add("shown");
  }
  async function copyPre(text: string) {
    try { await navigator.clipboard.writeText(text); showToast(tr("Copied")); } catch { /* ignore */ }
  }
  /** Clicked slide `i` of a carousel: open its photos full screen. */
  function openPhotos(items: CarouselItem[], i: number) {
    const photos = items.filter((x) => x.kind === "image" && x.src);
    const at = photos.indexOf(items[i]);
    if (photos.length) openGallery(photos.map((x) => ({ url: x.src!, kind: "image" as const })), Math.max(0, at),undefined,undefined,restricted);
  }
</script>

{#snippet inl(nodes: Inline[])}
  {#each nodes as n, k (k)}
    {#if n.t === "text"}{#if $emojiStyle === "system"}{n.v}{:else}{#each emojiRuns(n.v) as run}{#if run.emoji}<span class="mk-emoji"><EmojiArt token={run.text} /></span>{:else}{run.text}{/if}{/each}{/if}{:else if n.t === "br"}<br />{:else if n.t === "emoji"}
      {@const m = resolveEmoji?.(n.key)}
      {#if m}<span class="mk-emoji" title={emojiFallback(n.key)}><AnimatedMedia src={m.url} mime={m.mime} alt={emojiFallback(n.key)} play="auto" /></span>{:else}{emojiFallback(n.key)}{/if}
    {:else if n.t === "code"}<code class="mk-code">{n.v}</code>{:else if n.t === "b"}<strong>{@render inl(n.c)}</strong>{:else if n.t === "i"}<em>{@render inl(n.c)}</em>{:else if n.t === "u"}<u>{@render inl(n.c)}</u>{:else if n.t === "s"}<s>{@render inl(n.c)}</s>{:else if n.t === "spoiler"}<!-- svelte-ignore a11y_click_events_have_key_events --><span class="mk-spoiler" role="button" tabindex="0" title={tr("Spoiler — click to show")} onclick={reveal}>{@render inl(n.c)}</span>{:else if n.t === "link"}<a class="mk-link" href={n.href} title={n.href} onclick={(e) => click(e, n.href)}>{@render inl(n.c)}</a>{:else if n.t === "mention"}<button class="mk-mention" onclick={(e) => { e.stopPropagation(); void openMention(n.v); }}>@{n.v}</button>{:else if n.t === "hashtag"}<span class="mk-tag">#{n.v}</span>{:else if n.t === "botcmd"}<button class="mk-cmd" onclick={(e) => { e.stopPropagation(); window.dispatchEvent(new CustomEvent("aqua:botcmd", { detail: n.v })); }}>/{n.v}</button>{:else if n.t === "date"}<span class="mk-date" title={new Date(n.at * 1000).toString()}>📅 {fmtDate(n.at)}</span>{/if}
  {/each}
{/snippet}

{#snippet blocksOf(list: Block[])}
  {#each list as b, k (k)}
    {#if b.t === "p"}
      <p class="mk-p">{@render inl(b.c)}</p>
    {:else if b.t === "h1"}
      <h3 class="mk-h1">{@render inl(b.c)}</h3>
    {:else if b.t === "h2"}
      <h4 class="mk-h2">{@render inl(b.c)}</h4>
    {:else if b.t === "quote"}
      <blockquote class="mk-quote" class:pull={b.pull}>{@render blocksOf(b.c)}</blockquote>
    {:else if b.t === "pre"}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <pre class="mk-pre" title={tr("Click to copy")} onclick={(e) => { e.stopPropagation(); void copyPre(b.v); }}>{#if b.lang}<span class="mk-lang">{b.lang}</span>{/if}<code>{b.v}</code></pre>
    {:else if b.t === "ul"}
      <ul class="mk-list">{#each b.items as it, j (j)}<li>{@render inl(it)}</li>{/each}</ul>
    {:else if b.t === "ol"}
      <ol class="mk-list" start={b.start ?? 1}>{#each b.items as it, j (j)}<li>{@render inl(it)}</li>{/each}</ol>
    {:else if b.t === "hr"}
      <hr class="mk-hr" />
    {:else if b.t === "gallery"}
      {@const items = slideItems(b.items)}
      <figure class="mk-fig">
        <Carousel {items} {restricted} aspect={compact ? 16 / 10 : 4 / 3} thumbs={!compact && items.length > 1} onopen={(i) => openPhotos(items, i)} />
        {#if b.caption}<figcaption>{@render inl(b.caption)}</figcaption>{/if}
      </figure>
    {:else if b.t === "video" || b.t === "embed"}
      <figure class="mk-fig">
        <LinkPreview url={b.url} />
        {#if b.caption}<figcaption>{@render inl(b.caption)}</figcaption>{/if}
      </figure>
    {/if}
  {/each}
{/snippet}

<div class="mk" class:compact class:msg={mode === "message"} class:article={mode === "article"}>{@render blocksOf(tree)}</div>

<style>
  .mk { min-width: 0; overflow-wrap: anywhere; }
  /* Chat bubbles: text flows inline so the time stamp floats after it. */
  .mk.msg { display: inline; }
  .mk.msg .mk-p { display: inline; }
  .mk-p { margin: 0; white-space: pre-wrap; }
  /* Long articles: skip layout / paint of what's far off screen. */
  .article > :global(*) { content-visibility: auto; contain-intrinsic-size: auto 120px; }
  .article .mk-p { margin: 0 0 0.85em; white-space: normal; }
  .mk-h1 { font-size: 1.3em; font-weight: 800; margin: 1.1em 0 0.4em; letter-spacing: -0.01em; line-height: 1.25; }
  .mk-h2 { font-size: 1.1em; font-weight: 700; margin: 1em 0 0.35em; color: var(--fg-muted); }
  .mk > :first-child { margin-top: 0; }
  .mk-quote {
    margin: 4px 0;
    padding: 3px 10px;
    border-left: 3px solid var(--accent);
    border-radius: calc(4px * var(--rk, 1));
    background: color-mix(in srgb, var(--accent) 9%, transparent);
  }
  .article .mk-quote { margin: 0.9em 0; padding: 8px 14px; }
  .mk-quote > :global(:last-child) { margin-bottom: 0; }
  .mk-quote.pull {
    border-left: none; background: none; text-align: center;
    font-size: 1.15em; font-style: italic; color: var(--fg-muted);
    padding: 0.6em 1.5em;
  }
  .mk-pre {
    position: relative;
    margin: 4px 0;
    padding: 8px 10px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: calc(8px * var(--rk, 1));
    font-family: var(--font-mono);
    font-size: 0.88em;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-x: auto;
    cursor: copy;
  }
  .article .mk-pre { margin: 0.9em 0; }
  .mk-lang { display: block; font-size: 0.8em; color: var(--accent); font-weight: 700; margin-bottom: 4px; text-transform: lowercase; }
  .mk-code {
    font-family: var(--font-mono);
    font-size: 0.9em;
    padding: 1px 5px;
    border-radius: calc(4px * var(--rk, 1));
    background: var(--bg-input);
    color: var(--accent);
  }
  .mk-list { margin: 0.2em 0 0.85em; padding-left: 1.4em; }
  .mk-list li { margin-bottom: 0.25em; }
  .mk-hr { border: none; height: 1px; background: var(--border-strong); margin: 1.4em 15%; }
  .mk-fig { margin: 0.8em 0; }
  .compact .mk-fig { margin: 6px 0; }
  .mk-fig figcaption { font-size: 0.86em; color: var(--fg-dim); text-align: center; margin-top: 6px; }
  .mk-link { color: var(--accent); text-decoration: underline; text-decoration-color: color-mix(in srgb, var(--accent) 45%, transparent); cursor: pointer; word-break: break-word; }
  .mk-link:hover { text-decoration-color: var(--accent); }
  .mk-date { color: var(--accent); font-weight: 600; text-decoration: underline dotted; text-underline-offset: 3px; cursor: help; white-space: nowrap; }
  .mk-mention { all: unset; color: var(--accent); cursor: pointer; font-weight: 600; }
  .mk-mention:hover { text-decoration: underline; }
  .mk-tag { color: var(--accent); }
  .mk-spoiler {
    border-radius: calc(4px * var(--rk, 1));
    background: var(--fg-dim);
    color: transparent;
    cursor: pointer;
    transition: background 0.2s, color 0.2s;
    user-select: none;
  }
  .mk-spoiler :global(*) { visibility: hidden; }
  .mk-spoiler:global(.shown) { background: color-mix(in srgb, var(--fg) 8%, transparent); color: inherit; user-select: text; cursor: text; }
  .mk-spoiler:global(.shown) :global(*) { visibility: visible; }
  .mk-emoji { display: inline-block; width: 1.35em; height: 1.35em; vertical-align: -0.3em; margin: 0 1px; }
  .mk-emoji :global(img), .mk-emoji :global(video) { width: 100%; height: 100%; object-fit: contain; }
  strong { font-weight: 700; }
  .mk-cmd { background: none; border: none; padding: 0; font: inherit; color: var(--accent); cursor: pointer; }
  .mk-cmd:hover { text-decoration: underline; }
</style>
