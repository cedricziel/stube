package dev.stube.photos

import java.io.Closeable
import java.util.concurrent.ScheduledThreadPoolExecutor
import java.util.concurrent.TimeUnit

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
 * threads, is held until the provider returns, maybe never. An authority that holds one gets no
 * further place (its items are left out at once), so a broken provider cannot take every place from
 * the good ones.
 */
class BlockedProviders {
    private val counts = HashMap<String, Int>()

    @Synchronized
    fun isBlocked(uri: String): Boolean = (counts[ShareIntake.authorityKey(uri)] ?: 0) > 0

    @Synchronized
    private fun add(key: String) {
        counts[key] = (counts[key] ?: 0) + 1
    }

    @Synchronized
    private fun remove(key: String) {
        val left = (counts[key] ?: return) - 1
        if (left <= 0) counts.remove(key) else counts[key] = left
    }

    /** A call to [uri]'s provider: told when it is given up on, and when the provider returns from it. */
    fun call(uri: String): Call = Call(ShareIntake.authorityKey(uri))

    inner class Call internal constructor(private val key: String) {
        private var timedOut = false
        private var returned = false

        /** The call was given up on while the provider still holds it. */
        fun timedOut() {
            synchronized(this) {
                if (returned || timedOut) return
                timedOut = true
            }
            add(key)
        }

        /** The provider returned from the call, whatever it answered. */
        fun returned() {
            val release = synchronized(this) {
                returned = true
                timedOut.also { timedOut = false }
            }
            if (release) remove(key)
        }
    }

    companion object {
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

/** Runs [action] once after a delay unless the returned handle is closed first. */
interface SilenceTimer {
    fun after(delayMs: Long, action: () -> Unit): Closeable

    companion object {
        val default: SilenceTimer = object : SilenceTimer {
            private val pool = ScheduledThreadPoolExecutor(1) { r ->
                Thread(r, "share-silence").apply { isDaemon = true }
            }.apply { removeOnCancelPolicy = true }

            override fun after(delayMs: Long, action: () -> Unit): Closeable {
                val task = pool.schedule({ action() }, delayMs, TimeUnit.MILLISECONDS)
                return Closeable { task.cancel(false) }
            }
        }
    }
}
