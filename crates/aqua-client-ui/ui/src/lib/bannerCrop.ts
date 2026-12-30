/** Encodes only a newly cropped, silent video; never modifies the source. */
export async function recordBannerCrop(src:string,pos:{x:number;y:number}):Promise<Blob>{
  const mime=["video/webm;codecs=vp8","video/webm;codecs=vp9","video/webm"].find(m=>typeof MediaRecorder!=="undefined" && MediaRecorder.isTypeSupported(m));
  if(!mime)throw new Error("This device has no supported WebM video crop encoder");
  const video=document.createElement("video"),canvas=document.createElement("canvas");
  video.muted=true; video.playsInline=true; video.preload="auto";
  canvas.width=636; canvas.height=212;
  const ctx=canvas.getContext("2d");
  if(!ctx||!canvas.captureStream)throw new Error("Video cropping is unavailable on this device");
  let stream:MediaStream|undefined,rec:MediaRecorder|undefined,raf=0,timer=0;
  try{
    await new Promise<void>((resolve,reject)=>{
      const timeout=window.setTimeout(()=>reject(new Error("Video preview timed out")),10000);
      video.onloadeddata=()=>{clearTimeout(timeout);resolve();};
      video.onerror=()=>{clearTimeout(timeout);reject(new Error("Could not decode banner video"));};
      video.src=src;
    });
    const w=video.videoWidth,h=video.videoHeight,cw=Math.min(w,h*3),ch=Math.min(h,w/3);
    if(!w||!h)throw new Error("Video dimensions unavailable");
    const px=(w-cw)*pos.x,py=(h-ch)*pos.y;
    const draw=()=>ctx.drawImage(video,px,py,cw,ch,0,0,canvas.width,canvas.height);
    draw();stream=canvas.captureStream(20);
    rec=new MediaRecorder(stream,{mimeType:mime,videoBitsPerSecond:1_100_000});
    const recorder=rec;
    const blob=await new Promise<Blob>((resolve,reject)=>{
      const chunks:Blob[]=[];
      const stop=()=>{cancelAnimationFrame(raf);if(recorder.state==="recording")recorder.stop();};
      recorder.ondataavailable=e=>{if(e.data.size)chunks.push(e.data);};
      recorder.onerror=()=>reject(new Error("Video crop encoding failed"));
      recorder.onstop=()=>resolve(new Blob(chunks,{type:"video/webm"}));
      video.onended=stop;
      recorder.start(100);
      video.play().then(()=>{const loop=()=>{if(recorder.state!=="recording")return;draw();raf=requestAnimationFrame(loop);};loop();timer=window.setTimeout(stop,8000);},reject);
    });
    if(!blob.size||blob.size>2_900_000)throw new Error("Cropped banner is empty or exceeds 3 MB");
    return blob;
  }finally{
    clearTimeout(timer);cancelAnimationFrame(raf);if(rec?.state==="recording")rec.stop();
    stream?.getTracks().forEach(t=>t.stop());video.pause();video.removeAttribute("src");video.load();
  }
}
