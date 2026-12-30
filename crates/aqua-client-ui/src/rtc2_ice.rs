//! Normalize only authenticated relay ICE configuration; no public STUN or fallback.
use serde_json::{Value,json};
fn valid_turn_url(s:&str)->bool{
 if s.len()>512 || !s.is_ascii() || s.bytes().any(|b|b.is_ascii_whitespace()||b.is_ascii_control()){return false}
 let Some((scheme,rest))=s.split_once(':') else{return false};
 if !matches!(scheme,"turn"|"turns"){return false}
 let (authority,query)=match rest.split_once('?'){Some((a,q))=>(a,Some(q)),None=>(rest,None)};
 if authority.contains(['/', '@', '#', '\\']) || authority.is_empty(){return false}
 if query.is_some_and(|q|q!="transport=udp"&&q!="transport=tcp") || (scheme=="turns"&&query==Some("transport=udp")){return false}
 let Ok(url)=reqwest::Url::parse(&format!("https://{authority}/")) else{return false};
 url.host_str().is_some() && url.username().is_empty() && url.password().is_none() && url.port_or_known_default().is_some_and(|p|p>0)
}
pub(crate) fn normalize(server:&str,v:Value)->Result<Value,String>{
 let o=v.as_object().ok_or("bad ICE response")?;
 if o.is_empty(){return Ok(json!([]))} // authenticated relay has no TURN, direct-only.
 if o.keys().any(|s|!matches!(s.as_str(),"urls"|"port"|"username"|"credential")){return Err("unexpected ICE fields".into())}
 let field=|key:&str|v[key].as_str().filter(|s|!s.is_empty()&&s.len()<=256&&s.bytes().all(|b|b.is_ascii_graphic())).ok_or("invalid ICE credentials");
 let user=field("username")?;let cred=field("credential")?;
 let urls:Vec<String>=match (v.get("urls"),v.get("port")){
  (Some(u),None)=>{let a=u.as_array().filter(|a|!a.is_empty()&&a.len()<=4).ok_or("invalid TURN URLs")?;a.iter().map(|u|u.as_str().filter(|s|valid_turn_url(s)).map(str::to_owned).ok_or("invalid TURN URL")).collect::<Result<_,_>>()?},
  (None,Some(p))=>{let port=p.as_u64().filter(|p|*p>0&&*p<=65535).ok_or("invalid TURN port")?;let url=reqwest::Url::parse(server).map_err(|_|"invalid relay URL")?;let host=url.host_str().ok_or("invalid relay host")?;let host=if host.contains(':')&&!host.starts_with('['){format!("[{host}]")}else{host.to_owned()};vec![format!("turn:{host}:{port}?transport=udp")]},
  _=>return Err("ambiguous ICE configuration".into())
 };
 if urls.iter().any(|u|!valid_turn_url(u)){return Err("invalid TURN URL".into())}
 Ok(json!([{ "urls":urls,"username":user,"credential":cred }]))
}
#[cfg(test)] mod tests{use super::*;
 #[test] fn authenticated_empty_direct_only(){assert_eq!(normalize("https://relay.example",json!({})).unwrap(),json!([]));}
 #[test] fn built_in_and_external(){assert_eq!(normalize("https://relay.example:8443",json!({"port":3478,"username":"a","credential":"b"})).unwrap()[0]["urls"][0],"turn:relay.example:3478?transport=udp");assert!(normalize("https://relay.example",json!({"urls":["turn:turn.example:3478?transport=tcp","turns:[2001:db8::1]:5349"],"username":"a","credential":"b"})).is_ok());}
 #[test] fn reject_bad(){for u in ["stun:public.example","https://turn.example","turn:user@host:3478","turn:host:0","turn:host:99999","turn:host/path","turn:host#x","turn:host?transport=ws","turns:host?transport=udp","turn:host\n"]{assert!(normalize("https://relay.example",json!({"urls":[u],"username":"a","credential":"b"})).is_err(),"{u}");}assert!(normalize("https://relay.example",json!({"urls":["turn:host"],"port":3478,"username":"a","credential":"b"})).is_err());}
}
