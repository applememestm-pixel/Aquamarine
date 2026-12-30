export async function renderPng(url: string, quarterTurns: number): Promise<Blob> {
    const src = await (await fetch(url)).blob();
    const obj = URL.createObjectURL(src);
    try {
      const img = new Image();
      img.src = obj;
      await img.decode();
      const w = img.naturalWidth, h = img.naturalHeight;
      const side = quarterTurns % 2 === 1;
      const c = document.createElement("canvas");
      c.width = side ? h : w;
      c.height = side ? w : h;
      const ctx = c.getContext("2d");
      if (!ctx) throw new Error("no 2d context");
      ctx.translate(c.width / 2, c.height / 2);
      ctx.rotate((quarterTurns * Math.PI) / 2);
      ctx.drawImage(img, -w / 2, -h / 2);
      return await new Promise<Blob>((res, rej) =>
        c.toBlob((b) => (b ? res(b) : rej(new Error("toBlob failed"))), "image/png"));
    } finally {
      URL.revokeObjectURL(obj);
    }
  }

import { invoke } from "@tauri-apps/api/core";
import { IS_DESKTOP } from "./platform";

export async function copyPng(png: Promise<Blob>) {
  if (IS_DESKTOP && /linux/i.test(navigator.userAgent) && "__TAURI_INTERNALS__" in window) {
    await invoke("copy_png_linux", new Uint8Array(await (await png).arrayBuffer()));
    return;
  }
  await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
}
