"use strict";
// App-owned immutable voice broker, no TCP listener or generic API.
const {chromium}=require("./playwright-core");
const {pathToFileURL}=require("node:url"),path=require("node:path");
const origin=pathToFileURL(path.join(__dirname,"voice.html")).href;
const send=(v)=>process.stdout.write(JSON.stringify(v)+"\n");
let browser,page,ended=false,buf="",chain=Promise.resolve(),phase="new",quota=0;
const browserPath=process.argv[2],fs=require("node:fs");
function allowedBrowser(p){
 try{return ["/usr/bin/chromium","/usr/bin/chromium-browser","/usr/lib64/chromium-browser/chromium-browser","/usr/lib/chromium/chromium","/opt/google/chrome/chrome"].some(x=>{try{return fs.realpathSync(x)===p;}catch{return false;}})&&fs.statSync(p).uid===0&&(fs.statSync(p).mode&0o022)===0;}catch{return false;}
}
if(!allowedBrowser(browserPath)||Number(process.versions.node.split(".")[0])<20)process.exit(2);
function validIce(v){return Array.isArray(v)&&v.length<=1&&v.every(x=>x&&Object.keys(x).sort().join(",")==="credential,urls,username"&&Array.isArray(x.urls)&&x.urls.length>0&&x.urls.length<=4&&x.urls.every(u=>typeof u==="string"&&u.length<=512&&/^turns?:[^\s]+$/.test(u))&&[x.username,x.credential].every(s=>typeof s==="string"&&s.length>0&&s.length<=256));}

function valid(s){
 if(!s||typeof s!=="object"||JSON.stringify(s).length>65536)return false;
 const keys=Object.keys(s).sort().join(",");
 if(s.type==="offer"||s.type==="answer")return keys==="sdp,type"&&typeof s.sdp==="string"&&s.sdp.startsWith("v=0");
 return s.type==="ice"&&keys==="candidate,type"&&s.candidate&&typeof s.candidate.candidate==="string"&&s.candidate.candidate.length<=2048
}
async function close(reason){
 if(ended)return;ended=true;try{await Promise.race([page?.evaluate(()=>shutdown()),new Promise(r=>setTimeout(r,500))])}catch{}
 try{await browser?.close()}catch{}send({event:"ended",reason});process.stdin.pause();
}
async function command(v){
 if(ended)return;
 const keys=Object.keys(v||{}).sort().join(",");
 if(v.op==="end"&&keys==="op")return close("native-end");
 if(v.op==="mute"&&keys==="op,value"&&typeof v.value==="boolean"&&phase==="active")return page.evaluate(x=>mute(x),v.value);
 if(v.op==="outgoing"&&keys==="ice,op"&&validIce(v.ice)&&phase==="ready"){phase="active";await page.evaluate(ice=>init(ice),v.ice);await page.evaluate(()=>start());return}
 if(v.op==="accept"&&keys==="ice,op,signal"&&validIce(v.ice)&&phase==="ready"&&valid(v.signal)&&v.signal.type==="offer"){phase="active";await page.evaluate(ice=>init(ice),v.ice);await page.evaluate(x=>receive(x),v.signal);return}
 if(v.op==="remote"&&keys==="op,signal"&&phase==="active"&&valid(v.signal))return page.evaluate(x=>receive(x),v.signal)
 throw Error("invalid command");
}
process.stdin.on("data",chunk=>{
 buf+=chunk.toString("utf8");if(buf.length>70000){void close("oversize");return}
 for(let i;(i=buf.indexOf("\n"))>=0;){let line=buf.slice(0,i);buf=buf.slice(i+1);chain=chain.then(()=>command(JSON.parse(line))).catch(()=>close("broker-error"))}
});
process.stdin.on("end",()=>void close("native-eof"));process.on("SIGTERM",()=>void close("signal"));
(async()=>{
 browser=await chromium.launch({headless:true,chromiumSandbox:true,executablePath:browserPath,ignoreDefaultArgs:["--mute-audio"],
 args:["--disable-background-networking","--autoplay-policy=no-user-gesture-required"]});
 if(ended){await browser.close();return}
 browser.on("disconnected",()=>void close("browser-exit"));
 const probe=await browser.newPage();await probe.goto("chrome://sandbox");const text=await probe.locator("body").innerText();await probe.close();
 if(!text.includes("You are adequately sandboxed.")||!text.includes("Seccomp-BPF sandbox\tYes"))throw Error("sandbox unavailable");
 // Dedicated temporary browser context, only the app's local file. Grant
 // microphone exclusively here after native caller/accept authorisation.
 const context=await browser.newContext({permissions:["microphone"]});
 page=await context.newPage();
 await page.route("**/*",r=>r.request().url()===origin?r.continue():r.abort());
 await page.exposeBinding("aquaSignal",(source,s)=>{
  if(ended||phase!=="active"||source.page!==page||source.frame!==page.mainFrame()||source.frame.url()!==origin||!valid(s)||++quota>128)throw Error("signal denied");
  send({event:"signal",signal:s});return true;
 });
 await page.exposeBinding("aquaStatus",(source,s)=>{
  if(ended||source.page!==page||source.frame!==page.mainFrame()||source.frame.url()!==origin||!["new","connecting","connected","disconnected","failed","closed"].includes(s))throw Error("status denied");
  send({event:"state",state:s});return true;
 });
 await page.goto(origin);phase="ready";send({event:"ready"});
})().catch(()=>close("startup-failed"));
