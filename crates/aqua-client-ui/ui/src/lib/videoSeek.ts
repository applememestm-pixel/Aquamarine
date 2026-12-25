/** Return a media time for a pointer position inside a seek track. */
export function seekTargetAt(clientX: number, left: number, width: number, duration: number): number | null {
  if (![clientX, left, width, duration].every(Number.isFinite) || width <= 0 || duration <= 0) return null;
  const fraction = Math.max(0, Math.min(1, (clientX - left) / width));
  return fraction * duration;
}

export function formatMediaTime(seconds: number): string {
  const total = Math.max(0, Math.floor(Number.isFinite(seconds) ? seconds : 0));
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}
