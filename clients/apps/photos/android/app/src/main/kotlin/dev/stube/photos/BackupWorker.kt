package dev.stube.photos

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import androidx.work.CoroutineWorker
import androidx.work.WorkerParameters
import io.flutter.FlutterInjector
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.embedding.engine.dart.DartExecutor
import io.flutter.plugin.common.MethodChannel
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

// One run of the automatic backup: a Flutter engine without a screen runs Dart's
// `backgroundBackupMain`, which does the work and says when it is done. Android stops a worker
// after about ten minutes, or when its constraints no longer hold; Dart is then told to stop,
// and the next run goes on.
class BackupWorker(context: Context, parameters: WorkerParameters) :
    CoroutineWorker(context, parameters) {
    override suspend fun doWork(): Result {
        if (ShareWork.NAME in tags) {
            val result = doShareWork()
            if (result == Result.success()) ShareWork.finished(applicationContext)
            return result
        }
        // The watch of the library does not outlive a restart of the phone.
        BackgroundBackup.watchLibrary(applicationContext)
        var yielded = false
        // One engine at a time: two would only find each other's lock.
        val done =
            oneAtATime.withLock {
                withContext(Dispatchers.Main) {
                    val media = BackgroundBackup.isChangeRun(tags)
                    runEngine(
                        if (media) "dev.stube.photos.refresh" else "dev.stube.photos.backup",
                    ) { yielded = true }
                }
            }
        // A run that yielded to "Back up now" may have left items: it is asked for again, and finds
        // nothing to do if the press took them all. Given up on, it ends as a success, so that a
        // run waiting behind it is not failed with it.
        val unfinished = !done || yielded
        return if (unfinished && BackgroundBackup.retries(runAttemptCount)) {
            Result.retry()
        } else {
            Result.success()
        }
    }

    // Goes on with unfinished shares. While the app lives it has them: the run only stays beside
    // it, which keeps the process awake to send, and takes over once the app is gone. It is asked
    // for again until nothing is left that goes on by itself; there is no last attempt.
    private suspend fun doShareWork(): Result =
        withContext(Dispatchers.Main) {
            var asked = 0
            while (MainActivity.isAlive) {
                if (MainActivity.sharesUnfinished() == false) return@withContext Result.success()
                if (++asked > ASKS) return@withContext Result.retry()
                delay(ASK_EVERY_MILLIS)
            }
            var yielded = false
            val done =
                oneAtATime.withLock { runEngine(ShareWork.NAME) { yielded = true } }
            if (done && !yielded) Result.success() else Result.retry()
        }

    // On the main thread, as an engine and its channels must be.
    private suspend fun runEngine(identifier: String, onYield: () -> Unit): Boolean = coroutineScope {
        val share = identifier == ShareWork.NAME
        val engine = FlutterEngine(applicationContext)
        ShareNotice.listen(applicationContext, engine.dartExecutor.binaryMessenger)
        StuckNotice.listen(applicationContext, engine.dartExecutor.binaryMessenger)
        val finished = CompletableDeferred<Boolean>()
        val channel = MethodChannel(engine.dartExecutor.binaryMessenger, BackgroundBackup.CHANNEL)
        val task = Task(channel, identifier, ++launches, onYield)
        val notice =
            launch {
                // Most runs find nothing to do; only one that takes a while says so.
                delay(NOTICE_AFTER_MILLIS)
                showNotice(share)
            }
        try {
            engine.plugins.add(MediaStoreBridgePlugin())
            engine.plugins.add(StagingSpacePlugin())
            engine.plugins.add(DeviceConditionsPlugin())
            channel.setMethodCallHandler { call, result ->
                when (call.method) {
                    "ready" -> {
                        result.success(null)
                        // The app was opened while this engine started: the share is the app's.
                        if (share && MainActivity.isAlive) {
                            onYield()
                            finished.complete(false)
                        } else {
                            active.add(task)
                            channel.invokeMethod("launch", task.arguments())
                        }
                    }
                    "finished" -> {
                        result.success(null)
                        finished.complete(call.argument<Boolean>("success") ?: false)
                    }
                    else -> BackgroundBackup.handle(applicationContext, call, result)
                }
            }
            engine.dartExecutor.executeDartEntrypoint(
                DartExecutor.DartEntrypoint(
                    FlutterInjector.instance().flutterLoader().findAppBundlePath(),
                    "package:photos/main.dart",
                    "backgroundBackupMain",
                ),
            )
            finished.await()
        } finally {
            withContext(NonCancellable) {
                // Stopped by Android: give the run a moment to stop and to let its lock go.
                if (!finished.isCompleted) {
                    if (task in active) {
                        task.expire(null)
                        withTimeoutOrNull(STOP_MILLIS) { finished.await() }
                    }
                }
                active.remove(task)
                notice.cancel()
                notifications().cancel(NOTICE)
                channel.setMethodCallHandler(null)
                engine.destroy()
            }
        }
    }

    private fun showNotice(share: Boolean) {
        val says = NoticeWords(applicationContext)
        notifications()
            .createNotificationChannel(
                NotificationChannel(
                    NOTICE_CHANNEL,
                    says.backupChannel,
                    NotificationManager.IMPORTANCE_LOW,
                ),
            )
        notifications()
            .notify(
                NOTICE,
                Notification.Builder(applicationContext, NOTICE_CHANNEL)
                    .setSmallIcon(android.R.drawable.stat_sys_upload)
                    .setContentTitle(if (share) says.addingShared else says.backingUp)
                    .setOngoing(true)
                    .setOnlyAlertOnce(true)
                    // Gone by itself should the process die before it is taken back.
                    .setTimeoutAfter(NOTICE_LIMIT_MILLIS)
                    .build(),
            )
    }

    private fun notifications() =
        applicationContext.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

    private class Task(
        private val channel: MethodChannel,
        val identifier: String,
        private val launch: Int,
        private val onYield: () -> Unit,
    ) {
        fun arguments(): Map<String, Any> = mapOf("identifier" to identifier, "launch" to launch)

        fun expire(reason: String?) {
            if (reason == "yield") onYield()
            val arguments = arguments()
            channel.invokeMethod(
                "expire",
                if (reason == null) arguments else arguments + ("reason" to reason),
            )
        }
    }

    companion object {
        private const val NOTICE = 2
        private const val NOTICE_CHANNEL = "backup"
        private const val NOTICE_AFTER_MILLIS = 5_000L
        private const val NOTICE_LIMIT_MILLIS = 15 * 60 * 1000L
        private const val STOP_MILLIS = 5_000L
        private const val ASK_EVERY_MILLIS = 10_000L

        // Under the ten minutes Android gives a worker.
        private const val ASKS = 54

        private val oneAtATime = Mutex()

        // Both are only touched on the main thread.
        private val active = mutableSetOf<Task>()
        private var launches = 0

        // The person asked for a run now: the one that is going stops at a file boundary.
        fun yieldRuns(): Boolean {
            val backups = active.filter { it.identifier != ShareWork.NAME }
            backups.forEach { it.expire("yield") }
            return backups.isNotEmpty()
        }

        // The app is opened: it takes its shares itself.
        fun yieldShares() {
            active.filter { it.identifier == ShareWork.NAME }.forEach { it.expire("yield") }
        }
    }
}
