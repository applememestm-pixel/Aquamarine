import { backOnce } from "./back";
import { fromEdge } from "./tabSwipe";

// Inside a manager, a deliberate horizontal drag goes back just like a
// conversation. Leave Android's system edge gesture and vertical scrolling alone.
export function managerSwipe(node: HTMLElement) {
  let start: {x:number;y:number;t:number;horizontal:boolean;dx:number} | null = null;
  const down = (e:TouchEvent) => {
    const t=e.touches[0];
    if(e.touches.length!==1 || !matchMedia("(max-width: 720px)").matches || fromEdge(t.clientX) ||
      (e.target as Element)?.closest("input, textarea, select, [contenteditable], pre, code, [role=alertdialog]")) { start=null; return; }
    start={x:t.clientX,y:t.clientY,t:performance.now(),horizontal:false,dx:0};
  };
  const bridge=()=>window as Window & {__aquaBack?:(side:-1|1)=>boolean;__aquaBackProgress?:(side:-1|1,p:number)=>void;__aquaBackCancel?:()=>void};
  const cancel=()=>{ if(start?.horizontal)bridge().__aquaBackCancel?.(); start=null; };
  const move=(e:TouchEvent)=>{
    if(!start || e.touches.length!==1){cancel();return;}
    const x=e.touches[0].clientX-start.x,y=e.touches[0].clientY-start.y;
    if(!start.horizontal){
      if(Math.hypot(x,y)<12)return;
      if(Math.abs(x)<Math.abs(y)*1.4){start=null;return;}
      start.horizontal=true;
    }
    if(e.cancelable)e.preventDefault();
    start.dx=x;
    bridge().__aquaBackProgress?.(x<0?-1:1,Math.min(1,Math.abs(x)/Math.max(1,innerWidth)));
  };
  const up=(e:TouchEvent)=>{
    if(!start)return;
    const current=start;start=null;
    if(!current.horizontal)return;
    if(e.cancelable)e.preventDefault();
    const distance=Math.abs(current.dx),elapsed=Math.max(1,performance.now()-current.t);
    if(distance>=Math.min(104,innerWidth*.27)||distance>40&&distance/elapsed>.6) {
      const side = current.dx<0?-1:1;
      const native = bridge().__aquaBack; if(native)native(side);else backOnce(side);
    } else bridge().__aquaBackCancel?.();
  };
  node.addEventListener("touchstart",down,{passive:true});node.addEventListener("touchmove",move,{passive:false});
  node.addEventListener("touchend",up,{passive:false});node.addEventListener("touchcancel",cancel);
  return {destroy(){cancel();node.removeEventListener("touchstart",down);node.removeEventListener("touchmove",move);node.removeEventListener("touchend",up);node.removeEventListener("touchcancel",cancel);}};
}
