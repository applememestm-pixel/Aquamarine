/**
 * Phones: keep the composer above the on-screen keyboard.
 *
 * The Android WebView (edge-to-edge) doesn't shrink the page when the
 * keyboard comes up — only the visual viewport shrinks, and the browser
 * scrolls just the caret into view, so the message field was half under
 * the keyboard. Here the keyboard's height goes into `--kb` and
 * `html.kb-open` is set; the open chat leaves that much room at the bottom
 * (app.css), and the page is scrolled back so nothing drifts. Where the
 * system does shrink the page instead, only `kb-open` is set (the bottom
 * safe-area padding then isn't needed above the keyboard).
 */
import { nativeKeyboard } from "./insets";

export function startKeyboardInset(): () => void {
  const vv = window.visualViewport;
  const root = document.documentElement;
  let tall = window.innerHeight, width = window.innerWidth;
  let raf = 0;
  const apply = () => {
    raf = 0;
    if (window.innerWidth !== width) { width = window.innerWidth; tall = window.innerHeight; }
    tall = Math.max(tall, window.innerHeight);
    const pinch = vv && Math.abs(vv.scale - 1) > 0.01;
    const kb = vv && !pinch ? Math.max(0, Math.round(window.innerHeight - vv.height)) : 0;
    const shrunk = tall - window.innerHeight;
    // Only a focused field means a keyboard: a window made smaller by the
    // system (Xiaomi's sidebar / floating window, split screen) isn't one —
    // it lifted the composer and the page drifted.
    const typing = !!document.activeElement?.closest("input, textarea, [contenteditable=true], [contenteditable='']");
    // Android says it itself (any keyboard app): trust that over the guess.
    const nk = nativeKeyboard();
    // Android can dispatch IME insets before WebView finishes resizing.
    // If the layout already lost the reported keyboard height, reserving
    // that space again pushes the composer off the top of the chat.
    const resizedForIme = nk?.shown && shrunk > 120 && !pinch && kb <= 40
      && Math.abs(shrunk - nk.css) <= 48;
    const overlay = nk ? nk.shown && nk.css > 40 && !resizedForIme : typing && kb > 120;
    const open = nk ? nk.shown : overlay || (typing && shrunk > 120);
    const cover = nk ? nk.css : kb;
    if (!typing && shrunk > 120 && kb <= 120) tall = window.innerHeight;
    const measured = overlay ? cover : open ? shrunk : 0;
    if (measured > 120) root.style.setProperty("--kb-last", `${measured}px`);
    const height = overlay ? `${cover}px` : "0px";
    if (root.style.getPropertyValue("--kb") !== height) root.style.setProperty("--kb", height);
    root.classList.toggle("kb-open", open);
    // Undo the browser's own "scroll the caret into view": the room is ours now.
    if (open && (window.scrollY || document.scrollingElement?.scrollTop)) window.scrollTo(0, 0);
    // It also scrolls the field's NON-scrolling ancestors (the chat, the
    // pane — overflow hidden): the header went off the top and the field
    // stayed half under the keyboard. Those are put back.
    if (open) {
      for (let el = (document.activeElement as HTMLElement | null)?.parentElement ?? null; el; el = el.parentElement) {
        if (el.scrollTop === 0) continue;
        const oy = getComputedStyle(el).overflowY;
        if (oy !== "auto" && oy !== "scroll") el.scrollTop = 0;
      }
    }
    // A list that was at the bottom stays at the bottom.
    for (const el of document.querySelectorAll<HTMLElement>(".messages")) {
      if (el.dataset.atEnd === "1") el.scrollTop = el.scrollHeight;
    }
  };
  const schedule = () => {
    if (raf) return;
    // Remember who was at the bottom before the size changes.
    for (const el of document.querySelectorAll<HTMLElement>(".messages")) {
      el.dataset.atEnd = el.scrollHeight - el.scrollTop - el.clientHeight < 48 ? "1" : "0";
    }
    raf = requestAnimationFrame(apply);
  };
  vv?.addEventListener("resize", schedule);
  vv?.addEventListener("scroll", schedule);
  window.addEventListener("resize", schedule);
  window.addEventListener("scroll", schedule, { passive: true });
  // A field gained / lost focus: the keyboard check above depends on it.
  document.addEventListener("focusin", schedule);
  window.addEventListener("aqua-ime", schedule);
  // The browser scrolls the field into view a moment after focusing it (and
  // again once the keyboard is up): look again then.
  const late = () => { setTimeout(schedule, 150); setTimeout(schedule, 450); };
  document.addEventListener("focusin", late);
  document.addEventListener("focusout", schedule);
  apply();
  return () => {
    vv?.removeEventListener("resize", schedule);
    vv?.removeEventListener("scroll", schedule);
    window.removeEventListener("resize", schedule);
    window.removeEventListener("scroll", schedule);
    document.removeEventListener("focusin", schedule);
    window.removeEventListener("aqua-ime", schedule);
    document.removeEventListener("focusin", late);
    document.removeEventListener("focusout", schedule);
    cancelAnimationFrame(raf);
  };
}
