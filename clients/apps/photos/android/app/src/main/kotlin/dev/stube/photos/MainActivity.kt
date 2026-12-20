package dev.stube.photos

import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

// The share intake is not wired in yet (photos-share-import 4.2, ACTIVATION FOLLOW-UP): no
// `ShareIntakePlugin` registration and no `onCreate` / `onNewIntent` hook, so an explicit SEND
// intent is neither consumed nor retained. The hooks to re-add at final activation are recorded as
// data in test/android_main_activity_registrations_test.dart.
class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        flutterEngine.plugins.add(MediaStoreBridgePlugin())
        flutterEngine.plugins.add(PhotoSavePlugin())
        flutterEngine.plugins.add(StagingSpacePlugin())
        flutterEngine.plugins.add(DeviceConditionsPlugin())
    }
}
