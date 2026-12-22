package dev.stube.photos

/*
 * The share the app is working on and the ones that arrived meanwhile (photos-share-import 4.2a).
 *
 * A second share can arrive while the first is still on screen or copying. The second is kept
 * beside the first, within a bound, and never replaces it: one active share and at most
 * [ShareHolder.maxPending] waiting, at most [ShareHolder.maxItems] items in all. Anything past that
 * is refused with a reason, so the active share's state is never overwritten. The holder is memory
 * only: a process death loses what it holds. The app's own read right on the items (see
 * [UriGrants]) is taken once per share and given back when the share ends, however it ends.
 */

/**
 * What a copy that is blocked in the provider is stopped with. [cancel] marks the copy cancelled,
 * stops the open calls registered so far (quick, never blocking) and hands every stream registered
 * so far to [closer] to be closed, once. From then on [register] hands what it is given to [closer]
 * at once and says no: a stream that arrives after the cancel (the open returned meanwhile) is never
 * read. The closing of a stream can block, so it never happens on the thread that cancels (the main
 * thread) nor under a lock: [cancel] returns once the work is handed over.
 */
class CopyControl(private val closer: java.util.concurrent.Executor = ShareClosers.default) {
    @Volatile
    var isCancelled = false
        private set
    private val held = ArrayList<Held>()

    private class Held(val closeable: java.io.Closeable, val quick: Boolean)

    fun cancel() {
        val toStop: List<Held>
        synchronized(this) {
            isCancelled = true
            toStop = held.toList()
            held.clear()
        }
        toStop.forEach { if (it.quick) closeQuietly(it.closeable) else closeSoon(closer, it.closeable) }
    }

    /**
     * Whether [closeable] is now held; false, and handed to the closer already, when the cancel
     * came first. A [quick] one only signals (it must never block) and runs in the cancel itself.
     */
    fun register(closeable: java.io.Closeable, quick: Boolean = false): Boolean {
        synchronized(this) {
            if (!isCancelled) {
                held += Held(closeable, quick)
                return true
            }
        }
        if (quick) closeQuietly(closeable) else closeSoon(closer, closeable)
        return false
    }

    /** Whether [closeable] was still held, so that closing it is the caller's; false once a cancel took it. */
    fun unregister(closeable: java.io.Closeable): Boolean =
        synchronized(this) { held.removeAll { it.closeable === closeable } }
}

/** Hands [closeable] to [closer] to be closed there; a failure to close is of no use to anyone. */
internal fun closeSoon(closer: java.util.concurrent.Executor, closeable: java.io.Closeable) {
    closer.execute { closeQuietly(closeable) }
}

internal fun closeQuietly(closeable: java.io.Closeable?) {
    try {
        closeable?.close()
    } catch (_: Exception) {
        // The cancel is what matters; a stream that will not close is abandoned.
    }
}

/**
 * The threads that close streams: a few, so a slow close costs a thread of this pool and no more.
 *
 * A close is never dropped, never made on the thread that asks for it (the main thread, for a
 * cancel) and never waits for room: the number of streams that are open or waiting to be closed is
 * bounded by [admission], taken before a provider is asked to open anything, and the queue holds
 * at least that many, so a close handed over always finds its place.
 */
object ShareClosers {
    const val THREADS = 4

    /** Streams open, or closed by nobody yet, at once: the open past it is refused as busy. */
    const val MAX_STREAMS = 16

    /**
     * A pool of [threads] closers with a queue of [capacity]. The queue cannot overflow while
     * admission holds; a close the pool nevertheless cannot take (never meant to happen) gets a
     * thread of its own, so it is made, once, and not on the caller.
     */
    fun newPool(threads: Int, capacity: Int): java.util.concurrent.ThreadPoolExecutor =
        java.util.concurrent.ThreadPoolExecutor(
            threads,
            threads,
            30,
            java.util.concurrent.TimeUnit.SECONDS,
            java.util.concurrent.ArrayBlockingQueue(capacity),
            { r -> Thread(r, "share-close").apply { isDaemon = true } },
            { r, _ -> Thread(r, "share-close-overflow").apply { isDaemon = true }.start() },
        ).apply { allowCoreThreadTimeOut(true) }

    val admission = StreamAdmission(MAX_STREAMS)

    val default: java.util.concurrent.Executor by lazy { newPool(THREADS, MAX_STREAMS) }
}

/**
 * A count of the streams that are open or waiting to be closed. [tryAcquire] says yes or no at once
 * and never waits; [release] gives a place back, never below none.
 */
class StreamAdmission(val limit: Int) {
    private val taken = java.util.concurrent.atomic.AtomicInteger()

    val outstanding: Int get() = taken.get()

    fun tryAcquire(): Boolean {
        while (true) {
            val now = taken.get()
            if (now >= limit) return false
            if (taken.compareAndSet(now, now + 1)) return true
        }
    }

    fun release() {
        while (true) {
            val now = taken.get()
            if (now <= 0) return
            if (taken.compareAndSet(now, now - 1)) return
        }
    }
}

/** One place of a [StreamAdmission], given back once whoever ends it, however often it is asked. */
internal class Place(private val admission: StreamAdmission) {
    private val given = java.util.concurrent.atomic.AtomicBoolean()
    fun release() {
        if (given.compareAndSet(false, true)) admission.release()
    }
}

/** A provider's stream that gives its place back when it is closed, whether the close works or not. */
internal class PlacedStream(stream: java.io.InputStream, private val place: Place) : java.io.FilterInputStream(stream) {
    override fun close() {
        try {
            super.close()
        } finally {
            place.release()
        }
    }
}

/** The right to open the active share's URIs, given only once Dart says the share is eligible. */
class EligibilityPermit internal constructor(
    val shareId: Long,
    items: List<IncomingMedia> = emptyList(),
    closer: java.util.concurrent.Executor = ShareClosers.default,
    unsupported: List<IncomingMedia> = emptyList(),
) {
    private val uris: Map<Int, String> = items.associate { it.index to it.uri }
    private val unsupportedUris: Map<Int, String> = unsupported.associate { it.index to it.uri }

    /** The URI of an item left out by its type, to ask its name and nothing else; never to copy. */
    fun unsupportedUriFor(forShare: Long, index: Int): String? =
        if (forShare == shareId) unsupportedUris[index] else null

    /** What stops a copy of this share that is blocked in the provider. */
    val control = CopyControl(closer)

    /** The providers that went silent in this share: asked no more until it ends. */
    val silence = SilentAuthorities()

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

/** What [ShareHolder.release] did: whether the share ended, and the waiting one it promoted. */
data class Release(val ended: Boolean, val promoted: HeldShare?)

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
class ShareHolder(
    val maxPending: Int = 1,
    val maxItems: Int = 200,
    private val closer: java.util.concurrent.Executor = ShareClosers.default,
    private val grants: UriGrants = UriGrants.None,
) {
    private var next = 1L
    private var current: HeldShare? = null
    private var permit: EligibilityPermit? = null
    private var cancelled = false
    private val waiting = ArrayList<HeldShare>()

    val active: HeldShare? @Synchronized get() = current

    val pending: List<HeldShare> @Synchronized get() = waiting.toList()

    /**
     * Takes the app's own read right on the items of [parsed], while the activity the share was sent
     * to still holds the sender's. Each [take] is paired with one end of the share: [finish], or an
     * [offer] that refuses it.
     */
    fun take(parsed: ParsedShare) {
        (parsed.items + parsed.unsupported).forEach { grants.take(it.uri) }
    }

    private fun release(parsed: ParsedShare) {
        (parsed.items + parsed.unsupported).forEach { grants.release(it.uri) }
    }

    /** Keeps [parsed] as the active share if there is none, else beside it; refuses it past the bound. */
    @Synchronized
    fun offer(parsed: ParsedShare): Offer = offered(parsed).also { if (it is Offer.Refused) release(parsed) }

    private fun offered(parsed: ParsedShare): Offer {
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

    /**
     * The permit to copy the active share [shareId]; none for a share that is not the active one and
     * none for one that was cancelled, whenever that was: a cancel is not lost because it came before
     * the eligibility check.
     */
    @Synchronized
    fun markEligible(shareId: Long): EligibilityPermit? {
        if (current?.id != shareId || cancelled) return null
        return permit ?: EligibilityPermit(shareId, current!!.parsed.items, closer, current!!.parsed.unsupported).also { permit = it }
    }

    /** The permit of the active share [shareId] if [markEligible] gave it, else none; never grants one. */
    @Synchronized
    fun permitOf(shareId: Long): EligibilityPermit? = permit?.takeIf { current?.id == shareId }

    /**
     * Cancels the active share [shareId] without ending it: whatever copy it has is stopped for good,
     * and the cancel stays until [finish], so a share cancelled before [markEligible] never gets a
     * permit. False for a share that is not the active one (unknown, waiting or finished).
     */
    @Synchronized
    fun cancel(shareId: Long): Boolean {
        if (current?.id != shareId) return false
        cancelled = true
        permit?.cancel()
        return true
    }

    /**
     * The engine that copied the active share [shareId] is gone: its copy is stopped and its permit
     * is dropped, and the share stays held, not cancelled, so the next engine that asks for it can
     * take it again (the activity was recreated). The old permit stays dead: a late end of the old
     * copy cannot touch the next one.
     */
    @Synchronized
    fun abandon(shareId: Long) {
        if (current?.id != shareId) return
        permit?.revoke()
        permit = null
    }

    /**
     * Ends [shareId] (done, cancelled or refused). Ending the active share revokes its permit and
     * promotes the oldest waiting one, which is returned; ending a waiting one removes it.
     */
    @Synchronized
    fun finish(shareId: Long): HeldShare? = end(shareId).promoted

    /**
     * Ends [shareId] like [finish], unless a copy of it is running (it has its permit and was not
     * cancelled): that share belongs to the engine that copies it, and an engine that only waited
     * for it leaves it alone. A cancelled share, whose copy was stopped, is ended, and so is one
     * whose copier went away ([abandon]). A share that is
     * not held any more (the copier ended it meanwhile) is none of the caller's to end: false.
     */
    @Synchronized
    fun release(shareId: Long): Release {
        // A share the holder no longer has was ended by whoever copied it: nothing was ended here.
        if (current?.id != shareId && waiting.none { it.id == shareId }) return Release(false, null)
        if (current?.id == shareId && permit != null && !cancelled) return Release(false, null)
        return end(shareId)
    }

    private fun end(shareId: Long): Release {
        if (current?.id == shareId) {
            val ended = current!!
            permit?.revoke()
            permit = null
            cancelled = false
            current = if (waiting.isEmpty()) null else waiting.removeAt(0)
            release(ended.parsed)
            return Release(true, current)
        }
        waiting.filter { it.id == shareId }.forEach { release(it.parsed) }
        waiting.removeAll { it.id == shareId }
        return Release(true, null)
    }
}
