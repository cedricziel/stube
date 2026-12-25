package dev.stube.photos

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.view.WindowManager
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

// A share does not arrive here: ShareReceiverActivity takes it (photos-share-import 4.2, design D8)
// and only brings this activity's task to the front, as the launcher does. A share held by the
// process is found by the share intake plugin as soon as an engine attaches it.
class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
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
        BackupRunService.onLost = null
        BackupRunService.stopAll(applicationContext)
        super.onDestroy()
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
