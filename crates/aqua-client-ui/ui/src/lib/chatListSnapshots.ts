/** A late response (e.g. sendCurrent waiting for history) must not undo a
 * newer list snapshot. Metadata stays on the array, not on serialized rows. */
export class ChatListSnapshotGate {
  private next=0;
  private applied=0;
  private floor=0;
  private paused=false;
  private revisions=new WeakMap<object,number>();
  begin():number {return ++this.next;}
  tag<T extends object>(value:T, revision:number):T {this.revisions.set(value,revision);return value;}
  accept(value:object):boolean {
    const v=this.revisions.get(value);
    if(this.paused) return false;
    if(v===undefined) return true;
    if(v<this.floor||v<this.applied) return false;
    this.applied=v;
    return true;
  }
  suspend():void {this.paused=true;this.floor=this.next+1;}
  resume():void {this.floor=this.next+1;this.paused=false;}
}
export const chatListSnapshots=new ChatListSnapshotGate();
