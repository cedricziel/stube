package dev.stube.general

import android.content.Intent
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel

/**
 * What another app hands to Stube Hub to review: text shared with the system Share sheet
 * (mobile-apps 26.1b), the app's own link `dev.stube.general:/open?url=<encoded web URL>`
 * (26.1c) and a Files folder or file link tapped on the app-link domain (26.1e). All end in the
 * same place, a text Dart shows for the person to check.
 *
 * Only a plain `ACTION_SEND` of `text/plain`, an `ACTION_VIEW` whose scheme is exactly
 * `dev.stube.general`, with no authority and the path `/open`, or an `ACTION_VIEW` of an
 * `https` address on [appLinkDomain] under `/app/files/file/` or `/app/files/folder/`, counts.
 * Anything else is not touched, including every other path of the same domain: the manifest
 * filter is not relied on, because an app can send an explicit intent to this activity. A link
 * is handed over as the whole address, uncut and unparsed: Dart reads it strictly, and an
 * address longer than any link Dart accepts is dropped here (the scheme link) or handed over as
 * empty text, the length error of a share (a web link), never shortened.
 * The caller is not known and is not trusted; this class never asks who it is. The text waits
 * here, in memory, for one `take`, which also forgets it, so nothing is delivered twice and
 * nothing is written to disk. This class never starts an activity, reads a stream, a clip or a
 * file, or writes a log line: the text may be a private address.
 */
class SharedText(
    messenger: BinaryMessenger,
    private val appLinkDomain: String?,
) : MethodChannel.MethodCallHandler {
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
        } else if (isFilesLink(intent)) {
            text = if (fresh) readLink(intent) else null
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

    /**
     * The address Dart reviews, a link of the app-link domain. Its query, fragment and port are
     * left to Dart's strict reading of a Files link; what is decided here is only whether this
     * address may fill the review screen at all.
     */
    private fun isFilesLink(intent: Intent): Boolean {
        if (appLinkDomain.isNullOrBlank()) return false
        val uri = intent.data ?: return false
        val path = uri.encodedPath ?: return false
        return intent.action == Intent.ACTION_VIEW &&
            uri.scheme == "https" &&
            uri.host == appLinkDomain &&
            uri.userInfo == null &&
            // Android and browsers read an address with a backslash differently.
            !(intent.dataString ?: "").contains('\\') &&
            FILES_PATHS.any { path.startsWith(it) && path.length > it.length }
    }

    private fun readLink(intent: Intent): String? =
        intent.dataString?.let { if (it.length > MAX_LENGTH) OVER_LIMIT else it }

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

        /** The paths of the manifest's web filter; the filter and this list change together. */
        val FILES_PATHS = listOf("/app/files/file/", "/app/files/folder/")

        // Signal the length error without sending a partial address or the oversized payload.
        const val OVER_LIMIT = ""
    }
}
