package dev.stube.photos

import java.io.ByteArrayInputStream
import java.io.File
import java.io.InputStream
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * The bounds of the open and close work behind a copy (photos-share-import 4.2b): the opens that
 * can be blocked in a provider are few and a further one is refused, never queued; and the closing
 * of a slow stream never holds the thread that cancels nor a lock.
 */
class ShareCopyBoundsTest {
    @get:org.junit.Rule
    val freshBlocked = FreshBlockedProviders()

    @get:Rule
    val folder = TemporaryFolder()

    private val dir: File by lazy { folder.newFolder("batch") }

    /** Threads the tests wait on or run calls on; every wait below has a limit. */
    private val calls: ExecutorService = Executors.newCachedThreadPool { r -> Thread(r, "test-call").apply { isDaemon = true } }
    private val closer: ExecutorService = Executors.newCachedThreadPool { r -> Thread(r, "test-close").apply { isDaemon = true } }
    private val gates = CopyOnWriteArrayList<CountDownLatch>()

    @After
    fun releaseEverything() {
        gates.forEach { it.countDown() }
        calls.shutdownNow()
    }

    private fun gate(): CountDownLatch = CountDownLatch(1).also { gates += it }

    /** Blocks until [latch] opens, whatever interrupts it (a provider that ignores them); at most 30 s. */
    private fun awaitIgnoringInterrupts(latch: CountDownLatch) {
        val end = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
        while (System.nanoTime() < end) {
            try {
                if (latch.await(20, TimeUnit.MILLISECONDS)) return
            } catch (_: InterruptedException) {
                // A call that cannot be interrupted goes on waiting.
            }
        }
    }

    private class Tracked(bytes: ByteArray = ByteArray(10) { it.toByte() }, private val onClose: () -> Unit = {}) :
        ByteArrayInputStream(bytes) {
        @Volatile
        var closed = false

        @Volatile
        var closeStarted = false
        override fun close() {
            closeStarted = true
            onClose()
            closed = true
        }
    }

    /** A provider whose opens of [blocking] URIs block until [release] (or, if allowed, an interrupt). */
    private inner class Stuck(
        val release: CountDownLatch,
        private val interruptible: Boolean = false,
        private val closeGate: CountDownLatch? = null,
    ) : ShareProvider {
        val entered = Semaphore(0)
        val opens = AtomicInteger()
        val streams = CopyOnWriteArrayList<Tracked>()
        val blocking: MutableSet<String> = java.util.concurrent.ConcurrentHashMap.newKeySet()

        override fun open(uri: String, requireOriginal: Boolean): InputStream {
            opens.incrementAndGet()
            if (uri in blocking) {
                entered.release()
                if (interruptible) release.await(30, TimeUnit.SECONDS) else awaitIgnoringInterrupts(release)
            }
            return Tracked(onClose = { closeGate?.let { awaitIgnoringInterrupts(it) } }).also { streams += it }
        }
    }

    private fun freshPermit(uri: String): EligibilityPermit {
        val holder = ShareHolder(closer = closer)
        val parsed = ParsedShare(listOf(IncomingMedia(0, uri, "image/jpeg")), emptyList(), 0, null)
        val share = (holder.offer(parsed) as Offer.Active).share
        return holder.markEligible(share.id)!!
    }

    private fun copyOne(copy: ShareCopy, permit: EligibilityPermit, name: String = "item0", budget: ShareBudget = big()): Future<List<ItemOutcome>> =
        calls.submit<List<ItemOutcome>> { copy.copy(permit, dir, listOf(CopyRequest(permit.shareId, 0, name)), budget) }

    private fun big() = ShareBudget(Long.MAX_VALUE / 4, Long.MAX_VALUE / 4)

    private fun eventually(what: String, limitMs: Long = 5000, check: () -> Boolean) {
        val end = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(limitMs)
        while (System.nanoTime() < end) {
            if (check()) return
            Thread.sleep(5)
        }
        throw AssertionError("not within ${limitMs}ms: $what")
    }

    private fun <T> shortly(f: Future<T>): T = f.get(3, TimeUnit.SECONDS)

    // --- the bound on opens ---

    @Test
    fun the_bounded_opener_runs_up_to_its_bound_refuses_the_next_and_recovers() {
        val opener = BoundedOpener(2)
        val hold = gate()
        val started = CountDownLatch(2)
        repeat(2) { opener.execute { started.countDown(); awaitIgnoringInterrupts(hold) } }
        assertTrue(started.await(5, TimeUnit.SECONDS))
        assertEquals(2, opener.outstanding)

        try {
            opener.execute { }
            throw AssertionError("a third open was taken")
        } catch (_: RejectedExecutionException) {
            // refused at once, not queued
        }
        assertEquals(2, opener.outstanding)

        hold.countDown()
        eventually("the places are free again") { opener.outstanding == 0 }
        val ran = CountDownLatch(1)
        opener.execute { ran.countDown() }
        assertTrue(ran.await(5, TimeUnit.SECONDS))
    }

    @Test
    fun a_thread_that_cannot_start_is_a_refusal_and_gives_its_place_back() {
        val opener = BoundedOpener(1, newThread = { throw OutOfMemoryError("unable to create native thread") })
        try {
            opener.execute { }
            throw AssertionError("no thread, yet taken")
        } catch (_: RejectedExecutionException) {
            // refused
        }
        assertEquals(0, opener.outstanding)
    }

    @Test
    fun abandoned_opens_that_do_not_return_fill_the_bound_the_next_is_refused_promptly_and_it_recovers() {
        val created = AtomicInteger()
        val opener = BoundedOpener(2, newThread = { created.incrementAndGet(); Thread(it, "share-open").apply { isDaemon = true } })
        val release = gate()
        val provider = Stuck(release)
        val copy = ShareCopy(provider, false, opener = opener, closer = closer, blocked = BlockedProviders())

        // Two copies, each blocked in an open that ignores interrupts, each cancelled: abandoned.
        repeat(2) { n ->
            val uri = "content://p$n/x"
            provider.blocking += uri
            val permit = freshPermit(uri)
            val running = copyOne(copy, permit, "blocked$n")
            assertTrue(provider.entered.tryAcquire(5, TimeUnit.SECONDS))
            permit.cancel()
            assertEquals(listOf(ItemOutcome.Cancelled(0)), shortly(running))
        }
        assertEquals("both abandoned opens still hold a place", 2, opener.outstanding)

        // The next open has no place: refused at once as a typed outcome, with nothing left behind.
        // Another authority: the one of the abandoned opens is asked no more (design D15).
        val uri = "content://q/third"
        val permit = freshPermit(uri)
        val budget = big()
        val before = provider.opens.get()
        val out = shortly(copyOne(copy, permit, "third", budget))

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Unreadable(0, UnreadableCause.Busy)), out)
        assertEquals("no thread beyond the bound", 2, created.get())
        assertEquals("the provider was not asked", before, provider.opens.get())
        assertEquals("no budget kept", 0L, budget.spent)
        assertEquals("nothing left in the batch", emptyList<String>(), dir.list()!!.toList())
        assertTrue("the permit is still good for a later try", permit.isValid())

        // The blocked opens return: they are closed unread, the places are free, a fresh open works.
        release.countDown()
        eventually("the places are free again") { opener.outstanding == 0 }
        eventually("the late streams are closed unread") { provider.streams.size == 2 && provider.streams.all { it.closed } }
        val again = shortly(copyOne(copy, permit, "third"))
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Copied(0, 10)), again)
        assertEquals(listOf("third"), dir.list()!!.toList())
        assertEquals(0, opener.outstanding)
    }

    @Test
    fun opens_that_honour_an_interrupt_leave_no_place_taken_after_a_cancel() {
        val opener = BoundedOpener(1)
        val provider = Stuck(gate(), interruptible = true)
        val copy = ShareCopy(provider, false, opener = opener, closer = closer)
        repeat(3) { n ->
            val uri = "content://p/i$n"
            provider.blocking += uri
            val permit = freshPermit(uri)
            val running = copyOne(copy, permit, "i$n")
            assertTrue(provider.entered.tryAcquire(5, TimeUnit.SECONDS))
            permit.cancel()
            assertEquals(listOf(ItemOutcome.Cancelled(0)), shortly(running))
            eventually("the interrupted open returned") { opener.outstanding == 0 }
        }
        assertEquals(emptyList<String>(), dir.list()!!.toList())
    }

    @Test
    fun a_refusal_for_a_busy_provider_never_beats_a_cancel() {
        val opener = BoundedOpener(1)
        val release = gate()
        val provider = Stuck(release)
        val copy = ShareCopy(provider, false, opener = opener, closer = closer)
        provider.blocking += "content://p/a"
        val first = freshPermit("content://p/a")
        val running = copyOne(copy, first, "a")
        assertTrue(provider.entered.tryAcquire(5, TimeUnit.SECONDS))
        first.cancel()
        shortly(running)

        val second = freshPermit("content://p/b")
        second.cancel()
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), shortly(copyOne(copy, second, "b")))
        assertEquals(emptyList<String>(), dir.list()!!.toList())
    }

    // --- closing a slow stream ---

    @Test
    fun cancelling_a_control_does_not_wait_for_a_slow_close() {
        val closeGate = gate()
        val control = CopyControl(closer)
        val slow = Tracked(onClose = { awaitIgnoringInterrupts(closeGate) })
        val other = Tracked()
        assertTrue(control.register(slow))
        assertTrue(control.register(other))

        shortly(calls.submit { control.cancel() })

        eventually("the slow close started") { slow.closeStarted }
        assertFalse("the slow close is still pending", slow.closed)
        eventually("a slow close does not hold up the others") { other.closed }
        closeGate.countDown()
        eventually("the stream is closed in the end") { slow.closed }
    }

    @Test
    fun a_stream_registered_after_the_cancel_is_closed_without_waiting_for_it() {
        val closeGate = gate()
        val control = CopyControl(closer)
        control.cancel()
        val slow = Tracked(onClose = { awaitIgnoringInterrupts(closeGate) })

        assertFalse(shortly(calls.submit<Boolean> { control.register(slow) }))

        eventually("the slow close started") { slow.closeStarted }
        assertFalse(slow.closed)
        closeGate.countDown()
        eventually("closed in the end") { slow.closed }
    }

    @Test
    fun cancel_and_finish_return_while_a_stream_is_slow_to_close_and_the_holder_stays_usable() {
        val closeGate = gate()
        val holder = ShareHolder(closer = closer)
        val parsed = ParsedShare(listOf(IncomingMedia(0, "content://p/0", "image/jpeg")), emptyList(), 0, null)
        val first = (holder.offer(parsed) as Offer.Active).share
        val queued = (holder.offer(parsed) as Offer.Queued).share
        val permit = holder.markEligible(first.id)!!
        val slow = Tracked(onClose = { awaitIgnoringInterrupts(closeGate) })
        assertTrue(permit.control.register(slow))

        assertTrue("cancel returns", shortly(calls.submit<Boolean> { holder.cancel(first.id) }))
        eventually("the slow close started") { slow.closeStarted }

        // While that close is pending, the holder answers calls from other threads.
        assertEquals(first.id, shortly(calls.submit<Long?> { holder.active?.id }))
        assertEquals(1, shortly(calls.submit<Int> { holder.pending.size }))
        assertFalse("a cancelled share gets no permit", shortly(calls.submit<Boolean> { holder.markEligible(first.id) != null }))

        val promoted = shortly(calls.submit<HeldShare?> { holder.finish(first.id) })
        assertEquals(queued.id, promoted?.id)
        assertFalse(slow.closed)
        assertFalse("the finished share's permit is revoked", permit.isValid())
        closeGate.countDown()
        eventually("closed in the end") { slow.closed }
    }

    @Test
    fun finish_alone_returns_while_a_stream_is_slow_to_close() {
        val closeGate = gate()
        val holder = ShareHolder(closer = closer)
        val parsed = ParsedShare(listOf(IncomingMedia(0, "content://p/0", "image/jpeg")), emptyList(), 0, null)
        val share = (holder.offer(parsed) as Offer.Active).share
        val permit = holder.markEligible(share.id)!!
        val slow = Tracked(onClose = { awaitIgnoringInterrupts(closeGate) })
        permit.control.register(slow)

        assertNull(shortly(calls.submit<HeldShare?> { holder.finish(share.id) }))

        eventually("the slow close started") { slow.closeStarted }
        assertEquals(null, shortly(calls.submit<Long?> { holder.active?.id }))
        closeGate.countDown()
        eventually("closed in the end") { slow.closed }
    }

    @Test
    fun abandoning_a_call_that_has_a_result_does_not_wait_for_the_close_and_releases_the_waiter() {
        val closeGate = gate()
        val call = OpenCall(closer)
        val slow = Tracked(onClose = { awaitIgnoringInterrupts(closeGate) })
        call.run { slow }

        shortly(calls.submit { call.abandon() })

        eventually("the slow close started") { slow.closeStarted }
        assertFalse(slow.closed)
        assertNull("a waiter is released while the close is pending", shortly(calls.submit<OpenCall.Result?> { call.await() }))
        closeGate.countDown()
        eventually("closed in the end") { slow.closed }
    }

    @Test
    fun a_late_stream_of_an_abandoned_open_is_closed_off_the_opener_and_its_place_is_free_at_once() {
        val opener = BoundedOpener(1)
        val release = gate()
        val closeGate = gate()
        val provider = Stuck(release, closeGate = closeGate)
        val copy = ShareCopy(provider, false, opener = opener, closer = closer)
        provider.blocking += "content://p/0"
        val permit = freshPermit("content://p/0")
        val running = copyOne(copy, permit)
        assertTrue(provider.entered.tryAcquire(5, TimeUnit.SECONDS))
        permit.cancel()
        shortly(running)

        release.countDown()

        eventually("the late stream's close started") { provider.streams.firstOrNull()?.closeStarted == true }
        eventually("the opener is free while that close is still pending") { opener.outstanding == 0 }
        assertFalse(provider.streams.first().closed)
        closeGate.countDown()
        eventually("closed in the end") { provider.streams.first().closed }
    }

    @Test
    fun the_default_opener_of_a_copy_is_bounded_too() {
        assertTrue("a small, fixed bound", ShareCopy.MAX_OPENS in 1..16)
        val release = gate()
        val provider = Stuck(release)
        val copy = ShareCopy(provider, false, closer = closer, blocked = BlockedProviders())
        repeat(ShareCopy.MAX_OPENS) { n ->
            val uri = "content://p$n/d"
            provider.blocking += uri
            val permit = freshPermit(uri)
            val running = copyOne(copy, permit, "d$n")
            assertTrue(provider.entered.tryAcquire(5, TimeUnit.SECONDS))
            permit.cancel()
            shortly(running)
        }

        val permit = freshPermit("content://q/over")
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Unreadable(0, UnreadableCause.Busy)), shortly(copyOne(copy, permit, "over")))
        assertEquals(ShareCopy.MAX_OPENS, provider.opens.get())

        release.countDown()
        eventually("recovered") { shortly(copyOne(copy, permit, "over")) == listOf<ItemOutcome>(ItemOutcome.Copied(0, 10)) }
    }

    @Test
    fun a_cancel_releases_the_waiting_copy_even_when_every_closer_thread_is_stuck_in_a_slow_close() {
        val closeGate = gate()
        val release = gate()
        val provider = Stuck(release)
        val parsed = ParsedShare(listOf(IncomingMedia(0, "content://p/0", "image/jpeg")), emptyList(), 0, null)
        val oneCloser = java.util.concurrent.Executors.newFixedThreadPool(1) { r -> Thread(r, "one-closer").apply { isDaemon = true } }
        val holder = ShareHolder(closer = oneCloser)
        val permit = holder.markEligible((holder.offer(parsed) as Offer.Active).share.id)!!
        val stuckClose = Tracked(onClose = { awaitIgnoringInterrupts(closeGate) })
        assertTrue(permit.control.register(stuckClose))
        provider.blocking += "content://p/0"
        val running = calls.submit<List<ItemOutcome>> {
            ShareCopy(provider, false, opener = BoundedOpener(2), closer = oneCloser)
                .copy(permit, dir, listOf(CopyRequest(permit.shareId, 0, "x")), big())
        }
        assertTrue(provider.entered.tryAcquire(5, TimeUnit.SECONDS))

        permit.cancel()

        eventually("the only closer thread is in the slow close") { stuckClose.closeStarted }
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), shortly(running))
        closeGate.countDown()
    }

    @Test
    fun the_closing_after_a_cancel_or_a_finish_is_handed_to_the_closer_of_the_holder() {
        val tasks = CopyOnWriteArrayList<Runnable>()
        val holder = ShareHolder(closer = { tasks += it })
        val parsed = ParsedShare(listOf(IncomingMedia(0, "content://p/0", "image/jpeg")), emptyList(), 0, null)
        val share = (holder.offer(parsed) as Offer.Active).share
        val permit = holder.markEligible(share.id)!!
        val cancelled = Tracked()
        val finished = Tracked()
        permit.control.register(cancelled)

        holder.cancel(share.id)

        assertEquals(1, tasks.size)
        assertFalse("nothing is closed by the call itself", cancelled.closed)
        permit.control.register(finished).let { assertFalse(it) }
        assertEquals(2, tasks.size)
        tasks.forEach { it.run() }
        assertTrue(cancelled.closed)
        assertTrue(finished.closed)
    }

    @Test
    fun finish_hands_what_is_still_registered_to_the_closer_too() {
        val tasks = CopyOnWriteArrayList<Runnable>()
        val holder = ShareHolder(closer = { tasks += it })
        val parsed = ParsedShare(listOf(IncomingMedia(0, "content://p/0", "image/jpeg")), emptyList(), 0, null)
        val share = (holder.offer(parsed) as Offer.Active).share
        val permit = holder.markEligible(share.id)!!
        val stream = Tracked()
        permit.control.register(stream)

        holder.finish(share.id)

        assertEquals(1, tasks.size)
        assertFalse(stream.closed)
        tasks.single().run()
        assertTrue(stream.closed)
    }

    @Test
    fun the_channels_cancel_and_finish_answer_while_a_stream_is_slow_to_close() {
        val closeGate = gate()
        val holder = ShareHolder(closer = closer)
        val channel = ShareChannel(
            holder,
            { ShareCopy(Stuck(gate()), false, closer = closer) },
            object : ShareDescriber {
                override fun describe(uri: String): ItemMetadata? = null
            },
            { listOf(folder.root) },
            { _, _ -> },
        )
        channel.onIntent(IntentSnapshot(ShareIntake.ACTION_SEND, "image/jpeg", listOf(IntentStream("content://p/0", null)), emptyList()))
        val id = (channel.call("activeShare", emptyMap()) as ChannelReply.Ok).let { (it.value as Map<*, *>)["shareId"] as Long }
        channel.call("markEligible", mapOf("shareId" to id))
        val slow = Tracked(onClose = { awaitIgnoringInterrupts(closeGate) })
        holder.permitOf(id)!!.control.register(slow)

        assertEquals(ChannelReply.Ok(null), shortly(calls.submit<ChannelReply> { channel.call("cancel", mapOf("shareId" to id)) }))
        eventually("the slow close started") { slow.closeStarted }
        assertEquals(ChannelReply.Ok(null), shortly(calls.submit<ChannelReply> { channel.call("finish", mapOf("shareId" to id)) }))
        assertFalse(slow.closed)
        closeGate.countDown()
        eventually("closed in the end") { slow.closed }
    }
}
