package dev.stube.photos

import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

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
    }
}
