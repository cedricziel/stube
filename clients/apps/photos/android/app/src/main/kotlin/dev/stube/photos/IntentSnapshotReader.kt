package dev.stube.photos

/*
 * Reading a share intent into an [IntentSnapshot] (photos-share-import 4.2b).
 *
 * The Android `Intent` is behind [IntentSource], so what happens when a sender's extras are of the
 * wrong type, unreadable or missing is a pure-JVM test, not a guess. Nothing here asks a content
 * provider anything.
 */

/**
 * The questions the share intake asks of an intent. The answers are the platform's raw ones: any
 * call may throw (a bundle that cannot be unparcelled), answer null (a typed getter that refuses a
 * wrong type) or answer a value of the wrong type; [IntentSnapshotReader] decides what that means.
 */
interface IntentSource {
    fun action(): String?
    fun type(): String?

    /** The `EXTRA_STREAM` of an `ACTION_SEND`, as the platform returns it. */
    fun streamExtra(): Any?

    /** The `EXTRA_STREAM` list of an `ACTION_SEND_MULTIPLE`, as the platform returns it. */
    fun streamExtras(): List<*>?

    /** The URI of each `ClipData` item (null for an item without one); null without a clip. */
    fun clipUris(): List<String?>?

    /** The text of [value] if it is a URI, else null: the one place that knows the platform's `Uri`. */
    fun uriText(value: Any?): String?
}

object IntentSnapshotReader {
    /**
     * The snapshot of a share intent, or null for any other intent. A share whose extras cannot be
     * read is a share with nothing in it (refused as `empty`), never an exception; a part that
     * cannot be read never hides one that can, so a valid `ClipData` still carries the URIs when the
     * typed `EXTRA_STREAM` getter answers null, throws or answers the wrong type.
     */
    fun read(source: IntentSource): IntentSnapshot? {
        val action = attempt { source.action() } ?: return null
        if (action != ShareIntake.ACTION_SEND && action != ShareIntake.ACTION_SEND_MULTIPLE) return null
        val type = attempt { source.type() }
        val extras = attempt {
            if (action == ShareIntake.ACTION_SEND) {
                listOfNotNull(source.uriText(source.streamExtra()))
            } else {
                source.streamExtras().orEmpty().mapNotNull { source.uriText(it) }
            }
        }.orEmpty()
        val clip = attempt { source.clipUris() }.orEmpty()
        return IntentSnapshot(
            action,
            type,
            extras.map { IntentStream(it, null) },
            clip.map { IntentStream(it, null) },
        )
    }

    private inline fun <T> attempt(read: () -> T): T? = try {
        read()
    } catch (e: Exception) {
        null
    }
}
