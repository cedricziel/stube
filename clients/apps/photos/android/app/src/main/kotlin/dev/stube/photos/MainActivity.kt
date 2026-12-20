package dev.stube.photos

import android.content.Intent
import android.os.Bundle
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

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
        // A recreated activity (rotation) already handed its share over; the process holds it.
        if (savedInstanceState == null) consume(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        consume(intent)
    }

    // A share is read once and then cleared, so a recreation never reads it a second time.
    private fun consume(received: Intent?) {
        if (ShareIntakePlugin.deliver(received)) setIntent(Intent())
    }
}
