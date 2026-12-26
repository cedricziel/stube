package dev.stube.photos

import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Context
import android.provider.MediaStore
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequest
import androidx.work.PeriodicWorkRequest
import androidx.work.WorkInfo
import androidx.work.WorkManager
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.util.concurrent.TimeUnit

// Asks Android for the runs of the automatic backup (mobile-apps D7): one every hour, and one
// shortly after the library changed. The library is watched by a job of the app's own
// (MediaTriggerJob), not by WorkManager: WorkManager re-schedules its jobs when a process starts,
// which used up a content trigger before its run began. What WorkManager is given carries no
// trigger, so a run that is cancelled or stopped is run again once its constraints hold.
object BackgroundBackup {
    const val CHANNEL = "dev.stube.photos/background_tasks"

    private const val PERIODIC = "dev.stube.photos.backup.periodic"
    private const val CHANGES = "dev.stube.photos.backup.changes"
    private const val PREFERENCES = "background_backup"

    // Far above the ids WorkManager counts up from.
    private const val TRIGGER_JOB = 0x57420001
    private const val PERIOD_MINUTES = 60L
    private const val MEDIA_DELAY_MILLIS = 30_000L
    private const val MEDIA_MAX_DELAY_MILLIS = 5 * 60_000L
    private const val BACKOFF_MINUTES = 5L
    private const val MAX_RETRIES = 3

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
                .setConstraints(constraints(context))
                .setBackoffCriteria(BackoffPolicy.LINEAR, BACKOFF_MINUTES, TimeUnit.MINUTES)
                .build()
        // Update keeps the time of the next run, so asking again at every app start delays none.
        WorkManager.getInstance(context)
            .enqueueUniquePeriodicWork(PERIODIC, ExistingPeriodicWorkPolicy.UPDATE, periodic)
        watchLibrary(context)
        // A run already asked for has the old constraints.
        if (!unchanged) renewChangeRun(context)
    }

    // Also stops the runs that are going: WorkManager cancels their workers.
    fun cancel(context: Context) {
        preferences(context).edit().putBoolean("on", false).apply()
        jobs(context).cancel(TRIGGER_JOB)
        val work = WorkManager.getInstance(context)
        work.cancelUniqueWork(PERIODIC)
        work.cancelUniqueWork(CHANGES)
    }

    fun isOn(context: Context) = preferences(context).getBoolean("on", false)

    // Arms the watch of the library. A waiting one is left as it is, unless [again]: the job that
    // fired arms its successor while it still runs, so that no change between the two is lost.
    // Android keeps no such job over a restart of the phone, so the app's start and every run arm it.
    fun watchLibrary(context: Context, again: Boolean = false) {
        if (!isOn(context)) return
        val scheduler = jobs(context)
        if (!again && scheduler.getPendingJob(TRIGGER_JOB) != null) return
        val job =
            JobInfo.Builder(TRIGGER_JOB, ComponentName(context, MediaTriggerJob::class.java))
        for (uri in
            listOf(
                MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
                MediaStore.Video.Media.EXTERNAL_CONTENT_URI,
            )) {
            job.addTriggerContentUri(
                JobInfo.TriggerContentUri(
                    uri,
                    JobInfo.TriggerContentUri.FLAG_NOTIFY_FOR_DESCENDANTS,
                ),
            )
        }
        scheduler.schedule(
            job.setTriggerContentUpdateDelay(MEDIA_DELAY_MILLIS)
                .setTriggerContentMaxDelay(MEDIA_MAX_DELAY_MILLIS)
                .build(),
        )
    }

    // What a change of the library asks of the change runs there are.
    enum class OnChange {
        // Ask for one, behind a running one if there is one.
        ASK,

        // The waiting one is a retry, sitting out its backoff: start afresh.
        REPLACE,

        // One waits for its first attempt and will see the new photo.
        LEAVE,
    }

    // The library changed: see that a run follows soon. At most one waits behind a running one.
    fun runForChange(context: Context, done: Runnable) {
        val asked = WorkManager.getInstance(context).getWorkInfosForUniqueWork(CHANGES)
        asked.addListener(
            {
                val runs =
                    runCatching { asked.get().map { it.state to it.runAttemptCount } }
                        .getOrDefault(emptyList())
                val policy =
                    when (onChange(runs)) {
                        OnChange.ASK -> ExistingWorkPolicy.APPEND_OR_REPLACE
                        OnChange.REPLACE -> ExistingWorkPolicy.REPLACE
                        OnChange.LEAVE -> null
                    }
                if (policy == null) {
                    done.run()
                } else {
                    enqueueChange(context, policy).result.addListener(done, context.mainExecutor)
                }
            },
            context.mainExecutor,
        )
    }

    // [runs] are the change runs there are, each with the attempts it has made.
    fun onChange(runs: List<Pair<WorkInfo.State, Int>>): OnChange =
        when {
            runs.any { (state, attempts) ->
                state == WorkInfo.State.ENQUEUED && attempts > 0
            } -> OnChange.REPLACE
            runs.any { (state, _) ->
                state == WorkInfo.State.ENQUEUED || state == WorkInfo.State.BLOCKED
            } -> OnChange.LEAVE
            else -> OnChange.ASK
        }

    // Whether a run that did not finish its work is asked for again, having been retried
    // [attempts] times. After a few it ends, and the hourly run carries on in its own rhythm: with
    // ever longer waits the backup would lag hours behind a server that is back.
    fun retries(attempts: Int) = attempts < MAX_RETRIES

    private fun renewChangeRun(context: Context) {
        val asked = WorkManager.getInstance(context).getWorkInfosForUniqueWork(CHANGES)
        asked.addListener(
            {
                val states = runCatching { asked.get().map { it.state } }.getOrDefault(emptyList())
                if (isOn(context) && states.any { !it.isFinished }) {
                    enqueueChange(context, ExistingWorkPolicy.REPLACE)
                }
            },
            context.mainExecutor,
        )
    }

    private fun enqueueChange(context: Context, policy: ExistingWorkPolicy) =
        WorkManager.getInstance(context)
            .enqueueUniqueWork(
                CHANGES,
                policy,
                OneTimeWorkRequest.Builder(BackupWorker::class.java)
                    .setConstraints(constraints(context))
                    .setBackoffCriteria(
                        BackoffPolicy.LINEAR,
                        BACKOFF_MINUTES,
                        TimeUnit.MINUTES,
                    )
                    .addTag(CHANGES)
                    .build(),
            )

    fun isChangeRun(tags: Set<String>) = CHANGES in tags

    private fun constraints(context: Context): Constraints {
        val saved = preferences(context)
        return Constraints.Builder()
            .setRequiredNetworkType(networkTypeFor(saved.getBoolean("wifiOnly", true)))
            .setRequiresCharging(saved.getBoolean("charging", false))
            .setRequiresBatteryNotLow(true)
            .build()
    }

    fun networkTypeFor(wifiOnly: Boolean) =
        if (wifiOnly) NetworkType.UNMETERED else NetworkType.CONNECTED

    private fun jobs(context: Context) =
        context.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler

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
            "scheduleShares" -> {
                ShareWork.schedule(context, call.argument<Boolean>("anyNetwork") ?: false)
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
