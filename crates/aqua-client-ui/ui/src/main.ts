import "./app.css";
import { accountBoot } from "./lib/accountStorage";

// App and its dependencies initialise stores at import time. Only evaluate
// them after the native account and the WebView storage agree.
const popout = (window as Window & {__AQUA_POPOUT__?:string}).__AQUA_POPOUT__ || /^#popout=.+/.test(location.hash);
try {
  let gate = "";
  if (!popout) {
    try { await accountBoot(); }
    catch (error) {
      if (error !== "locked" && error !== "vault-locked") throw error;
      gate = error;
    }
  }
  if (gate === "locked") {
    // The native lock rejects account_boot until the first successful unlock.
    // LockScreen reloads the page after unlock, so no chat UI starts here.
    const { mount } = await import("svelte");
    const { default: LockScreen } = await import("./lib/components/LockScreen.svelte");
    const target = document.getElementById("app")!;
    mount(LockScreen, { target });
    if (/android|iphone|ipad/i.test(navigator.userAgent)) document.documentElement.classList.add("phone");
    const { locked } = await import("./lib/lock");
    locked.subscribe(value => {
      if (value) requestAnimationFrame(() => {
        if (target.querySelector(".lock")?.getBoundingClientRect().height) console.info("Aquamarine lock screen rendered");
      });
    });
  } else {
    if (!gate) performance.mark("aqua-account-ready");
    await import("./start");
    performance.mark("aqua-mounted");
  }
} catch (err) {
  console.error("Aquamarine startup failed", err);
  const retry = document.createElement("button");
  retry.textContent = navigator.language.startsWith("ru") ? "Повторить запуск" : "Retry startup";
  retry.onclick = () => location.reload();
  document.getElementById("app")?.replaceChildren(retry);
}
