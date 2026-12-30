import assert from "node:assert/strict";
import {get} from "svelte/store";
import {info} from "../src/lib/stores";
import {requestAndroidAudioMode,chooseRtc2Audio,rtc2Choice} from "../src/lib/rtc2Call";
let pending:any[]=[],actions:any[]=[],legacy=0; const g=globalThis as any;
g.__mockInvoke=async(cmd:string,args:any)=>{
 if(cmd==="rtc2_android_choice")return new Promise(r=>pending.push({args,resolve:r}));
 if(cmd==="rtc2_android_legacy_choice")return new Promise(r=>pending.push({args,resolve:r}));
 if(cmd==="rtc2_available")return true;
 if(cmd==="rtc2_action"){actions.push(args);return true}
 throw Error("unexpected "+cmd)
};
const account=(relay:string,dir:string,uid:string)=>({connected:true,registered:true,username:"same",server_url:relay,data_dir:dir,uid} as any);
const A=account("https://a.invalid","/synthetic/a","1234567890"),B=account("https://b.invalid","/synthetic/b","2234567890");
const result=(token:string,known=false)=>({token,known,enabled:true,available:true});
(async()=>{
 info.set(A);let p=requestAndroidAudioMode("peer",()=>legacy++);
 assert.deepEqual(pending[0].args.expected,["same","/synthetic/a","https://a.invalid","1234567890"]);
 info.set(B);pending.shift().resolve(result("old"));await p;assert.equal(get(rtc2Choice),null);
 info.set(A);p=requestAndroidAudioMode("peer",()=>legacy++);info.set(B);info.set(A);pending.shift().resolve(result("old-aba"));await p;assert.equal(get(rtc2Choice),null);
 p=requestAndroidAudioMode("first",()=>legacy++);let q=requestAndroidAudioMode("second",()=>legacy++);let old=pending.shift(),fresh=pending.shift();fresh.resolve(result("new"));await q;old.resolve(result("old"));await p;assert.equal(get(rtc2Choice)?.peer,"second");
 await chooseRtc2Audio("rtc2");assert.deepEqual(actions,[{op:"start",peer:"second",expectedAccount:"same",expectedScope:"new"}]);
 p=requestAndroidAudioMode("peer",()=>legacy++);pending.shift().resolve(result("legacy"));await p;q=chooseRtc2Audio("legacy");info.set(B);pending.shift().resolve(true);await q;assert.equal(legacy,0);
 info.set(A);p=requestAndroidAudioMode("peer",()=>legacy++);pending.shift().resolve(result("legacy-good"));await p;q=chooseRtc2Audio("legacy");pending.shift().resolve(true);await q;assert.equal(legacy,1);
 info.set(A);p=requestAndroidAudioMode("peer",()=>legacy++);pending.shift().resolve(result("known",true));await p;await chooseRtc2Audio("legacy");assert.equal(legacy,1);assert.equal(pending.length,0);
 console.log("PASS real RTC2 selector module: same username different relay, A→B→A invalidation, overlapping request generation, exact native token on RTC2 start, stale legacy approval discarded, explicit valid legacy and known-peer refusal");
})().catch(e=>{console.error(e);process.exit(1)});
