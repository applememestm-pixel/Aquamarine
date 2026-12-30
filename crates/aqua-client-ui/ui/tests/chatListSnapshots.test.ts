import { ChatListSnapshotGate } from "../src/lib/chatListSnapshots";
const gate=new ChatListSnapshotGate();
function check(v:boolean,msg:string){if(!v)throw new Error(msg)}
const first=gate.begin(),second=gate.begin();
const old=gate.tag([{id:"old"}],first),newer=gate.tag([{id:"fresh"}],second);
check(gate.accept(newer),"new incoming snapshot accepted");
check(!gate.accept(old),"late old snapshot rejected");
const third=gate.begin();check(gate.accept(gate.tag([],third)),"empty deletion snapshot is legal");
const beforeSwitch=gate.begin();gate.suspend();
check(!gate.accept(gate.tag([{id:"old-account"}],beforeSwitch)),"account transition pauses publication");
const duringSwitch=gate.begin();gate.resume();
check(!gate.accept(gate.tag([{id:"old-account"}],duringSwitch)),"failed account switch invalidates in-flight snapshots");
check(gate.accept(gate.tag([{id:"new-state"}],gate.begin())),"refresh after failed switch is allowed");
console.log("6 snapshot revision/account isolation assertions passed");
