/** Owned sticker namespace; reject paths with credentials, encoded aliases or queries. */
export const ownedStickerName = (name: string) => /^u_[a-f0-9]{32}$/.test(name);
export function publicStickerUrl(server: string, name: string): string | null {
  if (!ownedStickerName(name)) return null;
  try {
    const base = new URL(server);
    if (!['http:', 'https:'].includes(base.protocol) || base.username || base.password || base.search || base.hash) return null;
    return base.href.replace(/\/+$/, '') + '/v1/packs/' + name;
  } catch { return null; }
}
export function looksLikePublicStickerUrl(link: string): boolean {
  try { return /\/v1\/packs\/u_/i.test(new URL(link).pathname); }
  catch { return false; }
}
export function matchPublicStickerUrl(link: string, server: string): string | null {
  const name = link.trim().split('/').at(-1) ?? '';
  const expected = publicStickerUrl(server, name);
  return expected && expected === link.trim() ? expected : null;
}
