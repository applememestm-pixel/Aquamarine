export interface CirclePlaybackDecision<T> {
  previous?: T;
  active?: T;
  play: boolean;
  reset: boolean;
}

/** Decide explicit tap behavior; visibility and rerenders never call this. */
export function nextCirclePlayback<T>(active: T | undefined, clicked: T, paused: boolean, ended: boolean): CirclePlaybackDecision<T> {
  if (active === clicked && !paused) return { previous: clicked, active: undefined, play: false, reset: false };
  return {
    previous: active && active !== clicked ? active : undefined,
    active: clicked,
    play: true,
    reset: ended,
  };
}
