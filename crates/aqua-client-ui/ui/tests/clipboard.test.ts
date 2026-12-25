import assert from "node:assert/strict";
import { copyTextWith } from "../src/lib/clipboard.js";

const text = "aqua:@alice?s=https%3A%2F%2Frelay.example";
let seen = "";
assert.equal(await copyTextWith(text, { browser: async (v) => { seen = v; } }), true);
assert.equal(seen, text);
let nativeCalled = false;
assert.equal(await copyTextWith(text, { browser: async () => { throw new Error("denied"); }, native: async (v) => { nativeCalled = true; seen = v; } }), true);
assert.equal(nativeCalled, true);
assert.equal(seen, text);
let browserCalled = false; nativeCalled = false;
assert.equal(await copyTextWith(text, { browser: async () => { browserCalled = true; }, native: async (v) => { nativeCalled = true; seen = v; }, preferNative: true }), true);
assert.equal(nativeCalled, true); assert.equal(browserCalled, false);
assert.equal(await copyTextWith(text, { browser: async () => { throw new Error("denied"); }, native: async () => { throw new Error("unavailable"); }, legacy: () => true }), true);
assert.equal(await copyTextWith(text, { browser: async () => { throw new Error("denied"); }, native: async () => { throw new Error("unavailable"); }, legacy: () => false }), false);
console.log("clipboard: success only on confirmed browser, native, or WebView copy");
