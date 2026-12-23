// Run via esbuild with --bundle --platform=node, like the other UI tests.
import { strict as assert } from "node:assert";
import { startInsets } from "../src/lib/insets";
import { startKeyboardInset } from "../src/lib/keyboard";

const props = new Map<string, string>();
const root = {
  classList: { toggle() {} },
  style: {
    setProperty: (key: string, value: string) => props.set(key, value),
    getPropertyValue: (key: string) => props.get(key),
  },
};
const viewport = Object.assign(new EventTarget(), { height: 800, scale: 1 });
const win = Object.assign(new EventTarget(), { innerWidth: 400, innerHeight: 800, visualViewport: viewport });
const doc = Object.assign(new EventTarget(), { documentElement: root, querySelectorAll: () => [], activeElement: { closest: () => true } });
Object.defineProperty(globalThis, "navigator", { configurable: true, value: { userAgent: "Android" } });
Object.assign(globalThis, {
  window: win, document: doc, innerWidth: 400, innerHeight: 800,
  requestAnimationFrame: (callback: () => void) => { queueMicrotask(callback); return 1; },
  cancelAnimationFrame() {},
});
startInsets();
const stop = startKeyboardInset();
async function check(layout: number, visible: number, ime: number, expected: number) {
  win.innerHeight = layout;
  Object.assign(globalThis, { innerHeight: layout });
  viewport.height = visible;
  window.__aquaInsets!({ l: 0, t: 0, r: 0, b: 0, w: 800, h: 1600, kv: ime > 0, k: ime * 2 });
  win.dispatchEvent(new Event("resize"));
  await Promise.resolve();
  assert.equal(props.get("--kb"), expected + "px");
}
await check(800, 800, 0, 0);
await check(800, 480, 320, 320);
await check(480, 480, 320, 0);
await check(480, 480, 0, 0);
await check(800, 800, 0, 0);
await check(800, 800, 320, 320);
stop();
console.log("keyboard: 6 viewport transitions passed");
