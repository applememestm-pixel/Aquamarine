/**
 * Svelte transitions run in JS, past the CSS switches in app.css (reduced
 * motion, power saving, Linux's software rendering): the same rules here.
 * Checked at the moment a transition starts, so a switch applies at once.
 */
export function calm(allowCompositedMotion = false): boolean {
  if (typeof document === "undefined") return true;
  const c = document.documentElement.classList;
  return matchMedia("(prefers-reduced-motion: reduce)").matches
    || c.contains("soft-render") || c.contains("ps-ui") || c.contains("ps-chat")
    || (!allowCompositedMotion && c.contains("wk-lowfx"));
}

/** `n` ms, or 0 when things shouldn't move. */
export const motionMs = (n: number) => (calm() ? 0 : n);

/** Fade and transform effects can also run with lightweight effects enabled. */
export const compositedMotionMs = (n: number) => (calm(true) ? 0 : n);
