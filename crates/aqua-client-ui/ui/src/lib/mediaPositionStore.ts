/** Account-local, bounded resume positions. Never store a bearer/stream URL. */
export const POSITION_STORAGE = "aqua.media.positions.v1";
type Row = { t: number; duration: number; at: number };
const MAX = 512;
const sane = (v: unknown): v is Row => !!v && typeof v === "object" &&
  ["t","duration","at"].every(k => Number.isFinite((v as any)[k])) &&
  (v as Row).t >= 0 && (v as Row).duration > 0 && (v as Row).t < (v as Row).duration;
function read(storage: Storage, scope: string): Record<string,Row> {
  try { const x=JSON.parse(storage.getItem(POSITION_STORAGE) ?? "null");
    if (x?.scope !== scope || !x.rows || typeof x.rows !== "object" || Array.isArray(x.rows)) return Object.create(null);
    return Object.assign(Object.create(null),Object.fromEntries(Object.entries(x.rows).filter(([,v])=>sane(v))));
  } catch { return Object.create(null); }
}
export function loadPosition(storage: Storage, scope: string, key: string, duration: number): number {
  if (!scope || !key || !Number.isFinite(duration) || duration <= 0) return 0;
  const row=read(storage,scope)[key];
  if (!row || Math.abs(row.duration-duration)>Math.max(2,duration*0.02) || row.t>=duration-0.05) return 0;
  return row.t;
}
export function savePosition(storage: Storage, scope: string, key: string, time: number, duration: number, ended=false) {
  if (!scope || !key || key.length>4096 || !Number.isFinite(duration) || duration<=0 || !Number.isFinite(time) || time<0) return;
  const rows=read(storage,scope);
  if (ended || time<=0.05 || time>=duration-0.05) delete rows[key];
  else rows[key]={t:time,duration,at:Date.now()};
  const newest=Object.entries(rows).sort((a,b)=>b[1].at-a[1].at).slice(0,MAX);
  try { storage.setItem(POSITION_STORAGE,JSON.stringify({scope,rows:Object.fromEntries(newest)})); } catch { /* quota/private storage */ }
}

export function forgetPositions(storage: Storage, scope: string, predicate:(key:string)=>boolean) {
 const rows=read(storage,scope);let changed=false;
 for(const key of Object.keys(rows))if(predicate(key)){delete rows[key];changed=true}
 if(!changed)return;
 try { storage.setItem(POSITION_STORAGE,JSON.stringify({scope,rows})); }catch{}
}
