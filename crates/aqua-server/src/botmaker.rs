//! Bot constructor: a bot made in the app without code. Its owner saves a
//! spec — a greeting, /commands, answers to words, buttons that lead from
//! one answer to another or open a link — and this relay answers for the bot.
//!
//! `GET / PUT / DELETE /v1/botmaker/spec` with the bot's token (the app keeps
//! it in the owner's vault). Specs live in the directory DB, scoped to its incarnation; each bot
//! with a spec gets its own loop over its queue, like the built-in bots.
//! Messages reach the bot the usual way (`deliver_to_bot`), from this relay
//! and from the network.

use std::collections::HashMap;
use std::hash::{Hash,Hasher};
use crate::directory::BotPrincipal;

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{AppState, BotUpdate};

const FILE: &str = "aqua-bot-specs.json";
const TEXT_MAX: usize = 4000;
const COMMANDS_MAX: usize = 50;
const KEYWORDS_MAX: usize = 100;
const ROWS_MAX: usize = 8;
const ROW_MAX: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Button {
    pub text: String,
    /// Another answer of this bot: a command's name, or "start".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub goto: String,
    /// …or a link (http / https).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Vec<Button>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Command {
    pub command: String,
    #[serde(default)]
    pub description: String,
    pub reply: Reply,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Keyword {
    /// Comma-separated; a message with any of them (any case) gets the reply.
    pub words: String,
    pub reply: Reply,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    label: String,
    next: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Step {
    Message { text: String, next: String },
    Buttons { text: String, choices: Vec<Choice> },
    Wait { next: String },
    Branch { equals: String, yes: String, no: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scenario {
    entry: String,
    steps: std::collections::BTreeMap<String, Step>,
}

impl Scenario {
    fn validate(&self) -> bool {
        let target = |s: &str| s.is_empty() || self.steps.contains_key(s);
        let text = |s: &str| s.len() <= TEXT_MAX && !s.trim().is_empty();
        self.steps.len() <= 50 && self.steps.contains_key(&self.entry) && self.steps.iter().all(|(id, step)| {
            if !valid_command(id) { return false; }
            match step {
                Step::Message { text: message, next } => text(message) && target(next),
                Step::Buttons { text: message, choices } => text(message) && (1..=8).contains(&choices.len()) &&
                    choices.iter().all(|b| !b.label.trim().is_empty() && b.label.len() <= 64 && target(&b.next)),
                Step::Wait { next } => target(next),
                Step::Branch { equals, yes, no } => equals.len() <= 200 && target(yes) && target(no),
            }
        })
    }

    fn advance(&self, cursor: &mut String, update: &BotUpdate, bot: &str) -> Vec<String> {
        let reset = update.text.split_whitespace().next().is_some_and(|w|
            w == "/start" || w.strip_prefix("/start@").is_some_and(|name| name.eq_ignore_ascii_case(bot))
        );
        let mut reply = Vec::new();
        if reset || cursor.is_empty() {
            if !reset && cursor.is_empty() && update.callback.is_some() { return reply; }
            *cursor = self.entry.clone();
        } else {
            match self.steps.get(cursor.as_str()) {
                Some(Step::Wait { next }) if update.callback.is_none() => cursor.clone_from(next),
                Some(Step::Buttons { choices, .. }) => {
                    let prefix = format!("pro:{cursor}:");
                    let index = update.callback.as_deref().and_then(|v| v.strip_prefix(&prefix))
                        .and_then(|v| v.parse::<usize>().ok());
                    let Some(choice) = index.and_then(|i| choices.get(i)) else { return reply; };
                    cursor.clone_from(&choice.next);
                }
                _ => return reply,
            }
        }
        for _ in 0..16 {
            match self.steps.get(cursor.as_str()) {
                Some(Step::Message { text, next }) => {
                    reply.push(text.clone());
                    cursor.clone_from(next);
                }
                Some(Step::Buttons { text, choices }) => {
                    let rows: Vec<_> = choices.iter().enumerate().map(|(i, b)|
                        [json!({ "t": b.label, "cb": format!("pro:{cursor}:{i}") })]
                    ).collect();
                    let keyboard = json!({ "kind": "inline", "m": 0, "rows": rows });
                    reply.push(format!("{}{keyboard}\\n{text}", crate::tgapi::KB_PREFIX));
                    return reply;
                }
                Some(Step::Wait { .. }) => return reply,
                Some(Step::Branch { equals, yes, no }) => {
                    cursor.clone_from(if update.text.trim().to_lowercase() == equals.trim().to_lowercase() { yes } else { no });
                }
                None => { cursor.clear(); return reply; }
            }
        }
        cursor.clear();
        reply
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spec {
    #[serde(default)]
    pub about: String,
    /// /start — and the first message of a new chat.
    #[serde(default)]
    pub start: Reply,
    #[serde(default)]
    pub commands: Vec<Command>,
    #[serde(default)]
    pub keywords: Vec<Keyword>,
    /// Anything else (none: the bot stays silent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<Reply>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario: Option<Scenario>,
}

// Bounded stripes prevent an attacker from allocating a lock per arbitrary
// name. Use the normalized canonical name for every acquisition. No SQLite
// mutex lives over await. Only local dispatch work holds a stripe; quota
// entitlement/network lookup is done outside it and the lease is rechecked.
const STRIPES:usize=128;
fn locks()->&'static [tokio::sync::Mutex<()>;STRIPES]{
    static L:std::sync::OnceLock<[tokio::sync::Mutex<()>;STRIPES]>=std::sync::OnceLock::new();
    L.get_or_init(||std::array::from_fn(|_|tokio::sync::Mutex::new(())))
}
pub(crate) async fn lifecycle(name:&str)->tokio::sync::MutexGuard<'static,()>{
    let mut h=std::collections::hash_map::DefaultHasher::new();
    name.trim().to_ascii_lowercase().hash(&mut h);
    locks()[h.finish() as usize % STRIPES].lock().await
}
pub(crate) async fn lifecycle_all()->Vec<tokio::sync::MutexGuard<'static,()>>{
    let mut out=Vec::with_capacity(STRIPES);
    for lock in locks(){out.push(lock.lock().await);}
    out
}
fn spec_of(state:&AppState,bot:&str,generation:&str)->Option<Spec>{
    state.directory.bot_spec_json(bot,generation).and_then(|s|serde_json::from_str(&s).ok())
}
enum Principal { Owner([u8;32]), Token(String) }
impl Principal {
    fn as_ref(&self)->BotPrincipal<'_>{match self{Self::Owner(dh)=>BotPrincipal::Owner(dh),Self::Token(token)=>BotPrincipal::Token(token)}}
}
struct Lease { bot:String, generation:String, principal:Principal }
impl Lease{
    fn new(state:&AppState,bot:String,principal:Principal)->Result<Self,Err>{
        let generation=state.directory.bot_authorized_generation(&bot,principal.as_ref()).ok_or_else(||match &principal{
            Principal::Owner(_)=>(StatusCode::NOT_FOUND,"bot not found".into()),
            Principal::Token(_)=>(StatusCode::UNAUTHORIZED,"bad bot token".into())
        })?;
        Ok(Self{bot,generation,principal})
    }
    fn valid(&self,state:&AppState)->bool{
        state.directory.bot_authorized_generation(&self.bot,self.principal.as_ref()).as_deref()==Some(self.generation.as_str())
    }
    fn stale(&self)->Err{match &self.principal{Principal::Owner(_)=>(StatusCode::NOT_FOUND,"bot not found".into()),Principal::Token(_)=>(StatusCode::UNAUTHORIZED,"bad bot token".into())}}
    fn commit(&self,state:&AppState,spec:Option<&str>)->Result<(),Err>{
        if state.directory.bot_spec_commit(&self.bot,&self.generation,self.principal.as_ref(),spec)
            .map_err(|_|(StatusCode::INTERNAL_SERVER_ERROR,"could not save bot constructor".into()))?{Ok(())}else{Err(self.stale())}
    }
}
async fn owner_lease(state:&AppState,dh:[u8;32],name:String)->Result<Lease,Err>{
    let bot=name.trim().to_ascii_lowercase(); let _guard=lifecycle(&bot).await;
    Lease::new(state,bot,Principal::Owner(dh))
}
async fn token_lease(state:&AppState,headers:&HeaderMap)->Result<Lease,Err>{
    // Resolve first (including wrong-token rate delay), then revalidate
    // the very same token under the name guard, not just the resolved name.
    let bot=crate::bot_auth(state,headers,"").await?;
    let _guard=lifecycle(&bot).await;
    Lease::new(state,bot,Principal::Token(crate::bot_token_of(headers,"")))
}

fn command_name(s: &str) -> String {
    s.trim().trim_start_matches('/').to_lowercase()
}

fn valid_command(c: &str) -> bool {
    !c.is_empty() && c.len() <= 32 && c.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

fn clean_text(t: &str) -> String {
    t.trim().chars().take(TEXT_MAX).collect()
}

/// Checked and trimmed: what a client sends is never stored as it came.
pub fn clean(mut s: Spec) -> Result<Spec, String> {
    if s.scenario.as_ref().is_some_and(|scenario| !scenario.validate()) {
        return Err("invalid scenario steps or links".into());
    }
    s.about = s.about.trim().chars().take(512).collect();
    if s.commands.len() > COMMANDS_MAX {
        return Err(format!("at most {COMMANDS_MAX} commands"));
    }
    if s.keywords.len() > KEYWORDS_MAX {
        return Err(format!("at most {KEYWORDS_MAX} answers to words"));
    }
    let mut names = vec!["start".to_string()];
    for c in &mut s.commands {
        c.command = command_name(&c.command);
        if !valid_command(&c.command) {
            return Err(format!("/{}: a command is 1–32 latin letters, digits or _", c.command));
        }
        if names.contains(&c.command) {
            return Err(format!("/{} is there twice", c.command));
        }
        names.push(c.command.clone());
        c.description = c.description.trim().chars().take(256).collect();
    }
    for k in &mut s.keywords {
        k.words = k.words.split(',').map(str::trim).filter(|w| !w.is_empty()).map(|w| w.chars().take(64).collect::<String>()).collect::<Vec<_>>().join(", ");
        if k.words.is_empty() {
            return Err("an answer to words has no words".into());
        }
    }
    let fix = |r: &mut Reply| -> Result<(), String> {
        r.text = clean_text(&r.text);
        if r.buttons.len() > ROWS_MAX || r.buttons.iter().any(|row| row.len() > ROW_MAX) {
            return Err(format!("buttons: at most {ROWS_MAX} rows of {ROW_MAX}"));
        }
        r.buttons.retain(|row| !row.is_empty());
        for b in r.buttons.iter_mut().flatten() {
            b.text = b.text.trim().chars().take(64).collect();
            b.goto = command_name(&b.goto);
            b.url = b.url.trim().to_string();
            if b.text.is_empty() {
                return Err("a button has no name".into());
            }
            match (b.goto.is_empty(), b.url.is_empty()) {
                (false, true) if names.contains(&b.goto) => {}
                (false, true) => return Err(format!("«{}» leads to /{}, and there's no such command", b.text, b.goto)),
                (true, false) if (b.url.starts_with("https://") || b.url.starts_with("http://")) && b.url.len() <= 512 => {}
                (true, false) => return Err(format!("«{}»: the link must start with https://", b.text)),
                _ => return Err(format!("«{}»: a button leads to a command or opens a link", b.text)),
            }
        }
        if r.text.is_empty() {
            return Err("an answer has no text".into());
        }
        Ok(())
    };
    fix(&mut s.start)?;
    for c in &mut s.commands {
        fix(&mut c.reply).map_err(|e| format!("/{}: {e}", c.command))?;
    }
    for k in &mut s.keywords {
        fix(&mut k.reply).map_err(|e| format!("«{}»: {e}", k.words))?;
    }
    if let Some(f) = s.fallback.as_mut() {
        fix(f)?;
    }
    Ok(s)
}

/// What the bot says to this update, if anything.
pub fn pick<'a>(s: &'a Spec, bot: &str, u: &BotUpdate) -> Option<&'a Reply> {
    let by_name = |name: &str| -> Option<&'a Reply> {
        if name == "start" {
            return Some(&s.start);
        }
        s.commands.iter().find(|c| c.command == name).map(|c| &c.reply)
    };
    if let Some(cb) = u.callback.as_deref() {
        return cb.strip_prefix("go:").and_then(by_name);
    }
    let t = u.text.trim();
    if let Some(rest) = t.strip_prefix('/') {
        let word = rest.split_whitespace().next().unwrap_or("");
        let word = word.split_once('@').filter(|(_, at)| at.eq_ignore_ascii_case(bot)).map(|(w, _)| w).unwrap_or(word);
        return by_name(&word.to_lowercase()).or(s.fallback.as_ref());
    }
    // Whole words: "hi" answers "hi there", not "this".
    let norm = |x: &str| format!(" {} ", x.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let low = norm(t);
    s.keywords
        .iter()
        .find(|k| k.words.split(',').map(norm).any(|w| !w.trim().is_empty() && low.contains(&w)))
        .map(|k| &k.reply)
        .or(s.fallback.as_ref())
}

/// The message as the app draws it: `[kb:v1]{…}` + text when there are buttons.
pub fn render(r: &Reply) -> String {
    if r.buttons.is_empty() {
        return r.text.clone();
    }
    let rows: Vec<Vec<Value>> = r
        .buttons
        .iter()
        .map(|row| {
            row.iter()
                .map(|b| if b.url.is_empty() { json!({ "t": b.text, "cb": format!("go:{}", b.goto) }) } else { json!({ "t": b.text, "url": b.url }) })
                .collect()
        })
        .collect();
    let kb = json!({ "kind": "inline", "m": 0, "rows": rows });
    format!("{}{kb}\n{}", crate::tgapi::KB_PREFIX, r.text)
}

/// The "/" menu and description, as the app asks for them. The spec
/// has already been cleaned. Publish synchronously while holding the same
/// lifecycle stripe as the successful generation-scoped commit.
fn publish(state:&AppState,bot:&str,s:&Spec){
    let cmds:Vec<Value>=s.commands.iter().map(|c|json!({"command":c.command,"description":if c.description.is_empty(){c.command.clone()}else{c.description.clone()}})).collect();
    state.tg.commands.insert(bot.to_string(),Value::Array(cmds));
    state.tg.about.entry(bot.to_string()).or_default().0=s.about.clone();
}

fn running()->&'static dashmap::DashSet<(String,String)>{
    static R:std::sync::OnceLock<dashmap::DashSet<(String,String)>>=std::sync::OnceLock::new();
    R.get_or_init(dashmap::DashSet::new)
}

/// Worker is bound to a durable lineage. Queue acquisition and draining
/// happen under the stripe with the generation verified, never while
/// waiting for updates or querying a remote entitlement.
fn run(state:AppState,bot:String,generation:String){
    let key=(bot.clone(),generation.clone());
    if !running().insert(key.clone()){return}
    struct Done(Option<(String,String)>);
    impl Done{fn finish(&mut self){if let Some(key)=self.0.take(){running().remove(&key);}}}
    impl Drop for Done{fn drop(&mut self){self.finish();}}
    tokio::spawn(async move{
        let mut done=Done(Some(key.clone()));
        let mut current_scenario:Option<Scenario>=None;
        let mut cursors:HashMap<String,String>=HashMap::new();
        loop{
            let (q,snapshot)={
                let _guard=lifecycle(&bot).await;
                let Some(spec)=spec_of(&state,&bot,&generation) else{
                    done.finish();return;
                };
                (state.bot_queue(&bot),spec)
            };
            let notify=q.lock().await.notify.clone();
            let wait=notify.notified();
            if q.lock().await.updates.is_empty(){let _=tokio::time::timeout(std::time::Duration::from_secs(10),wait).await;}
            // May involve an external stars lookup; never hold a name stripe
            // or SQLite mutex over this await.
            let pro=if snapshot.scenario.is_some(){Some(pro_enabled(&state,&bot).await)}else{None};
            let _guard=lifecycle(&bot).await;
            let Some(spec)=spec_of(&state,&bot,&generation) else{
                done.finish();return;
            };
            if spec.scenario.is_some()&&pro.is_none(){continue}
            // A queue retired by delete/recreate must not be drained again
            // and the previous worker must never drain a replacement queue.
            if !state.bot_queues.get(&bot).is_some_and(|entry|std::sync::Arc::ptr_eq(entry.value(),&q)){continue}
            let batch:Vec<BotUpdate>=q.lock().await.updates.drain(..).collect();
            if batch.is_empty(){continue}
            if current_scenario!=spec.scenario{current_scenario.clone_from(&spec.scenario);cursors.clear();}
            for u in batch{
                if u.from_bot{continue}
                if let Some(scenario)=&spec.scenario{
                    if pro==Some(true){
                        if cursors.len()>=10_000&&!cursors.contains_key(&u.from){cursors.clear();}
                        let cursor=cursors.entry(u.from.clone()).or_default();
                        for text in scenario.advance(cursor,&u,&bot){
                            // Local delivery is enqueued under the stripe;
                            // federation forwarding is spawned by deliver().
                            if state.directory.bot_incarnation(&bot).as_deref()!=Some(generation.as_str()){return}
                            crate::bot_deliver_text(&state,&bot,&u.from,&text).await;
                        }
                    }
                    continue;
                }
                if let Some(r)=pick(&spec,&bot,&u){
                    if state.directory.bot_incarnation(&bot).as_deref()!=Some(generation.as_str()){return}
                    crate::bot_deliver_text(&state,&bot,&u.from,&render(r)).await;
                }
            }
        }
    });
}

/// Unbound pre-lineage JSON stays untouched as a quarantine copy. It may
/// have belonged to a deleted account; never disclose/execute/adopt it on
/// the basis of a reusable name. An admin can verify its historical
/// ownership offline and the current owner can configure a fresh spec.
pub fn spawn(state:AppState){
    if std::path::Path::new(FILE).exists(){
        tracing::warn!("legacy bot constructor JSON quarantined in place; verify historical ownership offline before owner reconfiguration");
    }
    let all=state.directory.bot_spec_lineages();
    tokio::spawn(async move{
        for(bot,generation)in all{
            let _guard=lifecycle(&bot).await;
            if let Some(s)=spec_of(&state,&bot,&generation){
                publish(&state,&bot,&s);run(state.clone(),bot,generation);
            }
        }
    });
}

type Err=(StatusCode,String);
async fn get_spec(state:AppState,lease:Lease)->Result<Json<Value>,Err>{
    let _guard=lifecycle(&lease.bot).await;
    if !lease.valid(&state){return Err(lease.stale())}
    Ok(Json(spec_of(&state,&lease.bot,&lease.generation).map(|s|json!(s)).unwrap_or(Value::Null)))
}

pub async fn spec_get(State(state):State<AppState>,headers:HeaderMap)->Result<Json<Value>,Err>{
    let lease=token_lease(&state,&headers).await?;get_spec(state,lease).await
}
pub async fn spec_put(State(state):State<AppState>,headers:HeaderMap,Json(s):Json<Spec>)->Result<StatusCode,Err>{
    let lease=token_lease(&state,&headers).await?;put_spec(state,lease,s).await
}
async fn pro_enabled(state:&AppState,bot:&str)->bool{
    let Some(owner)=state.directory.bot_owner_name(bot)else{return false};
    crate::quota::paid(crate::quota::tier_of_user(state,&owner).await)
}
async fn put_spec(state:AppState,lease:Lease,s:Spec)->Result<StatusCode,Err>{
    let s=clean(s).map_err(|e|(StatusCode::BAD_REQUEST,e))?;
    // A revoked token/old owner cannot use a delayed entitlement response
    // to write a replacement bot. Revalidate and commit under the guard.
    if s.scenario.is_some()&&!pro_enabled(&state,&lease.bot).await{return Err((StatusCode::FORBIDDEN,"Stars subscription required".into()))}
    let _guard=lifecycle(&lease.bot).await;
    if !lease.valid(&state){return Err(lease.stale())}
    if matches!(&lease.principal,Principal::Token(_))&&s.scenario.is_none()&&spec_of(&state,&lease.bot,&lease.generation).is_some_and(|old|old.scenario.is_some()){
        return Err((StatusCode::CONFLICT,"edit the Pro scenario from your account".into()))
    }
    let raw=serde_json::to_string(&s).map_err(|_|(StatusCode::INTERNAL_SERVER_ERROR,"could not encode constructor".into()))?;
    lease.commit(&state,Some(&raw))?;
    publish(&state,&lease.bot,&s);
    run(state,lease.bot,lease.generation);
    Ok(StatusCode::NO_CONTENT)
}
async fn delete_spec(state:AppState,lease:Lease)->Result<StatusCode,Err>{
    let _guard=lifecycle(&lease.bot).await;
    lease.commit(&state,None)?;
    state.tg.commands.remove(&lease.bot);
    Ok(StatusCode::NO_CONTENT)
}
pub async fn spec_delete(State(state):State<AppState>,headers:HeaderMap)->Result<StatusCode,Err>{
    let lease=token_lease(&state,&headers).await?;delete_spec(state,lease).await
}
pub async fn owner_get(State(state):State<AppState>,crate::Caller(dh):crate::Caller,Path(name):Path<String>)->Result<Json<Value>,Err>{
    let lease=owner_lease(&state,dh,name).await?;get_spec(state,lease).await
}
pub async fn owner_put(State(state):State<AppState>,crate::Caller(dh):crate::Caller,Path(name):Path<String>,Json(spec):Json<Spec>)->Result<StatusCode,Err>{
    let lease=owner_lease(&state,dh,name).await?;put_spec(state,lease,spec).await
}
pub async fn owner_delete(State(state):State<AppState>,crate::Caller(dh):crate::Caller,Path(name):Path<String>)->Result<StatusCode,Err>{
    let lease=owner_lease(&state,dh,name).await?;delete_spec(state,lease).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(t: &str) -> Reply {
        Reply { text: t.into(), buttons: vec![] }
    }
    fn upd(text: &str, cb: Option<&str>) -> BotUpdate {
        BotUpdate { id: 0, from: "u".into(), text: text.into(), ts: 0, callback: cb.map(str::to_string), callback_msg: None, from_bot: false }
    }
    fn spec() -> Spec {
        Spec {
            about: String::new(),
            start: Reply { text: "Hi".into(), buttons: vec![vec![Button { text: "Prices".into(), goto: "prices".into(), url: String::new() }]] },
            commands: vec![Command { command: "prices".into(), description: "Prices".into(), reply: r("100") }],
            keywords: vec![Keyword { words: "hello, привет".into(), reply: r("Hey") }],
            fallback: Some(r("?")),
            scenario: None,
        }
    }

    #[test]
    fn scenario_waits_branches_and_resets_independently() {
        let scenario: Scenario = serde_json::from_value(json!({
            "entry": "ask", "steps": {
                "ask": { "type": "message", "text": "Ready?", "next": "wait" },
                "wait": { "type": "wait", "next": "branch" },
                "branch": { "type": "branch", "equals": "yes", "yes": "done", "no": "ask" },
                "done": { "type": "message", "text": "Done", "next": "" }
            }
        })).unwrap();
        assert!(scenario.validate());
        let (mut alice, mut bob) = (String::new(), String::new());
        assert_eq!(scenario.advance(&mut alice, &upd("/start", None), "bot"), ["Ready?"]);
        assert_eq!(scenario.advance(&mut bob, &upd("hello", None), "bot"), ["Ready?"]);
        assert_eq!(scenario.advance(&mut alice, &upd(" YES ", None), "bot"), ["Done"]);
        assert_eq!(scenario.advance(&mut bob, &upd("/start", None), "bot"), ["Ready?"]);
        assert_eq!(bob, "wait");
    }

    #[test]
    fn answers() {
        let s = clean(spec()).unwrap();
        assert_eq!(pick(&s, "shop", &upd("/start", None)).unwrap().text, "Hi");
        assert_eq!(pick(&s, "shop", &upd("/prices@shop", None)).unwrap().text, "100");
        assert_eq!(pick(&s, "shop", &upd("x", Some("go:prices"))).unwrap().text, "100");
        assert_eq!(pick(&s, "shop", &upd("Ну ПРИВЕТ!", None)).unwrap().text, "Hey");
        assert_eq!(pick(&s, "shop", &upd("shellohello", None)).unwrap().text, "?", "whole words only");
        assert_eq!(pick(&s, "shop", &upd("what", None)).unwrap().text, "?");
        assert_eq!(pick(&s, "shop", &upd("/nope", None)).unwrap().text, "?");
        assert!(pick(&s, "shop", &upd("x", Some("go:nope"))).is_none());
        let mut quiet = s.clone();
        quiet.fallback = None;
        assert!(pick(&quiet, "shop", &upd("what", None)).is_none());
    }

    #[test]
    fn renders_buttons() {
        let s = clean(spec()).unwrap();
        let out = render(&s.start);
        assert!(out.starts_with(crate::tgapi::KB_PREFIX));
        assert!(out.contains(r#""cb":"go:prices""#) && out.ends_with("\nHi"));
        assert_eq!(render(&r("plain")), "plain");
    }

    /// Deterministically interleave a stale authorized constructor request
    /// with replacement ownership. Exercise the actual commit and worker,
    /// not a mock cache. This test uses only an isolated temporary directory.
    #[tokio::test(flavor="multi_thread",worker_threads=2)]
    async fn constructor_lifecycle_stale_lease_and_worker() {
        use crate::directory::Directory;
        let tmp=tempfile::tempdir().unwrap();
        let mut state=AppState::isolated(tmp.path().join("blobs"),None);
        let db_path=tmp.path().join("lineage.sqlite");
        state.directory=std::sync::Arc::new(Directory::open_path(db_path.to_str().unwrap()).unwrap());
        let name="qa_lifecycle";
        let a=[7u8;32];let b=[8u8;32];
        let old_token=state.directory.register_bot(name,&a,"Alice bot").unwrap();
        let alice=Lease::new(&state,name.into(),Principal::Owner(a)).unwrap();
        let old_key=Lease::new(&state,name.into(),Principal::Token(old_token.clone())).unwrap();
        let first=alice.generation.clone();
        alice.commit(&state,Some(&serde_json::to_string(&spec()).unwrap())).unwrap();
        let rotated=state.directory.register_bot(name,&a,"Alice bot").unwrap();
        assert_eq!(state.directory.bot_incarnation(name).as_deref(),Some(first.as_str()));
        assert!(old_key.commit(&state,Some("{}")).is_err());
        assert!(old_key.commit(&state,None).is_err());
        let rotated_lease=Lease::new(&state,name.into(),Principal::Token(rotated)).unwrap();
        assert_eq!(rotated_lease.generation,first);
        assert!(spec_of(&state,name,&first).is_some());
        // Real DB reopened: lineage and bound spec survive restart.
        let reopened=Directory::open_path(db_path.to_str().unwrap()).unwrap();
        assert_eq!(reopened.bot_incarnation(name).as_deref(),Some(first.as_str()));
        assert!(reopened.bot_spec_json(name,&first).is_some());drop(reopened);

        // Start actual old worker, wait until it holds the OLD queue and is
        // waiting, then replace the bot while holding the same lifecycle
        // stripe. No old worker may drain/dispatch into Bob's incarnation.
        run(state.clone(),name.into(),first.clone());
        tokio::time::timeout(std::time::Duration::from_secs(3),async{
            while !state.bot_queues.contains_key(name){tokio::task::yield_now().await;}
        }).await.unwrap();
        let old_queue=state.bot_queue(name);
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        let bob_generation;
        let new_queue;
        {
            let _guard=lifecycle(name).await;
            // Alice's pre-authorized PUT/DELETE lease remains alive, but not
            // valid after deletion. Bob takes the same public username.
            state.directory.delete_bot(name,&a).unwrap();
            state.bot_queues.remove(name);
            state.directory.register_bot(name,&b,"Bob bot").unwrap();
            let bob=Lease::new(&state,name.into(),Principal::Owner(b)).unwrap();
            bob_generation=bob.generation.clone();assert_ne!(bob_generation,first);
            assert!(spec_of(&state,name,&bob_generation).is_none());
            let mut fresh=spec();fresh.about="Bob only".into();
            bob.commit(&state,Some(&serde_json::to_string(&fresh).unwrap())).unwrap();
            assert!(alice.commit(&state,Some("{}")).is_err());
            assert!(alice.commit(&state,None).is_err());
            assert!(rotated_lease.commit(&state,Some("{}")).is_err());
            assert!(rotated_lease.commit(&state,None).is_err());
            assert_eq!(spec_of(&state,name,&bob_generation).unwrap().about,"Bob only");
            new_queue=state.bot_queue(name);
            assert!(!std::sync::Arc::ptr_eq(&old_queue,&new_queue));
            new_queue.lock().await.updates.push_back(upd("/start",None));
            let mut old=old_queue.lock().await;old.updates.push_back(upd("/start",None));old.notify.notify_waiters();
        }
        tokio::time::timeout(std::time::Duration::from_secs(12),async{
            while running().contains(&(name.to_string(),first.clone())){tokio::time::sleep(std::time::Duration::from_millis(10)).await;}
        }).await.unwrap();
        assert_eq!(new_queue.lock().await.updates.len(),1,"old worker cannot drain replacement queue");
        assert_eq!(old_queue.lock().await.updates.len(),1,"old worker cannot dispatch a retired batch");
        assert_eq!(state.directory.inbox_len("u"),0,"old worker must not send");
        assert!(spec_of(&state,name,&first).is_none());
        assert_eq!(spec_of(&state,name,&bob_generation).unwrap().about,"Bob only");

        // Even a same-owner recreation has a new lineage although public
        // UID is deterministic. An old Bob lease cannot mutate the new bot.
        let bob=Lease::new(&state,name.into(),Principal::Owner(b)).unwrap();
        let uid=state.directory.uid_of(name);
        state.directory.delete_bot(name,&b).unwrap();
        state.directory.register_bot(name,&b,"Bob again").unwrap();
        assert_eq!(state.directory.uid_of(name),uid);
        assert_ne!(state.directory.bot_incarnation(name).as_deref(),Some(bob_generation.as_str()));
        assert!(bob.commit(&state,Some("{}")).is_err());
        assert!(bob.commit(&state,None).is_err());
    }

    #[test]
    fn rejects_bad_specs() {
        let mut s = spec();
        s.start.buttons[0][0].goto = "missing".into();
        assert!(clean(s).is_err());
        let mut s = spec();
        s.start.buttons[0][0] = Button { text: "Site".into(), goto: String::new(), url: "javascript:alert(1)".into() };
        assert!(clean(s).is_err());
        let mut s = spec();
        s.commands.push(s.commands[0].clone());
        assert!(clean(s).is_err());
        let mut s = spec();
        s.commands[0].command = "Bad Name".into();
        assert!(clean(s).is_err());
        let mut s = spec();
        s.commands[0].command = "/Prices".into();
        assert_eq!(clean(s).unwrap().commands[0].command, "prices");
    }
}
