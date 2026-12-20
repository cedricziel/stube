package dev.stube.photos

/*
 * The share the app is working on and the ones that arrived meanwhile (photos-share-import 4.2a).
 *
 * `MainActivity` is `singleTop`, so a second share arrives in `onNewIntent` while the first is
 * still on screen or copying. The second is kept beside the first, within a bound, and never
 * replaces it: one active share and at most [ShareHolder.maxPending] waiting, at most
 * [ShareHolder.maxItems] items in all. Anything past that is refused with a reason, so the active
 * share's state is never overwritten. The holder is memory only: a process death loses what it
 * holds, and the sender's read grant is lost with the process anyway.
 */

/**
 * What a copy that is blocked in the provider is stopped with. [cancel] closes every stream and
 * open call registered so far, once, and from then on [register] closes what it is given at once
 * and says no: a stream that arrives after the cancel (the open returned meanwhile) is never read.
 */
class CopyControl {
    @Volatile
    var isCancelled = false
        private set
    private val closers = ArrayList<java.io.Closeable>()

    fun cancel() {
        val toClose: List<java.io.Closeable>
        synchronized(this) {
            isCancelled = true
            toClose = closers.toList()
            closers.clear()
        }
        toClose.forEach { closeQuietly(it) }
    }

    /** Whether [closer] is now held; false, and closed already, when the cancel came first. */
    fun register(closer: java.io.Closeable): Boolean {
        synchronized(this) {
            if (!isCancelled) {
                closers += closer
                return true
            }
        }
        closeQuietly(closer)
        return false
    }

    fun unregister(closer: java.io.Closeable) {
        synchronized(this) { closers.remove(closer) }
    }

    private fun closeQuietly(closer: java.io.Closeable) {
        try {
            closer.close()
        } catch (_: Exception) {
            // The cancel is what matters; a stream that will not close is abandoned.
        }
    }
}

/** The right to open the active share's URIs, given only once Dart says the share is eligible. */
class EligibilityPermit internal constructor(val shareId: Long, items: List<IncomingMedia> = emptyList()) {
    private val uris: Map<Int, String> = items.associate { it.index to it.uri }

    /** What stops a copy of this share that is blocked in the provider. */
    val control = CopyControl()

    /** The accepted URI of item [index] of share [forShare]; none for anything else. */
    fun uriFor(forShare: Long, index: Int): String? = if (forShare == shareId) uris[index] else null

    /** The number of items this permit may open. */
    val size: Int get() = uris.size

    @Volatile
    private var open = true
    fun isValid(): Boolean = open && !control.isCancelled

    /** Stops every copy this permit started, for good; the share stays held until it is finished. */
    fun cancel() {
        control.cancel()
    }

    internal fun revoke() {
        open = false
        control.cancel()
    }
}

data class HeldShare(val id: Long, val parsed: ParsedShare)

enum class HoldRefusal(val code: String) {
    NothingToShare("nothing_to_share"),
    TooManyShares("too_many_shares"),
    TooManyItems("too_many_items"),
}

sealed class Offer {
    data class Active(val share: HeldShare) : Offer()
    data class Queued(val share: HeldShare, val position: Int) : Offer()
    data class Refused(val reason: HoldRefusal) : Offer()
}

/**
 * One active share and up to [maxPending] waiting, [maxItems] items across all of them (two default
 * shares of the staging area's 100 items). Safe to call from the channel thread and the main thread.
 */
class ShareHolder(val maxPending: Int = 1, val maxItems: Int = 200) {
    private var next = 1L
    private var current: HeldShare? = null
    private var permit: EligibilityPermit? = null
    private val waiting = ArrayList<HeldShare>()

    val active: HeldShare? @Synchronized get() = current

    val pending: List<HeldShare> @Synchronized get() = waiting.toList()

    /** Keeps [parsed] as the active share if there is none, else beside it; refuses it past the bound. */
    @Synchronized
    fun offer(parsed: ParsedShare): Offer {
        if (parsed.refusal != null) return Offer.Refused(HoldRefusal.NothingToShare)
        val held = (current?.parsed?.items?.size ?: 0) + waiting.sumOf { it.parsed.items.size }
        if (held + parsed.items.size > maxItems) return Offer.Refused(HoldRefusal.TooManyItems)
        if (current == null) {
            return Offer.Active(HeldShare(next++, parsed).also { current = it })
        }
        if (waiting.size >= maxPending) return Offer.Refused(HoldRefusal.TooManyShares)
        val share = HeldShare(next++, parsed)
        waiting += share
        return Offer.Queued(share, waiting.size)
    }

    /** The permit to copy the active share [shareId]; none for a share that is not the active one. */
    @Synchronized
    fun markEligible(shareId: Long): EligibilityPermit? {
        if (current?.id != shareId) return null
        return permit ?: EligibilityPermit(shareId, current!!.parsed.items).also { permit = it }
    }

    /** The permit of the active share [shareId] if [markEligible] gave it, else none; never grants one. */
    @Synchronized
    fun permitOf(shareId: Long): EligibilityPermit? = permit?.takeIf { current?.id == shareId }

    /** Stops the copy of the active share [shareId] without ending the share; whether there was one. */
    @Synchronized
    fun cancel(shareId: Long): Boolean {
        val live = permit?.takeIf { current?.id == shareId } ?: return false
        live.cancel()
        return true
    }

    /**
     * Ends [shareId] (done, cancelled or refused). Ending the active share revokes its permit and
     * promotes the oldest waiting one, which is returned; ending a waiting one removes it.
     */
    @Synchronized
    fun finish(shareId: Long): HeldShare? {
        if (current?.id == shareId) {
            permit?.revoke()
            permit = null
            current = if (waiting.isEmpty()) null else waiting.removeAt(0)
            return current
        }
        waiting.removeAll { it.id == shareId }
        return null
    }
}
