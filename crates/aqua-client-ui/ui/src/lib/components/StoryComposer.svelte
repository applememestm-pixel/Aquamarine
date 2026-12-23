<script lang="ts">
  /**
   * Before a story goes up (Telegram): the picture / video, a caption, who
   * may see it (everyone, my contacts, close friends, chosen people) and
   * how long it lives (6 / 12 / 24 / 48 h). The choice is remembered.
   */
  import { untrack } from "svelte";
  import { t, tr } from "../i18n";
  import { api, assetUrl } from "../tauri";
  import { editAndSend, editVideoAndSend } from "../panels/photoEditor";
  import { onBack } from "../back";
  import { streamSrc } from "../media";
  import { chats } from "../stores";
  import { avatars } from "../people";
  import { storyDraft } from "../storyFeed";
  import { postStory, closeFriends, storyDefaults, type StoryAudience } from "../stories";
  import { showToast } from "./Toast.svelte";
  import { IS_MOBILE } from "../platform";

  type Frame = { path: string; caption: string };
  let frames = $state<Frame[]>([]);
  let index = $state(0);
  let capturing = $state(false);
  const draft = $derived(frames[index]);
  const isVideo = $derived(!!draft && /\.(mp4|webm|mov|m4v|mkv|3gp)$/i.test(draft.path));

  let aud = $state<StoryAudience>($storyDefaults.aud);
  let sel = $state<string[]>([...$storyDefaults.sel]);
  let hours = $state($storyDefaults.hours);
  /** Choosing people: for close friends or for "selected". */
  let picking = $state<null | "close" | "selected">(null);
  let pickSet = $state<string[]>([]);
  let q = $state("");
  let posting = $state(false);

  const isOpen = $derived(!!$storyDraft);
  $effect(() => {
    if (!isOpen) { frames = []; return; }
    frames = untrack(() => ($storyDraft!.paths ?? [$storyDraft!.path]).map(path => ({path, caption:""})));
    index = 0;
    const defaults = untrack(() => $storyDefaults);
    picking = null; posting = false;
    aud = defaults.aud; sel = [...defaults.sel]; hours = defaults.hours;
    let release = onBack(handleBack);
    function handleBack() {
      if (posting || editing || capturing) release = onBack(handleBack);
      else close();
    }
    return () => release();
  });
  const isPicking = $derived(!!picking);
  $effect(() => { if (isPicking) return onBack(() => (picking = null)); });

  const people = $derived($chats.filter((c) => !c.id.startsWith("grp_") && !c.id.startsWith("__") && !c.channel));
  const shown = $derived(q.trim() ? people.filter((c) => c.name.toLowerCase().includes(q.trim().toLowerCase()) || c.id.includes(q.trim().toLowerCase())) : people);

  function close() { if (!posting && !editing && !capturing) storyDraft.set(null); }
  async function addFrame(camera: boolean) {
    if (capturing || posting || editing || frames.length >= 10) return;
    capturing = true;
    const session = $storyDraft;
    try {
      let paths: string[];
      if (camera) {
        const {captureSession} = await import("./CameraCapture.svelte");
        paths = await captureSession(10 - frames.length, true);
      } else {
        const {openFileDialog} = await import("../dialog");
        const picks = await openFileDialog({multiple: true, directory: false, title: tr("Add a story"),
          filters:[{name:tr("Photo or video"),extensions:["jpg","jpeg","png","webp","gif","mp4","webm","mov","m4v"]}]});
        paths = Array.isArray(picks) ? picks.map(String) : picks ? [String(picks)] : [];
      }
      if (paths.length > 10 - frames.length) showToast(tr("Select up to 10 items at a time"));
      for (const source of paths.slice(0,10 - frames.length)) {
        const path = /^(content|file):/.test(source) ? await api.pickedMediaPath(source) : source;
        if (session !== $storyDraft) return;
        frames.push({path, caption:""});
        index = frames.length - 1;
      }
    } catch (e) { showToast(tr("Could not open") + " · " + String(e)); }
    finally { capturing = false; }
  }
  function removeFrame() {
    if (frames.length < 2) return;
    frames.splice(index, 1);
    index = Math.min(index, frames.length - 1);
  }
  /** Telegram's story editor: crop, draw, text, stickers, filters. */
  let editing = $state(false);
  async function edit() {
    const d = draft;
    if (!d || posting || editing || capturing) return;
    editing = true;
    try {
      if (isVideo) {
        await editVideoAndSend({peerId:"__story__", path:d.path, url:assetUrl(d.path), caption:d.caption,
          deliver: (path, text) => { d.path = path; d.caption = text; }});
        return;
      }
      const bytes = await api.readUserImage(d.path);
      const name = d.path.split(/[\\/]/).pop() || "story.jpg";
      const mime = /\.png$/i.test(name) ? "image/png" : /\.webp$/i.test(name) ? "image/webp" : "image/jpeg";
      await editAndSend({ path: d.path, bytes, mime, name, peerId: "__story__", doneLabel: "Done",
        deliver: async (n, _m, b) => { d.path = await api.saveTempFile(n, b); } });
    } catch (e) {
      showToast(`${tr("Could not open the editor")}: ${e}`, 5000);
    } finally { editing = false; }
  }
  function openPick(k: "close" | "selected") {
    picking = k;
    pickSet = k === "close" ? [...$closeFriends] : [...sel];
    q = "";
  }
  function donePick() {
    if (picking === "close") { closeFriends.set([...pickSet]); aud = "close"; }
    else { sel = [...pickSet]; aud = "selected"; }
    picking = null;
  }
  const toggle = (id: string) => (pickSet = pickSet.includes(id) ? pickSet.filter((x) => x !== id) : [...pickSet, id]);

  async function post() {
    const d = draft;
    if (!d || posting || editing || capturing) return;
    if (aud === "selected" && !sel.length) { openPick("selected"); return; }
    posting = true;
    storyDefaults.set({ aud, sel: [...sel], hours });
    const opts = { aud, sel: [...sel], hours };
    try {
      index = 0;
      while (frames.length) {
        const frame = frames[0];
        await postStory(frame.path, {...opts, caption:frame.caption});
        // A retry only sends frames not yet published.
        frames.shift();
      }
      storyDraft.set(null);
      showToast(tr("Story posted — it's visible for {n} hours", { n: hours }), 3500);
    } catch (e) {
      showToast(`${tr("Could not post the story")}: ${e}`, 6000);
    } finally {
      posting = false;
    }
  }

  const AUD: [StoryAudience, string, string][] = [
    ["all", "Everyone", "Everyone you chat with"],
    ["contacts", "My contacts", "Only people in your contacts"],
    ["close", "Close friends", "A green ring — only for them"],
    ["selected", "Selected people", "Only the people you choose"],
  ];
</script>

{#if draft && !capturing}
  <div class="sc" data-phone-full class:phone={IS_MOBILE} role="dialog" aria-modal="true" aria-label={$t("New story")} data-own-back>
    <div class="card">
      {#if !picking}
        <div class="head">
          <button class="ic" data-x disabled={posting} onclick={close} aria-label={$t("Close")}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M6 6l12 12M18 6 6 18"/></svg>
          </button>
          <b>{$t("New story")}</b>
        </div>
        <div class="body">
          <div class="pv">
            {#if isVideo}
              <!-- svelte-ignore a11y_media_has_caption -->
              <video use:streamSrc={assetUrl(draft.path)} autoplay={!editing} loop muted playsinline></video>
            {:else}
              <img class="bg" src={assetUrl(draft.path)} alt="" aria-hidden="true" />
              <img class="fg" src={assetUrl(draft.path)} alt="" />
            {/if}
          </div>
          <fieldset class="side" disabled={posting || editing} aria-busy={posting}>
            {#if frames.length > 1}
              <div class="strip">
                {#each frames as frame, i}
                  <button class:on={i === index} aria-pressed={i === index} onclick={() => index = i}>
                    {#if /[.](mp4|webm|mov|m4v|mkv|3gp)$/i.test(frame.path)}▶{:else}<img alt="" src={assetUrl(frame.path)} />{/if}
                    <span>{i+1}</span>
                  </button>
                {/each}
              </div>
            {/if}
            <div class="frame-actions">
              <button onclick={() => addFrame(true)} disabled={frames.length >= 10}>＋ {$t("Camera")}</button>
              <button onclick={() => addFrame(false)} disabled={frames.length >= 10}>{$t("Gallery")}</button>
              <button onclick={edit}>{$t("Edit")}</button>
              {#if frames.length > 1}<button aria-label={$t("Remove")} onclick={removeFrame}>×</button>{/if}
            </div>
            <input class="cap" maxlength="200" placeholder={$t("Add a caption…")} bind:value={frames[index].caption}
              onkeydown={(e) => { if (!IS_MOBILE && !e.isComposing && e.key === "Enter") { e.preventDefault(); void post(); } }} />
            <div class="lbl">{$t("Who can see this story")}</div>
            <div class="rows">
              {#each AUD as [k, label, hint] (k)}
                <div class="row" class:on={aud === k}>
                  <button class="pick" onclick={() => { if (k === "selected" && !sel.length) openPick("selected"); else aud = k; }}>
                    <span class="radio" class:green={k === "close"}></span>
                    <span class="txt"><b>{$t(label)}</b><small>{k === "close" ? $t("{n} people", { n: $closeFriends.length }) : k === "selected" ? $t("{n} people", { n: sel.length }) : $t(hint)}</small></span>
                  </button>
                  {#if k === "close" || k === "selected"}
                    <button class="edit" onclick={() => openPick(k)}>{$t(k === "close" ? "Edit" : "Choose")}</button>
                  {/if}
                </div>
              {/each}
            </div>
            <div class="lbl">{$t("Keep for")}</div>
            <div class="chips">
              {#each [6, 12, 24, 48] as h (h)}
                <button class="chip" class:on={hours === h} onclick={() => (hours = h)}>{$t("{n} h", { n: h })}</button>
              {/each}
            </div>
            <button class="go" disabled={posting} onclick={post}>{$t(posting ? "Posting the story…" : "Post story")}{frames.length > 1 ? " · " + frames.length : ""}</button>
          </fieldset>
        </div>
      {:else}
        <div class="head">
          <button class="ic" onclick={() => (picking = null)} aria-label={$t("Back")}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"/></svg>
          </button>
          <b>{$t(picking === "close" ? "Close friends" : "Selected people")}</b>
          <button class="done" onclick={donePick}>{$t("Done")}</button>
        </div>
        <div class="plist">
          <input class="cap" placeholder={$t("Search")} bind:value={q} />
          {#if !shown.length}<div class="empty">{$t("No one here yet")}</div>{/if}
          {#each shown as c (c.id)}
            <button class="person" onclick={() => toggle(c.id)}>
              <span class="pa" style:--gradient={c.gradient} style:background-image={$avatars[c.id] ? `url("${$avatars[c.id]}")` : undefined}>{$avatars[c.id] ? "" : c.letter}</span>
              <span class="pn"><b>{c.name}</b><small>@{c.id}</small></span>
              <span class="check" class:on={pickSet.includes(c.id)} class:green={picking === "close"}></span>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  fieldset.side { border: 0; margin: 0; min-inline-size: 0; }
  .sc { position: fixed; inset: 0; z-index: 10096; display: grid; place-items: center; background: rgba(0,0,0,.72); }
  .card { width: min(820px, calc(100vw - 32px)); height: min(640px, calc(100% - 48px)); display: flex; flex-direction: column; background: var(--bg-shell); color: var(--fg);
    border: 1px solid var(--border-strong); border-radius: calc(18px * var(--rk, 1)); overflow: hidden; }
  .sc.phone { background: var(--bg-shell); padding: var(--sat, env(safe-area-inset-top, 0px)) 0 var(--sab, env(safe-area-inset-bottom, 0px)); box-sizing: border-box; }
  .sc.phone .card { width: 100%; height: 100%; border: none; border-radius: 0; }
  .head { display: flex; align-items: center; gap: 8px; padding: 8px 10px; border-bottom: 1px solid var(--border); flex-shrink: 0; }
  .head b { flex: 1; font-size: 16px; }
  .ic { width: 38px; height: 38px; border: none; border-radius: 50%; background: transparent; color: var(--fg); display: grid; place-items: center; cursor: pointer; }
  .ic:hover { background: var(--bg-hover); }
  .ic svg { width: 21px; height: 21px; }
  .done { border: none; background: transparent; color: var(--accent); font: 700 14.5px var(--font-ui, inherit); padding: 8px 10px; cursor: pointer; }
  .body { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(0, 300px) 1fr; gap: 18px; padding: 16px; }
  .phone .body { grid-template-columns: 1fr; grid-template-rows: minmax(160px, 1fr) auto; overflow-y: auto; gap: 12px; padding: 12px; }
  .pv { position: relative; display: grid; place-items: center; background: #000; border-radius: calc(14px * var(--rk, 1)); overflow: hidden; min-height: 0; aspect-ratio: 9 / 16; max-height: 100%; justify-self: center; height: 100%; }
  .pv img, .pv video { grid-area: 1 / 1; width: 100%; height: 100%; object-fit: contain; }
  .pv img.bg { object-fit: cover; filter: blur(24px) brightness(.55); transform: scale(1.15); }
  .pv img.fg, .pv video { position: relative; z-index: 1; }
  .strip, .frame-actions { display:flex; align-items:center; gap:6px; overflow-x:auto; flex:none; min-width:0; }
  .strip button, .frame-actions button { position:relative; flex:none; min-height:40px; border-radius:12px; color:var(--fg); font:inherit; background:var(--bg-surface); border:0; cursor:pointer; padding:6px 9px; }
  .frame-actions button { color:var(--accent); font-size:14px; }
  .frame-actions button:disabled { opacity:.4; }
  .strip button { padding:0; width:46px; height:54px; overflow:hidden; border:2px solid transparent; }
  .strip button.on { border-color:var(--accent); }
  .strip img { width:100%; height:100%; object-fit:cover; }
  .strip span { position:absolute; bottom:0; right:0; padding:2px 5px; font-size:12px; background:#000a; color:white; border-radius:8px 0 0; }
  .side > * { flex-shrink:0; box-sizing:border-box; }
  .phone .body { grid-template-columns:minmax(0,1fr); }
  .phone .pv { max-width:100%; }
  .side { display: flex; flex-direction: column; gap: 10px; min-height: 0; overflow-y: auto; }
  .cap { width: 100%; padding: 11px 14px; border-radius: calc(12px * var(--rk, 1)); border: 1px solid var(--border-strong); background: var(--bg-surface); color: var(--fg); font: 15px var(--font-ui, inherit); outline: none; }
  .cap:focus { border-color: var(--accent); }
  .lbl { margin-top: 4px; font-size: 12.5px; font-weight: 700; color: var(--accent); text-transform: uppercase; letter-spacing: .03em; }
  .rows { display: flex; flex-direction: column; border-radius: calc(12px * var(--rk, 1)); background: var(--bg-surface); overflow: hidden; }
  .row { display: flex; align-items: center; }
  .row + .row { border-top: 1px solid var(--border); }
  .pick { flex: 1; display: flex; align-items: center; gap: 12px; padding: 10px 12px; border: none; background: transparent; color: var(--fg); text-align: left; cursor: pointer; }
  .pick:hover { background: var(--bg-hover); }
  .txt { display: flex; flex-direction: column; min-width: 0; }
  .txt b { font-size: 14.5px; font-weight: 600; }
  .txt small { font-size: 12.5px; color: var(--fg-muted); }
  .radio { width: 20px; height: 20px; border-radius: 50%; border: 2px solid var(--border-strong); flex-shrink: 0; box-sizing: border-box; }
  .row.on .radio { border: 6px solid var(--accent); }
  .row.on .radio.green { border-color: #34C759; }
  .edit { border: none; background: transparent; color: var(--accent); font: 600 13.5px var(--font-ui, inherit); padding: 10px 12px; cursor: pointer; }
  .chips { display: flex; gap: 8px; flex-wrap: wrap; }
  .chip { padding: 8px 14px; border-radius: 999px; border: 1px solid var(--border-strong); background: var(--bg-surface); color: var(--fg); font: 600 13.5px var(--font-ui, inherit); cursor: pointer; }
  .chip.on { background: var(--accent-soft); border-color: var(--accent); color: var(--accent); }
  .go { margin-top: auto; padding: 13px; border: none; border-radius: calc(12px * var(--rk, 1)); background: linear-gradient(135deg, var(--accent), var(--accent-2)); color: #06070c; font: 800 15px var(--font-ui, inherit); cursor: pointer; }
  .go:disabled { opacity: .6; }
  .plist { flex: 1; min-height: 0; overflow-y: auto; padding: 10px; display: flex; flex-direction: column; gap: 2px; }
  .plist .cap { margin-bottom: 6px; }
  .empty { padding: 30px; text-align: center; color: var(--fg-muted); }
  .person { display: flex; align-items: center; gap: 12px; padding: 8px; border: none; background: transparent; color: var(--fg); border-radius: calc(10px * var(--rk, 1)); cursor: pointer; text-align: left; }
  .person:hover { background: var(--bg-hover); }
  .pa { width: 40px; height: 40px; border-radius: var(--ava-r, 50%); flex-shrink: 0; display: grid; place-items: center; background: var(--gradient, var(--bg-surface-2)) center / cover; color: rgba(6,7,12,.85); font-weight: 800; }
  .pn { flex: 1; display: flex; flex-direction: column; min-width: 0; }
  .pn b { font-size: 14.5px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .pn small { font-size: 12.5px; color: var(--fg-muted); }
  .check { width: 22px; height: 22px; border-radius: 50%; border: 2px solid var(--border-strong); box-sizing: border-box; flex-shrink: 0; }
  .check.on { background: var(--accent); border-color: var(--accent); box-shadow: inset 0 0 0 3px var(--bg-shell); }
  .check.on.green { background: #34C759; border-color: #34C759; }
</style>
