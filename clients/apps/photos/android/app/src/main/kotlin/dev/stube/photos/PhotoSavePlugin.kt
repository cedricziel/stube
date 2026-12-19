package dev.stube.photos

import android.content.ContentResolver
import android.os.Handler
import android.os.Looper
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * The channel Dart's `PlatformCopySaver` talks to, scoped to the engine: the worker, the
 * handler and the channel exist from attach to detach, so a restarted activity or a second
 * engine never leaves a thread behind.
 *
 * Detaching lets a save that is already running finish, all or nothing, and drops what was only
 * queued. Nothing answers after detach; no engine is left to hear it.
 */
class PhotoSavePlugin : FlutterPlugin, MethodChannel.MethodCallHandler {
    private var resolver: ContentResolver? = null
    private var channel: MethodChannel? = null
    private var worker: ExecutorService? = null
    private var main: Handler? = null

    @Volatile
    private var detached = true

    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        detached = false
        resolver = binding.applicationContext.contentResolver
        worker = Executors.newSingleThreadExecutor()
        main = Handler(Looper.getMainLooper())
        channel = MethodChannel(binding.binaryMessenger, CHANNEL).also {
            it.setMethodCallHandler(this)
        }
    }

    override fun onDetachedFromEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        detached = true
        channel?.setMethodCallHandler(null)
        channel = null
        // Not shutdownNow: interrupting a running save would only abort it half way.
        worker?.shutdown()
        worker = null
        main = null
        resolver = null
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            // Adding to the collection needs no permission on the supported versions.
            "requestAccess" -> result.success(true)
            "save" -> save(call, result)
            else -> result.notImplemented()
        }
    }

    private fun save(call: MethodCall, result: MethodChannel.Result) {
        val path = call.argument<String>("path")
        val name = call.argument<String>("name")
        val mimeType = call.argument<String>("mimeType")
        val store = resolver
        val executor = worker
        val handler = main
        if (path == null || name == null || mimeType == null) {
            result.error(PhotoSaveFailure.Other.code, null, null)
            return
        }
        if (store == null || executor == null || handler == null) {
            result.error(PhotoSaveFailure.Other.code, null, null)
            return
        }
        executor.execute {
            if (detached) return@execute
            val failure = try {
                PhotoSaver.save(store, File(path), name, mimeType)
                null
            } catch (error: PhotoSaveException) {
                error.failure.code
            } catch (error: Throwable) {
                PhotoSaveFailure.Other.code
            }
            handler.post {
                if (detached) return@post
                if (failure == null) result.success(null) else result.error(failure, null, null)
            }
        }
    }

    private companion object {
        const val CHANNEL = "dev.stube.photos/save"
    }
}
