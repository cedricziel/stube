package dev.stube.photos

import android.content.Context
import android.provider.MediaStore
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequest
import androidx.work.PeriodicWorkRequest
import androidx.work.WorkManager
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.util.concurrent.TimeUnit

// Asks Android for the runs of the automatic backup (mobile-apps D7): one every hour, and one
// shortly after the library changed. WorkManager keeps both over a restart of the phone.
object BackgroundBackup {
    const val CHANNEL = "dev.stube.photos/background_tasks"

    private const val PERIODIC = "dev.stube.photos.backup.periodic"
    private const val MEDIA = "dev.stube.photos.backup.media"
    private const val REST = "dev.stube.photos.backup.rest"
    private const val PREFERENCES = "background_backup"
    private const val PERIOD_MINUTES = 60L
    private const val MEDIA_DELAY_SECONDS = 30L
    private const val BACKOFF_MINUTES = 5L
    private const val REST_DELAY_MINUTES = 1L

    fun schedule(context: Context, wifiOnly: Boolean, requiresCharging: Boolean) {
        val saved = preferences(context)
        val unchanged =
            saved.getBoolean("on", false) &&
                saved.getBoolean("wifiOnly", true) == wifiOnly &&
                saved.getBoolean("charging", false) == requiresCharging
        saved
            .edit()
            .putBoolean("on", true)
            .putBoolean("wifiOnly", wifiOnly)
            .putBoolean("charging", requiresCharging)
            .apply()
        val periodic =
            PeriodicWorkRequest.Builder(BackupWorker::class.java, PERIOD_MINUTES, TimeUnit.MINUTES)
                .setConstraints(constraints(context).build())
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, BACKOFF_MINUTES, TimeUnit.MINUTES)
                .build()
        // Update keeps the time of the next run, so asking again at every app start delays none.
        WorkManager.getInstance(context)
            .enqueueUniquePeriodicWork(PERIODIC, ExistingPeriodicWorkPolicy.UPDATE, periodic)
        // A follow-up asked for under the old settings has their constraints.
        if (!unchanged) WorkManager.getInstance(context).cancelUniqueWork(REST)
        // Replacing stops a run that is going: right after a change of the settings, not when the
        // app merely starts.
        watchMedia(context, if (unchanged) ExistingWorkPolicy.KEEP else ExistingWorkPolicy.REPLACE)
    }

    // Also stops the runs that are going: WorkManager cancels their workers.
    fun cancel(context: Context) {
        preferences(context).edit().putBoolean("on", false).apply()
        val work = WorkManager.getInstance(context)
        work.cancelUniqueWork(PERIODIC)
        work.cancelUniqueWork(MEDIA)
        work.cancelUniqueWork(REST)
    }

    // A content trigger fires once, so the run it started asks for the next one.
    fun watchMediaAgain(context: Context) {
        if (!preferences(context).getBoolean("on", false)) return
        watchMedia(context, ExistingWorkPolicy.APPEND_OR_REPLACE)
    }

    // Android stopped a run with work left. WorkManager would leave the rest to the next new
    // photo or the next hour; this asks for it soon. A run with nothing to do ends by itself, so
    // it asks for no other. Kept when one is already asked for, the follow-up itself included,
    // which WorkManager runs again on its own.
    fun runTheRest(context: Context) {
        if (!preferences(context).getBoolean("on", false)) return
        val request =
            OneTimeWorkRequest.Builder(BackupWorker::class.java)
                .setConstraints(constraints(context).build())
                .setInitialDelay(REST_DELAY_MINUTES, TimeUnit.MINUTES)
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, BACKOFF_MINUTES, TimeUnit.MINUTES)
                .build()
        WorkManager.getInstance(context).enqueueUniqueWork(REST, ExistingWorkPolicy.KEEP, request)
    }

    fun isMediaRun(tags: Set<String>) = MEDIA in tags

    private fun watchMedia(context: Context, policy: ExistingWorkPolicy) {
        val changed =
            constraints(context)
                .addContentUriTrigger(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, true)
                .addContentUriTrigger(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, true)
                .setTriggerContentUpdateDelay(MEDIA_DELAY_SECONDS, TimeUnit.SECONDS)
                .build()
        val request =
            OneTimeWorkRequest.Builder(BackupWorker::class.java)
                .setConstraints(changed)
                .addTag(MEDIA)
                .build()
        WorkManager.getInstance(context).enqueueUniqueWork(MEDIA, policy, request)
    }

    private fun constraints(context: Context): Constraints.Builder {
        val saved = preferences(context)
        return Constraints.Builder()
            .setRequiredNetworkType(networkTypeFor(saved.getBoolean("wifiOnly", true)))
            .setRequiresCharging(saved.getBoolean("charging", false))
            .setRequiresBatteryNotLow(true)
    }

    fun networkTypeFor(wifiOnly: Boolean) =
        if (wifiOnly) NetworkType.UNMETERED else NetworkType.CONNECTED

    private fun preferences(context: Context) =
        context.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)

    // The calls Dart makes, from the app's engine and from the engine of a run alike.
    fun handle(context: Context, call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "schedule" -> {
                schedule(
                    context,
                    wifiOnly = call.argument<Boolean>("wifiOnly") ?: true,
                    requiresCharging = call.argument<Boolean>("requiresExternalPower") ?: false,
                )
                result.success(null)
            }
            "cancel" -> {
                cancel(context)
                result.success(null)
            }
            "yield" -> result.success(BackupWorker.yieldRuns())
            else -> result.notImplemented()
        }
    }

    fun register(context: Context, messenger: BinaryMessenger) {
        val application = context.applicationContext
        MethodChannel(messenger, CHANNEL).setMethodCallHandler { call, result ->
            handle(application, call, result)
        }
    }
}
