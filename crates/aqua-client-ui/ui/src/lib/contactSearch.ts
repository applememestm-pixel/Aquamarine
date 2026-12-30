/** Local-only approximate matching of explicitly saved names / usernames.
 * Never guess phone digits or submit typo variants to the remote directory. */
const normalized=(x:string)=>x.normalize("NFKC").trim().replace(/^@+/,"").toLowerCase();
function near(a:string,b:string,max:number):boolean {
  const x=Array.from(a),y=Array.from(b);
  if(Math.abs(x.length-y.length)>max||x.length>64||y.length>64)return false;
  let prev=Array.from({length:y.length+1},(_,i)=>i),before:number[]=[];
  for(let i=1;i<=x.length;i++){
    const row=[i];
    for(let j=1;j<=y.length;j++){
      row[j]=Math.min(prev[j]+1,row[j-1]+1,prev[j-1]+Number(x[i-1]!==y[j-1]));
      if(i>1&&j>1&&x[i-1]===y[j-2]&&x[i-2]===y[j-1])row[j]=Math.min(row[j],before[j-2]+1);
    }
    if(Math.min(...row)>max)return false;
    before=prev;prev=row;
  }
  return prev[y.length]<=max;
}
export function localContactMatches(username:string,fullName:string,phone:string,query:string,fuzzy=true):boolean {
  const q=normalized(query);if(!q)return true;
  const fields=[normalized(username),normalized(fullName)];
  if(fields.some(v=>v.includes(q))||phone.toLowerCase().includes(q))return true;
  if(/^[+()0-9\s-]+$/.test(q)){
    const digits=q.replace(/\D/g,"");
    return !!digits&&phone.replace(/\D/g,"").includes(digits);
  }
  if(!fuzzy||q.length<4||q.length>64||/\d/.test(q))return false;
  const max=q.length>=7?2:1;
  return fields.flatMap(v=>[v,...v.split(/\s+/)]).some(v=>!!v&&near(v,q,max));
}
