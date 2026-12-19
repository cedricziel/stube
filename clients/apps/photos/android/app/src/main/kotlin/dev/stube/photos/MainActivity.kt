package dev.stube.photos

import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        PhotoSaveChannel(applicationContext.contentResolver)
            .register(flutterEngine.dartExecutor.binaryMessenger)
    }
}
