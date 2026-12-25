/** Map a pointer on a circular scrubber to a time, starting at 12 o'clock clockwise. */
export function seekTargetOnRing(clientX: number, clientY: number, left: number, top: number, width: number, height: number, duration: number): number | null {
  if (![clientX, clientY, left, top, width, height, duration].every(Number.isFinite) || width <= 0 || height <= 0 || duration <= 0) return null;
  const x = (clientX - left) / width - 0.5;
  const y = (clientY - top) / height - 0.5;
  if (x * x + y * y < 0.04) return null;
  const angle = Math.atan2(y, x);
  const fraction = ((angle + Math.PI / 2 + Math.PI * 2) % (Math.PI * 2)) / (Math.PI * 2);
  return fraction * duration;
}

export function formatMediaTime(seconds: number): string {
  const total = Math.max(0, Math.floor(Number.isFinite(seconds) ? seconds : 0));
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}
