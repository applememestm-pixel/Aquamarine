/**
 * Middle-button autoscroll (Windows-style), for every scrollable pane:
 * press the wheel over a chat or the chat list, move the mouse away from the
 * anchor and the pane scrolls — faster the further you go. Hold-and-drag
 * ends on release; a click toggles it on until the next click or Esc.
 * WebKitGTK has none of its own, and WebView2's was blocked by us.
 */
function scrollableAt(el: Element | null) {
  for (let n = el as HTMLElement | null; n && n !== document.body; n = n.parentElement) {
    const cs = getComputedStyle(n);
    const x = /^(auto|scroll)$/.test(cs.overflowX) && n.scrollWidth > n.clientWidth + 2;
    const y = /^(auto|scroll)$/.test(cs.overflowY) && n.scrollHeight > n.clientHeight + 2;
    if (x || y) return { element: n, x, y };
  }
  return null;
}

const DEAD_ZONE = 12;
const MAX_SPEED = 5200;
function speed(distance: number): number {
  const travel = Math.max(0, Math.abs(distance) - DEAD_ZONE);
  return Math.sign(distance) * Math.min(MAX_SPEED, Math.pow(travel, 1.25) * 24);
}

export function startAutoscroll(): () => void {
  let target: ReturnType<typeof scrollableAt> = null;
  let ax = 0, ay = 0, t0 = 0, moved = false;
  let raf = 0, lastFrame = 0, vx = 0, vy = 0;
  let direction = 0;
  const root = document.documentElement.classList;

  const cancelFrame = () => {
    cancelAnimationFrame(raf);
    raf = lastFrame = 0;
  };
  const stop = () => {
    if (!target) return;
    target = null;
    cancelFrame();
    vx = vy = direction = 0;
    root.remove("autoscrolling", "as-up", "as-down");
  };
  const frame = (now: number) => {
    if (!target?.element.isConnected) { stop(); return; }
    // Don't jump to catch up after a slow frame or while history is being laid out.
    const seconds = (lastFrame ? Math.min(20, now - lastFrame) : 1000 / 60) / 1000;
    lastFrame = now;
    target.element.scrollBy({ left: vx * seconds, top: vy * seconds, behavior: "instant" });
    raf = requestAnimationFrame(frame);
  };
  const down = (e: MouseEvent) => {
    if (target) { e.preventDefault(); e.stopPropagation(); stop(); return; }
    if (e.button !== 1) return;
    const t = e.target instanceof Element ? e.target : null;
    if (!t || t.closest("input, textarea, [contenteditable], a, video, audio")) return;
    e.preventDefault();
    const sc = scrollableAt(t);
    if (!sc) return;
    target = sc; ax = e.clientX; ay = e.clientY; t0 = performance.now(); moved = false;
    root.add("autoscrolling");
  };
  const move = (e: MouseEvent) => {
    if (!target) return;
    const dx = e.clientX - ax, dy = e.clientY - ay;
    vx = target.x ? speed(dx) : 0;
    vy = target.y ? speed(dy) : 0;
    if (vx || vy) moved = true;
    const next = Math.sign(vy);
    if (direction !== next) {
      direction = next;
      root.toggle("as-up", direction < 0);
      root.toggle("as-down", direction > 0);
    }
    if (!vx && !vy) cancelFrame();
    else if (!raf) raf = requestAnimationFrame(frame);
  };
  const up = (e: MouseEvent) => {
    // Held and dragged → release ends it; a quick click keeps it on.
    if (target && e.button === 1 && (moved || performance.now() - t0 > 450)) stop();
  };
  const key = (e: KeyboardEvent) => { if (target && e.key === "Escape") { e.preventDefault(); stop(); } };
  const wheel = () => { if (target) stop(); };
  const aux = (e: MouseEvent) => { if (e.button === 1) e.preventDefault(); };

  document.addEventListener("mousedown", down, true);
  document.addEventListener("mousemove", move, true);
  document.addEventListener("mouseup", up, true);
  document.addEventListener("keydown", key, true);
  document.addEventListener("wheel", wheel, { passive: true, capture: true });
  document.addEventListener("auxclick", aux);
  window.addEventListener("blur", stop);
  return () => {
    stop();
    document.removeEventListener("mousedown", down, true);
    document.removeEventListener("mousemove", move, true);
    document.removeEventListener("mouseup", up, true);
    document.removeEventListener("keydown", key, true);
    document.removeEventListener("wheel", wheel, true);
    document.removeEventListener("auxclick", aux);
    window.removeEventListener("blur", stop);
  };
}
