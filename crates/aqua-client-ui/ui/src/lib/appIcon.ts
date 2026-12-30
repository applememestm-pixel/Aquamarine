/** Real app icon selection: in-app logo, desktop window and supported OS launcher. */
import { derived } from "svelte/store";
import { settings } from "./theme";
import { invoke } from "@tauri-apps/api/core";
import { IS_MOBILE, IS_WINDOWS } from "./platform";

export interface AppIconSetting { mode: "default" | "custom" | "theme" | "preset"; preset?: string; custom?: string }
export const waveIcons = ["pearl", "tide", "crystal", "bubbles"];
export const DEFAULT_ICON = "/logo.webp";
const MAX_DATA_URL=2_700_000;
export const appIconUrl = derived(settings, (s) => resolveIcon(s.appIcon), DEFAULT_ICON);
export function validCustomIcon(url: unknown): url is string {
  return typeof url === "string" && url.length <= MAX_DATA_URL && /^data:image\/(?:png|jpeg|webp);base64,[A-Za-z0-9+/]+={0,2}$/.test(url);
}
export function resolveIcon(a: AppIconSetting | undefined): string {
  if (a?.mode === "preset" && a.preset && waveIcons.includes(a.preset)) return "/" + a.preset + ".webp";
  return a?.mode === "custom" && validCustomIcon(a.custom) ? a.custom : DEFAULT_ICON;
}
/** The picker must provide actual raster bytes, not a path string, SVG or renamed file. */
export function validPickedIcon(raw: Uint8Array) {
  if(raw.length<12 || raw.length>8*1024*1024) return false;
  return (raw[0]===137 && raw[1]===80 && raw[2]===78 && raw[3]===71 && raw[4]===13 && raw[5]===10 && raw[6]===26 && raw[7]===10)
    || (raw[0]===255 && raw[1]===216 && raw[2]===255)
    || (String.fromCharCode(...raw.slice(0,4))==="RIFF" && String.fromCharCode(...raw.slice(8,12))==="WEBP");
}
async function rasterize(url: string): Promise<{rgba: number[]; png: number[]}> {
  const img=new Image(); img.decoding="async"; img.src=url;
  await img.decode();
  if(!img.naturalWidth || !img.naturalHeight || img.naturalWidth>8192 || img.naturalHeight>8192 || img.naturalWidth*img.naturalHeight>32_000_000) throw new Error("Invalid icon image");
  const size=256,c=document.createElement("canvas"); c.width=c.height=size;
  const g=c.getContext("2d"); if(!g) throw new Error("Icon rendering unavailable");
  const k=Math.max(size/img.naturalWidth,size/img.naturalHeight), w=img.naturalWidth*k,h=img.naturalHeight*k;
  g.drawImage(img,(size-w)/2,(size-h)/2,w,h);
  const rgba=Array.from(g.getImageData(0,0,size,size).data);
  const blob=await new Promise<Blob|null>(r=>c.toBlob(r,"image/png"));
  if(!blob || blob.size>2_000_000) throw new Error("Invalid icon image");
  return {rgba,png:Array.from(new Uint8Array(await blob.arrayBuffer()))};
}
function modeOf(url: string) { return url===DEFAULT_ICON ? "default" : waveIcons.find(p=>url===`/${p}.webp`) ?? "custom"; }
let lastApplied="", explicit=false, chain: Promise<unknown>=Promise.resolve();
function favicon(url:string) {
  let link=document.querySelector<HTMLLinkElement>("link[rel~='icon']");
  if(!link){link=document.createElement("link");link.rel="icon";document.head.appendChild(link);}
  link.href=url;
}
async function applyNative(url:string, raster:Awaited<ReturnType<typeof rasterize>>, pin:boolean):Promise<string> {
  if(!IS_MOBILE) {try{await invoke("set_window_icon",{rgba:raster.rgba,size:256});}catch{/* Wayland may ignore window icon. */}}
  try {
    const mode=modeOf(url);
    // Preserve the old Windows shortcut cache across ordinary startups, so
    // choosing a theme or simply launching never rewrites every .lnk again.
    let tag="";
    if(IS_WINDOWS){
      let h=0;for(let i=0;i<url.length;i+=Math.max(1,Math.floor(url.length/4096)))h=(h*31+url.charCodeAt(i))|0;
      tag=`${url.length}:${h}`;
      try{const old=localStorage.getItem("aqua.shortcutIcon");if(!pin&&(old===tag||(!old&&mode==="default")))return "window-and-shortcuts-requested";}catch{}
    }
    const result=await invoke<string>("apply_launcher_icon",{mode,png:mode==="default"?null:raster.png,pin});
    if(IS_WINDOWS&&result==="window-and-shortcuts-requested")try{localStorage.setItem("aqua.shortcutIcon",tag);}catch{}
    return typeof result==="string"?result:"in-app-only";
  } catch { return "in-app-only"; }
}
/** Startup never requests a new pinned shortcut. Existing OS launcher settings persist. */
export function startAppIcon() {
  return appIconUrl.subscribe(url=>{
    if(typeof document==="undefined")return;
    favicon(url);
    if(explicit || url===lastApplied)return;
    lastApplied=url;
    chain=chain.catch(()=>{}).then(async()=>{
      try {const raster=await rasterize(url); if(lastApplied===url)await applyNative(url,raster,false);}catch{if(lastApplied===url)favicon(DEFAULT_ICON);}
    });
  });
}
/** Commit only a decoded image. Return actual platform status, not fake success. */
export async function setAppIcon(a: AppIconSetting):Promise<string> {
  if(a.mode==="preset" && !waveIcons.includes(a.preset??""))throw new Error("Invalid icon preset");
  if(a.mode==="custom" && !validCustomIcon(a.custom))throw new Error("Invalid icon image");
  const url=resolveIcon(a), raster=await rasterize(url);
  explicit=true;lastApplied=url;
  try {
    const next=chain.catch(()=>{}).then(()=>applyNative(url,raster,true));chain=next;
    const status=await next;
    settings.update(s=>({...s,appIcon:a}));favicon(url);
    return status;
  } finally { explicit=false; }
}
