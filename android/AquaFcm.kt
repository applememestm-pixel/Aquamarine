package app.aquamarine.messenger

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import org.json.JSONArray
import java.io.File
import java.util.concurrent.atomic.AtomicLong

object AquaFcm {
  private const val JOB = 7797
  @Volatile var foreground = false
  val wakeRequests = AtomicLong()

  private fun prefs(context: Context) =
    context.getSharedPreferences("aqua_fcm", Context.MODE_PRIVATE)

  fun configure(context: Context, instance: String, path: String?) {
    prefs(context).edit().putString("path:$instance", path).apply()
    if (path == null || FirebaseApp.getApps(context).isEmpty()) return
    if (token(context) == null) {
      FirebaseMessaging.getInstance().token.addOnSuccessListener { saveToken(context, it) }
    }
  }

  fun ready(context: Context): Boolean =
    FirebaseApp.getApps(context).isNotEmpty() && prefs(context).getBoolean("ready", false)

  fun setReady(context: Context, ready: Boolean) {
    prefs(context).edit().putBoolean("ready", ready).apply()
  }

  fun token(context: Context): String? =
    if (FirebaseApp.getApps(context).isEmpty()) null else prefs(context).getString("token", null)

  fun saveToken(context: Context, token: String) {
    prefs(context).edit().putString("token", token).apply()
  }

  fun paths(context: Context): List<String> = prefs(context).all
    .filterKeys { it.startsWith("path:") }
    .values.filterIsInstance<String>()

  fun schedule(context: Context, high: Boolean, followUp: Boolean = false) {
    if (foreground || paths(context).isEmpty()) return
    val scheduler = context.getSystemService(JobScheduler::class.java)
    if (!followUp) {
      wakeRequests.incrementAndGet()
      if (scheduler.getPendingJob(JOB) != null) return
    }
    val job = JobInfo.Builder(JOB, ComponentName(context, AquaFcmJob::class.java))
      .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
    if (high && Build.VERSION.SDK_INT >= 31) {
      if (scheduler.schedule(job.setExpedited(true).build()) == JobScheduler.RESULT_SUCCESS) return
      job.setExpedited(false)
    }
    scheduler.schedule(job.build())
  }

  fun clear(context: Context) {
    val manager = context.getSystemService(NotificationManager::class.java)
    manager.activeNotifications.filter { it.id == JOB }.forEach {
      manager.cancel(it.tag, it.id)
    }
  }

  fun notify(context: Context, path: String, preview: org.json.JSONObject) {
    if (foreground || path !in paths(context)) return
    if (Build.VERSION.SDK_INT >= 33 &&
      context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
    val seen = prefs(context)
    val ids = seen.getString("seen:$path", null)?.split(',').orEmpty()
    val id = preview.getString("id")
    if (id in ids) return
    val manager = context.getSystemService(NotificationManager::class.java)
    val channel = "aquamarine-message-push"
    if (Build.VERSION.SDK_INT >= 26) {
      manager.createNotificationChannel(NotificationChannel(channel, "Aquamarine", NotificationManager.IMPORTANCE_HIGH))
    }
    val intent = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return
    val open = PendingIntent.getActivity(context, JOB, intent,
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    @Suppress("DEPRECATION")
    val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(context, channel)
      else Notification.Builder(context)
    val body = preview.getString("body")
    manager.notify("${path.hashCode()}:${preview.getString("chat").hashCode()}", JOB,
      builder.setContentTitle(preview.getString("title"))
        .setContentText(body)
        .setStyle(Notification.BigTextStyle().bigText(body))
        .setVisibility(Notification.VISIBILITY_PRIVATE)
        .setSmallIcon(R.drawable.ic_stat_aquamarine)
        .setAutoCancel(true)
        .setContentIntent(open)
        .build())
    seen.edit().putString("seen:$path", (ids + id).takeLast(128).joinToString(",")).apply()
  }
}

class AquaFcmReceiver : FirebaseMessagingService() {
  override fun onNewToken(token: String) = AquaFcm.saveToken(this, token)

  override fun onMessageReceived(message: RemoteMessage) {
    if (message.data["aq"] == "wake") {
      AquaFcm.schedule(this, message.priority == RemoteMessage.PRIORITY_HIGH)
    }
  }

  override fun onDeletedMessages() = AquaFcm.schedule(this, false)
}

class AquaFcmJob : JobService() {
  private var worker: Thread? = null
  private external fun nativePreviews(path: String, key: ByteArray): String?

  override fun onStartJob(params: JobParameters): Boolean {
    val wake = AquaFcm.wakeRequests.get()
    worker = Thread {
      var retry = false
      try {
        System.loadLibrary("aqua_client_ui_lib")
        for (path in AquaFcm.paths(this)) {
          if (Thread.currentThread().isInterrupted || AquaFcm.foreground) break
          val dir = File(path)
          val key = runCatching { AquaKeystore.unwrap(File(dir, "master.key.ks").readText()) }
            .recoverCatching { File(dir, "master.key").readBytes() }.getOrNull()
            ?: continue
          val json = try { nativePreviews(path, key) } finally { key.fill(0) }
          if (json == null) {
            retry = true
            continue
          }
          val previews = JSONArray(json)
          for (index in 0 until previews.length()) {
            if (Thread.currentThread().isInterrupted) break
            AquaFcm.notify(this, path, previews.getJSONObject(index))
          }
        }
      } catch (error: Exception) {
        android.util.Log.w("AquaFcm", "Could not read notifications", error)
      } catch (error: LinkageError) {
        android.util.Log.w("AquaFcm", "Notification library unavailable", error)
      } finally {
        if (!Thread.currentThread().isInterrupted) {
          Handler(Looper.getMainLooper()).post {
            if (worker == null) return@post
            worker = null
            val followUp = AquaFcm.wakeRequests.get() != wake
            jobFinished(params, retry && !followUp)
            if (followUp) AquaFcm.schedule(this, false, followUp = true)
          }
        }
      }
    }.also { it.start() }
    return true
  }

  override fun onStopJob(params: JobParameters): Boolean {
    worker?.interrupt()
    worker = null
    return true
  }
}
