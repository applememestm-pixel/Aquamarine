/** Generic media indexes are convenience surfaces, not the protected chat/view-once player. */
export function regularIndexedMedia(category: string | null | undefined, deleted = false): boolean {
  return !deleted && !["once", "once-seen"].includes((category ?? "").toLowerCase());
}
export function authoredByAccount(from: string, username: string): boolean {
  return from === "me" || (!!username && from === username);
}
export function indexNeedsImageVerdict(input: { mime: string | null, name: string, category: string | null }, mine: boolean, savedChat: boolean, contact: boolean, mode: "all" | "strangers" | "off"): boolean {
  if (mine || savedChat || mode === "off" || (mode === "strangers" && contact)) return false;
  const mime = (input.mime ?? "").toLowerCase();
  const category = (input.category ?? "").toLowerCase();
  return mime.startsWith("image/") || /\.(png|jpe?g|gif|webp|bmp|svg|heic|tgs)$/i.test(input.name) || ["gif", "sticker"].includes(category);
}
export function indexedMediaVisible(category: string | null, scopeAllowed: boolean, needsVerdict: boolean, verdict: "clean" | "pending" | "explicit"): boolean {
  return scopeAllowed && regularIndexedMedia(category) && (!needsVerdict || verdict === "clean");
}
