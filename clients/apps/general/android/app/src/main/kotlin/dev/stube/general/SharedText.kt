package dev.stube.general

import android.content.Intent
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel

/**
 * What another app hands to Stube Hub to review: text shared with the system Share sheet
 * (mobile-apps 26.1b) and the app's own link `dev.stube.general:/open?url=<encoded web URL>`
 * (26.1c). Both end in the same place, a text Dart shows for the person to check.
 *
 * Only a plain `ACTION_SEND` of `text/plain`, or an `ACTION_VIEW` whose scheme is exactly
 * `dev.stube.general`, with no authority and the path `/open`, counts. Anything else is not
 * touched. A link is handed over as the whole address, uncut and unparsed: Dart reads its query
 * strictly, and an address longer than any link Dart accepts is dropped here, never shortened.
 * The caller is not known and is not trusted; this class never asks who it is. The text waits
 * here, in memory, for one `take`, which also forgets it, so nothing is delivered twice and
 * nothing is written to disk. This class never starts an activity, reads a stream, a clip or a
 * file, or writes a log line: the text may be a private address.
 */
class SharedText(messenger: BinaryMessenger) : MethodChannel.MethodCallHandler {
    private val channel = MethodChannel(messenger, CHANNEL)
    private var pending: String? = null

    init {
        channel.setMethodCallHandler(this)
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        if (call.method != "take") {
            result.notImplemented()
            return
        }
        val text = pending
        pending = null
        result.success(text)
    }

    /**
     * Keeps the text of [intent] when it is a fresh share or link, and tells Dart when [notify]
     * is set (the app was already running). A newer one replaces an older one that was not taken.
     * What was read is removed from [intent], so the same intent cannot be read twice and the
     * engine cannot route it.
     */
    fun offer(intent: Intent?, notify: Boolean) {
        val text = extract(intent) ?: return
        pending = text
        if (notify) channel.invokeMethod("arrived", null)
    }

    private fun extract(intent: Intent?): String? {
        if (intent == null) return null
        // Android hands the original intent back when the app is brought up from Recents or the
        // process is recreated; without its share or link it is only a launch.
        val fresh = (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0
        val text: String?
        if (intent.action == Intent.ACTION_SEND && intent.type == "text/plain") {
            text = if (fresh) readText(intent) else null
            intent.action = null
            intent.removeExtra(Intent.EXTRA_TEXT)
        } else if (isOpenLink(intent)) {
            text = if (fresh) intent.dataString?.takeIf { it.length <= MAX_LINK_LENGTH } else null
            intent.action = null
            intent.data = null
        } else {
            return null
        }
        return text
    }

    private fun isOpenLink(intent: Intent): Boolean {
        val uri = intent.data ?: return false
        return intent.action == Intent.ACTION_VIEW &&
            uri.scheme == SCHEME &&
            uri.authority == null &&
            uri.path == OPEN_PATH
    }

    private fun readText(intent: Intent): String? =
        try {
            intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.let {
                when {
                    it.length > MAX_LENGTH -> OVER_LIMIT
                    it.isBlank() -> null
                    else -> it.toString()
                }
            }
        } catch (_: Exception) {
            null
        }

    private companion object {
        const val CHANNEL = "dev.stube.general/shared_text"
        const val SCHEME = "dev.stube.general"
        const val OPEN_PATH = "/open"

        /** The scheme and path, then a url of at most 2048 characters, each as `%XX` (3 each). */
        const val MAX_LINK_LENGTH = 6172

        const val MAX_LENGTH = 2048

        // Signal the length error without sending a partial address or the oversized payload.
        const val OVER_LIMIT = ""
    }
}
