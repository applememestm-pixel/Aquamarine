import assert from "node:assert/strict";
Object.defineProperty(globalThis,"navigator",{value:{userAgent:"Android Test"},configurable:true});
let ready=true, retry=false, abortLate=false, cancelled=0, active="";let chunks:number[]=[];
const port:{onmessage:((m:{data:string})=>void)|null;postMessage:(m:string)=>void}={onmessage:null,postMessage(raw){
 const m=JSON.parse(raw);const ack=(data:Record<string,unknown>={})=>queueMicrotask(()=>port.onmessage?.({data:JSON.stringify({kind:"ack",rid:m.rid,ok:true,...data})}));
 const event=(type:string,text:string)=>port.onmessage?.({data:JSON.stringify({kind:"event",id:m.id,event:{type,text}})});
 switch(m.op){case "status":ack({ready});break;case "start": active=m.id;chunks=[];retry=false;ack();break;
 case "chunk":if(!retry){retry=true;ack({accepted:false})}else{chunks.push(...Buffer.from(m.pcm,"base64"));ack({accepted:true})}break;
 case "finish":ack({accepted:true});setTimeout(()=>{event("partial","draft");setTimeout(()=>{event("refining","better");event("final","corrected final")},abortLate?30:5)},5);break;
 case "cancel":cancelled++;ack();break;default:throw Error("unexpected command");}
}};
Object.defineProperty(globalThis,"window",{value:{AquaTinyAsr:port},configurable:true});
const mod=await import("../src/lib/tinyAsr");const pcm=Uint8Array.from({length:70000},(_,i)=>i%251);
assert.equal(await mod.tinyStatus(),true);const observed:string[]=[];assert.equal(await mod.tinyRecognize(pcm,"ru",p=>observed.push(p.text)),"corrected final");assert.deepEqual(chunks,[...pcm]);assert.deepEqual(observed,["draft","better"]);assert.ok(active);console.log("exact PCM, bounded chunks/backpressure, draft/refining separate from final");
abortLate=true;const c=new AbortController();const old:string[]=[];await assert.rejects(mod.tinyRecognize(pcm,"auto",p=>{old.push(p.text);c.abort()},c.signal),/cancelled/);await new Promise(r=>setTimeout(r,60));assert.equal(cancelled,1);assert.deepEqual(old,["draft"]);abortLate=false;assert.equal(await mod.tinyRecognize(pcm,"uk"),"corrected final");console.log("cancel rejects; late final ignored; retry independent");
ready=false;assert.equal(await mod.tinyStatus(),false);console.log("missing provider not reported ready");
