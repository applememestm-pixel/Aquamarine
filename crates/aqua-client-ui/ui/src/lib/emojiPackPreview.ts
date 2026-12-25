export interface EmojiPackPreview<T> {
  name: string;
  title: string;
  items: readonly T[];
}

export function visibleEmojiPackPreviews<T>(reaction: EmojiPackPreview<T>, imported: readonly EmojiPackPreview<T>[]) {
  return [
    ...(reaction.items.length ? [reaction] : []),
    ...imported.filter((pack) => pack.name !== reaction.name && pack.items.length > 0),
  ];
}
