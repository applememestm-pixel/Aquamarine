//! One-time Android call-mode selection bound to actual native account generation.
use std::{path::PathBuf,sync::Weak,time::{Duration,Instant}};
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct Identity {
 pub username:String, pub directory:PathBuf, pub relay:String, pub uid:String,
 pub account_epoch:u64,pub lock_epoch:u64,
}
pub(crate) struct Binding<T> { pub identity:Identity,pub transport:Weak<T> }
impl<T> Binding<T> {
 fn same(&self,other:&Self)->bool {
  self.identity==other.identity && Weak::ptr_eq(&self.transport,&other.transport)
      && self.transport.strong_count()>0 && other.transport.strong_count()>0
 }
}
pub(crate) struct Ticket<T> {pub token:String,peer:String,binding:Binding<T>,issued:Instant}
impl<T> Ticket<T>{
 pub fn new(token:String,peer:String,binding:Binding<T>)->Self{Self{token,peer,binding,issued:Instant::now()}}
 pub fn consume(slot:&mut Option<Self>,token:&str,peer:&str,current:&Binding<T>)->bool{
  if !slot.as_ref().is_some_and(|v|v.token==token){return false}
  let v=slot.take().unwrap();
  v.peer==peer && v.issued.elapsed()<Duration::from_secs(90) && v.binding.same(current)
 }
}
#[cfg(test)] mod tests{
 use super::*; use std::sync::Arc;
 fn binding(t:&Arc<()>,relay:&str,dir:&str,epoch:u64,lock:u64,uid:&str)->Binding<()>{
  Binding{identity:Identity{username:"same".into(),directory:dir.into(),relay:relay.into(),uid:uid.into(),account_epoch:epoch,lock_epoch:lock},transport:Arc::downgrade(t)}
 }
 #[test] fn account_relay_epoch_transport_and_one_shot(){
  let t=Arc::new(());let t2=Arc::new(());
  let old=||binding(&t,"https://a.invalid","/synthetic/a",1,1,"1234567890");
  let variants=[binding(&t,"https://b.invalid","/synthetic/a",1,1,"1234567890"),binding(&t,"https://a.invalid","/synthetic/b",1,1,"1234567890"),binding(&t,"https://a.invalid","/synthetic/a",2,1,"1234567890"),binding(&t,"https://a.invalid","/synthetic/a",1,2,"1234567890"),binding(&t,"https://a.invalid","/synthetic/a",1,1,"2234567890"),binding(&t2,"https://a.invalid","/synthetic/a",1,1,"1234567890")];
  for v in variants{let mut x=Some(Ticket::new("old".into(),"peer".into(),old()));assert!(!Ticket::consume(&mut x,"old","peer",&v));assert!(x.is_none())}
  let mut x=Some(Ticket::new("new".into(),"peer".into(),old()));assert!(!Ticket::consume(&mut x,"old","peer",&old()));assert!(x.is_some());
  assert!(Ticket::consume(&mut x,"new","peer",&old()));assert!(!Ticket::consume(&mut x,"new","peer",&old()));
  let mut x=Some(Ticket::new("new".into(),"peer".into(),old()));assert!(!Ticket::consume(&mut x,"new","other",&old()));
  let mut x=Some(Ticket::new("expired".into(),"peer".into(),old()));x.as_mut().unwrap().issued=Instant::now()-Duration::from_secs(91);assert!(!Ticket::consume(&mut x,"expired","peer",&old()));
 }
}
