package dev.stube.photos

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.work.Data
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequest
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import java.util.concurrent.TimeUnit

// "Backup is stuck" (mobile-apps A42). Dart decides when and words it; this only holds it back
// until then, as one delayed work of its own with no constraints. WorkManager keeps it over a
// restart of the phone and may run it late in Doze, never early.
object StuckNotice {
    private const val CHANNEL = "stuck"
    private const val WORK = "dev.stube.photos.stuck"
    private const val ID = 7506

    // A tap on the notice that Dart has not asked about yet, and the channel of the app's screen.
    private var tapped = false
    private var window: MethodChannel? = null

    fun tap() {
        tapped = true
        window?.invokeMethod("tapped", null)
    }

    // [ask] asks the person for the permission; an engine without a screen has none.
    fun listen(
        context: Context,
        messenger: BinaryMessenger,
        ask: ((MethodChannel.Result) -> Unit)? = null,
    ) {
        val app = context.applicationContext
        val channel = MethodChannel(messenger, "dev.stube.photos/stuck_notice")
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "allowed" -> result.success(allowed(app))
                "ask" -> if (ask == null) result.success(allowed(app)) else ask(result)
                "schedule" -> {
                    schedule(
                        app,
                        seconds = call.argument<Number>("delaySeconds")?.toLong() ?: 0,
                        Data.Builder()
                            .putString("channel", call.argument<String>("channel"))
                            .putString("title", call.argument<String>("title"))
                            .putString("body", call.argument<String>("body"))
                            .build(),
                    )
                    result.success(null)
                }
                "cancel" -> {
                    WorkManager.getInstance(app).cancelUniqueWork(WORK)
                    manager(app).cancel(ID)
                    result.success(true)
                }
                "takeTap" -> result.success(tapped.also { tapped = false })
                "showSettings" -> {
                    app.startActivity(
                        Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                            .putExtra(Settings.EXTRA_APP_PACKAGE, app.packageName)
                            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                    )
                    result.success(true)
                }
                else -> result.notImplemented()
            }
        }
        // Only the screen's engine can ask the person, and only it is told of a tap.
        if (ask != null) window = channel
    }

    // Whether the phone would show the notice: the app's notifications, and its channel.
    fun allowed(context: Context): Boolean {
        val manager = manager(context)
        return manager.areNotificationsEnabled() &&
            manager.getNotificationChannel(CHANNEL)?.importance !=
            NotificationManager.IMPORTANCE_NONE
    }

    private fun schedule(context: Context, seconds: Long, words: Data) {
        WorkManager.getInstance(context)
            .enqueueUniqueWork(
                WORK,
                ExistingWorkPolicy.REPLACE,
                OneTimeWorkRequest.Builder(StuckNoticeWorker::class.java)
                    .setInitialDelay(seconds, TimeUnit.SECONDS)
                    .setInputData(words)
                    .build(),
            )
    }

    fun post(context: Context, words: Data) {
        if (!allowed(context)) return
        val manager = manager(context)
        manager.createNotificationChannel(
            NotificationChannel(
                CHANNEL,
                words.getString("channel"),
                NotificationManager.IMPORTANCE_DEFAULT,
            ),
        )
        val open = Intent(context, StuckNoticeTapActivity::class.java)
        val body = words.getString("body")
        manager.notify(
            ID,
            Notification.Builder(context, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_sys_warning)
                .setContentTitle(words.getString("title"))
                .setContentText(body)
                .setStyle(Notification.BigTextStyle().bigText(body))
                .setContentIntent(
                    PendingIntent.getActivity(context, ID, open, PendingIntent.FLAG_IMMUTABLE),
                )
                .setAutoCancel(true)
                .build(),
        )
    }

    private fun manager(context: Context) =
        context.getSystemService(NotificationManager::class.java)
}

class StuckNoticeWorker(context: Context, parameters: WorkerParameters) :
    Worker(context, parameters) {
    override fun doWork(): Result {
        StuckNotice.post(applicationContext, inputData)
        return Result.success()
    }
}
