/** A daily plan is a floating local calendar date list, not a series of UTC timestamps. */
export const DAILY_MAX_DAYS = 30;
export interface DailyPlan { id: string; title: string; days: string[] }
export const dateKey = (d:Date) => `${d.getFullYear().toString().padStart(4,"0")}-${String(d.getMonth()+1).padStart(2,"0")}-${String(d.getDate()).padStart(2,"0")}`;
export function dayDate(k:string): Date | null {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(k)) return null;
  const [y,m,d] = k.split("-").map(Number);
  if(y<1900||y>9999)return null;
  const x = new Date(y,m-1,d,12);
  return dateKey(x)===k ? x:null;
}
export function dateRange(a:string,b:string):string[]|null {
  const start=dayDate(a),end=dayDate(b);
  if(!start||!end||a>b)return null;
  const out:string[]=[];
  for(let d=start;dateKey(d)<=b;d=new Date(d.getFullYear(),d.getMonth(),d.getDate()+1,12)){
    if(out.length>=DAILY_MAX_DAYS)return null;
    out.push(dateKey(d));
  }
  return out;
}
export function validDays(value:unknown):string[]|null {
  if(!Array.isArray(value)||!value.length||value.length>DAILY_MAX_DAYS||!value.every(x=>typeof x==="string"&&dayDate(x)))return null;
  const days=[...new Set<string>(value)].sort();
  return days.length===value.length&&dateRange(days[0],days.at(-1)!) ? days:null;
}
export function validPlan(value:unknown):DailyPlan|null {
  if(!value||typeof value!=="object")return null;
  const p=value as Partial<DailyPlan>,days=validDays(p.days);
  if(typeof p.id!=="string"||! /^[a-zA-Z0-9_-]{1,40}$/.test(p.id)||typeof p.title!=="string"||!p.title.trim()||!days)return null;
  return {id:p.id,title:p.title.slice(0,120),days};
}
export function dailyScope(chat:string,id:string):string {return JSON.stringify([chat,id]);}
export type DailyTicks = Record<string,Record<string,string[]>>;
export function setDailyTick(state:DailyTicks, chat:string, plan:DailyPlan, day:string, who:string, on:boolean):DailyTicks {
  if(!plan.days.includes(day)||!who||typeof on!=="boolean")return state;
  const scope=dailyScope(chat,plan.id),prev=state[scope]??{},set=new Set(prev[day]??[]);
  if(set.has(who)===on)return state;
  if(on)set.add(who);else set.delete(who);
  return {...state,[scope]:{...prev,[day]:[...set]}};
}
export function dailyProgress(state:DailyTicks,chat:string,plan:DailyPlan,who:string):number {
  const t=state[dailyScope(chat,plan.id)]??{};
  return plan.days.filter(day=>t[day]?.includes(who)).length;
}
export function monthMark(day:string):string {
  const d=dayDate(day)!; return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
}
