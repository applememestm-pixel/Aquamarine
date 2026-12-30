/**
 * Native touch events and PointerEvents are separate streams. A captured
 * round-player pointer can still bubble a touchstart/end to the global
 * drawer/chat recognizers, even when the player consumes its PointerEvents.
 * Treat a gesture according to its original control, not its release point.
 */
const ownerSelector = "[data-circle-gesture]";
export function circleOwnsGesture(event: Event): boolean {
  return event.composedPath().some(node => node instanceof Element && node.matches(ownerSelector)) ||
    (event.target instanceof Element && !!event.target.closest(ownerSelector));
}

/** Block bubbling touch events at the surface. Browsers keep default vertical
 * scrolling on a normal inline video; the actual seek ring/floating body use
 * touch-action:none. Capture listeners also use circleOwnsGesture. */
export function circleTouchBoundary(node: HTMLElement) {
  const stop = (event: TouchEvent) => event.stopPropagation();
  const events = ["touchstart", "touchmove", "touchend", "touchcancel"] as const;
  for (const event of events) node.addEventListener(event, stop, { passive:true });
  return { destroy() { for (const event of events) node.removeEventListener(event, stop); } };
}
