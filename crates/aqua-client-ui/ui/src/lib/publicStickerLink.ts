import { get } from 'svelte/store';
import { info } from './stores';
import { locked } from './lock';
import { tr } from './i18n';
import { showToast } from './components/Toast.svelte';
import { looksLikePublicStickerUrl, matchPublicStickerUrl, publicStickerUrl } from './publicStickerUrl';
export function publicStickerScope() {
  const i = get(info);
  if (!i?.registered || !i.connected || get(locked) || !i.username || !i.data_dir || !i.server_url) return null;
  return {username:i.username,data_dir:i.data_dir,server_url:i.server_url};
}
export async function openPublicStickerLink(href: string): Promise<boolean> {
  if (!looksLikePublicStickerUrl(href)) return false;
  const scope=publicStickerScope(); const link=scope&&matchPublicStickerUrl(href,scope.server_url);
  if (!link) { showToast(tr('Public sticker link must point to the current relay.')); return true; }
  const { openPublicPackSheet }=await import('./components/PackSheet.svelte');
  if (JSON.stringify(scope)===JSON.stringify(publicStickerScope())) openPublicPackSheet(link);
  return true;
}
export async function openPublicStickerRef(name: string) {
  const scope=publicStickerScope(); const link=scope&&publicStickerUrl(scope.server_url,name);
  if (!link) { showToast(tr('Public sticker link must point to the current relay.')); return; }
  await openPublicStickerLink(link);
}
