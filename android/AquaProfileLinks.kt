package app.aquamarine.messenger

import android.content.Intent
import java.net.URI
import java.net.URLDecoder
import android.webkit.WebView
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature

/** External links are untrusted. Keep at most one reference in memory;
 * the main in-app page consumes it only after account unlock/confirmation. */
object AquaProfileLinks {
  private var pending: String? = null
  internal fun canonical(raw: String): String? {
    if (raw.length > 512 || raw.any { it <= ' ' || it == '\u007f' }) return null
    return try {
      val u = URI(raw)
      if (u.scheme == "aqua" && u.host == "message") return canonicalMessage(u)
      if (u.scheme != "aqua" || u.host != "profile" || u.port != -1 || u.userInfo != null ||
        u.fragment != null || u.path !in listOf(null, "", "/")) return null
      val fields = LinkedHashMap<String, String>()
      for (part in (u.rawQuery ?: return null).split('&')) {
        val pair = part.split('=', limit = 2)
        if (pair.size != 2) return null
        val k = URLDecoder.decode(pair[0], "UTF-8")
        val v = URLDecoder.decode(pair[1], "UTF-8")
        if (k !in listOf("u", "r", "i") || fields.put(k, v) != null) return null
      }
      val name = fields["u"] ?: return null
      val relay = fields["r"]
      val uid = fields["i"]
      if (!name.matches(Regex("[a-zA-Z0-9_.]{3,32}")) ||
        (relay != null && !relay.matches(Regex("[a-f0-9]{64}"))) ||
        (uid != null && !uid.matches(Regex("[0-9]{10}"))) || (relay == null && uid == null)) return null
      val scope = listOfNotNull(relay?.let { "r=$it" }, uid?.let { "i=$it" }).joinToString("&")
      "https://aquamarinemessenger.pw/profile.html?u=${name.lowercase(java.util.Locale.ROOT)}#$scope"
    } catch (_: Exception) { null }
  }
  private fun canonicalMessage(u: URI): String? {
    if (u.port != -1 || u.userInfo != null || u.fragment != null || u.path !in listOf(null, "", "/")) return null
    val fields = LinkedHashMap<String,String>()
    for(part in (u.rawQuery ?: return null).split('&')) {
      val pair=part.split('=',limit=2);if(pair.size!=2)return null
      val k=URLDecoder.decode(pair[0],"UTF-8"); val v=URLDecoder.decode(pair[1],"UTF-8")
      if(k !in listOf("v","r","c","m","a") || (if(k=="v") v!="1" else !v.matches(Regex("[a-f0-9]{64}"))) || fields.put(k,v)!=null) return null
    }
    if(!listOf("v","r","c","m").all{fields.containsKey(it)})return null
    val scope=listOf("v","r","c","m","a").mapNotNull{k->fields[k]?.let{"$k=$it"}}.joinToString("&")
    return "https://aquamarinemessenger.pw/message.html#$scope"
  }
  fun receive(intent: Intent?) {
    if (intent?.action != Intent.ACTION_VIEW) return
    val value = canonical(intent.dataString ?: return) ?: return
    synchronized(this) { pending = value }
    // Do not replay the same link on an Activity recreation.
    intent.data = null
  }
  private fun take(): String? = synchronized(this) { pending.also { pending = null } }
  fun install(web: WebView) {
    if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) return
    val origins = setOf("http://tauri.localhost", "https://tauri.localhost")
    WebViewCompat.addWebMessageListener(web, "AquaProfileLinks", origins) { _, msg, origin, main, proxy ->
      if (main && origins.contains(origin.toString()) && msg.data == "take") {
        proxy.postMessage(take() ?: "")
      }
    }
  }
}
