package dev.stube.photos

import android.Manifest
import android.content.ContentResolver
import android.content.Context
import android.content.pm.PackageManager
import java.io.InputStream
import java.util.concurrent.ConcurrentHashMap
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * The backup's read of the Android photo library, one MediaStore volume at a
 * time (mobile-apps 12.1b, design D6). Each row says which folder it is in,
 * for backing up selected albums (A36). Dart merges the volumes and names each
 * item `a1:<volume>:<version>:<id>`; this class only lists volumes with their
 * versions and reads a volume's photos and videos, newest first.
 *
 * It never asks for a permission and never reads a location: a selection
 * (READ_MEDIA_VISUAL_USER_SELECTED) simply shows up as fewer rows. Failures
 * reach Dart as a fixed code and the exception's class name, never its
 * message, which can hold a path or a file name.
 *
 * Every call needs API 29 (`getExternalVolumeNames`, `getVersion(volume)`),
 * which is the app's minSdk, so there is no older fallback to carry.
 */
class MediaStoreBridgePlugin : FlutterPlugin, MethodChannel.MethodCallHandler {
    private var context: Context? = null
    private var channel: MethodChannel? = null
    private var executor: ExecutorService? = null
    private val main = Handler(Looper.getMainLooper())
    private val open = ConcurrentHashMap<Int, OpenItem>()
    private val lock = Any()
    private var nextHandle = 0

    // Set once the engine lets go of the plugin. Work already queued or running then must
    // neither open a stream nor keep one: nobody is left to close it.
    private var detached = false

    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        synchronized(lock) { detached = false }
        context = binding.applicationContext
        executor = Executors.newSingleThreadExecutor()
        channel = MethodChannel(binding.binaryMessenger, CHANNEL).also {
            it.setMethodCallHandler(this)
        }
    }

    override fun onDetachedFromEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        channel?.setMethodCallHandler(null)
        channel = null
        synchronized(lock) {
            detached = true
            open.values.forEach { it.stream.closeQuietly() }
            open.clear()
        }
        // Drops what is still queued; a task already running finds `detached` set.
        executor?.shutdownNow()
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
        worker.execute {
            if (synchronized(lock) { detached }) return@execute
            try {
                val answer: Any = when (call.method) {
                    "volumes" -> volumes(app)
                    "page" -> page(app, call)
                    "open" -> openItem(app, call)
                    "read" -> readItem(app, call)
                    "close" -> closeItem(call)
                    "mediaLocation" -> mediaLocationGranted(app)
                    "access" -> accessTo(app)
                    else -> {
                        main.post { result.notImplemented() }
                        return@execute
                    }
                }
                main.post { result.success(answer) }
            } catch (e: Exception) {
                main.post { result.error("platform", e.javaClass.simpleName, null) }
            }
        }
    }

    private fun volumes(app: Context): List<Map<String, String>> =
        MediaStore.getExternalVolumeNames(app).sorted().map { name ->
            mapOf("name" to name, "version" to (versionOf(app, name) ?: ""))
        }

    private fun page(app: Context, call: MethodCall): Map<String, Any> {
        val volume = call.argument<String>("volume") ?: throw IllegalArgumentException()
        val version = call.argument<String>("version") ?: throw IllegalArgumentException()
        val offset = call.argument<Int>("offset") ?: throw IllegalArgumentException()
        val limit = call.argument<Int>("limit") ?: throw IllegalArgumentException()
        if (offset < 0 || limit <= 0) throw IllegalArgumentException()
        // The version is checked on both sides of the read: ids read across a
        // version change may name other items, so those rows are never returned.
        if (versionOf(app, volume) != version) return CHANGED
        val rows = read(app, volume, offset, limit)
        if (versionOf(app, volume) != version) return CHANGED
        return mapOf("rows" to rows)
    }

    /**
     * Opens one item through its own volume's content URI. An image is opened
     * with `setRequireOriginal` so its location metadata is not redacted; that
     * needs ACCESS_MEDIA_LOCATION, so
     * without it an image is refused (`original: false`) instead of being
     * read as a redacted copy. Videos carry no such redaction.
     */
    private fun openItem(app: Context, call: MethodCall): Map<String, Any> {
        val volume = call.argument<String>("volume") ?: throw IllegalArgumentException()
        val version = call.argument<String>("version") ?: throw IllegalArgumentException()
        val id = call.argument<Number>("id")?.toLong() ?: throw IllegalArgumentException()
        val video = call.argument<Boolean>("video") ?: throw IllegalArgumentException()
        if (versionOf(app, volume) != version) return CHANGED
        var uri = if (video) {
            MediaStore.Video.Media.getContentUri(volume, id)
        } else {
            MediaStore.Images.Media.getContentUri(volume, id)
        }
        if (!video) {
            val held = app.checkSelfPermission(Manifest.permission.ACCESS_MEDIA_LOCATION) ==
                PackageManager.PERMISSION_GRANTED
            if (!held) return mapOf("original" to false)
            uri = MediaStore.setRequireOriginal(uri)
        }
        val stream = app.contentResolver.openInputStream(uri) ?: throw IllegalStateException()
        if (versionOf(app, volume) != version) {
            stream.closeQuietly()
            return CHANGED
        }
        val handle = synchronized(lock) {
            if (detached) {
                stream.closeQuietly()
                throw IllegalStateException()
            }
            val next = ++nextHandle
            open[next] = OpenItem(volume, version, stream)
            next
        }
        return mapOf("handle" to handle)
    }

    private fun readItem(app: Context, call: MethodCall): Map<String, Any> {
        val handle = call.argument<Int>("handle") ?: throw IllegalArgumentException()
        val max = call.argument<Int>("max") ?: throw IllegalArgumentException()
        val item = open[handle] ?: throw IllegalStateException()
        if (max <= 0) throw IllegalArgumentException()
        val buffer = ByteArray(max)
        val count = item.stream.read(buffer)
        // A version that moved while reading means the bytes may be another
        // file's: say so instead of returning them.
        if (versionOf(app, item.volume) != item.version) return CHANGED
        return mapOf("bytes" to if (count <= 0) ByteArray(0) else buffer.copyOf(count))
    }

    /** Whether ACCESS_MEDIA_LOCATION is held. It only checks; the request is Dart's, after an explanation. */
    private fun mediaLocationGranted(app: Context): Boolean =
        app.checkSelfPermission(Manifest.permission.ACCESS_MEDIA_LOCATION) ==
            PackageManager.PERMISSION_GRANTED

    // Which photos and videos the app may read, asked of the app's context: photo_manager needs an
    // activity for it, which a backup run without a screen does not have.
    private fun accessTo(app: Context): String {
        fun granted(permission: String) =
            app.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            return if (granted(Manifest.permission.READ_EXTERNAL_STORAGE)) "all" else "none"
        }
        val images = granted(Manifest.permission.READ_MEDIA_IMAGES)
        val videos = granted(Manifest.permission.READ_MEDIA_VIDEO)
        val selected =
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE &&
                granted(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED)
        return when {
            images && videos -> "all"
            images || videos || selected -> "some"
            else -> "none"
        }
    }

    private fun closeItem(call: MethodCall): Map<String, Any> {
        val handle = call.argument<Int>("handle") ?: throw IllegalArgumentException()
        open.remove(handle)?.stream?.closeQuietly()
        return emptyMap()
    }

    private class OpenItem(val volume: String, val version: String, val stream: InputStream)

    private fun InputStream.closeQuietly() {
        try {
            close()
        } catch (e: Exception) {
            // Nothing to do for a stream that will not close.
        }
    }

    private fun versionOf(app: Context, volume: String): String? = try {
        if (volume in MediaStore.getExternalVolumeNames(app)) {
            // The provider's reply can carry no version, whatever the declared type says.
            val version: String? = MediaStore.getVersion(app, volume)
            version?.takeIf { it.isNotEmpty() }
        } else {
            null
        }
    } catch (e: RuntimeException) {
        null
    }

    private fun read(app: Context, volume: String, offset: Int, limit: Int): List<Map<String, Any?>> {
        val uri = MediaStore.Files.getContentUri(volume)
        val projection = arrayOf(
            MediaStore.MediaColumns._ID,
            MediaStore.Files.FileColumns.MEDIA_TYPE,
            MediaStore.MediaColumns.DISPLAY_NAME,
            MediaStore.MediaColumns.DATE_ADDED,
            MediaStore.MediaColumns.DATE_MODIFIED,
            MediaStore.MediaColumns.DATE_TAKEN,
            MediaStore.MediaColumns.BUCKET_ID,
            MediaStore.MediaColumns.BUCKET_DISPLAY_NAME,
        )
        val order = "${MediaStore.MediaColumns.DATE_ADDED} DESC, ${MediaStore.MediaColumns._ID} DESC"
        val args = Bundle().apply {
            putString(
                ContentResolver.QUERY_ARG_SQL_SELECTION,
                "${MediaStore.Files.FileColumns.MEDIA_TYPE} IN (?, ?)",
            )
            putStringArray(
                ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS,
                arrayOf(
                    MediaStore.Files.FileColumns.MEDIA_TYPE_IMAGE.toString(),
                    MediaStore.Files.FileColumns.MEDIA_TYPE_VIDEO.toString(),
                ),
            )
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                // R and newer validate the sort order, so the window is passed as arguments.
                putString(ContentResolver.QUERY_ARG_SQL_SORT_ORDER, order)
                putInt(ContentResolver.QUERY_ARG_LIMIT, limit)
                putInt(ContentResolver.QUERY_ARG_OFFSET, offset)
            } else {
                // Q's MediaProvider takes the window as part of the sort order.
                putString(ContentResolver.QUERY_ARG_SQL_SORT_ORDER, "$order LIMIT $limit OFFSET $offset")
            }
        }
        val rows = mutableListOf<Map<String, Any?>>()
        // A null cursor is a provider that did not answer, not an empty library: an empty page
        // here would end the scan early, so it fails like any other platform error.
        val cursor = app.contentResolver.query(uri, projection, args, null)
            ?: throw IllegalStateException()
        cursor.use {
            val id = cursor.getColumnIndexOrThrow(MediaStore.MediaColumns._ID)
            val type = cursor.getColumnIndexOrThrow(MediaStore.Files.FileColumns.MEDIA_TYPE)
            val name = cursor.getColumnIndexOrThrow(MediaStore.MediaColumns.DISPLAY_NAME)
            val added = cursor.getColumnIndexOrThrow(MediaStore.MediaColumns.DATE_ADDED)
            val modified = cursor.getColumnIndexOrThrow(MediaStore.MediaColumns.DATE_MODIFIED)
            val taken = cursor.getColumnIndexOrThrow(MediaStore.MediaColumns.DATE_TAKEN)
            val bucket = cursor.getColumnIndexOrThrow(MediaStore.MediaColumns.BUCKET_ID)
            val bucketName = cursor.getColumnIndexOrThrow(MediaStore.MediaColumns.BUCKET_DISPLAY_NAME)
            while (cursor.moveToNext()) {
                rows.add(
                    mapOf(
                        "id" to cursor.getLong(id),
                        "video" to (cursor.getInt(type) == MediaStore.Files.FileColumns.MEDIA_TYPE_VIDEO),
                        "name" to (cursor.getString(name) ?: ""),
                        "added" to cursor.getLong(added),
                        "modified" to cursor.getLong(modified),
                        "taken" to if (cursor.isNull(taken)) null else cursor.getLong(taken),
                        // The folder, which the backup offers as an album.
                        "bucket" to cursor.getString(bucket),
                        "bucketName" to cursor.getString(bucketName),
                    ),
                )
            }
        }
        return rows
    }

    private companion object {
        const val CHANNEL = "dev.stube.photos/media_store"
        val CHANGED: Map<String, Any> = mapOf("changed" to true)
    }
}
