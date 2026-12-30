export type DirectRule={who:"everybody"|"contacts"|"nobody";allow:string[];deny:string[]};
export function mayDirect(peer:string,r:DirectRule,book:Set<string>,wrote:Set<string>,blocked:Set<string>):boolean {
 if(blocked.has(peer)||r.deny.includes(peer))return false;
 if(peer.startsWith("grp_")||peer.startsWith("__"))return true;
 if(r.allow.includes(peer)||wrote.has(peer))return true;
 return r.who==="everybody"||(r.who==="contacts"&&book.has(peer));
}
export function explicitContacts(book:Record<string,unknown>):Set<string>{return new Set(Object.keys(book).filter(id=>!!id&&!id.startsWith("__")&&!id.startsWith("grp_")&&!id.includes("~")));}
