package dev.stube.photos

import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * The streams that are open or waiting to be closed are few (photos-share-import 4.2b): a further
 * open is refused as `busy` before the provider is asked, a close is never dropped nor made on the
 * calling thread, and the places come back as the closes finish.
 */
class ShareClosersTest {
    @get:org.junit.Rule
    val freshBlocked = FreshBlockedProviders()

    @get:Rule
    val folder = TemporaryFolder()

    private val dir: File by lazy { folder.newFolder("batch") }
    private val calls: ExecutorService = Executors.newCachedThreadPool { r -> Thread(r, "test-call").apply { isDaemon = true } }
    private val gates = CopyOnWriteArrayList<CountDownLatch>()
    private val pools = CopyOnWriteArrayList<ThreadPoolExecutor>()

    @After
    fun tidy() {
        gates.forEach { it.countDown() }
        calls.shutdownNow()
        pools.forEach { it.shutdownNow() }
    }

    private fun gate() = CountDownLatch(1).also { gates += it }

    private fun pool(threads: Int, capacity: Int) = ShareClosers.newPool(threads, capacity).also { pools += it }

    private fun awaitIgnoringInterrupts(latch: CountDownLatch) {
        val end = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
        while (System.nanoTime() < end) {
            try {
                if (latch.await(20, TimeUnit.MILLISECONDS)) return
            } catch (_: InterruptedException) {
                // A close that cannot be interrupted goes on.
            }
        }
    }

    private fun eventually(what: String, check: () -> Boolean) {
        val end = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (System.nanoTime() < end) {
            if (check()) return
            Thread.sleep(5)
        }
        throw AssertionError("not within 5 s: $what")
    }

    /** A stream whose read blocks until its close starts, and whose close waits for [closeGate]. */
    private class Held(private val closeGate: CountDownLatch?, private val wait: (CountDownLatch) -> Unit) : InputStream() {
        val closes = AtomicInteger()
        val closedOn = CopyOnWriteArrayList<Thread>()
        private val readEnds = CountDownLatch(1)

        /** Ends the read that is blocked, as a provider that fails its reads once it is cancelled does. */
        fun failRead() = readEnds.countDown()

        override fun read(): Int = throw UnsupportedOperationException()

        override fun read(b: ByteArray, off: Int, len: Int): Int {
            readEnds.await(30, TimeUnit.SECONDS)
            throw IOException("closed")
        }

        override fun close() {
            closes.incrementAndGet()
            closedOn += Thread.currentThread()
            closeGate?.let(wait)
        }
    }

    private inner class Provider(private val closeGate: CountDownLatch?) : ShareProvider {
        val opens = AtomicInteger()
        val streams = CopyOnWriteArrayList<Held>()
        var plain = false
        override fun open(uri: String, requireOriginal: Boolean): InputStream {
            opens.incrementAndGet()
            if (uri.endsWith("/gone")) throw FileNotFoundException(uri)
            if (plain) return java.io.ByteArrayInputStream(ByteArray(10))
            return Held(closeGate, ::awaitIgnoringInterrupts).also { streams += it }
        }
    }

    /** A permit whose cancel hands the closes to [closer], as the holder of the app does. */
    private fun permit(uri: String, closer: java.util.concurrent.Executor = pool(1, 1)): EligibilityPermit {
        val holder = ShareHolder(closer = closer)
        val share = (holder.offer(ParsedShare(listOf(IncomingMedia(0, uri, "image/jpeg")), emptyList(), 0, null)) as Offer.Active).share
        return holder.markEligible(share.id)!!
    }

    private fun copyOf(copy: ShareCopy, permit: EligibilityPermit, name: String = "s"): Future<List<ItemOutcome>> =
        calls.submit<List<ItemOutcome>> {
            copy.copy(permit, dir, listOf(CopyRequest(permit.shareId, 0, name)), ShareBudget(1 shl 30, 1 shl 30))
        }

    // ---- the pool ----

    @Test
    fun the_default_closers_have_a_bounded_queue_that_the_admission_limit_fits_in() {
        val default = ShareClosers.default as ThreadPoolExecutor

        assertEquals(ShareClosers.THREADS, default.maximumPoolSize)
        assertTrue("bounded", default.queue.remainingCapacity() < Int.MAX_VALUE / 2)
        assertTrue(
            "the streams admitted fit the queue",
            ShareClosers.admission.limit <= default.queue.remainingCapacity() + default.queue.size,
        )
    }

    @Test
    fun a_close_the_pool_cannot_take_is_still_made_once_and_never_on_the_calling_thread() {
        val pool = pool(threads = 1, capacity = 1)
        val hold = gate()
        val ran = CopyOnWriteArrayList<Pair<Int, Thread>>()
        val caller = Thread.currentThread()
        repeat(4) { n -> closeSoon(pool, java.io.Closeable { ran += n to Thread.currentThread(); awaitIgnoringInterrupts(hold) }) }

        hold.countDown()

        eventually("every close ran") { ran.size == 4 }
        assertEquals(listOf(0, 1, 2, 3), ran.map { it.first }.sorted())
        assertTrue("none on the calling thread", ran.none { it.second === caller })
    }

    // ---- the admission ----

    @Test
    fun the_admission_counts_up_to_its_limit_and_gives_places_back() {
        val admission = StreamAdmission(2)

        assertTrue(admission.tryAcquire())
        assertTrue(admission.tryAcquire())
        assertFalse(admission.tryAcquire())
        assertEquals(2, admission.outstanding)
        admission.release()
        assertEquals(1, admission.outstanding)
        assertTrue(admission.tryAcquire())
    }

    @Test
    fun a_release_that_was_never_taken_does_not_make_room_past_the_limit() {
        val admission = StreamAdmission(1)

        admission.release()
        admission.release()

        assertEquals(0, admission.outstanding)
        assertTrue(admission.tryAcquire())
        assertFalse(admission.tryAcquire())
    }

    @Test
    fun a_stream_closed_twice_gives_its_place_back_once() {
        val admission = StreamAdmission(2)
        assertTrue(admission.tryAcquire())
        assertTrue(admission.tryAcquire())
        val stream = PlacedStream(java.io.ByteArrayInputStream(ByteArray(1)), Place(admission))

        stream.close()
        stream.close()

        assertEquals("the other stream still has its place", 1, admission.outstanding)
    }

    @Test
    fun a_stream_whose_close_fails_still_gives_its_place_back() {
        val admission = StreamAdmission(1)
        assertTrue(admission.tryAcquire())
        val failing = object : java.io.ByteArrayInputStream(ByteArray(1)) {
            override fun close() = throw IOException("close")
        }

        try {
            PlacedStream(failing, Place(admission)).close()
        } catch (_: IOException) {
            // The close failed; the place is back all the same.
        }

        assertEquals(0, admission.outstanding)
    }

    @Test
    fun a_result_the_waiter_took_is_closed_by_the_waiter_only_never_by_a_later_abandon() {
        val closer = pool(1, 2)
        val stream = Held(null) { }
        val call = OpenCall(closer)
        assertTrue(call.run { stream })

        val result = call.await()!!
        call.abandon()

        Thread.sleep(100)
        assertEquals("the waiter owns what it took", 0, stream.closes.get())
        assertEquals(stream, result.stream)
    }

    @Test
    fun a_result_nobody_took_is_closed_once_by_the_abandon() {
        val closer = pool(1, 2)
        val stream = Held(null) { }
        val call = OpenCall(closer)
        call.run { stream }

        call.abandon()
        call.abandon()

        eventually("closed") { stream.closes.get() == 1 }
        Thread.sleep(100)
        assertEquals(1, stream.closes.get())
        assertEquals(null, call.await())
    }

    @Test
    fun an_open_that_began_after_the_abandon_is_never_asked_and_says_so() {
        val call = OpenCall(pool(1, 2))
        call.abandon()

        assertFalse(call.run { throw AssertionError("asked") })
    }

    // ---- the whole path ----

    @Test
    fun saturated_closes_refuse_the_next_open_before_the_provider_then_everything_closes_once_and_it_recovers() {
        val limit = 3
        val closeGate = gate()
        val provider = Provider(closeGate)
        val admission = StreamAdmission(limit)
        val closer = pool(threads = 2, capacity = limit)
        val copy = ShareCopy(provider, false, closer = closer, admission = admission)
        val permits = (0 until limit).map { permit("content://p/$it", closer) }
        val running = permits.mapIndexed { i, p -> copyOf(copy, p, "s$i") }
        eventually("every open returned") { provider.streams.size == limit }
        // Every read is blocked; the cancel hands each close to the closers, where each one blocks.
        permits.forEach { it.cancel() }
        provider.streams.forEach { it.failRead() }
        running.forEach { assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), it.get(5, TimeUnit.SECONDS)) }
        eventually("both closer threads are inside a close ${provider.streams.map { it.closes.get() }}") { provider.streams.count { it.closes.get() > 0 } == 2 }
        assertEquals("the third waits in the queue", limit, admission.outstanding)

        val refused = copyOf(copy, permit("content://p/extra", closer), "extra").get(2, TimeUnit.SECONDS)

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Unreadable(0, UnreadableCause.Busy)), refused)
        assertEquals("no provider call for the refused one", limit, provider.opens.get())
        assertTrue("nothing was closed on a calling thread", provider.streams.flatMap { it.closedOn }.none { it.name == "test-call" })
        assertEquals("no close is dropped or made twice so far", 2, provider.streams.sumOf { it.closes.get() })

        closeGate.countDown()

        eventually("every stream closed") { provider.streams.all { it.closes.get() == 1 } }
        eventually("every place is back") { admission.outstanding == 0 }
        assertTrue(provider.streams.flatMap { it.closedOn }.all { it.name == "share-close" })
        provider.plain = true
        val again = copyOf(copy, permit("content://p/again", closer), "again").get(5, TimeUnit.SECONDS)
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Copied(0, 10)), again)
        eventually("the new stream is closed and its place back") { admission.outstanding == 0 }
    }

    @Test
    fun a_copy_that_finishes_gives_its_place_back_once_its_stream_is_closed() {
        val provider = Provider(null).also { it.plain = true }
        val admission = StreamAdmission(1)
        val copy = ShareCopy(provider, false, closer = pool(1, 1), admission = admission)

        repeat(3) { n ->
            assertEquals(listOf<ItemOutcome>(ItemOutcome.Copied(0, 10)), copy.copy(permit("content://p/$n"), dir, listOf(CopyRequest(1, 0, "s$n")), ShareBudget(1000, 1000)))
            eventually("the stream is closed and its place back") { admission.outstanding == 0 }
        }
    }

    @Test
    fun a_copy_that_finishes_returns_while_its_close_blocks_and_the_close_is_made_by_a_closer() {
        val closeGate = gate()
        val closed = CopyOnWriteArrayList<Thread>()
        val admission = StreamAdmission(2)
        val provider = object : ShareProvider {
            override fun open(uri: String, requireOriginal: Boolean): InputStream = object : java.io.ByteArrayInputStream(ByteArray(10)) {
                override fun close() {
                    closed += Thread.currentThread()
                    awaitIgnoringInterrupts(closeGate)
                }
            }
        }
        val closer = pool(1, 2)
        val copy = ShareCopy(provider, false, closer = closer, admission = admission)

        val outcome = copyOf(copy, permit("content://p/0", closer)).get(3, TimeUnit.SECONDS)

        assertEquals("the copy does not wait for the close", listOf<ItemOutcome>(ItemOutcome.Copied(0, 10)), outcome)
        eventually("the close started") { closed.size == 1 }
        assertEquals("share-close", closed.single().name)
        assertEquals("the place is held until the close ends", 1, admission.outstanding)
        closeGate.countDown()
        eventually("its place is back") { admission.outstanding == 0 }
        assertEquals(1, closed.size)
    }

    @Test
    fun an_open_that_fails_gives_its_place_back() {
        val provider = Provider(null)
        val admission = StreamAdmission(1)
        val copy = ShareCopy(provider, false, closer = pool(1, 1), admission = admission)

        repeat(3) { n ->
            val outcome = copy.copy(permit("content://p/gone"), dir, listOf(CopyRequest(1, 0, "g$n")), ShareBudget(1000, 1000))
            assertEquals(listOf<ItemOutcome>(ItemOutcome.Unreadable(0, UnreadableCause.Missing)), outcome)
            assertEquals(0, admission.outstanding)
        }
    }

    @Test
    fun an_open_the_opener_refuses_gives_its_place_back_and_is_busy() {
        val provider = Provider(null)
        val admission = StreamAdmission(1)
        val copy = ShareCopy(provider, false, opener = BoundedOpener(0), closer = pool(1, 1), admission = admission)

        val outcome = copy.copy(permit("content://p/0"), dir, listOf(CopyRequest(1, 0, "s")), ShareBudget(1000, 1000))

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Unreadable(0, UnreadableCause.Busy)), outcome)
        assertEquals(0, admission.outstanding)
        assertEquals(0, provider.opens.get())
    }

    @Test
    fun an_open_cancelled_before_its_thread_began_asks_nothing_and_gives_its_place_back() {
        val queued = java.util.concurrent.LinkedBlockingQueue<Runnable>()
        val provider = Provider(null)
        val admission = StreamAdmission(1)
        val copy = ShareCopy(provider, false, opener = { queued.add(it) }, closer = pool(1, 1), admission = admission)
        val permit = permit("content://p/0")
        val running = copyOf(copy, permit)
        val task = queued.poll(5, TimeUnit.SECONDS)!!
        assertEquals("the place is taken before the provider is asked", 1, admission.outstanding)

        permit.cancel()
        task.run()

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), running.get(5, TimeUnit.SECONDS))
        assertEquals("the provider was never asked", 0, provider.opens.get())
        assertEquals(0, admission.outstanding)
    }

    @Test
    fun a_stream_that_arrives_after_the_cancel_is_closed_by_the_closers_and_gives_its_place_back() {
        val release = gate()
        val admission = StreamAdmission(1)
        val late = Held(null) { }
        val entered = gate()
        val provider = object : ShareProvider {
            override fun open(uri: String, requireOriginal: Boolean): InputStream {
                entered.countDown()
                awaitIgnoringInterrupts(release)
                return late
            }
        }
        val copy = ShareCopy(provider, false, closer = pool(1, 1), admission = admission)
        val permit = permit("content://p/0")
        val running = copyOf(copy, permit)
        assertTrue("the provider is inside the open", entered.await(5, TimeUnit.SECONDS))
        assertEquals(1, admission.outstanding)

        permit.cancel()
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), running.get(5, TimeUnit.SECONDS))
        assertEquals("the place stays taken while the provider holds the open", 1, admission.outstanding)
        release.countDown()

        eventually("the late stream was closed") { late.closes.get() == 1 }
        eventually("its place is back") { admission.outstanding == 0 }
        assertEquals("share-close", late.closedOn.single().name)
        assertNotEquals("test-call", late.closedOn.single().name)
    }
}
