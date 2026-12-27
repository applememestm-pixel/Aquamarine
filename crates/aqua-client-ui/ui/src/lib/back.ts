/**
 * The phone's Back button / back gesture, one place for all of it.
 *
 * Whatever is open on top — a dialog, a sheet, the emoji panel, the message
 * menu or a selection, the open chat, a tab other than Chats — registers
 * how to close itself with `onBack`. While anything is registered, one
 * history entry ("guard") sits on top; Back pops it, the newest thing
 * closes, and the guard goes back while something is still open. With
 * nothing open there is no guard, and Back leaves the app as usual.
 *
 * Before, only the open chat had a history entry: Back with a sheet or a
 * menu open, or on the Files / Contacts tab, closed the whole app.
 *
 * Settings registers its list and detail page in the same stack.
 */
import { circleOwnsGesture } from "./circleGesture";
import { compositedMotionMs } from "./motion";

type BackDirection = -1 | 1;
type BackGesture = { move: (direction: BackDirection, progress: number) => void; cancel: () => void };
type Closer = { id: number; close: (direction?: BackDirection) => void; el?: Element; gesture?: BackGesture };
const stack: Closer[] = [];
let guard = false;
let removingGuard = false;
let seq = 0;

function ensureGuard() {
  if (guard || removingGuard) return;
  try { history.pushState({ aquaBack: true }, ""); guard = true; } catch { /* ignore */ }
}

function releaseGuardIfEmpty() {
  if (stack.length || !guard) return;
  guard = false;
  removingGuard = true;
  try { history.back(); } catch { removingGuard = false; }
}

/** Register a way to close something; returns `release` for when it closes
 *  by other means (a tap on ×, a swipe…). Svelte: `$effect(() => { if (open) return onBack(close); })`. */
export function onBack(close: Closer["close"], gesture?: BackGesture): () => void {
  const c = { id: ++seq, close, gesture };
  stack.push(c);
  ensureGuard();
  return () => {
    const i = stack.indexOf(c);
    if (i < 0) return; // already closed by Back
    stack.splice(i, 1);
    releaseGuardIfEmpty();
  };
}

/** Android predictive Back owns this animation. Touch gestures inside the
 * screen remain independent (reply, scrolling, media and folder navigation). */
export function onScreenBack(element: () => HTMLElement | null, close: () => void) {
  let offset = 0;
  let animation: Animation | undefined;
  let finishing = false;
  let moving: HTMLElement | null = null;
  // A full-screen dialog often lives inside a fixed backdrop. Move the
  // whole layer, not just its sheet, so the backdrop cannot hide the real
  // previous page. Nested settings details only move their own content.
  function screenLayer(el: HTMLElement): HTMLElement {
    const parent = el.parentElement;
    if (!el.hasAttribute("data-phone-full") || !parent || getComputedStyle(parent).position !== "fixed") return el;
    const r = parent.getBoundingClientRect();
    return r.width >= innerWidth - 2 && r.height >= innerHeight - 2 ? parent : el;
  }
  function slide(x: number) { return 'translate3d(' + x + 'px,0,0)'; }
  function settle(direction?: BackDirection) {
    const el = element();
    const duration = compositedMotionMs(230);
    if (!el || !matchMedia("(max-width: 720px)").matches || !duration || !direction && !offset) {
      if (el) el.style.removeProperty("translate");
      moving?.style.removeProperty("translate");
      moving = null;
      if (finishing) close();
      return;
    }
    animation?.cancel();
    const layer = moving ?? screenLayer(el);
    moving = layer;
    layer.style.removeProperty("translate");
    animation = layer.animate([{transform: slide(offset)}, {transform: slide((direction ?? 0) * window.innerWidth)}],
      {duration, easing:"cubic-bezier(.22,.72,.22,1)", fill:"both"});
    offset = 0;
    animation.onfinish = () => {
      if (finishing) {
        // Keep the filled final frame until Svelte has committed the close.
        // Cancelling first can briefly repaint the outgoing screen.
        el.dataset.backComplete = "true";
        close();
        queueMicrotask(() => { animation?.cancel(); delete el.dataset.backComplete; });
      } else { animation?.cancel(); moving = null; }
    };
  }
  const release = onBack(direction => {
    finishing = true;
    settle(direction);
  }, {
    move(direction, progress) {
      const el = element();
      if (!el || !matchMedia("(max-width: 720px)").matches || !compositedMotionMs(1)) return;
      animation?.cancel();
      offset = direction * progress * window.innerWidth;
      const layer = moving ?? screenLayer(el);
      moving = layer;
      layer.style.translate = offset + "px";
    },
    cancel() { settle(); }
  });
  return () => { release(); animation?.cancel(); moving?.style.removeProperty("translate"); moving = null; element()?.style.removeProperty("translate"); };
}

function onBackEl(el: Element, close: () => void): () => void {
  const release = el instanceof HTMLElement && el.hasAttribute("data-phone-full")
    ? onScreenBack(() => el, close) : onBack(close);
  const top = stack[stack.length - 1];
  if (top) top.el = el;
  return release;
}

/** Close the newest open thing, as Back does (Esc on a phone keyboard, a swipe…). */
export function backOnce(direction?: BackDirection): boolean {
  const top = stack.pop();
  if (!top) return false;
  try { top.close(direction); } catch (e) { console.warn("[back]", e); }
  releaseGuardIfEmpty();
  return true;
}

export function startBack(): () => void {
  // Some Android builds send Back without a side after taking over an
  // edge touch. Only remember a cancelled, single-finger edge contact.
  let edge: BackDirection | undefined;
  let cancelledAt = -Infinity;
  let trackedSide: BackDirection | undefined;
  const touch = (e: TouchEvent) => {
    const x = e.touches[0]?.clientX;
    cancelledAt = -Infinity;
    edge = circleOwnsGesture(e) || e.touches.length !== 1 ? undefined : x <= 32 ? 1 : x >= window.innerWidth - 32 ? -1 : undefined;
  };
  const taken = () => { cancelledAt = performance.now(); };
  const resetEdge = () => { edge = undefined; cancelledAt = -Infinity; };
  const side = () => {
    const value = trackedSide ?? (performance.now() - cancelledAt < 700 ? edge : undefined);
    resetEdge();
    trackedSide = undefined;
    return value;
  };
  if (/Android/i.test(navigator.userAgent)) {
    window.addEventListener("touchstart", touch, {capture:true, passive:true});
    window.addEventListener("touchcancel", taken, true);
    window.addEventListener("touchend", resetEdge, true);
  }
  const onPop = () => {
    if (removingGuard) {
      removingGuard = false;
      if (stack.length) ensureGuard();
      return;
    }
    if (history.state?.aquaBack) { guard = true; return; }
    guard = false;
    backOnce(side() ?? 1);
    if (stack.length) ensureGuard();
  };
  window.addEventListener("popstate", onPop);
  // Android (MainActivity.kt) asks here first: the system no longer hands
  // Back to the WebView's history on new Android versions, the app closed.
  // true: we closed something; false: nothing open, the app goes to the
  // background.
  let exitAsked = 0;
  const bridge = window as Window & {
    __aquaBack?: (direction?: BackDirection) => boolean;
    __aquaBackProgress?: (direction: BackDirection, progress: number) => void;
    __aquaBackCancel?: () => void;
  };
  let tracking: Closer | undefined;
  bridge.__aquaBackProgress = (direction, progress) => {
    trackedSide = direction;
    const top = stack.at(-1);
    if (tracking && top !== tracking) {
      tracking.gesture?.cancel();
      tracking = undefined;
      return;
    }
    if (!top?.gesture) return;
    tracking = top;
    top.gesture.move(direction, Math.max(0, Math.min(progress, 1)));
  };
  bridge.__aquaBackCancel = () => {
    trackedSide = undefined;
    resetEdge();
    tracking?.gesture?.cancel();
    tracking = undefined;
  };
  bridge.__aquaBack = (direction) => {
    const fallback = side();
    direction = direction ?? fallback ?? 1;
    if (tracking && tracking !== stack.at(-1)) bridge.__aquaBackCancel?.();
    tracking = undefined;
    if (backOnce(direction)) return true;
    // Main screen: leave only on a second Back within two seconds.
    if (Date.now() - exitAsked < 2000) return false;
    exitAsked = Date.now();
    void Promise.all([import("./components/Toast.svelte"), import("./i18n")])
      .then(([m, i]) => m.showToast(i.tr("Press Back again to exit"), 2000)).catch(() => {});
    return true;
  };

  // Any modal dialog counts as "open on top": Back sends it the Esc it
  // already understands.
  const dialogs = new Map<Element, () => void>();
  const scan = () => {
    // Side panels without a modal role (thread, calendar, shared media…)
    // opt in with data-back; their close button carries data-x.
    for (const el of document.querySelectorAll('[role="dialog"][aria-modal="true"], [data-back]')) {
      if (dialogs.has(el) || el.closest("[data-own-back]")) continue;
      dialogs.set(el, onBackEl(el, () => {
        // Back used this entry: forget it, so a dialog that is still open
        // afterwards gets a new one (else the next Back closed the app).
        dialogs.delete(el);
        el.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
        setTimeout(() => {
          if (!el.isConnected) return;
          // Didn't take the Esc: press its own close / cancel button.
          const btn = el.querySelector<HTMLElement>('[data-x], .close, .x, button[aria-label="Close"], button[aria-label="Закрыть"], .btn-cancel, button.cancel');
          btn?.click();
          setTimeout(scan, 60);
        }, 60);
      }));
    }
    for (const [el, release] of dialogs) {
      if (!el.isConnected) { dialogs.delete(el); release(); }
    }
  };
  let queued = false;
  const mo = new MutationObserver(() => {
    if (queued) return;
    queued = true;
    queueMicrotask(() => { queued = false; scan(); });
  });
  mo.observe(document.body, { childList: true, subtree: true });
  scan();

  return () => {
    window.removeEventListener("touchstart", touch, true);
    window.removeEventListener("touchcancel", taken, true);
    window.removeEventListener("touchend", resetEdge, true);
    window.removeEventListener("popstate", onPop); mo.disconnect();
    bridge.__aquaBackCancel?.();
    delete bridge.__aquaBack;
    delete bridge.__aquaBackProgress;
    delete bridge.__aquaBackCancel;
  };
}
