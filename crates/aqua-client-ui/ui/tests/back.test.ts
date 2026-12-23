// The phone's Back button (lib/back.ts): the newest open thing closes first,
// one guard history entry while something is open, two presses to leave.
import { onBack, backOnce, startBack } from "../src/lib/back";

let failed = 0;
const check = (name: string, ok: boolean) => { if (!ok) { failed++; console.error("FAIL", name); } };

// A history with one entry per push; back() fires popstate.
const entries: unknown[] = [null];
const pops: Array<() => void> = [];
let pushes = 0;
let deferBack = false;
let finishBack: (() => void) | undefined;
const g = globalThis as unknown as Record<string, unknown>;
g.history = {
  get state() { return entries[entries.length - 1]; },
  pushState: (s: unknown) => { entries.push(s); pushes++; },
  back: () => {
    const pop = () => { if (entries.length > 1) entries.pop(); pops.forEach((f) => f()); };
    if (deferBack) finishBack = pop;
    else pop();
  },
};
g.window = {
  addEventListener: (_: string, f: () => void) => { pops.push(f); },
  removeEventListener: () => {},
};
g.document = { body: { classList: { contains: () => false } }, querySelectorAll: () => [] };
g.MutationObserver = class { observe() {} disconnect() {} };

const stop = startBack();
const { __aquaBack: aquaBack, __aquaBackProgress: progressBack, __aquaBackCancel: cancelBack } = g.window as {
  __aquaBack: (direction?: -1 | 1) => boolean;
  __aquaBackProgress: (direction: -1 | 1, progress: number) => void;
  __aquaBackCancel: () => void;
};
const closed: string[] = [];

const chat = onBack(() => closed.push("chat"));
onBack(() => closed.push("sheet"));
check("one guard entry for two open things", pushes === 1);
check("Back closes", aquaBack() === true);
check("the newest first", closed.join() === "sheet");
check("then the chat", aquaBack() === true && closed.join() === "sheet,chat");
chat(); // already closed by Back: nothing to do
check("releasing a closed one changes nothing", closed.length === 2 && entries.length === 1);

const menu = onBack(() => closed.push("menu"));
menu(); // closed with ×
check("the guard goes away with the last thing", entries.length === 1);
check("without closing it again", closed.length === 2);
check("nothing left to close", backOnce() === false);

check("the first Back on the main screen stays", aquaBack() === true);
check("the second leaves", aquaBack() === false);

// Closing the drawer and opening Settings happen in one tap. Chrome and
// WebView deliver the drawer guard's popstate in a later task.
deferBack = true;
const drawer = onBack(() => closed.push("drawer"));
drawer();
const beforeSettings = pushes;
onBack(() => closed.push("settings"));
check("a replacement screen waits for the old guard to pop", pushes === beforeSettings);
deferBack = false;
finishBack?.();
check("the replacement screen rearms the guard", pushes === beforeSettings + 1 && entries.length === 2);
(g.history as { back: () => void }).back();
check("browser Back closes the replacement screen", closed.at(-1) === "settings" && entries.length === 1);

// The WebView's own Back (older Android): popstate closes the top one and
// the guard comes back while something is still open.
onBack(() => closed.push("a"));
onBack(() => closed.push("b"));
(g.history as { back: () => void }).back();
check("popstate closes the newest", closed[closed.length - 1] === "b");
check("and keeps a guard for the rest", entries.length === 2);
const gestures: string[] = [];
onBack((side) => gestures.push(`close:${side}`), {
  move: (side, progress) => gestures.push(`move:${side}:${progress}`),
  cancel: () => gestures.push("cancel"),
});
progressBack(-1, 0.4);
cancelBack();
progressBack(1, 0.3);
aquaBack(1);
check("gesture direction, cancellation and commit reach the current screen", gestures.join() === "move:-1:0.4,cancel,move:1:0.3,close:1");
onBack(side => gestures.push("commit:" + side), { move: () => {}, cancel: () => {} });
progressBack(-1, 0.45);
aquaBack();
check("side survives a commit without edge metadata", gestures.at(-1) === "commit:-1");
onBack(side => gestures.push("key:" + side));
aquaBack();
check("Back key does not reuse previous gesture", gestures.at(-1) === "key:1");
stop();

if (failed) process.exit(1);
console.log("back: ok");
