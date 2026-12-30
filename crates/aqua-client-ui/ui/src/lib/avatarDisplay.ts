import { derived, readable, writable } from "svelte/store";
import { power } from "./power";

const reducedOrHidden = readable(false, (set) => {
  const motion = matchMedia("(prefers-reduced-motion: reduce)");
  const sync = () => set(document.hidden || motion.matches);
  sync();
  document.addEventListener("visibilitychange", sync);
  motion.addEventListener("change", sync);
  return () => {
    document.removeEventListener("visibilitychange", sync);
    motion.removeEventListener("change", sync);
  };
});

export const animateAvatars = derived([power, reducedOrHidden], ([p, still]) => p.avatars && !still);

type Posters = ReadonlyMap<string, string>;
const posters = writable< Map<string, string> >(new Map());
const pending = new Set<string>();
const queue: string[] = [];
let loading = 0;

async function makePoster(url: string): Promise<string> {
  const response = await fetch(url);
  if (!response.ok) return "";
  const bitmap = await createImageBitmap(await response.blob(), { resizeWidth: 192, resizeHeight: 192 });
  try {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 192;
    const context = canvas.getContext("2d");
    if (!context) return "";
    context.drawImage(bitmap, 0, 0);
    return canvas.toDataURL("image/webp", 0.85);
  } finally {
    bitmap.close();
  }
}

function schedulePoster(url: string) {
  if (pending.has(url)) return;
  pending.add(url);
  queue.push(url);
  drain();
}

function drain() {
  while (loading < 2 && queue.length) {
    const url = queue.shift()!;
    loading++;
    void makePoster(url).catch(() => "").then((poster) => {
      posters.update((cache) => cache.set(url, poster));
    }).finally(() => {
      pending.delete(url);
      loading--;
      drain();
    });
  }
}

export const avatarDisplay = derived([animateAvatars, posters], ([animated, cache]: [boolean, Posters]) =>
  (url: string | undefined): string => {
    if (!url) return "";
    const still = /\.(?:jpe?g|bmp|ico)(?:[?#]|$)/i.test(url) || /^data:image\/jpeg[;,]/i.test(url);
    if (animated || still) return url;
    if (cache.has(url)) return cache.get(url) ?? "";
    schedulePoster(url);
    return "";
  });

/** Sample the avatar once per URL. Two tones are enough for the drawer. */
export async function avatarColors(url: string): Promise<[string, string] | undefined> {
  const response = await fetch(url);
  if (!response.ok) return;
  const sample = await createImageBitmap(await response.blob(), { resizeWidth: 12, resizeHeight: 12 });
  try {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 12;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.drawImage(sample, 0, 0);
    const color = (start: number) => {
      const { data } = ctx.getImageData(0, start, 12, 6);
      const total = [0, 0, 0];
      let weights = 0;
      for (let i = 0; i < data.length; i += 4) {
        const r = data[i], g = data[i + 1], b = data[i + 2];
        const weight = data[i + 3] * (32 + Math.max(r, g, b) - Math.min(r, g, b));
        total[0] += r * weight;
        total[1] += g * weight;
        total[2] += b * weight;
        weights += weight;
      }
      return weights ? `rgb(${total.map((v) => Math.round(v / weights)).join(" ")})` : "var(--accent)";
    };
    return [color(0), color(6)];
  } finally {
    sample.close();
  }
}
