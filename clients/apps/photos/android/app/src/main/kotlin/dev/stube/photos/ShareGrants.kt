package dev.stube.photos

/*
 * The app's own read right on the URIs of a share (photos-share-import 4.2, design D8 and D14).
 *
 * The sender's grant belongs to the activity the share was sent to, and ends when that activity
 * finishes. `ShareReceiverActivity` finishes at once (the app's own task is only brought to the
 * front), so while it still holds the grant it takes one that is not tied to it, and the holder
 * gives it back when the share ends, however it ends: finished, cancelled or refused. Nothing here
 * knows Android; the adapter is `ProcessGrants`.
 */

/** Takes and gives back the app's read right on one URI. */
interface UriGrants {
    /** Whether the right was taken; false for a URI that will not let it (that item is unreadable later). */
    fun take(uri: String): Boolean

    fun release(uri: String)

    object None : UriGrants {
        override fun take(uri: String) = true

        override fun release(uri: String) = Unit
    }
}

/**
 * Counts what is taken, so a URI that two shares hold is given back when the last of them ends and
 * never while one still needs it. Every take is counted, whether or not the URI let it: the share
 * gives back exactly what it took. A URI that would not let the right be taken is asked again by
 * the next take, until it has.
 */
class CountedGrants(private val inner: UriGrants) : UriGrants {
    private class Held(var count: Int, var acquired: Boolean)

    private val held = HashMap<String, Held>()

    @Synchronized
    override fun take(uri: String): Boolean {
        val entry = held.getOrPut(uri) { Held(0, false) }
        entry.count++
        if (!entry.acquired) entry.acquired = inner.take(uri)
        return entry.acquired
    }

    @Synchronized
    override fun release(uri: String) {
        val entry = held[uri] ?: return
        entry.count--
        if (entry.count <= 0) {
            held.remove(uri)
            inner.release(uri)
        }
    }
}
