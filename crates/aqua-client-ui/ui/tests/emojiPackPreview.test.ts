import assert from "node:assert/strict";
import { visibleEmojiPackPreviews } from "../src/lib/emojiPackPreview";

const empty = { name: "reactions", title: "El Taller", items: [] as string[] };
const imported = [
  { name: "reactions", title: "duplicate", items: ["👍"] },
  { name: "empty", title: "Empty pack", items: [] as string[] },
  { name: "custom", title: "Custom", items: ["🌊", "✨"] },
];
assert.deepEqual(visibleEmojiPackPreviews(empty, imported).map((pack) => pack.name), ["custom"]);
assert.deepEqual(visibleEmojiPackPreviews({ ...empty, items: ["🔥"] }, imported).map((pack) => pack.name), ["reactions", "custom"]);
console.log("emoji pack previews: empty and duplicate packs hidden, populated packs visible");
