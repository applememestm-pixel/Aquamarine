/** OS-originating URLs are untrusted, even after an OS launch. Queue in
 * memory until the existing account is ready/unlocked; ask before lookup.
 * No server selection, contact add or message send is performed here. */
import { invoke } from "@tauri-apps/api/core";
import { get } from "svelte/store";
import { info } from "./stores";
import { locked } from "./lock";
import { parseProfileLink } from "./profileLink";
import { parseMessageLink, openMessageLink } from "./messageLink";
import { openLinkedProfile, profileAccountKey } from "./profileOpen";
import { tr } from "./i18n";
import { askConfirm } from "./components/Confirm.svelte";

type Bridge = { postMessage: (message: string) => void; onmessage?: ((event: MessageEvent<string>) => void) | null };
type ProfileWindow = Window & { AquaProfileLinks?: Bridge };

async function take(): Promise<string | null> {
  const bridge = (window as ProfileWindow).AquaProfileLinks;
  if (bridge) {
    return new Promise(resolve => {
      const old = bridge.onmessage;
      let done = false;
      const finish = (value: string | null) => {
        if (done) return;
        done = true; clearTimeout(timer); bridge.onmessage = old; resolve(value);
      };
      const timer = setTimeout(() => finish(null), 750);
      bridge.onmessage = ev => finish(typeof ev.data === "string" && ev.data ? ev.data : null);
      try { bridge.postMessage("take"); } catch { finish(null); }
    });
  }
  try { return await invoke<string | null>("take_profile_link"); }
  catch { return null; }
}

export function startProfileHandoff(): () => void {
  let running = false, stopped = false, pending: string | null = null;
  const ready = () => !stopped && document.visibilityState === "visible" && !get(locked) && !!get(info)?.registered
    && !document.querySelector('[role="alertdialog"],[role="dialog"][aria-modal="true"],dialog:modal');
  const poll = async () => {
    if (running || !ready()) return;
    running = true;
    try {
      pending ??= await take();
      if (!pending || !ready()) return;
      const message = parseMessageLink(pending);
      const target = parseProfileLink(pending);
      pending = null;
      if(message){const owner=profileAccountKey();const yes=await askConfirm({title:tr("Open message link"),text:tr("Open this reference using your current account. It will not add a contact or send a message."),ok:tr("Open")});if(yes&&!stopped&&!get(locked)&&owner===profileAccountKey())await openMessageLink(message);return;}
      if (!target) return;
      const owner = profileAccountKey();
      const yes = await askConfirm({ title: tr("Open profile @{u}?", { u: target.username }), text: tr("Open this reference using your current account. It will not add a contact or send a message."), ok: tr("Open") });
      if (yes && !stopped && !get(locked) && owner === profileAccountKey()) await openLinkedProfile(target);
    } finally { running = false; }
  };
  const wake = () => { void poll(); };
  window.addEventListener("focus", wake);
  document.addEventListener("visibilitychange", wake);
  const stopInfo = info.subscribe(wake);
  const stopLock = locked.subscribe(wake);
  const timer = setInterval(wake, 2000);
  return () => { stopped = true; clearInterval(timer); stopInfo(); stopLock(); window.removeEventListener("focus", wake); document.removeEventListener("visibilitychange", wake); };
}
