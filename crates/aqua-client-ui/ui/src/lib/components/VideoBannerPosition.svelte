<script lang="ts">
  import {onBack} from "../back";
  import {t} from "../i18n";
  let {src,done}:{src:string;done:(pos:{x:number;y:number}|null)=>void}=$props();
  let x=$state(50),y=$state(50),ready=$state(false),failed=$state(false);
  let video:HTMLVideoElement;
  let drag:{x:number;y:number;px:number;py:number}|null=null;
  function modal(el:HTMLDialogElement){el.showModal();return {destroy(){if(el.open)el.close();}};}
  function close(){done(null);}
  $effect(()=>onBack(close));
  function move(e:PointerEvent){if(!drag||!ready)return;const r=video.getBoundingClientRect();const scale=Math.max(r.width/video.videoWidth,r.height/video.videoHeight);const dx=video.videoWidth*scale-r.width,dy=video.videoHeight*scale-r.height;
    if(dx>1)x=Math.max(0,Math.min(100,drag.px-(e.clientX-drag.x)*100/dx));
    if(dy>1)y=Math.max(0,Math.min(100,drag.py-(e.clientY-drag.y)*100/dy));}
</script>
<dialog use:modal data-own-back class="vp" aria-label={$t("Position your banner")} oncancel={(e)=>{e.preventDefault();close();}} onkeydown={(e)=>{if(e.key==="Escape"){e.preventDefault();e.stopImmediatePropagation();close();}}}>
  <header><b>{$t("Position your banner")}</b><button onclick={close} aria-label={$t("Close")}>×</button></header>
  <button class="frame" type="button" aria-label={$t("Position your banner")} onpointerdown={(e)=>{if(!e.isPrimary)return;drag={x:e.clientX,y:e.clientY,px:x,py:y};(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);}} onpointermove={move} onpointerup={()=>drag=null} onpointercancel={()=>drag=null}>
    <video bind:this={video} {src} muted loop autoplay playsinline preload="metadata" onloadedmetadata={()=>ready=true} onerror={()=>failed=true} style:object-position={x+"% "+y+"%"}></video>
  </button>
  {#if failed}<p>{$t("Could not load video")}</p>{/if}
  <div class="sliders"><label>X <input type="range" min="0" max="100" bind:value={x} /></label><label>Y <input type="range" min="0" max="100" bind:value={y} /></label></div>
  <footer><button onclick={()=>{x=50;y=50;}}>{$t("Reset")}</button><button onclick={close}>{$t("Cancel")}</button><button class="apply" disabled={!ready||failed} onclick={()=>done({x:x/100,y:y/100})}>{$t("Save")}</button></footer>
</dialog>
<style>
.vp{width:min(620px,94vw);box-sizing:border-box;margin:auto;padding:18px;color:var(--fg);background:var(--bg-shell);border:1px solid var(--border);border-radius:calc(18px * var(--rk,1));}
.vp::backdrop{background:#0009;} header,footer{display:flex;align-items:center;gap:8px;} header{justify-content:space-between;margin-bottom:12px;}footer{justify-content:flex-end;margin-top:12px;}
button{font:inherit;color:var(--fg);background:var(--bg-input);border:1px solid var(--border);border-radius:12px;padding:9px 14px;}.apply{background:var(--accent);color:var(--bg-shell);}.apply:disabled{opacity:.4;}
.frame{width:100%;aspect-ratio:3;display:block;padding:0;overflow:hidden;background:#000;touch-action:none;cursor:grab;}.frame video{width:100%;height:100%;display:block;object-fit:cover;pointer-events:none;}
.sliders{display:grid;gap:8px;margin-top:12px;}.sliders label{display:flex;gap:12px;align-items:center;}.sliders input{flex:1;accent-color:var(--accent);}
</style>
