package dev.stube.general

import android.app.Activity
import android.content.Intent
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel

/**
 * The system document picker for a hosted page's file input (mobile-apps 25.7).
 *
 * One `ACTION_OPEN_DOCUMENT` request at a time. The person picks the files; Android then grants this
 * app read access to exactly those `content:` URIs until the app process ends. Nothing here asks
 * for a storage permission, takes a persistable grant, writes, captures from a camera or logs a
 * URI, name or type. Dart decides whether a request is allowed and what it may ask for.
 */
class DocumentPicker(private val activity: Activity, messenger: BinaryMessenger) :
    MethodChannel.MethodCallHandler {

    private var pending: MethodChannel.Result? = null

    init {
        MethodChannel(messenger, CHANNEL).setMethodCallHandler(this)
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        if (call.method != "pick") {
            result.notImplemented()
            return
        }
        if (pending != null) {
            result.error("busy", null, null)
            return
        }
        val multiple = call.argument<Boolean>("multiple") == true
        val types = call.argument<List<String>>("mimeTypes").orEmpty()
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "*/*"
            if (types.isNotEmpty()) putExtra(Intent.EXTRA_MIME_TYPES, types.toTypedArray())
            putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple)
        }
        pending = result
        try {
            activity.startActivityForResult(intent, REQUEST_CODE)
        } catch (_: Exception) {
            pending = null
            result.error("unavailable", null, null)
        }
    }

    /** Answers the open request; false when [requestCode] is not this picker's. */
    fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?): Boolean {
        if (requestCode != REQUEST_CODE) return false
        val result = pending ?: return true
        pending = null
        val uris = mutableListOf<String>()
        if (resultCode == Activity.RESULT_OK && data != null) {
            val clip = data.clipData
            if (clip != null) {
                for (i in 0 until clip.itemCount) clip.getItemAt(i).uri?.let { uris.add(it.toString()) }
            } else {
                data.data?.let { uris.add(it.toString()) }
            }
        }
        result.success(uris.filter { it.startsWith("content://") })
        return true
    }

    private companion object {
        const val CHANNEL = "dev.stube.general/document_picker"
        const val REQUEST_CODE = 0x5B01
    }
}
