/** Swipes navigate chat folders only. Main sections require explicit selection. */
import { tick } from "svelte";
import { compositedMotionMs } from "./motion";
import { get } from "svelte/store";
import { activeTab } from "./stores";
import { folders, activeFolder } from "./folders";
import { settings } from "./theme";
import { circleOwnsGesture } from "./circleGesture";

/** A touch that starts this close to a side edge is the system's (Back
 *  gesture, Xiaomi's sidebar, Samsung's edge panel): the app leaves it alone. */
export const fromEdge = (x: number) => x < 24 || x > window.innerWidth - 24;

export function startTabSwipe(): () => void {
  if (!/android|iphone|ipad/i.test(navigator.userAgent) && !matchMedia("(pointer: coarse)").matches) return () => {};
  const desktop = matchMedia("(min-width: 721px)");
  let start: { x: number; y: number; t: number } | null = null;
  let motion: Animation | undefined;
  let revision = 0;
  async function reveal(direction: number, selector: string) {
    const current = ++revision;
    motion?.cancel();
    await tick();
    const duration = compositedMotionMs(235);
    if (!duration || current !== revision) return;
    motion = document.querySelector(selector)?.animate([
      { transform: `translate3d(${direction * 36}px,0,0)`, opacity: 0.8 },
      { transform: "translate3d(0,0,0)", opacity: 1 },
    ], { duration, easing: "cubic-bezier(.22,.72,.24,1)" });
  }
  const skip = (el: Element | null) => {
    const strip = el?.closest<HTMLElement>(".folder-strip");
    if (strip && strip.scrollWidth > strip.clientWidth + 1) return true;
    return !!el?.closest("input, textarea, [contenteditable], .sh-freq, .search-tabs, .stories, [data-hscroll], [role=dialog], .main-pane, .rail, .settings-open");
  };
  const down = (e: TouchEvent) => {
    if (circleOwnsGesture(e) || e.defaultPrevented || e.touches.length !== 1 || document.body.classList.contains("chat-open") || desktop.matches) { start = null; return; }
    const tg = e.target as Element | null;
    if (!tg?.closest(".chat-tab:not([hidden]) .chats:not([data-search])") || fromEdge(e.touches[0].clientX) || skip(tg) || document.body.classList.contains("settings-open")) { start = null; return; }
    start = { x: e.touches[0].clientX, y: e.touches[0].clientY, t: performance.now() };
  };
  const up = (e: TouchEvent) => {
    if (circleOwnsGesture(e) || e.defaultPrevented) { start = null; return; }
    if (!start) return;
    const p = e.changedTouches[0];
    if (!p || e.touches.length) { start = null; return; }
    const dx = p.clientX - start.x, dy = p.clientY - start.y, dt = performance.now() - start.t;
    start = null;
    if (Math.abs(dx) < 48 || Math.abs(dx) < Math.abs(dy) * 1.35 || dt > 900) return;
    const dir = dx < 0 ? 1 : -1;
    const tab = get(activeTab);
    const fl = get(folders);
    if (tab === "chats" && fl.length) {
      const ids = fl.map((f) => f.id);
      if (!get(settings).hideAllTab) ids.unshift("all");
      const i = ids.indexOf(get(activeFolder));
      const j = Math.max(0, i) + dir;
      if (j >= 0 && j < ids.length) {
        activeFolder.set(ids[j]);
        void reveal(dir, ".chat-tab:not([hidden]) .chats");
      }
      return;
    }
  };
  document.addEventListener("touchstart", down, { passive: true });
  document.addEventListener("touchend", up, { passive: true });
  const cancel = () => { start = null; };
  document.addEventListener("touchcancel", cancel, { passive: true });
  return () => {
    revision++;
    motion?.cancel();
    document.removeEventListener("touchcancel", cancel);
    document.removeEventListener("touchstart", down);
    document.removeEventListener("touchend", up);
  };
}
