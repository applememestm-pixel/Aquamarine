import assert from "node:assert/strict";
import { snapshot, prepareAccountSnapshot, registerAccountFlush } from "../src/lib/accountStorage";

class FakeStorage implements Storage {
  m=new Map<string,string>();
  failRead:string|null=null;
  failWrite=false;
  get length(){return this.m.size}
  key(i:number){return Array.from(this.m.keys())[i]??null}
  getItem(k:string){ if(k===this.failRead)throw Error("storage read failed");return this.m.get(k)??null; }
  setItem(k:string,v:string){ if(this.failWrite)throw Error("storage quota");this.m.set(k,v); }
  removeItem(k:string){this.m.delete(k)}
  clear(){this.m.clear()}
}
const storage = new FakeStorage();
storage.setItem("aqua.acct","a");storage.setItem("aqua-settings","device");
storage.setItem("aqua.articleDraft.peer","old");
storage.setItem("aqua.chatFolders","folders");
assert.deepEqual(JSON.parse(snapshot(storage)),{"aqua.articleDraft.peer":"old","aqua.chatFolders":"folders"});
storage.failRead="aqua.chatFolders";
assert.throws(()=>snapshot(storage),/read failed/);
storage.failRead=null;
const old=storage.getItem("aqua.articleDraft.peer");
let current="freshly typed, not yet autosaved";
let writes=0;
const unsubscribe=registerAccountFlush(()=>{writes++;storage.setItem("aqua.articleDraft.peer",current)});
const switched=JSON.parse(prepareAccountSnapshot(storage));
assert.equal(switched["aqua.articleDraft.peer"],current);
assert.notEqual(switched["aqua.articleDraft.peer"],old);
storage.failWrite=true;
current="latest edits after failed write";
assert.throws(()=>prepareAccountSnapshot(storage),/storage quota/);
storage.failWrite=false;
assert.equal(JSON.parse(prepareAccountSnapshot(storage))["aqua.articleDraft.peer"],current);
unsubscribe();const oldWrites=writes;prepareAccountSnapshot(storage);assert.equal(writes,oldWrites);
console.log("complete account snapshot, fail-closed read/write, latest edits flush, retry, unregister PASS");
