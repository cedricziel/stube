package dev.stube.photos

/*
 * A provider that is slow or does not answer (photos-share-import design D15). What is bounded is
 * silence, never the total time: a provider that keeps sending bytes is never cut off.
 */

/** How long a provider may say nothing before it is given up on, in milliseconds. */
data class SilenceLimits(
    /** Its answer about an item's name, size and type. */
    val metadataMs: Long = 8_000,
    /** Its opening of an item: some providers fetch the whole cloud file in it and give no byte before. */
    val openMs: Long = 60_000,
    /** Between one read of an item's bytes and the next. */
    val readMs: Long = 30_000,
)

/**
 * The calls given up on in a provider that have not returned, by authority, for the whole process.
 * The platform cannot interrupt a blocked call: its thread, and so its place on the bounded set of
 * threads, is held until the provider returns, maybe never. An authority whose call went silent
 * gets no further place (its items are left out at once), so a broken provider cannot take every
 * place from the good ones. A call that was only cancelled (a share ended while it was in flight)
 * says nothing of the provider: one is let to stand, so the next share is not turned away from a
 * library that was merely busy, and a second one stops it, since four cancels must not use up the
 * places either.
 */
class BlockedProviders {
    private val silent = HashMap<String, Int>()
    private val cancelled = HashMap<String, Int>()

    @Synchronized
    fun isBlocked(uri: String): Boolean {
        val key = ShareIntake.authorityKey(uri)
        return (silent[key] ?: 0) > 0 || (cancelled[key] ?: 0) >= MAX_CANCELLED
    }

    /** How many abandoned calls of [uri]'s authority have not returned, of either kind. */
    @Synchronized
    fun held(uri: String): Int {
        val key = ShareIntake.authorityKey(uri)
        return (silent[key] ?: 0) + (cancelled[key] ?: 0)
    }

    /** Forgets every call: the tests that share the process's registry start and end with none. */
    @Synchronized
    internal fun resetForTests() {
        silent.clear()
        cancelled.clear()
    }

    private fun add(counts: HashMap<String, Int>, key: String) {
        counts[key] = (counts[key] ?: 0) + 1
    }

    private fun remove(counts: HashMap<String, Int>, key: String) {
        val left = (counts[key] ?: return) - 1
        if (left <= 0) counts.remove(key) else counts[key] = left
    }

    /** A call to [uri]'s provider: told when it is given up on, and when the provider returns from it. */
    fun call(uri: String): Call = Call(ShareIntake.authorityKey(uri))

    private enum class Left { Silent, Cancelled }

    /**
     * A call to a provider. Its state and the count move under one lock, so a return that comes
     * between the giving up and the counting is never lost: whichever comes first, the count ends
     * where it started.
     */
    inner class Call internal constructor(private val key: String) {
        private var left: Left? = null
        private var returned = false

        /** The call stayed silent past its limit and was given up on while the provider may still hold it. */
        fun timedOut() = synchronized(this@BlockedProviders) {
            if (returned || left == Left.Silent) return
            if (left == Left.Cancelled) remove(cancelled, key)
            left = Left.Silent
            add(silent, key)
        }

        /** The call was cancelled while the provider may still hold it: no sign of a broken provider. */
        fun cancelled() = synchronized(this@BlockedProviders) {
            if (returned || left != null) return
            left = Left.Cancelled
            add(cancelled, key)
        }

        /** The provider returned from the call, whatever it answered. */
        fun returned() = synchronized(this@BlockedProviders) {
            returned = true
            when (left) {
                Left.Silent -> remove(silent, key)
                Left.Cancelled -> remove(cancelled, key)
                null -> Unit
            }
            left = null
        }
    }

    companion object {
        /** The cancelled calls of one authority that are let to stand: from this many on it gets no place. */
        const val MAX_CANCELLED = 2

        /** The process's: the threads it guards are the process's too. */
        val process = BlockedProviders()
    }
}

/** The authorities of one share that went silent: asked no more for the rest of that share. */
class SilentAuthorities {
    private val silent = HashSet<String>()
    private val copies = HashMap<String, Int>()

    @Synchronized
    fun isSilent(uri: String): Boolean = ShareIntake.authorityKey(uri) in silent

    /** One silent read of a name, size and type ends the asking. */
    @Synchronized
    fun metadataSilent(uri: String) {
        silent += ShareIntake.authorityKey(uri)
    }

    /** Two silent copies in a row end it; a copy that came through starts the count over ([heard]). */
    @Synchronized
    fun copySilent(uri: String) {
        val key = ShareIntake.authorityKey(uri)
        val n = (copies[key] ?: 0) + 1
        copies[key] = n
        if (n >= COPIES_IN_A_ROW) silent += key
    }

    @Synchronized
    fun heard(uri: String) {
        copies.remove(ShareIntake.authorityKey(uri))
    }

    companion object {
        const val COPIES_IN_A_ROW = 2
    }
}
