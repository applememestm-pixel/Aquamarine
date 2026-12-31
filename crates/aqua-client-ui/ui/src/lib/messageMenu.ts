// Place a fixed message menu in the visible, system-bar-free rectangle.
// A single action owns placement, including reaction expansion and IME/zoom.
export type MenuAnchor = { x: number; y: number; touch: boolean; message: HTMLElement | null };
export function placeMessageMenu(node: HTMLElement, initial: MenuAnchor) {
  let anchor = initial;
  let frame = 0;
  const probe = document.createElement("div");
  probe.style.cssText = "position:fixed;visibility:hidden;pointer-events:none;width:0;height:0;box-sizing:content-box;" +
    "padding:var(--sat,env(safe-area-inset-top,0px)) var(--sar,env(safe-area-inset-right,0px)) var(--sab,env(safe-area-inset-bottom,0px)) var(--sal,env(safe-area-inset-left,0px));";
  document.body.append(probe);
  const set = (prop: "maxWidth" | "maxHeight" | "left" | "top", n: number) => {
    const value = `${n}px`;
    if (node.style[prop] !== value) node.style[prop] = value;
  };
  const fit = () => {
    const v = window.visualViewport;
    const safe = getComputedStyle(probe);
    const px = (s: string) => parseFloat(s) || 0;
    const left = Math.max(v?.offsetLeft ?? 0, px(safe.paddingLeft)) + 8;
    const top = Math.max(v?.offsetTop ?? 0, px(safe.paddingTop)) + 8;
    const right = Math.max(left + 1, Math.min((v?.offsetLeft ?? 0) + (v?.width ?? innerWidth), innerWidth - px(safe.paddingRight)) - 8);
    const bottom = Math.max(top + 1, Math.min((v?.offsetTop ?? 0) + (v?.height ?? innerHeight), innerHeight - px(safe.paddingBottom)) - 8);
    const width = right - left, height = bottom - top;
    set("maxWidth", width);
    const w = Math.min(node.offsetWidth, width);
    // Child cards don't shrink; scrollHeight therefore includes overflow and
    // remains correct when an already-clamped menu expands or contracts.
    const natural = Math.max(node.scrollHeight, node.offsetHeight);
    let h = Math.min(natural, height);
    let x = anchor.x, y = anchor.y;
    const r = anchor.message?.isConnected ? anchor.message.getBoundingClientRect() : null;
    if (anchor.touch && r) {
      x = r.left;
      const above = Math.max(0, Math.min(height, r.top - 6 - top));
      const below = Math.max(0, Math.min(height, bottom - r.bottom - 6));
      const room = Math.max(above, below);
      if (room >= Math.min(h, 176)) {
        h = Math.min(h, room);
        y = below >= above ? r.bottom + 6 : r.top - 6 - h;
      } else {
        // A large bubble can occupy almost the whole viewport. Keep the
        // usable menu as near to the touch as possible, even with overlap.
        y = anchor.y - h / 2;
      }
    }
    set("maxHeight", h);
    set("left", Math.max(left, Math.min(right - w, x)));
    set("top", Math.max(top, Math.min(bottom - h, y)));
    node.style.visibility = "visible";
  };
  const schedule = () => { cancelAnimationFrame(frame); frame = requestAnimationFrame(fit); };
  const resize = new ResizeObserver(schedule);
  resize.observe(node);
  const children = () => { for (const child of node.children) resize.observe(child); };
  children();
  const mutation = new MutationObserver(() => { children(); schedule(); });
  mutation.observe(node, {childList: true, subtree: true, characterData: true});
  // Android's native inset bridge writes the root style independently of vv.
  const insetMutation = new MutationObserver(schedule);
  insetMutation.observe(document.documentElement, {attributes: true, attributeFilter: ["style", "class"]});
  window.addEventListener("resize", schedule);
  window.visualViewport?.addEventListener("resize", schedule);
  window.visualViewport?.addEventListener("scroll", schedule);
  fit();
  return {
    update(value: MenuAnchor) { anchor = value; schedule(); },
    destroy() {
      cancelAnimationFrame(frame); resize.disconnect(); mutation.disconnect(); insetMutation.disconnect(); probe.remove();
      window.removeEventListener("resize", schedule);
      window.visualViewport?.removeEventListener("resize", schedule);
      window.visualViewport?.removeEventListener("scroll", schedule);
    },
  };
}
