package app.aquamarine.messenger

import android.app.Activity
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.content.pm.PackageManager
import android.os.IBinder
import android.os.Parcel
import android.os.ParcelFileDescriptor
import android.util.Base64
import android.webkit.WebView
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONObject
import java.io.BufferedReader
import java.io.InputStreamReader
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.Executors

/** Non-GPL, origin-restricted adapter to a separately installed local GPL provider.
 * No file path, credential, account ID or server leaves this app; only explicit PCM.
 */
class AquaTinyAsr(private val host:Activity,private val web:WebView) {
  companion object {
    private const val PKG="pw.cezeos.tinyasr"
    private const val SERVICE="$PKG.RecognitionService"
    private const val PERM="$PKG.ACCESS"
    private const val DESC="$PKG.IRecognitionService"
    private const val MAX_BYTES=16000*2*600
    private val origins=setOf("http://tauri.localhost","https://tauri.localhost")
  }
  private val io=Executors.newCachedThreadPool()
  private var active:Job?=null // GUI thread only
  private var disposed=false
  private class Job(val id:String,val language:String,val expected:Int,val startRid:String,val reply:JavaScriptReplyProxy){
    val queue=ArrayBlockingQueue<ByteArray>(8)
    @Volatile var remote:IBinder?=null
    @Volatile var serviceId:String?=null
    @Volatile var write:ParcelFileDescriptor?=null
    @Volatile var read:ParcelFileDescriptor?=null
    @Volatile var cancelled=false
    var received=0
    var finished=false
    var connected=false
    var startAck=false
    var connection:ServiceConnection?=null
  }
  fun install(){
    if(!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER))return
    WebViewCompat.addWebMessageListener(web,"AquaTinyAsr",origins){_,msg,origin,main,proxy->
      if(!disposed&&main&&origins.contains(origin.toString()))handle(msg.data?:"",proxy)
    }
  }
  private fun available():Boolean=try{
    val pm=host.packageManager
    pm.checkSignatures(host.packageName,PKG)==PackageManager.SIGNATURE_MATCH && host.checkSelfPermission(PERM)==PackageManager.PERMISSION_GRANTED &&
      pm.resolveService(Intent().setComponent(ComponentName(PKG,SERVICE)),0)!=null
  }catch(_:Exception){false}
  private fun send(proxy:JavaScriptReplyProxy,obj:JSONObject){if(!disposed)try{proxy.postMessage(obj.toString())}catch(_:Exception){}}
  private fun ack(proxy:JavaScriptReplyProxy,rid:String,ok:Boolean,extra:JSONObject=JSONObject()){
    send(proxy,extra.put("kind","ack").put("rid",rid).put("ok",ok))
  }
  private fun event(j:Job,line:JSONObject){web.post{if(active===j&&!disposed){send(j.reply,JSONObject().put("kind","event").put("id",j.id).put("event",line))}}}
  private fun error(j:Job,s:String){web.post{if(active===j){if(!j.startAck)ack(j.reply,j.startRid,false,JSONObject().put("error",s)) else send(j.reply,JSONObject().put("kind","event").put("id",j.id).put("event",JSONObject().put("type","error").put("text",s)));close(j)}}}
  private fun handle(raw:String,p:JavaScriptReplyProxy){
    if(raw.length>65536)return
    try{
      val o=JSONObject(raw);val rid=o.optString("rid"); if(rid.length !in 1..80)return
      val op=o.optString("op")
      if(op=="status"){ack(p,rid,true,JSONObject().put("ready",available()));return}
      val id=o.optString("id");if(!id.matches(Regex("[A-Za-z0-9_.-]{1,80}"))){ack(p,rid,false);return}
      if(op=="start"){
        val n=o.optInt("bytes",-1);val l=o.optString("language")
        if(!available()||active!=null||n !in 2..MAX_BYTES||n%2!=0||l !in listOf("auto","ru","en","uk")){ack(p,rid,false,JSONObject().put("error","TinyASR not installed, busy or invalid request"));return}
        val j=Job(id,l,n,rid,p);active=j;connect(j);return
      }
      val j=active;if(j==null||j.id!=id){ack(p,rid,false);return}
      when(op){
        "chunk"->{
          if(!j.connected||j.finished){ack(p,rid,false);return}
          val b=Base64.decode(o.optString("pcm"),Base64.NO_WRAP)
          if(b.isEmpty()||b.size>32768||b.size%2!=0||j.received+b.size>j.expected){ack(p,rid,false);close(j);return}
          val accepted=j.queue.offer(b);if(accepted)j.received+=b.size
          ack(p,rid,true,JSONObject().put("accepted",accepted))
        }
        "finish"->{if(j.received!=j.expected||j.finished){ack(p,rid,false);close(j);return};val accepted=j.queue.offer(ByteArray(0));if(accepted)j.finished=true;ack(p,rid,true,JSONObject().put("accepted",accepted))}
        "cancel"->{ack(p,rid,true);close(j)}
        else->ack(p,rid,false)
      }
    }catch(_:Exception){/* Malformed untrusted web message is rejected, never eval'ed. */}
  }
  private fun transact(remote:IBinder,code:Int,write:(Parcel)->Unit,read:(Parcel)->Unit){val d=Parcel.obtain();val r=Parcel.obtain();try{d.writeInterfaceToken(DESC);write(d);if(!remote.transact(IBinder.FIRST_CALL_TRANSACTION+code,d,r,0))throw IllegalStateException("Incompatible TinyASR provider");r.readException();read(r)}finally{d.recycle();r.recycle()}}
  private fun connect(j:Job){
    val conn=object:ServiceConnection{
      override fun onServiceConnected(n:ComponentName,b:IBinder){
        if(active!==j||j.cancelled)return;j.remote=b
        io.execute{try{
          transact(b,0,{}, {if(it.readInt()!=1)throw IllegalStateException("Incompatible TinyASR provider")})
          val a=ParcelFileDescriptor.createPipe();val z=ParcelFileDescriptor.createPipe()
          if(j.cancelled){a.forEach{it.close()};z.forEach{it.close()};return@execute}
          j.write=a[1];j.read=z[0]
          try{transact(b,1,{it.writeTypedObject(a[0],0);it.writeTypedObject(z[1],0);it.writeString(j.language);it.writeInt(2)},{j.serviceId=it.readString()?:throw IllegalStateException("TinyASR refused job")})}finally{a[0].close();z[1].close()}
          if(j.cancelled){cancelRemote(j);return@execute}
          web.post{if(active===j){j.connected=true;j.startAck=true;ack(j.reply,j.startRid,true)}}
          io.execute{try{ParcelFileDescriptor.AutoCloseOutputStream(j.write).use{out->while(!j.cancelled){val chunk=j.queue.poll(30,java.util.concurrent.TimeUnit.SECONDS)?:throw IllegalStateException("PCM send timeout");if(chunk.isEmpty())break;out.write(chunk);chunk.fill(0)}}}catch(e:Exception){if(!j.cancelled)error(j,"TinyASR PCM pipe closed")}}
          var final=false
          ParcelFileDescriptor.AutoCloseInputStream(j.read).use{input->BufferedReader(InputStreamReader(input,Charsets.UTF_8)).use{r->while(!j.cancelled){val line=r.readLine()?:break;if(line.length>1024*1024)throw IllegalStateException("TinyASR response too large");val e=JSONObject(line);event(j,e);if(e.optString("type") in listOf("final","error"))final=true}}}
          web.post{if(active===j){if(!final)error(j,"TinyASR disconnected") else close(j,false)}}
        }catch(e:Exception){if(!j.cancelled)error(j,"TinyASR connection failed: ${e.javaClass.simpleName}")}}
      }
      override fun onServiceDisconnected(n:ComponentName){if(active===j)error(j,"TinyASR disconnected")}
      override fun onNullBinding(n:ComponentName){if(active===j)error(j,"TinyASR unavailable")}
      override fun onBindingDied(n:ComponentName){if(active===j)error(j,"TinyASR disconnected")}
    };j.connection=conn
    try{if(!host.bindService(Intent().setComponent(ComponentName(PKG,SERVICE)),conn,Context.BIND_AUTO_CREATE)){error(j,"TinyASR unavailable");return}}catch(_:Exception){error(j,"TinyASR permission or installation missing");return}
    web.postDelayed({if(active===j&&!j.connected)error(j,"TinyASR connection timeout")},10000)
  }
  private fun cancelRemote(j:Job){val b=j.remote?:return;val id=j.serviceId?:return;try{transact(b,2,{it.writeString(id)},{})}catch(_:Exception){}}
  private fun close(j:Job,cancel:Boolean=true){
    if(active!==j)return;active=null;j.cancelled=true
    j.queue.forEach{it.fill(0)};j.queue.clear();j.queue.offer(ByteArray(0))
    try{j.write?.close()}catch(_:Exception){};try{j.read?.close()}catch(_:Exception){}
    if(cancel)io.execute{cancelRemote(j)};j.connection?.let{try{host.unbindService(it)}catch(_:Exception){}}
  }
  fun dispose(){active?.let{close(it)};disposed=true;io.shutdown()}
}
