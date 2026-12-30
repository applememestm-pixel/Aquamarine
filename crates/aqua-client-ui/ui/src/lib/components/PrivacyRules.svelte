<script lang="ts">
  import { tick } from "svelte";
  import { onBack } from "../back";
  import { privacy, PRIV_ITEMS, setAudience, setException, audienceLabel, type PrivKey, type Audience } from "../privacy";
  import { validManualUsername, applyPrivacySelection } from "../privacyPicker";
  import { avatars } from "../people";
  import { openProfile } from "./ProfileModal.svelte";
  import { t, tn } from "../i18n";
  import { chats, info } from "../stores";
  import { contacts } from "../contacts";

  type Kind = "allow" | "deny";
  let open = $state<PrivKey | null>(null);
  let picker = $state<Kind | null>(null);
  let query = $state("");
  let selected = $state<Set<string>>(new Set());
  let initial = new Set<string>();
  let ruleOpener: HTMLElement | null = null;
  let pickerOpener: HTMLElement | null = null;
  let openedScope = "";
  const scope = $derived(JSON.stringify([$info?.server_url, $info?.username, $info?.data_dir]));
  const item = $derived(PRIV_ITEMS.find(i => i.key === open));
  const rule = $derived(open ? $privacy[open] : null);
  const kindLabel = (kind: Kind) => kind === "allow" ? "Always allow" : "Never allow";
  const AUD: [Audience, string][] = [["everybody", "Everybody"], ["contacts", "My contacts"], ["nobody", "Nobody"]];
  const own = $derived($info?.username?.toLowerCase() ?? "");
  function individual(u: string) {
    return !!u && u !== "me" && u.toLowerCase() !== own && !u.startsWith("grp_") && !u.startsWith("__");
  }
  const channelIds = $derived(new Set($chats.filter(c => c.channel).map(c => c.id)));
  const known = $derived.by(() => {
    const m = new Map<string, string>();
    for (const c of $chats) if (individual(c.id) && !c.channel) m.set(c.id, c.name || c.id);
    for (const [u, c] of Object.entries($contacts)) if (individual(u) && !channelIds.has(u)) m.set(u, c.full_name || m.get(u) || u);
    return [...m.entries()].sort((a,b) => a[1].localeCompare(b[1]) || a[0].localeCompare(b[0]));
  });
  const rows = $derived.by(() => {
    const m = new Map<string, string>();
    const allKnown = new Map(known);
    for (const u of selected) if (!allKnown.has(u)) m.set(u, u);
    for (const [u,n] of known) m.set(u,n);
    const q = query.trim().replace(/^@/, "").toLowerCase();
    return [...m].filter(([u,n]) => !q || u.toLowerCase().includes(q) || n.toLowerCase().includes(q));
  });
  const manual = $derived(validManualUsername(query));
  const manualAdd = $derived(manual && individual(manual) && !selected.has(manual) && !rows.some(([u]) => u === manual) && !channelIds.has(manual) ? manual : null);
  const people = $derived.by(() => {
    const m = new Map<string, number>();
    for (const k of Object.keys($privacy) as PrivKey[]) for (const u of [...$privacy[k].allow, ...$privacy[k].deny]) m.set(u, (m.get(u) ?? 0) + 1);
    return [...m.entries()].sort((a,b) => a[0].localeCompare(b[0]));
  });
  function openRule(key: PrivKey, e: MouseEvent) {
    openedScope = scope;
    ruleOpener = e.currentTarget as HTMLElement;
    open = key;
  }
  async function closeRule() {
    picker = null;
    open = null;
    await tick();
    ruleOpener?.focus();
  }
  function openPicker(kind: Kind, e: MouseEvent) {
    if (!rule || scope !== openedScope) return;
    pickerOpener = e.currentTarget as HTMLElement;
    initial = new Set(rule[kind]);
    selected = new Set(initial);
    query = "";
    picker = kind;
  }
  async function closePicker() {
    picker = null;
    query = "";
    selected = new Set();
    await tick();
    pickerOpener?.focus();
  }
  function toggle(u: string) {
    const s = new Set(selected);
    if (s.has(u)) s.delete(u); else s.add(u);
    selected = s;
  }
  function addManual() {
    if (!manualAdd) return;
    selected = new Set([...selected, manualAdd]);
    query = "";
  }
  function commit() {
    const key = open, kind = picker;
    if (key && kind && scope === openedScope) {
      const before = initial, after = selected;
      privacy.update(all => ({...all, [key]: applyPrivacySelection(all[key], kind, before, after)}));
    }
    void closePicker();
  }
  $effect(() => { if (open && scope !== openedScope) void closeRule(); });
  function modal(el: HTMLDialogElement, close: () => void) {
    el.showModal();
    const release = onBack(close);
    return { destroy() { release(); if (el.open) el.close(); } };
  }
  function key(e: KeyboardEvent, close: () => void) {
    if (e.key === "Escape") { e.preventDefault(); e.stopImmediatePropagation(); close(); }
  }
</script>

{#snippet avatar(u: string)}
  <span class="pr-ava">{#if $avatars[u]}<img src={$avatars[u]} alt="" />{:else}{u.charAt(0).toUpperCase()}{/if}</span>
{/snippet}

<section class="pr-group">
  <div class="pr-label">{$t("Privacy")}</div>
  {#each PRIV_ITEMS as it (it.key)}
    <button class="pr-row pr-rule" onclick={(e) => openRule(it.key, e)}>
      <span class="pr-name">{$t(it.label)}</span><span class="pr-val">{audienceLabel($privacy[it.key])}</span><span class="pr-chev">›</span>
    </button>
  {/each}
  <div class="pr-note">{$t("“My contacts” means people in your contact book and everyone you have a chat with.")}</div>
</section>
{#if people.length}
  <section class="pr-group">
    <div class="pr-label">{$t("Exceptions for people")}</div>
    {#each people as [u,n] (u)}
      <button class="pr-row" onclick={() => openProfile(u)}>
        {@render avatar(u)}<span class="pr-name">@{u}</span><span class="pr-val">{$tn(n, "rule")}</span><span class="pr-chev">›</span>
      </button>
    {/each}
  </section>
{/if}

{#if item && rule}
  <dialog class="pr-modal" use:modal={() => void closeRule()} data-own-back aria-label={$t(item.label)}
    onkeydown={(e) => key(e, closeRule)} oncancel={(e) => { e.preventDefault(); void closeRule(); }}>
    <div class="pr-screen">
      <header><button class="pr-back" aria-label={$t("Back")} onclick={closeRule}>‹</button><h2>{$t(item.label)}</h2></header>
      <main>
        <section class="pr-group">
          <div class="pr-label">{$t(item.q)}</div>
          {#each AUD as [id,lbl] (id)}
            <button class="pr-row pr-opt" aria-pressed={rule.who === id} onclick={() => open && scope === openedScope && setAudience(open, id)}>
              <span class="radio" class:on={rule.who === id}></span><span class="pr-name">{$t(lbl)}</span>
            </button>
          {/each}
        </section>
        <section class="pr-group">
          <div class="pr-label">{$t("Exceptions for people")}</div>
          {#each (["allow","deny"] as const) as kind}
            <button class="pr-row pr-exception" onclick={(e) => openPicker(kind,e)}>
              <span class="pr-name">{$t(kindLabel(kind))}</span><span class="pr-val">{rule[kind].length}</span><span class="pr-chev">›</span>
            </button>
            {#each rule[kind] as u (u)}
              <div class="pr-person">
                {@render avatar(u)}<span class="pr-name">@{u}</span>
                <button class="pr-x" onclick={() => open && scope === openedScope && setException(open,u,null)} aria-label={$t("Remove") + " @" + u}>×</button>
              </div>
            {/each}
          {/each}
          <div class="pr-note">{$t("You can also set these for one person from their profile → Privacy for this person.")}</div>
        </section>
      </main>
    </div>
  </dialog>
{/if}
{#if picker}
  <dialog class="pr-modal pr-picker" use:modal={() => void closePicker()} data-own-back aria-label={$t(kindLabel(picker))}
    onkeydown={(e) => key(e, closePicker)} oncancel={(e) => { e.preventDefault(); void closePicker(); }}>
    <div class="pr-screen">
      <header><button class="pr-back" aria-label={$t("Back")} onclick={closePicker}>‹</button><h2>{$t(kindLabel(picker))}</h2>
        <button class="pr-done" onclick={commit}>{$t("Done")}</button>
      </header>
      <div class="pr-search">
        <input aria-label={$t("Search contacts")} placeholder={$t("Search contacts") + " / @username"} bind:value={query}
          autocapitalize="off" autocomplete="off" spellcheck="false" />
        <small>{$t("Selected")}: {selected.size}</small>
      </div>
      <main class="pr-contacts">
        <section class="pr-group">
          {#if manualAdd}
            <button class="pr-row pr-manual" onclick={addManual}><span class="pr-name">{$t("Add")} @{manualAdd}</span><span class="pr-chev">＋</span></button>
          {/if}
          {#each rows as [u,n] (u)}
            <button class="pr-row pr-contact" aria-pressed={selected.has(u)} data-peer={u} onclick={() => toggle(u)}>
              {@render avatar(u)}<span class="pr-name">{n}<small>@{u}</small></span>
              <span class="pr-check" class:on={selected.has(u)} aria-hidden="true">{selected.has(u) ? "✓" : ""}</span>
            </button>
          {/each}
          {#if !rows.length && !manualAdd}
            <div class="pr-note">{$t("Nothing found")}</div>
            {#if query.trim()}<div class="pr-note">{$t("@username: 3–32 characters, a-z 0-9 _ . only")}</div>{/if}
          {/if}
        </section>
      </main>
    </div>
  </dialog>
{/if}

<style>
  .pr-group { background: var(--bg-surface); border-radius: calc(14px * var(--rk, 1)); padding: 6px; margin: 0 18px 12px; }
  .pr-label { font-size: 11.5px; font-weight: 800; color: var(--accent); text-transform: uppercase; letter-spacing: .06em; padding: 8px 10px 6px; }
  .pr-row,.pr-person { display:flex; align-items:center; gap:10px; width:100%; box-sizing:border-box; padding:10px; border-radius:calc(10px * var(--rk,1)); background:none; border:none; color:var(--fg); font:inherit; font-size:14px; text-align:left; cursor:pointer; min-height:44px; }
  .pr-person { padding-left:24px; cursor:default; }
  .pr-row:hover,.pr-row:focus-visible { background:var(--bg-hover); }
  .pr-name { flex:1; min-width:0; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
  .pr-name small { display:block; font-size:11px; color:var(--fg-dim); margin-top:2px; }
  .pr-val { font-size:13px; color:var(--accent); white-space:nowrap; }
  .pr-chev { color:var(--fg-dim); font-size:18px; line-height:1; }
  .pr-ava { width:32px; height:32px; border-radius:var(--ava-r,50%); flex-shrink:0; overflow:hidden; display:grid; place-items:center; background:var(--bg-input); color:var(--fg); font-weight:800; font-size:13px; }
  .pr-ava img { width:100%; height:100%; object-fit:cover; }
  .pr-note { font-size:12px; color:var(--fg-dim); padding:6px 10px 8px; line-height:1.5; }
  .pr-modal { position:fixed; inset:0; width:min(520px, 96vw); height:min(690px,94dvh); max-width:none; max-height:none; box-sizing:border-box; padding:0; border:1px solid var(--border); border-radius:calc(20px * var(--rk,1)); margin:auto; background:var(--bg-shell); color:var(--fg); overflow:hidden; }
  .pr-modal::backdrop { background:rgba(5,8,10,.62); }
  .pr-screen { display:flex; flex-direction:column; width:100%; height:100%; min-height:0; box-sizing:border-box; }
  header { flex:none; display:flex; align-items:center; gap:12px; padding:12px 16px; border-bottom:1px solid var(--border); }
  header h2 { margin:0; font-size:17px; flex:1; min-width:0; overflow-wrap:anywhere; }
  .pr-back,.pr-done { border:none; background:var(--bg-input); color:var(--fg); font:inherit; font-weight:700; cursor:pointer; min-height:38px; border-radius:calc(10px * var(--rk,1)); padding:8px 12px; }
  .pr-back { font-size:26px; line-height:1; min-width:38px; }
  .pr-done { color:var(--accent); }
  main { flex:1; min-height:0; overflow-y:auto; overscroll-behavior:contain; padding:16px 0; }
  .radio,.pr-check { width:19px; height:19px; border-radius:50%; border:2px solid var(--fg-dim); flex-shrink:0; position:relative; box-sizing:border-box; }
  .radio.on,.pr-check.on { border-color:var(--accent); }
  .radio.on::after { content:""; position:absolute; inset:3px; border-radius:50%; background:var(--accent); }
  .pr-check { display:grid; place-items:center; font-size:12px; font-weight:bold; line-height:1; }
  .pr-check.on { background:var(--accent); color:var(--bg-shell); }
  .pr-x { background:none; border:none; color:var(--fg-dim); font:inherit; font-size:20px; cursor:pointer; padding:8px; }
  .pr-x:hover {color:var(--danger,#ff6b6b);}
  .pr-search { flex:none; display:grid; gap:6px; padding:12px 18px 0; }
  .pr-search input { width:100%; box-sizing:border-box; background:var(--bg-input); border:1px solid var(--border); border-radius:calc(10px * var(--rk,1)); color:var(--fg); font:inherit; padding:10px 12px; outline:none; }
  .pr-search input:focus {border-color:var(--accent);}
  .pr-search small { color:var(--fg-dim); }
  .pr-contacts .pr-contact { min-height:48px; }
  @media(max-width:720px) {
    .pr-modal {width:100%;height:100%;height:100dvh;border:0;border-radius:0;}
    header {padding-top:calc(12px + env(safe-area-inset-top));}
    main {padding-bottom:calc(16px + env(safe-area-inset-bottom));}
  }
</style>
