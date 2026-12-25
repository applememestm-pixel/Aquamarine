import { invoke } from "@tauri-apps/api/core";
import { IS_DESKTOP } from "./platform";

type CopyPorts = {
  browser?: (text: string) => Promise<void>;
  native?: (text: string) => Promise<void>;
  legacy?: (text: string) => boolean;
  preferNative?: boolean;
};

/** Try each clipboard path in order; callers only show success after true. */
export async function copyTextWith(text: string, ports: CopyPorts): Promise<boolean> {
  const paths = ports.preferNative ? [ports.native, ports.browser] : [ports.browser, ports.native];
  for (const path of paths) {
    if (!path) continue;
    try { await path(text); return true; } catch { /* try the next platform path */ }
  }
  try { return ports.legacy?.(text) === true; } catch { return false; }
}

function legacyCopy(text: string): boolean {
  const field = document.createElement("textarea");
  field.value = text;
  field.setAttribute("readonly", "");
  field.style.position = "fixed"; field.style.opacity = "0"; field.style.pointerEvents = "none";
  document.body.appendChild(field);
  field.select(); field.setSelectionRange(0, field.value.length);
  const ok = document.execCommand("copy");
  field.remove();
  return ok;
}

export async function copyText(text: string): Promise<boolean> {
  const browser = typeof navigator !== "undefined" && navigator.clipboard?.writeText
    ? (value: string) => navigator.clipboard.writeText(value) : undefined;
  const native = IS_DESKTOP && /linux/i.test(navigator.userAgent) && typeof window !== "undefined" && "__TAURI_INTERNALS__" in window
    ? (value: string) => invoke("copy_text_linux", { text: value }).then(() => undefined)
    : undefined;
  return copyTextWith(text, { browser, native, legacy: legacyCopy, preferNative: !!native });
}
