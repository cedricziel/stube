package dev.stube.photos

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.StatFs
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * The free space the backup checks before and while it copies a photo or video
 * into its staging directory (mobile-apps 12.2, design D6). One question only:
 * how many bytes an app can still write on the volume that holds a path.
 *
 * The path must lie inside one of the app's own directories (cache, files or
 * external cache), so the channel cannot be used to probe other places. The
 * directory need not exist yet: the nearest existing parent answers for it.
 * Failures reach Dart as a fixed code and the exception's class name, never
 * its message, which can hold a path.
 */
class StagingSpacePlugin : FlutterPlugin, MethodChannel.MethodCallHandler {
    private var context: Context? = null
    private var channel: MethodChannel? = null
    private var executor: ExecutorService? = null
    private val main = Handler(Looper.getMainLooper())

    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        context = binding.applicationContext
        executor = Executors.newSingleThreadExecutor()
        channel = MethodChannel(binding.binaryMessenger, CHANNEL).also {
            it.setMethodCallHandler(this)
        }
    }

    override fun onDetachedFromEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        channel?.setMethodCallHandler(null)
        channel = null
        executor?.shutdown()
        executor = null
        context = null
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        val app = context
        val worker = executor
        if (app == null || worker == null) {
            result.error("detached", null, null)
            return
        }
        if (call.method != "freeBytes") {
            result.notImplemented()
            return
        }
        worker.execute {
            try {
                val path = call.argument<String>("path") ?: throw IllegalArgumentException()
                val free = freeBytes(app, path)
                main.post { result.success(free) }
            } catch (e: Exception) {
                main.post { result.error("platform", e.javaClass.simpleName, null) }
            }
        }
    }

    private fun freeBytes(app: Context, path: String): Long {
        val roots = listOfNotNull(app.cacheDir, app.filesDir, app.externalCacheDir)
            .map { it.canonicalFile }
        val target = File(path).canonicalFile
        // Only the app's own directories are asked about, never a place named by a caller.
        if (roots.none { target.startsWith(it) }) throw IllegalArgumentException()
        var probe: File? = target
        while (probe != null && !probe.exists()) probe = probe.parentFile
        if (probe == null) throw IllegalStateException()
        return StatFs(probe.path).availableBytes
    }

    companion object {
        const val CHANNEL = "dev.stube.photos/staging_space"
    }
}
