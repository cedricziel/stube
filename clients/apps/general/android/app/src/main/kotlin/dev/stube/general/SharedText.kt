package dev.stube.general

import android.content.Intent
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel

/**
 * Text another app shares to Stube Hub with the system Share sheet (mobile-apps 26.1b).
 *
 * Only a plain `ACTION_SEND` of `text/plain` counts. The text waits here, in memory, for one
 * `take`, which also forgets it, so nothing is delivered twice and nothing is written to disk.
 * This class never starts an activity, reads a stream, a clip or a file, or writes a log line: the
 * text may be a private address. Dart decides whether it is a link the person may open.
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
     * Keeps the text of [intent] when it is a fresh share, and tells Dart when [notify] is set
     * (the app was already running). A newer share replaces an older one that was not taken.
     * The share is removed from [intent], so the same intent cannot be read twice.
     */
    fun offer(intent: Intent?, notify: Boolean) {
        val text = extract(intent) ?: return
        pending = text
        if (notify) channel.invokeMethod("arrived", null)
    }

    private fun extract(intent: Intent?): String? {
        if (intent == null) return null
        val fresh = (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0
        val shared = intent.action == Intent.ACTION_SEND && intent.type == "text/plain"
        val text = if (fresh && shared) readText(intent) else null
        if (shared) {
            // Android hands the original intent back when the app is brought up from Recents or
            // the process is recreated; without its share it is only a launch.
            intent.action = null
            intent.removeExtra(Intent.EXTRA_TEXT)
        }
        return text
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

        const val MAX_LENGTH = 2048

        // Signal the length error without sending a partial address or the oversized payload.
        const val OVER_LIMIT = ""
    }
}
