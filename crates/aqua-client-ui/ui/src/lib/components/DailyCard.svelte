<script lang="ts">
  import { t,tr,lang } from "../i18n";
  import { dailyScope, dailyProgress, dayDate, type DailyPlan } from "../daily";
  import { dailyTicks, rememberDaily, tickDaily, ME } from "../planner";
  import {showToast} from "./Toast.svelte";
  let {plan,chat,day, outgoing=false}:{plan:DailyPlan;chat:string;day?:string;outgoing?:boolean}=$props();
  $effect(()=>rememberDaily(chat,plan));
  let status=$derived($dailyTicks[dailyScope(chat,plan.id)]??{});
  let progress=$derived(dailyProgress($dailyTicks,chat,plan,ME));
  let dates=$derived(day ? plan.days.filter(d=>d===day):plan.days);
  let busy=$state<string[]>([]);
  async function toggle(d:string,on:boolean){
    if(busy.includes(d))return;
    busy=[...busy,d];
    try{await tickDaily(chat,plan,d,on)}catch(e){showToast(String(e))}finally{busy=busy.filter(x=>x!==d);}
  }
</script>
<div class="daily-card" class:out={outgoing} class:compact={!!day}>
  <div class="daily-head"><span>✅ {$t("Daily tasks")}</span><b>{progress}/{plan.days.length}</b></div>
  <strong>{plan.title}</strong>
  <div class="daily-bar"><i style:width={`${100*progress/plan.days.length}%`}></i></div>
  {#each dates as d (d)}
    {@const who=status[d]??[]}
    {@const mine=who.includes(ME)}
    <div class="daily-row">
      <button class="daily-check" class:on={mine} aria-label={tr(mine?"Untick {d}":"Tick {d}",{d})} aria-pressed={mine} disabled={busy.includes(d)} onclick={()=>toggle(d,!mine)}>{mine?"✓":""}</button>
      <span>{dayDate(d)?.toLocaleDateString($lang==="ru"?"ru-RU":undefined,{weekday:"short",day:"numeric",month:"short",year:"numeric"})}</span>
      <small title={who.map(u=>u===ME?$t("you"):"@"+u).join(", ")}>{tr("{n} completed",{n:who.length})}</small>
    </div>
  {/each}
</div>
<style>
  .daily-card{width:min(340px,72vw);box-sizing:border-box;padding:11px;border:1px solid var(--border);border-radius:var(--bubble-r,14px);background:var(--bg-bubble-in);display:flex;flex-direction:column;gap:8px;}
  .daily-card.compact{width:100%}.daily-card.out{border-color:var(--accent);background:var(--accent-soft);}
  .daily-head{display:flex;justify-content:space-between;color:var(--accent);font-size:12px;font-weight:700;}
  strong{overflow-wrap:anywhere}.daily-bar{height:4px;background:var(--bg-hover);border-radius:4px;overflow:hidden}.daily-bar i{display:block;height:100%;background:var(--accent);transition:width .15s;}
  .daily-row{display:flex;align-items:center;gap:8px;font-size:12px;color:var(--fg);min-width:0}
  .daily-row span{flex:1;min-width:0;overflow-wrap:anywhere}.daily-row small{color:var(--fg-dim);text-align:end}
  .daily-check{display:grid;place-items:center;width:26px;height:26px;flex-shrink:0;border:2px solid var(--border-strong);border-radius:8px;background:none;color:var(--bg-void);cursor:pointer;font:inherit;font-weight:900}
  .daily-check.on{background:var(--accent);border-color:var(--accent)}.daily-check:disabled{opacity:.5}
</style>
