/** Match only the actual message body or an explicit reply, never quoted
 * text from a different person or a lookalike longer username. */
export function isMention(username:string, raw:string):boolean {
  const me=username.trimStart().replace(/^@/,"").toLowerCase();
  if(!me)return false;
  let text=raw;
  // Only authored captions can mention a user. A shared transcript or
  // other file metadata never creates a ping.
  if(raw.startsWith("AQUA-FILE:v1:")){
    try{text=String(JSON.parse(raw.slice("AQUA-FILE:v1:".length)).cap??"");}
    catch{return false;}
  }
  for(const prefix of ["[reply:v1]","[cmt:v1]"]){
    if(!raw.startsWith(prefix))continue;
    try{
      const p=JSON.parse(raw.slice(prefix.length));
      const author=prefix==="[reply:v1]"?p.quoted_author:p.re?.a;
      if(typeof author==="string"&&author.replace(/^@/,"").toLowerCase()===me)return true;
      text=String(prefix==="[reply:v1]"?p.text??"":p.t??"");
    }catch{return false;}
    break;
  }
  if(text===raw&&raw.startsWith("["))return false;
  const tag="@"+me, lower=text.toLowerCase(), word=/[\p{L}\p{N}_.@]/u;
  for(let i=lower.indexOf(tag);i>=0;i=lower.indexOf(tag,i+tag.length)){
    const a=Array.from(lower.slice(0,i)).at(-1),b=Array.from(lower.slice(i+tag.length))[0];
    if((!a||!word.test(a))&&(!b||!word.test(b)))return true;
  }
  return false;
}
