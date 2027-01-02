package dev.stube.general

import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.util.TimeZone

class MainActivity : FlutterActivity() {
    private var documentPicker: DocumentPicker? = null
    private var sharedText: SharedText? = null
    private var sharedFiles: SharedFiles? = null

    /** False when the system recreated the activity, whose intent is then an old one. */
    private var launchedNow = false

    override fun onCreate(savedInstanceState: Bundle?) {
        launchedNow = savedInstanceState == null
        super.onCreate(savedInstanceState)
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "dev.stube.general/zone")
            .setMethodCallHandler { call, result ->
                // Dart cannot find out the name of the zone itself.
                if (call.method == "now") {
                    val zone = TimeZone.getDefault()
                    val offset = zone.getOffset(System.currentTimeMillis()) / 1000
                    result.success(mapOf("name" to zone.id, "offset" to offset))
                } else {
                    result.notImplemented()
                }
            }
        documentPicker = DocumentPicker(this, flutterEngine.dartExecutor.binaryMessenger)
        val shared = SharedText(flutterEngine.dartExecutor.binaryMessenger, appLinkDomain())
        sharedText = shared
        if (launchedNow) shared.offer(intent, notify = false)
        val files = SharedFiles(applicationContext, flutterEngine.dartExecutor.binaryMessenger)
        sharedFiles = files
        if (launchedNow) files.offer(intent, notify = false)
    }

    override fun onNewIntent(intent: Intent) {
        // Taken first: it removes a link's data from the intent before the engine can see it.
        sharedText?.offer(intent, notify = true)
        sharedFiles?.offer(intent, notify = true)
        super.onNewIntent(intent)
    }

    /** The domain the manifest's web filter matches, set once by the build; null if unreadable. */
    @Suppress("DEPRECATION")
    private fun appLinkDomain(): String? =
        try {
            packageManager.getActivityInfo(componentName, PackageManager.GET_META_DATA)
                .metaData?.getString("dev.stube.general.APP_LINK_DOMAIN")
        } catch (_: Exception) {
            null
        }

    @Deprecated("The picker answers through the activity result.")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (documentPicker?.onActivityResult(requestCode, resultCode, data) != true) {
            super.onActivityResult(requestCode, resultCode, data)
        }
    }
}
