/** Experimental Android audio-only renderer. Native controller owns the
 * authenticated peer, E2EE scope, signaling phase and all protocol nonces.
 * The opaque token only identifies this local broker generation. */
import {invoke} from "@tauri-apps/api/core";
type Json=Record<string,any>;
function validIce(v:unknown):v is RTCIceServer[]{return Array.isArray(v)&&v.length<=1&&v.every(x=>x&&Object.keys(x).sort().join(",")==="credential,urls,username"&&Array.isArray(x.urls)&&x.urls.length>0&&x.urls.length<=4&&x.urls.every((u:unknown)=>typeof u==="string"&&u.length<=512&&/^turns?:[^\s]+$/.test(u))&&[x.username,x.credential].every(s=>typeof s==="string"&&s.length>0&&s.length<=256));}
export function startAndroidRtc2(busy:()=>boolean=()=>false,subscribeBusy?:(notify:()=>void)=>()=>void){
  if(!/Android/i.test(navigator.userAgent)||typeof RTCPeerConnection!=="function"||typeof navigator.mediaDevices?.getUserMedia!=="function")return ()=>{};
  let dead=false,timer:ReturnType<typeof setTimeout>,token:string|null=null,queue:Json[]=[];
  let media:Media|null=null;
  type Media={token:string,outgoing:boolean,pc:RTCPeerConnection,stream:MediaStream|null,audio:HTMLAudioElement,pending:RTCIceCandidateInit[],ice:Json[],localSent:boolean,closed:boolean,muted:boolean,chain:Promise<void>};
  function close(){const m=media;media=null;queue=[];token=null;if(!m)return;m.closed=true;m.stream?.getTracks().forEach(t=>t.stop());m.pc.close();m.audio.srcObject=null;m.audio.remove()}
  function record(m:Media,v:Json){if(media!==m||m.closed)return;if(queue.length>=32){close();return}queue.push(v)}
  async function remote(m:Media,s:Json){
    if(m.closed)return;
    if(s.type==="ice"){if(m.pc.remoteDescription)await m.pc.addIceCandidate(s.candidate);else if(m.pending.length<128)m.pending.push(s.candidate);else throw Error("ICE queue full");}
    else if(s.type==="answer"&&m.outgoing&&m.pc.signalingState==="have-local-offer"){
      audioSdp(s.sdp);await m.pc.setRemoteDescription({type:"answer",sdp:s.sdp});for(const c of m.pending.splice(0))await m.pc.addIceCandidate(c)
    } else throw Error("unexpected remote signal");
  }
  function audioSdp(sdp:unknown){if(typeof sdp!=="string")throw Error("invalid SDP");
    const lines=sdp.split(/\r?\n/).filter(l=>l.startsWith("m="));
    if(lines.length!==1||!lines[0].startsWith("m=audio "))throw Error("not audio only");
  }
  async function activate(next:string,outgoing:boolean,s:Json|undefined,ice:unknown){
    if(busy()||media||token!==next||(!outgoing&&s?.type!=="offer"))throw Error("invalid call");
    if(!outgoing)audioSdp(s?.sdp);
    // Native exchanges this only after scoped authenticated relay discovery.
    if(!validIce(ice)||busy()||dead||token!==next)throw Error("ICE unavailable");
    const pc=new RTCPeerConnection({iceServers:ice,iceTransportPolicy:"all",bundlePolicy:"max-bundle",rtcpMuxPolicy:"require"});
    const audio=document.createElement("audio");audio.autoplay=true;audio.hidden=true;document.body.append(audio);
    const m:Media={token:next,outgoing,pc,stream:null,audio,pending:[],ice:[],localSent:false,closed:false,muted:false,chain:Promise.resolve()};media=m;
    pc.ontrack=e=>{if(!m.closed&&e.track.kind==="audio"){audio.srcObject=new MediaStream([e.track]);void audio.play().catch(()=>{})}};
    pc.onicecandidate=e=>{if(e.candidate&&!m.closed){const v={event:"signal",signal:{type:"ice",candidate:e.candidate.toJSON()}};if(m.localSent)record(m,v);else if(m.ice.length<128)m.ice.push(v);else record(m,{event:"ended"})}};
    pc.onconnectionstatechange=()=>{if(["connected","failed","closed"].includes(pc.connectionState))record(m,{event:"state",state:pc.connectionState})};
    // Native controller issues accept only after explicit user acceptance.
    const work=async()=>{
      if(outgoing)pc.addTransceiver("audio",{direction:"sendrecv"});else await pc.setRemoteDescription({type:"offer",sdp:s!.sdp});
      const tx=pc.getTransceivers();
      if(tx.length!==1||tx[0].receiver.track.kind!=="audio")throw Error("not audio only");
      if(busy()||m.closed||media!==m)throw Error("another call active");
      const stream=await navigator.mediaDevices.getUserMedia({audio:{echoCancellation:true,noiseSuppression:true},video:false});
      if(busy()||m.closed||media!==m){stream.getTracks().forEach(t=>t.stop());return}
      m.stream=stream;for(const t of stream.getAudioTracks())t.enabled=!m.muted;await tx[0].sender.replaceTrack(stream.getAudioTracks()[0]);tx[0].direction="sendrecv";
      for(const c of m.pending.splice(0))await pc.addIceCandidate(c);
      const desc=outgoing?await pc.createOffer():await pc.createAnswer();await pc.setLocalDescription(desc);
      record(m,{event:"signal",signal:{type:outgoing?"offer":"answer",sdp:desc.sdp}});m.localSent=true;
      for(const c of m.ice.splice(0))record(m,c);
    };
    m.chain=work().catch(()=>{record(m,{event:"ended"});m.stream?.getTracks().forEach(t=>t.stop());pc.close()});
  }
  async function poll(){
    if(dead)return;
    if(busy())close();
    try{
      const out=await invoke<{token:string|null,commands:Json[]}>("rtc2_android_exchange",{token,events:queue.splice(0,32),capable:!busy()});
      if(dead||busy()){close();if(!dead)timer=setTimeout(poll,1000);return}
      if(out.token!==token){close();token=out.token}
      if(token) for(const c of out.commands){
        if(c.op==="accept"||c.op==="outgoing"){try{await activate(token,c.op==="outgoing",c.signal,c.ice)}catch{queue.push({event:"ended"})}}
        else if(c.op==="remote"&&media){const m=media;m.chain=m.chain.then(()=>remote(m,c.signal)).catch(()=>record(m,{event:"ended"}))}
        else if(c.op==="mute"&&media){media.muted=!!c.value;for(const t of media.stream?.getAudioTracks()??[])t.enabled=!media.muted}
        else if(c.op==="end")close();
      }
    }catch{close();dead=true;return}
    if(!dead)timer=setTimeout(poll,token?100:1000);
  }
  const unsub=subscribeBusy?.(()=>{if(busy()){close();void invoke("rtc2_android_exchange",{token:null,events:[],capable:false}).catch(()=>{})}});
  void poll();
  const stop=()=>{unsub?.();dead=true;clearTimeout(timer);close();void invoke("rtc2_android_exchange",{token:null,events:[],capable:false}).catch(()=>{})};
  window.addEventListener("pagehide",stop,{once:true});
  return ()=>{window.removeEventListener("pagehide",stop);stop()};
}
