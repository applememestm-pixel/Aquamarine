import App from "./App.svelte";
import { mount } from "svelte";
import "./app.css";
import { IS_DESKTOP } from "./lib/platform";

import { api } from "./lib/tauri";
import { startInsets } from "./lib/insets";
import { startAutoscroll } from "./lib/autoscroll";

// A remote stylesheet in the document head stalls the first render on
// slow or offline connections. Keep the system fallback usable immediately.
const fonts = document.createElement("link");
fonts.rel = "stylesheet";
fonts.href = "https://fonts.googleapis.com/css2?family=Onest:wght@300;400;500;600;700;800&family=JetBrains+Mono:wght@400;500;600&display=swap";
if (IS_DESKTOP) document.head.append(fonts);

// Phones and tablets: no desktop title bar even when the screen is turned
// sideways and wider than the phone layout's breakpoint.
if (/android|iphone|ipad/i.test(navigator.userAgent)) document.documentElement.classList.add("phone");
// Android: windows close with Back, no × on them (app.css, lib/back.ts).
if (/android/i.test(navigator.userAgent)) document.documentElement.classList.add("android");
// Android: the system bars as the page really sees them (lib/insets.ts).
startInsets();
if (IS_DESKTOP) startAutoscroll();

// Linux desktop = WebKitGTK, which paints CSS blur on the CPU every frame
// (no Chrome in the UA there; Android's WebView and Windows' WebView2 have it,
// macOS WKWebView isn't Linux). Lighter effects keep it smooth — see app.css.
{
  const ua = navigator.userAgent;
  if (/Linux/.test(ua) && !/Android|Chrome/.test(ua)) {
    document.documentElement.classList.add("wk-lowfx", "wk-linux");
    // Diagnostics for the launcher log: report main-thread stalls together
    // with what was clicked last ("[aqua-stall] 2300 ms after click …").
    let last = performance.now();
    let lastClick = "";
    let lastClickAt = 0;
    addEventListener("pointerdown", (e) => {
      const t = e.target as Element | null;
      lastClick = t ? `${t.tagName.toLowerCase()}.${String((t as HTMLElement).className || "").split(" ")[0]}` : "?";
      lastClickAt = performance.now();
    }, true);
    // How long a click takes to show on screen ("[aqua-click] 180 ms on
    // button.chat-item"): the next painted frame after the click handlers.
    addEventListener("click", () => {
      const t0 = lastClickAt || performance.now();
      const what = lastClick;
      requestAnimationFrame(() => requestAnimationFrame(() => {
        const ms = performance.now() - t0;
        if (ms > 120) console.warn(`[aqua-click] ${Math.round(ms)} ms on ${what}`);
      }));
    }, true);
    setInterval(() => {
      const now = performance.now();
      const gap = now - last - 250;
      last = now;
      // Hidden / minimised windows get throttled timers: not a stall.
      if (document.hidden) return;
      if (gap > 400) console.warn(`[aqua-stall] ${Math.round(gap)} ms; last click ${lastClick} ${Math.round((now - lastClickAt) / 1000)} s ago`);
    }, 250);
    for (const ev of ["error", "stalled", "waiting"] as const) {
      addEventListener(ev, (e) => {
        const m = e.target as HTMLMediaElement;
        if (m && (m.tagName === "AUDIO" || m.tagName === "VIDEO")) console.warn(`[aqua-media] ${ev} ${m.tagName} err=${m.error?.code ?? "-"} ${m.error?.message ?? ""} src=${(m.currentSrc || "").slice(0, 60)}`);
      }, true);
    }
    // Smoothness report for the launcher log: frames per second during each
    // scroll gesture ("[aqua-fps] scroll 41 fps, worst frame 52 ms"), so a
    // "it lags" report comes with numbers. At most one line per 10 s.
    let active = false, frames = 0, t0 = 0, prev = 0, worst = 0, lastLog = 0;
    let idle: ReturnType<typeof setTimeout> | null = null;
    let what = "";
    const tick = () => {
      if (!active) return;
      const now = performance.now();
      worst = Math.max(worst, now - prev);
      prev = now;
      frames++;
      requestAnimationFrame(tick);
    };
    const end = () => {
      active = false;
      const dur = prev - t0;
      const now = performance.now();
      if (dur < 400 || frames < 5 || now - lastLog < 10_000) return;
      lastLog = now;
      console.warn(`[aqua-fps] scroll ${Math.round((frames * 1000) / dur)} fps, worst frame ${Math.round(worst)} ms over ${Math.round(dur)} ms in ${what}`);
    };
    addEventListener("scroll", (e) => {
      if (!active) {
        active = true; frames = 0; worst = 0; t0 = prev = performance.now();
        const el = e.target as HTMLElement | null;
        what = el && el.className ? `.${String(el.className).split(" ")[0]}` : "page";
        requestAnimationFrame(tick);
      }
      if (idle) clearTimeout(idle);
      idle = setTimeout(end, 250);
    }, { capture: true, passive: true });
    // The "ResizeObserver loop completed with undelivered notifications"
    // message is harmless noise from WebKit; keep it out of the log.
    addEventListener("error", (e) => {
      if (e.message?.includes("ResizeObserver loop")) { e.preventDefault(); e.stopImmediatePropagation(); }
    });
  }
}

const target = document.getElementById("app");
if (!target) throw new Error("#app root not found");

// A chat opened in its own window (Ctrl+click in the list): `#popout=<id>`.
// The window also gets the id from an init script (windows.rs): the hash
// alone could be lost, and then a whole second app came up.
const popId = (window as unknown as { __AQUA_POPOUT__?: string }).__AQUA_POPOUT__;
const pop = popId ? [location.hash, encodeURIComponent(popId)] : /^#popout=(.+)$/.exec(location.hash);
if (pop) document.documentElement.classList.add("popout");


// The account's data can't be opened (vault_key.rs): only the recovery
// screen — nothing else of the app starts.
const locked = pop ? null : await api.vaultBootState().catch(() => null);
const app = locked
  ? mount((await import("./lib/components/RecoveryScreen.svelte")).default, { target, props: { info: locked } })
  : pop
  ? mount((await import("./Popout.svelte")).default, { target, props: { chat: decodeURIComponent(pop[1]) } })
  : mount(App, { target });
export default app;

// F11: the whole window full screen, like any desktop app. The media viewer
// handles F11 itself first (and marks the key as handled).
let fsWasMax = false;
if (IS_DESKTOP) {
  window.addEventListener("keydown", async (e) => {
    if (e.key !== "F11" || e.defaultPrevented || e.repeat) return;
    e.preventDefault();
    try {
      const { getCurrentWindow } = await import("@tauri-apps/api/window");
      const w = getCurrentWindow();
      if (!(await w.isFullscreen())) {
        // Straight from "maximised" Windows kept the old size for the page
        // (a black strip at the bottom) and the frameless shadow drew a line
        // round the screen: un-maximise and drop the shadow first.
        fsWasMax = await w.isMaximized();
        if (fsWasMax) await w.unmaximize();
        await w.setShadow(false).catch(() => {});
        await w.setFullscreen(true);
      } else {
        await w.setFullscreen(false);
        await w.setShadow(true).catch(() => {});
        if (fsWasMax) await w.maximize();
      }
    } catch { /* not in the app */ }
  });
}

// Lightweight mode (Settings → Power saving): the same light effects as on
// Linux (class "wk-lowfx", see app.css) — automatically on phones (blur
// under the header and the message field was repainted on every scroll
// step), on weak devices (≤ 4 cores or ≤ 4 GB of memory, or software
// rendering), or by hand.
void import("./lib/theme").then(({ settings }) => {
  const root = document.documentElement;
  const nav = navigator as Navigator & { deviceMemory?: number };
  const weak = (nav.hardwareConcurrency ?? 8) <= 4 || (nav.deviceMemory ?? 8) <= 4 || root.classList.contains("soft-render");
  settings.subscribe((s) => {
    const m = s.liteFx ?? "auto";
    const on = m === "on" || (m === "auto" && (weak || root.classList.contains("wk-linux") || root.classList.contains("phone")));
    root.classList.toggle("wk-lowfx", on);
  });
});
