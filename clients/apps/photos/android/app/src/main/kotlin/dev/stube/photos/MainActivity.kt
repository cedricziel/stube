package dev.stube.photos

import android.content.Intent
import android.os.Bundle
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

// A share intent is handed to the share intake (photos-share-import 4.2) once: on a fresh start
// (a recreated activity, savedInstanceState != null, never reads the same intent again) and on every
// new intent. A consumed intent is replaced by an empty one, so nothing re-reads it.
class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        flutterEngine.plugins.add(MediaStoreBridgePlugin())
        flutterEngine.plugins.add(PhotoSavePlugin())
        flutterEngine.plugins.add(StagingSpacePlugin())
        flutterEngine.plugins.add(DeviceConditionsPlugin())
        flutterEngine.plugins.add(ShareIntakePlugin())
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) consume(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        consume(intent)
    }

    private fun consume(received: Intent?) {
        if (ShareIntakePlugin.deliver(received)) setIntent(Intent())
    }
}
