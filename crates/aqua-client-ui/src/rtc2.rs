//! Opt-in RTC protocol. Existing clients ignore type rtc2 on the legacy
//! call control channel. Only a challenge-bound, authenticated offer may ring.
//! A native caller must bind each Conversation to one verified device scope;
//! no renderer chooses nonces or time; no capability means no call.
use rand::{rngs::OsRng, RngCore};
use serde::{Serialize, Deserialize};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

const TTL:u64=20_000;
const SKEW:u64=3_000;
const MAX_CALL:u64=8*60*60*1000;
const MAX_SEQ:u32=128;

fn nonce()->String { let mut b=[0u8;32]; OsRng.fill_bytes(&mut b); hex::encode(b) }
fn is_nonce(s:&str)->bool { s.len()==64 && s.bytes().all(|b| b.is_ascii_hexdigit()) }
pub(crate) fn now()->u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64 }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Frame {
    #[serde(rename="type")] kind: String,
    call: String,
    challenge: Option<String>,
    seq: u32,
    expires: u64,
    sent: u64,
    phase: Kind,
    signal: Option<Value>,
}
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
enum Kind{Probe,Ready,Offer,Answer,Ice,End}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Phase{Probing,WaitingOffer,Ready,Ringing,Offered,Accepted,Connected,Ended}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Event{Ready,Ring,Answer,Ice,End}
pub(crate) struct Conversation{
    call:String,challenge:Option<String>,phase:Phase,started:u64,tx:u32,rx:u32,
}
impl Frame{
    fn fresh(&self,t:u64)->bool{
        self.kind=="rtc2" && is_nonce(&self.call) && self.seq>0 && self.seq<=MAX_SEQ &&
        self.expires==self.sent.saturating_add(TTL) && self.sent<=t.saturating_add(SKEW) && self.expires>=t &&
        self.challenge.as_ref().is_none_or(|s|is_nonce(s))
    }
    fn payload_ok(&self)->bool{
        match self.phase{
            Kind::Probe=>self.challenge.is_none()&&self.signal.is_none(),
            Kind::Ready=>self.challenge.is_some()&&self.signal.is_none(),
            k=>self.challenge.is_some() && self.signal.as_ref().is_some_and(|v| {
                let name=match k{Kind::Offer=>"offer",Kind::Answer=>"answer",Kind::Ice=>"ice",Kind::End=>"hangup",_=>return false};
                (v["type"]==name || k==Kind::End&&v["type"]=="reject") &&
                    crate::rtc_scope::validate_signal(&v.to_string()).is_ok()
            })
        }
    }
    pub(crate) fn parse(s:&str,t:u64)->Result<Self,&'static str>{
        if s.len()>70_000{return Err("frame too large")}
        let f:Self=serde_json::from_str(s).map_err(|_|"bad frame")?;
        if !f.fresh(t)||!f.payload_ok(){return Err("bad or expired frame")}
        Ok(f)
    }
    pub(crate) fn is_probe(&self)->bool{self.phase==Kind::Probe}
    pub(crate) fn signal(&self)->Option<Value>{self.signal.clone()}
    pub(crate) fn encode(&self)->String{serde_json::to_string(self).expect("RTC frame serialization")}
}
impl Conversation{
    pub(crate) fn live_at(&self,t:u64)->bool{self.live(t)}
    fn live(&self,t:u64)->bool{self.phase!=Phase::Ended&&t>=self.started&&t-self.started<=MAX_CALL}
    fn make(&mut self,k:Kind,signal:Option<Value>,t:u64)->Result<Frame,&'static str>{
        if !self.live(t)||self.tx>=MAX_SEQ{return Err("call expired")}
        let f=Frame{kind:"rtc2".into(),call:self.call.clone(),challenge:self.challenge.clone(),
            seq:self.tx+1,expires:t.saturating_add(TTL),sent:t,phase:k,signal};
        if !f.payload_ok(){return Err("invalid content")}
        self.tx+=1;Ok(f)
    }
    pub(crate) fn start(t:u64)->(Self,Frame){
        let mut s=Self{call:nonce(),challenge:None,phase:Phase::Probing,started:t,tx:0,rx:0};
        let f=s.make(Kind::Probe,None,t).unwrap();(s,f)
    }
    // Called only by native authenticated dispatch, only if receiver opts in
    // and owns the verified peer device. New random challenge each time;
    // retry/replay of a probe may reply but can NEVER ring by itself.
    pub(crate) fn respond(probe:&Frame,t:u64)->Result<(Self,Frame),&'static str>{
        if !probe.fresh(t)||!probe.payload_ok()||probe.phase!=Kind::Probe||probe.seq!=1{return Err("bad probe")}
        let mut s=Self{call:probe.call.clone(),challenge:Some(nonce()),phase:Phase::WaitingOffer,started:t,tx:0,rx:1};
        let f=s.make(Kind::Ready,None,t)?;Ok((s,f))
    }
    pub(crate) fn receive(&mut self,f:&Frame,t:u64)->Result<Event,&'static str>{
        if !self.live(t)||!f.fresh(t)||!f.payload_ok()||f.call!=self.call||f.seq!=self.rx+1{return Err("stale or replayed frame")}
        if self.phase==Phase::Probing&&f.phase==Kind::Ready&&f.seq==1{
            self.challenge=f.challenge.clone();self.phase=Phase::Ready;self.rx=f.seq;return Ok(Event::Ready)
        }
        if self.challenge.is_none()||self.challenge!=f.challenge{return Err("wrong challenge")}
        let (p,e)=match(self.phase,f.phase){
            (Phase::WaitingOffer,Kind::Offer)=>(Phase::Ringing,Event::Ring),
            (Phase::Offered,Kind::Answer)=>(Phase::Connected,Event::Answer),
            (Phase::Ringing|Phase::Offered|Phase::Accepted|Phase::Connected,Kind::Ice)=>(self.phase,Event::Ice),
            (Phase::Ringing|Phase::Offered|Phase::Accepted|Phase::Connected,Kind::End)=>(Phase::Ended,Event::End),
            _=>return Err("invalid phase")
        };
        self.phase=p;self.rx=f.seq;Ok(e)
    }
    pub(crate) fn accept(&mut self,t:u64)->Result<(),&'static str>{
        if !self.live(t)||self.phase!=Phase::Ringing{return Err("not ringing")}
        self.phase=Phase::Accepted;Ok(())
    }
    pub(crate) fn outgoing(&mut self,signal:Value,t:u64)->Result<Frame,&'static str>{
        let (kind,next)=match(self.phase,signal["type"].as_str()){
            (Phase::Ready,Some("offer"))=>(Kind::Offer,Phase::Offered),
            (Phase::Accepted,Some("answer"))=>(Kind::Answer,Phase::Connected),
            (Phase::Offered|Phase::Connected,Some("ice"))=>(Kind::Ice,self.phase),
            (Phase::Ringing|Phase::Offered|Phase::Accepted|Phase::Connected,Some("hangup"|"reject"))=>(Kind::End,Phase::Ended),
            _=>return Err("invalid local phase")
        };
        let f=self.make(kind,Some(signal),t)?;self.phase=next;Ok(f)
    }
    pub(crate) fn cancel(&mut self){self.phase=Phase::Ended}
}

#[cfg(test)]
mod tests{
use super::*;
use serde_json::json;
fn offer()->Value{json!({"type":"offer","sdp":"v=0"})}
fn answer()->Value{json!({"type":"answer","sdp":"v=0"})}
#[test]fn actual_negotiation_consent_and_old_probe_replay(){
 let t=100_000;
 let (mut a,p)=Conversation::start(t);
 assert!(a.outgoing(offer(),t).is_err()); // no capability ACK, no offer
 let (mut b,r)=Conversation::respond(&p,t).unwrap();
 assert_eq!(a.receive(&r,t),Ok(Event::Ready));
 let o=a.outgoing(offer(),t).unwrap();
 assert_eq!(b.receive(&o,t),Ok(Event::Ring));
 assert!(b.receive(&o,t).is_err());
 assert!(b.outgoing(answer(),t).is_err());
 b.accept(t).unwrap();
 let ans=b.outgoing(answer(),t).unwrap();
 assert_eq!(a.receive(&ans,t),Ok(Event::Answer));
 let (mut restarted,_)=Conversation::respond(&p,t).unwrap();
 assert!(restarted.receive(&o,t).is_err()); // old offer cannot ring after restart
 let end=a.outgoing(json!({"type":"hangup"}),t).unwrap();
 assert_eq!(b.receive(&end,t),Ok(Event::End));
 assert!(b.receive(&o,t).is_err());
}
#[test]fn expiry_sequence_and_cross_call_rejected(){
 let t=100_000;let(mut a,p)=Conversation::start(t);
 let(mut b,r)=Conversation::respond(&p,t).unwrap();a.receive(&r,t).unwrap();
 let o=a.outgoing(offer(),t).unwrap();
 assert!(b.receive(&o,t+TTL+1).is_err());
 let mut forged=o.clone();forged.seq+=1;assert!(b.receive(&forged,t).is_err());
 forged=o.clone();forged.call=nonce();assert!(b.receive(&forged,t).is_err());
 assert!(Frame::parse(&o.encode(),t+TTL+1).is_err());
 assert!(Frame::parse(&o.encode(),t-SKEW-1).is_err());
 assert!(Frame::parse(&o.encode(),t).is_ok());
 b.cancel();assert!(b.receive(&o,t).is_err());
}
}
