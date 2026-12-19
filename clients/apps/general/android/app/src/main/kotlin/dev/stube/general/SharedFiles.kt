package dev.stube.general

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.Executors

/**
 * PDF files another app shares to Stube Hub (mobile-apps 26.2c): one `ACTION_SEND` or an
 * `ACTION_SEND_MULTIPLE` whose type is exactly `application/pdf`.
 *
 * The caller is not known and not trusted, and the manifest filter is not relied on, because an
 * app can send an explicit intent to this exported activity. Only `content:` streams the sender
 * granted are kept: never a `file:` address or a path, nothing from this package's own providers,
 * at most [MAX_FILES], and a share with one bad stream is dropped whole, never trimmed. The
 * addresses stay here, in memory, unread; Dart is told how many files there are and, later, their
 * display names. Nothing is copied until Dart asks for one file by index, after the person chose
 * Send. A copy goes to one private folder of the app's cache, is never given a name from the
 * sender, and is deleted on [discard], when a newer share replaces this one and at every start.
 *
 * Nothing here starts an activity, takes a persistable grant, asks for a storage permission or
 * writes a log line: a name or an address may be private.
 */
class SharedFiles(
    private val context: Context,
    messenger: BinaryMessenger,
) : MethodChannel.MethodCallHandler {
    private val channel = MethodChannel(messenger, CHANNEL)
    private val worker = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())
    private val staging = File(context.cacheDir, STAGING)
    private val lock = Any()

    private class Share(val generation: Int, val uris: List<Uri>)

    private var pending: Share? = null
    private var announced = false
    private var generation = 0

    init {
        channel.setMethodCallHandler(this)
        // A copy left by a process that was killed mid-share is never used again.
        deleteCopies()
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "take" -> result.success(take())
            "describe" -> {
                val requested = call.argument<Int>("generation")
                worker.execute {
                    val files = describe(requested)
                    main.post {
                        val current = synchronized(lock) { pending?.generation == requested }
                        result.success(if (current) files else null)
                    }
                }
            }
            "stage" -> stage(call.argument<Int>("generation"), call.argument<Int>("index"), result)
            "discard" -> {
                discard()
                result.success(null)
            }
            else -> result.notImplemented()
        }
    }

    /**
     * Keeps the streams of [intent] when it is a fresh PDF share, and tells Dart when [notify] is
     * set (the app was already running). A newer share replaces an older one, copies included.
     * The streams are removed from [intent], so the same intent cannot be read twice.
     */
    fun offer(intent: Intent?, notify: Boolean) {
        val uris = extract(intent) ?: return
        synchronized(lock) {
            deleteCopies()
            pending = Share(++generation, uris)
            announced = false
        }
        if (notify) channel.invokeMethod("arrived", null)
    }

    private fun extract(intent: Intent?): List<Uri>? {
        if (intent == null) return null
        val action = intent.action
        if (action != Intent.ACTION_SEND && action != Intent.ACTION_SEND_MULTIPLE) return null
        if (intent.type?.lowercase() != PDF) return null
        // Android hands the original intent back when the app is brought up from Recents or the
        // process is recreated; without its share it is only a launch.
        val fresh = (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0
        val uris = if (fresh) readStreams(intent, action) else null
        intent.action = null
        intent.removeExtra(Intent.EXTRA_STREAM)
        intent.clipData = null
        return uris
    }

    @Suppress("DEPRECATION")
    private fun readStreams(intent: Intent, action: String): List<Uri>? {
        val streams: List<*> =
            try {
                if (action == Intent.ACTION_SEND) {
                    listOf(intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM))
                } else {
                    intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
                }
            } catch (_: Exception) {
                return null
            }
        if (streams.isEmpty() || streams.size > MAX_FILES) return null
        val uris = streams.filterIsInstance<Uri>()
        return if (uris.size == streams.size && uris.all { isGranted(it) }) uris else null
    }

    /** A `content:` address of another app: never `file:`, never one of this package's own. */
    private fun isGranted(uri: Uri): Boolean {
        if (uri.scheme != ContentResolver.SCHEME_CONTENT) return false
        // A multi-user address reads `content://<user id>@<authority>/...`.
        val authority = uri.authority?.substringAfterLast('@')?.lowercase() ?: return false
        val own = context.packageName.lowercase()
        return authority.isNotEmpty() && authority != own && !authority.startsWith("$own.")
    }

    /** `{generation, count}` of the share nobody was told about yet; null when there is none. */
    private fun take(): Map<String, Int>? =
        synchronized(lock) {
            val share = pending ?: return null
            if (announced) return null
            announced = true
            mapOf("generation" to share.generation, "count" to share.uris.size)
        }

    /**
     * The name, declared size and type of each file of share [generation], for the review. Only
     * what the provider says about the file is read, never its content. A size the provider does
     * not give is null, and is not trusted either way.
     */
    private fun describe(generation: Int?): List<Map<String, Any?>>? {
        val uris = synchronized(lock) { pending?.takeIf { it.generation == generation }?.uris }
            ?: return null
        return uris.mapIndexed { index, uri ->
            var name: String? = null
            var size: Long? = null
            try {
                context.contentResolver
                    .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)
                    ?.use { cursor ->
                        if (cursor.moveToFirst()) {
                            val n = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                            val s = cursor.getColumnIndex(OpenableColumns.SIZE)
                            if (n >= 0 && !cursor.isNull(n)) name = cursor.getString(n)
                            if (s >= 0 && !cursor.isNull(s)) size = cursor.getLong(s)
                        }
                    }
            } catch (_: Exception) {
                // The provider refused or failed: the file is still listed, by a generic name.
            }
            val type = try {
                context.contentResolver.getType(uri)?.lowercase()
            } catch (_: Exception) {
                null
            }
            mapOf(
                "index" to index,
                "name" to displayName(name, index),
                "type" to (type ?: PDF),
                "size" to size?.takeIf { it >= 0 },
            )
        }
    }

    /** A name safe to show and to pass on: no path, separator or control character, bounded. */
    private fun displayName(raw: String?, index: Int): String {
        val cleaned = (raw ?: "")
            .substringAfterLast('/')
            .substringAfterLast('\\')
            .filter { it.code >= 0x20 && it.code != 0x7f }
            .trim()
            .take(MAX_NAME)
        return if (cleaned.isEmpty() || cleaned == "." || cleaned == "..") "File ${index + 1}" else cleaned
    }

    /**
     * Copies file [index] of share [generation] into the private cache once and answers
     * `{path, size}`, or an error code: `gone` (a newer share or a discard), `unreadable`,
     * `too_large` or `no_space`. The copy runs off the main thread and is deleted again when the
     * share was discarded while it ran.
     */
    private fun stage(generation: Int?, index: Int?, result: MethodChannel.Result) {
        val uri = synchronized(lock) {
            val share = pending
            if (share == null || share.generation != generation || index == null) null
            else share.uris.getOrNull(index)
        }
        if (uri == null || generation == null || index == null) {
            result.error("gone", null, null)
            return
        }
        worker.execute {
            var copy: File? = null
            var failure: String? = null
            var size = 0L
            try {
                staging.mkdirs()
                if (staging.usableSpace < MIN_FREE_BYTES) {
                    failure = "no_space"
                } else {
                    val target = File(staging, "$generation-$index")
                    copy = target
                    context.contentResolver.openInputStream(uri).use { input ->
                        if (input == null) {
                            failure = "unreadable"
                        } else {
                            FileOutputStream(target).use { output ->
                                val buffer = ByteArray(BUFFER)
                                while (true) {
                                    val read = input.read(buffer)
                                    if (read < 0) break
                                    size += read
                                    if (size > MAX_BYTES) {
                                        failure = "too_large"
                                        break
                                    }
                                    output.write(buffer, 0, read)
                                }
                            }
                        }
                    }
                }
            } catch (_: Exception) {
                failure = "unreadable"
            }
            val still = synchronized(lock) { pending?.generation == generation }
            if (failure == null && !still) failure = "gone"
            if (failure != null) copy?.delete()
            val done = failure
            val path = copy?.absolutePath
            val bytes = size
            main.post {
                if (done != null) {
                    result.error(done, null, null)
                } else {
                    result.success(mapOf("path" to path, "size" to bytes))
                }
            }
        }
    }

    /** Forgets the share and deletes every copy. */
    fun discard() {
        synchronized(lock) {
            pending = null
            announced = true
            deleteCopies()
        }
    }

    private fun deleteCopies() {
        staging.listFiles()?.forEach { it.delete() }
    }

    private companion object {
        const val CHANNEL = "dev.stube.general/shared_files"
        const val PDF = "application/pdf"
        const val STAGING = "share-staging"

        /** The manifest filter and this list change together. */
        const val MAX_FILES = 20
        const val MAX_NAME = 120
        const val BUFFER = 64 * 1024
        const val MAX_BYTES = 1L shl 30
        const val MIN_FREE_BYTES = 64L shl 20
    }
}
