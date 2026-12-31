package dev.stube.photos

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.view.WindowManager
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.withTimeoutOrNull

// A share does not arrive here: ShareReceiverActivity takes it (photos-share-import 4.2, design D8)
// and only brings this activity's task to the front, as the launcher does. A share held by the
// process is found by the share intake plugin as soon as an engine attaches it.
class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        live++
        shares = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "dev.stube.photos/share_work")
        // A share a run without the app is sending is the app's from here on. The run lets go of
        // the account's import once its upload has stopped, and only then can the app open it.
        BackupWorker.yieldShares()
        ShareNotice.listen(applicationContext, flutterEngine.dartExecutor.binaryMessenger)
        StuckNotice.listen(applicationContext, flutterEngine.dartExecutor.binaryMessenger) {
            askForStuckNotice(it)
        }
        flutterEngine.plugins.add(MediaStoreBridgePlugin())
        flutterEngine.plugins.add(PhotoSavePlugin())
        flutterEngine.plugins.add(StagingSpacePlugin())
        flutterEngine.plugins.add(DeviceConditionsPlugin())
        flutterEngine.plugins.add(ShareIntakePlugin())
        // The automatic backup's schedule, which Dart sets and takes back.
        BackgroundBackup.register(this, flutterEngine.dartExecutor.binaryMessenger)
        // Dart asks for this only while a backup run goes and its screen is in front.
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "dev.stube.photos/screen")
            .setMethodCallHandler { call, result ->
                if (call.method != "keepOn") {
                    result.notImplemented()
                    return@setMethodCallHandler
                }
                val flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
                if (call.arguments == true) window.addFlags(flag) else window.clearFlags(flag)
                result.success(null)
            }
        // The language chosen for the account, for the words of the notifications.
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "dev.stube.photos/notice_language")
            .setMethodCallHandler { call, result ->
                if (call.method != "choose") {
                    result.notImplemented()
                    return@setMethodCallHandler
                }
                NoticeLanguage.keep(applicationContext, call.arguments as? String)
                result.success(null)
            }
        // Dart holds this while a run goes, so it goes on when the app is left.
        val run = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "dev.stube.photos/run")
        BackupRunService.onLost = { run.invokeMethod("lost", null) }
        run.setMethodCallHandler { call, result ->
            val owner = call.argument<String>("owner") ?: BackupRunService.BACKUP
            when (call.method) {
                "hold" -> {
                    // A share asks for nothing of its own: the prompt stays with backup.
                    if (owner == BackupRunService.BACKUP) askForNotifications()
                    result.success(BackupRunService.start(applicationContext, owner))
                }
                "show" -> {
                    // A size over 2 GB arrives as a Long, a smaller one as an Int.
                    BackupRunService.show(
                        applicationContext,
                        owner,
                        RunNotification.Reading(
                            done = call.argument<Int>("done") ?: 0,
                            total = call.argument<Int>("total"),
                            bytes = call.argument<Number>("bytes")?.toLong() ?: 0,
                            bytesTotal = call.argument<Number>("bytesTotal")?.toLong(),
                            words = call.argument<String>("words"),
                            bar = call.argument<Int>("bar"),
                        ),
                    )
                    result.success(null)
                }
                "release" -> {
                    BackupRunService.stop(applicationContext, owner)
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }
    }

    // The engine, and the run in it, go with this activity, so nothing is left to hold.
    override fun onDestroy() {
        live--
        if (live == 0) shares = null
        BackupRunService.onLost = null
        BackupRunService.stopAll(applicationContext)
        super.onDestroy()
    }

    companion object {
        // Both are only touched on the main thread.
        private var live = 0
        private var shares: MethodChannel? = null

        // Whether the app, and with it its Dart, is there.
        val isAlive
            get() = live > 0

        // Asks the app whether a share of it is unfinished; null when it gives no answer. On the
        // main thread.
        suspend fun sharesUnfinished(): Boolean? {
            val channel = shares ?: return null
            val answer = CompletableDeferred<Boolean?>()
            channel.invokeMethod(
                "unfinished",
                null,
                object : MethodChannel.Result {
                    override fun success(result: Any?) {
                        answer.complete(result as? Boolean)
                    }

                    override fun error(code: String, message: String?, details: Any?) {
                        answer.complete(null)
                    }

                    override fun notImplemented() {
                        answer.complete(null)
                    }
                },
            )
            return withTimeoutOrNull(ANSWER_MILLIS) { answer.await() }
        }

        private const val ANSWER_MILLIS = 5_000L
        private const val STUCK_REQUEST = 4102
    }

    // Waits for the person's answer to the prompt, so that the switch can say it.
    private var stuckAnswer: MethodChannel.Result? = null

    private fun askForStuckNotice(result: MethodChannel.Result) {
        val permission = Manifest.permission.POST_NOTIFICATIONS
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
        ) {
            result.success(StuckNotice.allowed(this))
            return
        }
        stuckAnswer?.success(false)
        stuckAnswer = result
        requestPermissions(arrayOf(permission), STUCK_REQUEST)
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode != STUCK_REQUEST) return
        stuckAnswer?.success(StuckNotice.allowed(this))
        stuckAnswer = null
    }

    // The run goes on without the answer; Android then shows its notification only in the
    // task manager.
    private fun askForNotifications() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        val permission = Manifest.permission.POST_NOTIFICATIONS
        if (checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(permission), 4101)
        }
    }
}
