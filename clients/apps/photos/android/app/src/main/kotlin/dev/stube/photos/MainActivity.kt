package dev.stube.photos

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
    }
}
