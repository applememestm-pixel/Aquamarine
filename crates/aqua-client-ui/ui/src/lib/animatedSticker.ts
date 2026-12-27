/** Raster GIF -> animated WebP. Every frame is a composited, full-canvas WebP
 * frame (no blend), not a screenshot of an animating HTMLImageElement. */
type Decoder = {tracks:{ready:Promise<void>;selectedTrack?:{frameCount:number;repetitionCount:number}};
  decode(o:{frameIndex:number}):Promise<{image: VideoFrame}>; close():void};
type DecoderClass = {new(o:{data:Uint8Array;type:string;preferAnimation:boolean}):Decoder;
  isTypeSupported(t:string):Promise<boolean>};
const enc = new TextEncoder();
const ascii = (b:Uint8Array) => String.fromCharCode(...b);
const le = (n:number,k:number) => Uint8Array.from({length:k},(_,i)=>(n>>>(i*8))&255);
function join(...xs:Uint8Array[]):Uint8Array {const b=new Uint8Array(xs.reduce((s,x)=>s+x.length,0));let p=0;for(const x of xs){b.set(x,p);p+=x.length;}return b;}
function chunk(name:string,data:Uint8Array){return join(enc.encode(name),le(data.length,4),data,new Uint8Array(data.length%2));}
function stillChunks(b:Uint8Array) {
 if(ascii(b.subarray(0,4))!=='RIFF'||ascii(b.subarray(8,12))!=='WEBP') throw Error('WebP encoder unavailable');
 const out:Uint8Array[]=[]; let image=false;
 for(let p=12;p+8<=b.length;){const k=ascii(b.subarray(p,p+4)), n=new DataView(b.buffer,b.byteOffset+p+4,4).getUint32(0,true);
  const end=p+8+n+(n%2); if(end>b.length)throw Error('Invalid encoded frame');
  if(['ALPH','VP8 ','VP8L'].includes(k)){out.push(b.subarray(p,end));if(k!=='ALPH')image=true;}p=end;}
 if(!image) throw Error('No encoded frame');return join(...out);
}
export async function animatedSticker(data:number[]):Promise<Uint8Array>{
 if(data.length>4*1024*1024||data.length<13)throw Error('GIF must be under 4 MiB');
 const input=new Uint8Array(data);if(!['GIF87a','GIF89a'].includes(ascii(input.subarray(0,6))))throw Error('Expected GIF');
 const w=input[6]+input[7]*256,h=input[8]+input[9]*256;
 if(!w||!h||Math.max(w,h)>2048)throw Error('GIF dimensions exceed 2048 pixels');
 const C=(globalThis as unknown as {ImageDecoder?:DecoderClass}).ImageDecoder;
 if(!C||!await C.isTypeSupported('image/gif'))throw Error('GIF decoder unavailable; add the original file without editing');
 const d=new C({data:input,type:'image/gif',preferAnimation:true});
 try{await d.tracks.ready;const track=d.tracks.selectedTrack,n=track?.frameCount??0;
  if(n<2||n>120||w*h*n>40000000)throw Error('Expected 2–120 frames within decode budget');
  const scale=Math.min(1,512/Math.max(w,h));const W=Math.max(1,Math.round(w*scale)),H=Math.max(1,Math.round(h*scale));
  const c=document.createElement('canvas');c.width=W;c.height=H;const ctx=c.getContext('2d');if(!ctx)throw Error('Canvas unavailable');
  const frames:Uint8Array[]=[];let duration=0,size=0;
  for(let i=0;i<n;i++){
   const {image}=await d.decode({frameIndex:i});let ms:number;
   try{ms=Math.max(1,Math.round((image.duration??100000)/1000));duration+=ms;
    if(duration>10000)throw Error('Maximum animation length is 10 seconds');
    ctx.clearRect(0,0,W,H);ctx.drawImage(image,0,0,W,H);
   }finally{image.close();}
   const blob=await new Promise<Blob>((res,rej)=>c.toBlob(b=>b&&b.type==='image/webp'?res(b):rej(Error('WebP encoder unavailable')),'image/webp',0.8));
   const payload=stillChunks(new Uint8Array(await blob.arrayBuffer()));
   const frame=chunk('ANMF',join(le(0,6),le(W-1,3),le(H-1,3),le(ms!,3),le(2,1),payload));
   size+=frame.length;if(size+64>512*1024)throw Error('Output exceeds 512 KiB; shorten the clip');
   frames.push(frame);
  }
  const repeats=track!.repetitionCount,loop=Number.isFinite(repeats)?Math.min(65535,Math.max(1,repeats+1)):0;
  const body=join(enc.encode('WEBP'),chunk('VP8X',join(le(0x12,4),le(W-1,3),le(H-1,3))),chunk('ANIM',join(le(0,4),le(loop,2))),...frames);
  return join(enc.encode('RIFF'),le(body.length,4),body);
 }finally{d.close();}
}
