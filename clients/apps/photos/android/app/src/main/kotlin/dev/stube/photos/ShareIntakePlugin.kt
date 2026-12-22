package dev.stube.photos

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.Parcelable
import android.provider.MediaStore
import android.provider.OpenableColumns
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.FileNotFoundException
import java.io.InputStream

/**
 * The Android adapters of the share intake (photos-share-import 4.2b): the Flutter channel, the
 * `Intent` and the `ContentResolver`. Everything that decides something is in the framework-free
 * [ShareChannel], [ShareIntake], [ShareHolder] and [ShareCopy], which the JVM tests cover; this file
 * only turns Android types into their plain values and back.
 *
 * The holder is the process's, not the engine's: a rotation, a new engine or a cold start finds
 * the share held. The copy runs on a worker thread and answers on the main thread; a cancel or a
 * finish is answered at once and closes the stream the worker is blocked in.
 */
class ShareIntakePlugin : FlutterPlugin, MethodChannel.MethodCallHandler {
    private var channel: MethodChannel? = null
    private var calls: ShareCalls? = null
    private var shareChannel: ShareChannel? = null
    private val main = Handler(Looper.getMainLooper())

    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        val app = binding.applicationContext
        val methods = MethodChannel(binding.binaryMessenger, CHANNEL).also { it.setMethodCallHandler(this) }
        channel = methods
        // The threads are the process's (ShareWorkers), so their bounds hold across engines; what is
        // per engine is the right to post: nothing reaches this messenger once it is detached.
        val shareCalls = ShareCalls(ShareWorkers.calls) { main.post(it) }
        calls = shareCalls
        val share = ShareChannel(
            holder,
            { ShareCopy(GuardedProvider(ContentResolverProvider(app.contentResolver, app.packageName), app.packageName), mediaLocationGranted(app)) },
            ContentResolverDescriber(app.contentResolver, app.packageName),
            { listOfNotNull(app.filesDir, app.cacheDir, app.externalCacheDir) },
            { method, args -> shareCalls.postLive { methods.invokeMethod(method, args) } },
            promote = { told -> route.announce { it.announce(told) } },
        )
        shareChannel = share
        route.attach(share)
    }

    override fun onDetachedFromEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        calls?.detach()
        shareChannel?.let {
            route.detach(it)
            it.detach()
        }
        channel?.setMethodCallHandler(null)
        channel = null
        calls = null
        shareChannel = null
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        val share = shareChannel
        val shareCalls = calls
        if (share == null || shareCalls == null) {
            result.error("detached", null, null)
            return
        }
        val args = (call.arguments as? Map<*, *>)?.entries?.associate { it.key.toString() to it.value } ?: emptyMap()
        // The calls that read from the provider wait on a bounded set of threads and are answered on
        // the main thread; every call gets one reply (ShareCalls), safe whatever went wrong.
        shareCalls.handle(share, call.method, args) { reply -> answer(result, reply) }
    }

    private fun answer(result: MethodChannel.Result, reply: ChannelReply) = when (reply) {
        is ChannelReply.Ok -> result.success(reply.value)
        is ChannelReply.Error -> result.error(reply.code, null, reply.details)
    }

    private fun mediaLocationGranted(app: Context): Boolean =
        app.checkSelfPermission(android.Manifest.permission.ACCESS_MEDIA_LOCATION) == PackageManager.PERMISSION_GRANTED

    companion object {
        const val CHANNEL = "dev.stube.photos/share_intake"

        /** The engines attached to the process, and the shares held while there is none. */
        private val route = ShareRoute<ShareChannel>()

        /** The share the process holds; it outlives an engine. */
        private val holder = ShareHolder(grants = CountedGrants(ProcessGrants))

        /**
         * Reads [intent] once, as plain values (no provider is asked), takes the app's own read
         * right on its items (the sender's ends with the activity that received it) and hands it to
         * the share intake; a share that arrives before an engine is attached waits for it. Returns
         * whether the intent was a share. Called by `ShareReceiverActivity` and nothing else.
         */
        fun deliver(intent: Intent?, ownPackage: String): Boolean {
            val snapshot = IntentReader.snapshot(intent ?: return false)?.copy(ownPackage = ownPackage) ?: return false
            holder.take(ShareIntake.parse(snapshot))
            route.deliver(snapshot)
            return true
        }
    }
}

/** An `Intent` as [IntentSnapshot]: the action, the declared type and the URIs, nothing opened. */
object IntentReader {
    /** The snapshot of a share intent, or null for any other intent (the launcher's included). */
    fun snapshot(intent: Intent): IntentSnapshot? = IntentSnapshotReader.read(AndroidIntentSource(intent))
}

/**
 * The platform answers, raw: the reader ([IntentSnapshotReader], on the JVM tests) decides what an
 * unreadable, null or wrong-typed answer means. The typed getters are the API 33 ones; before it the
 * untyped getter is read as a `Parcelable`, so a wrong type is null there too and never a cast here.
 */
private class AndroidIntentSource(private val intent: Intent) : IntentSource {
    override fun action(): String? = intent.action

    override fun type(): String? = intent.type

    override fun streamExtra(): Any? =
        if (Build.VERSION.SDK_INT >= 33) {
            intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableExtra<Parcelable>(Intent.EXTRA_STREAM)
        }

    override fun streamExtras(): List<*>? =
        if (Build.VERSION.SDK_INT >= 33) {
            intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableArrayListExtra<Parcelable>(Intent.EXTRA_STREAM)
        }

    override fun clipUris(): List<String?>? =
        intent.clipData?.let { data -> (0 until data.itemCount).map { data.getItemAt(it).uri?.toString() } }

    override fun uriText(value: Any?): String? = (value as? Uri)?.toString()
}

/** Opens shared content; `setRequireOriginal` only for a MediaStore URI under a held location grant. */
class ContentResolverProvider(private val resolver: ContentResolver, private val ownPackage: String) : ShareProvider {
    override fun open(uri: String, requireOriginal: Boolean): InputStream {
        var target = Uri.parse(uri)
        // The authority as Android reads it, which is the one the provider is looked up by.
        if (ShareIntake.isOwnAuthority(target.authority, ownPackage)) throw FileNotFoundException()
        if (requireOriginal && Build.VERSION.SDK_INT >= 29) target = MediaStore.setRequireOriginal(target)
        return resolver.openInputStream(target) ?: throw FileNotFoundException()
    }
}

/** The provider's display name, size and type of an item; null when it will not say any of them. */
class ContentResolverDescriber(private val resolver: ContentResolver, private val ownPackage: String) : ShareDescriber {
    override fun describe(uri: String): ItemMetadata? {
        val target = Uri.parse(uri)
        // An address of the app's own providers is never asked about (see GuardedProvider).
        if (ShareIntake.isOwnAuthority(target.authority, ownPackage)) return null
        // Only an item that declared no type uses the type (the channel decides); each question may
        // fail on its own, and a refusal is no answer.
        return ItemDescription.of(
            type = { resolver.getType(target) },
            row = {
                val columns = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
                resolver.query(target, columns, null, null, null)?.use { cursor ->
                    if (!cursor.moveToFirst()) return@use null
                    val name = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME).takeIf { it >= 0 }
                        ?.let { if (cursor.isNull(it)) null else cursor.getString(it) }
                    val size = cursor.getColumnIndex(OpenableColumns.SIZE).takeIf { it >= 0 }
                        ?.let { if (cursor.isNull(it)) null else cursor.getLong(it) }
                    ItemDescription.Row(name, size)
                }
            },
        )
    }
}

/**
 * The app's own read right on a URI of another app, as a grant to its own package: it does not end
 * with the activity that received the share, and ends with [release] (or a restart of the phone).
 * A URI that will not let it is the item that cannot be read; nothing else fails.
 */
object ProcessGrants : UriGrants {
    @Volatile
    private var app: Context? = null

    /** The application context, from the activity that receives a share. */
    fun attach(context: Context) {
        app = context.applicationContext
    }

    override fun take(uri: String): Boolean {
        val context = app ?: return false
        return try {
            context.grantUriPermission(context.packageName, Uri.parse(uri), Intent.FLAG_GRANT_READ_URI_PERMISSION)
            true
        } catch (e: RuntimeException) {
            false
        }
    }

    override fun release(uri: String) {
        val context = app ?: return
        try {
            context.revokeUriPermission(context.packageName, Uri.parse(uri), Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } catch (e: RuntimeException) {
            // Nothing left to give back.
        }
    }
}
