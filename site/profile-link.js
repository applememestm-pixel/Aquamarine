/* Static landing: deliberately no relay lookup, analytics, automatic redirect,
 * custom-scheme attempt, or contact operation. Keep grammar aligned with
 * crates/aqua-client-ui/ui/src/lib/profileLink.ts. */
(function () {
  "use strict";
  const u = new URL(location.href), name = u.searchParams.get("u");
  const fragment = new URLSearchParams(u.hash.slice(1));
  const relay = fragment.get("r"), uid = fragment.get("i");
  const valid = u.pathname === "/profile.html" && !u.username && !u.password &&
    typeof name === "string" && /^[a-z0-9_.]{3,32}$/i.test(name) && [...u.searchParams].length === 1 &&
    ![...fragment].some(([k]) => k !== "r" && k !== "i") && fragment.getAll("r").length <= 1 && fragment.getAll("i").length <= 1 &&
    (relay === null || /^[a-f0-9]{64}$/.test(relay)) && (uid === null || /^[0-9]{10}$/.test(uid)) && !!(relay || uid);
  const title = document.getElementById("title"), description = document.getElementById("description");
  if (!valid) {
    title.textContent = "Некорректная ссылка";
    description.textContent = "Попросите владельца профиля скопировать новую ссылку из Aquamarine.";
    return;
  }
  title.textContent = "@" + name.toLowerCase();
  description.textContent = "Откройте эту ссылку в Aquamarine. Проверка принадлежности профиля выполняется в приложении.";
  const canonical = new URL("/profile.html", "https://aquamarinemessenger.pw");
  canonical.searchParams.set("u", name.toLowerCase()); canonical.hash = fragment.toString();
  const input = document.getElementById("link"), status = document.getElementById("status");
  input.value = canonical.href;
  // An explicit click only. The Android/Linux handler validates the same
  // grammar again; older/uninstalled apps can use the copy fallback.
  const scheme = new URL("aqua://profile");
  scheme.searchParams.set("u", name.toLowerCase());
  if (relay) scheme.searchParams.set("r", relay);
  if (uid) scheme.searchParams.set("i", uid);
  document.getElementById("open-app").href = scheme.href;
  document.getElementById("valid").hidden = false;
  document.getElementById("open").addEventListener("click", () => {
    document.getElementById("instructions").hidden = false;
    document.getElementById("copy").focus();
  });
  document.getElementById("copy").addEventListener("click", async () => {
    try { await navigator.clipboard.writeText(canonical.href); status.textContent = "Ссылка скопирована."; }
    catch { input.focus(); input.select(); status.textContent = "Выделена ссылка. Скопируйте её вручную."; }
  });
})();
