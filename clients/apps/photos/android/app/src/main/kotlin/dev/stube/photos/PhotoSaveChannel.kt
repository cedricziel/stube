package dev.stube.photos

import android.content.ContentResolver
import android.os.Handler
import android.os.Looper
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.util.concurrent.Executors

/** The channel Dart's `PlatformCopySaver` talks to. */
class PhotoSaveChannel(private val resolver: ContentResolver) {
    private val worker = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())

    fun register(messenger: BinaryMessenger) {
        MethodChannel(messenger, "dev.stube.photos/save").setMethodCallHandler { call, result ->
            when (call.method) {
                // Adding to the collection needs no permission on the supported versions.
                "requestAccess" -> result.success(true)
                "save" -> {
                    val path = call.argument<String>("path")
                    val name = call.argument<String>("name")
                    val mimeType = call.argument<String>("mimeType")
                    if (path == null || name == null || mimeType == null) {
                        result.error(PhotoSaveFailure.Other.code, null, null)
                        return@setMethodCallHandler
                    }
                    worker.execute {
                        val failure = try {
                            PhotoSaver.save(resolver, File(path), name, mimeType)
                            null
                        } catch (error: PhotoSaveException) {
                            error.failure.code
                        } catch (error: Throwable) {
                            PhotoSaveFailure.Other.code
                        }
                        main.post {
                            if (failure == null) result.success(null)
                            else result.error(failure, null, null)
                        }
                    }
                }
                else -> result.notImplemented()
            }
        }
    }
}
