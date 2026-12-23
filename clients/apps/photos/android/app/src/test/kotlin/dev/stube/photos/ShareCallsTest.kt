package dev.stube.photos

import java.io.ByteArrayInputStream
import java.io.File
import java.io.FileNotFoundException
import java.io.InputStream
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executor
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * What stands between the Flutter channel and the dispatcher (photos-share-import 4.2b): every call
 * is answered exactly once, whatever the handler does; the threads that wait on a provider are few
 * and a further call is refused as busy; a blocked metadata read cannot starve the next share; and
 * nothing is posted to an engine that has gone.
 */
class ShareCallsTest {
    @get:org.junit.Rule
    val freshBlocked = FreshBlockedProviders()

    @get:Rule
    val folder = TemporaryFolder()

    private val root: File by lazy { folder.newFolder("staging") }
    private val batch: File by lazy { File(root, "batch").also { it.mkdirs() } }
    private val helpers: ExecutorService = Executors.newCachedThreadPool { r -> Thread(r, "test-helper").apply { isDaemon = true } }
    private val gates = CopyOnWriteArrayList<CountDownLatch>()

    @After
    fun releaseEverything() {
        gates.forEach { it.countDown() }
        helpers.shutdownNow()
    }

    private fun gate() = CountDownLatch(1).also { gates += it }

    private fun waitIgnoringInterrupts(latch: CountDownLatch) {
        val end = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
        while (System.nanoTime() < end) {
            try {
                if (latch.await(20, TimeUnit.MILLISECONDS)) return
            } catch (_: InterruptedException) {
                // a provider that ignores interrupts
            }
        }
    }

    /** The main thread: what is posted waits until the test drains it. */
    private class Main {
        val queue = LinkedBlockingQueue<Runnable>()
        fun post(r: Runnable) {
            queue.add(r)
        }

        fun drain() {
            while (true) (queue.poll() ?: return).run()
        }
    }

    private val main = Main()

    private class Provider : ShareProvider {
        val make = java.util.concurrent.ConcurrentHashMap<String, () -> InputStream>()
        val opens = AtomicInteger()
        override fun open(uri: String, requireOriginal: Boolean): InputStream {
            opens.incrementAndGet()
            return (make[uri] ?: throw FileNotFoundException(uri))()
        }
    }

    private class Describer : ShareDescriber {
        val meta = java.util.concurrent.ConcurrentHashMap<String, ItemMetadata>()
        val blocked = java.util.concurrent.ConcurrentHashMap.newKeySet<String>()
        var release: () -> Unit = {}
        val entered = java.util.concurrent.Semaphore(0)
        override fun describe(uri: String): ItemMetadata? {
            if (uri in blocked) {
                entered.release()
                release()
            }
            return meta[uri]
        }
    }

    private val provider = Provider()
    private val describer = Describer()
    private val holder = ShareHolder()
    private val pings = CopyOnWriteArrayList<Pair<String, Map<String, Any?>>>()

    private fun timeoutItem() = mapOf("index" to 0, "displayName" to "shared", "mediaType" to "", "size" to -1L, "leftOut" to "timeout")

    private fun channel(
        roots: () -> List<File> = { listOf(root) },
        copier: () -> ShareCopy = { ShareCopy(provider, false) },
        describeOpener: Executor = BoundedOpener(2),
        calls: ShareCalls? = null,
    ) = ShareChannel(
        holder,
        copier,
        describer,
        roots,
        { m, a -> calls?.postLive { pings += m to a } ?: run { pings += m to a } },
        describeOpener,
        blocked = BlockedProviders(),
    )

    private fun eventually(what: String, limitMs: Long = 5000, check: () -> Boolean) {
        val end = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(limitMs)
        while (System.nanoTime() < end) {
            main.drain()
            if (check()) return
            Thread.sleep(5)
        }
        throw AssertionError("not within ${limitMs}ms: $what")
    }

    private fun send(vararg uris: String) = IntentSnapshot(
        ShareIntake.ACTION_SEND_MULTIPLE,
        "image/jpeg",
        uris.map { IntentStream(it, null) },
        emptyList(),
    )

    private fun copyArgs(id: Long, index: Int, name: String) = mapOf<String, Any?>(
        "shareId" to id,
        "index" to index.toLong(),
        "directory" to batch.path,
        "name" to name,
        "capRoom" to 1_000_000L,
        "spaceRoom" to 1_000_000L,
        "declaredSize" to -1L,
    )

    private fun serve(uri: String, size: Int = 10) {
        provider.make[uri] = { ByteArrayInputStream(ByteArray(size) { 7 }) }
    }

    private fun arrive(channel: ShareChannel, vararg uris: String): Long {
        channel.onIntent(send(*uris))
        return ((channel.call("activeShare", emptyMap()) as ChannelReply.Ok).value as Map<*, *>)["shareId"] as Long
    }

    private fun replies() = CopyOnWriteArrayList<ChannelReply>()

    // ---- (2a) one safe reply per call ----

    @Test
    fun a_handler_that_throws_is_one_safe_error_reply_with_no_path_in_it() {
        val calls = ShareCalls(helpers, main::post)
        val ch = channel(roots = { throw SecurityException("/data/user/0/dev.stube/secret-dir denied") }, calls = calls)
        val id = arrive(ch, "content://p/0")
        ch.call("markEligible", mapOf("shareId" to id))
        serve("content://p/0")
        val out = replies()

        calls.handle(ch, "copyItem", copyArgs(id, 0, "s0")) { out += it }

        eventually("a reply") { out.isNotEmpty() }
        Thread.sleep(50)
        main.drain()
        assertEquals("exactly one reply", 1, out.size)
        assertEquals(ChannelReply.Error("internal"), out.single())
        assertFalse(out.single().toString().contains("secret"))
        assertFalse(out.single().toString().contains("/data"))
        assertEquals("nothing was opened", 0, provider.opens.get())
    }

    @Test
    fun the_channel_call_itself_never_throws_an_exception() {
        val ch = channel(roots = { throw java.io.IOException("/private/path") })
        val id = arrive(ch, "content://p/0")
        ch.call("markEligible", mapOf("shareId" to id))

        val reply = ch.call("copyItem", copyArgs(id, 0, "s0"))

        assertEquals(ChannelReply.Error("internal"), reply)
    }

    @Test
    fun an_error_in_a_worker_is_a_reply_too_and_a_fatal_one_is_rethrown_after_it() {
        val thrown = CopyOnWriteArrayList<Throwable>()
        val workers = Executor { task ->
            Thread(task, "test-worker").apply {
                isDaemon = true
                setUncaughtExceptionHandler { _, e -> thrown += e }
            }.start()
        }
        val calls = ShareCalls(workers, main::post)
        for (failure in listOf<Throwable>(NoClassDefFoundError("/secret/Class"), OutOfMemoryError("/secret/heap"))) {
            thrown.clear()
            val ch = channel(copier = { throw failure })
            val id = (ch.call("activeShare", emptyMap()) as ChannelReply.Ok).value?.let { ((it as Map<*, *>)["shareId"]) as Long }
                ?: arrive(ch, "content://p/0")
            ch.call("markEligible", mapOf("shareId" to id))
            val out = replies()

            calls.handle(ch, "copyItem", copyArgs(id, 0, "s0")) { out += it }

            eventually("a reply for $failure") { out.isNotEmpty() }
            assertEquals(ChannelReply.Error("internal"), out.single())
            assertFalse(out.single().toString().contains("secret"))
            if (failure is OutOfMemoryError) {
                eventually("the fatal error is rethrown") { thrown.isNotEmpty() }
                assertTrue(thrown.single() is OutOfMemoryError)
            } else {
                Thread.sleep(50)
                assertTrue("an ordinary error is not rethrown", thrown.isEmpty())
            }
        }
    }

    @Test
    fun a_second_reply_for_a_call_is_ignored() {
        val got = replies()
        val once = ReplyOnce { got += it }

        once.send(ChannelReply.Ok("first"))
        once.send(ChannelReply.Error("internal"))
        once.send(ChannelReply.Ok("third"))

        assertEquals(listOf<ChannelReply>(ChannelReply.Ok("first")), got.toList())
    }

    @Test
    fun a_reply_that_races_with_another_is_still_one() {
        repeat(50) {
            val count = AtomicInteger()
            val once = ReplyOnce { count.incrementAndGet() }
            val start = CountDownLatch(1)
            val done = CountDownLatch(4)
            repeat(4) {
                helpers.execute {
                    start.await()
                    once.send(ChannelReply.Ok(null))
                    done.countDown()
                }
            }
            start.countDown()
            assertTrue(done.await(5, TimeUnit.SECONDS))
            assertEquals(1, count.get())
        }
    }

    // ---- (2b) bounded workers ----

    @Test
    fun a_saturated_pool_is_refused_as_busy_at_once_and_recovers() {
        val release = gate()
        val entered = java.util.concurrent.Semaphore(0)
        val calls = ShareCalls(ShareWorkers.newPool(1, 1), main::post)
        val ch = channel(calls = calls)
        val id = arrive(ch, "content://p/0", "content://p/1", "content://p/2", "content://p/3")
        ch.call("markEligible", mapOf("shareId" to id))
        for (i in 0..3) serve("content://p/$i")
        provider.make["content://p/0"] = {
            entered.release()
            waitIgnoringInterrupts(release)
            ByteArrayInputStream(ByteArray(10))
        }
        val first = replies()
        val second = replies()
        val third = replies()

        calls.handle(ch, "copyItem", copyArgs(id, 0, "a")) { first += it }
        assertTrue(entered.tryAcquire(5, TimeUnit.SECONDS))
        calls.handle(ch, "copyItem", copyArgs(id, 1, "b")) { second += it }
        calls.handle(ch, "copyItem", copyArgs(id, 2, "c")) { third += it }

        assertEquals("refused at once, on the calling thread", listOf<ChannelReply>(ChannelReply.Error("busy")), third.toList())
        assertTrue(first.isEmpty() && second.isEmpty())

        release.countDown()
        eventually("the first two are answered") { first.size == 1 && second.size == 1 }
        assertEquals(ChannelReply.Ok(mapOf("outcome" to "copied", "size" to 10L)), first.single())
        val fourth = replies()
        calls.handle(ch, "copyItem", copyArgs(id, 3, "d")) { fourth += it }
        eventually("recovered") { fourth.isNotEmpty() }
        assertEquals(ChannelReply.Ok(mapOf("outcome" to "copied", "size" to 10L)), fourth.single())
    }

    @Test
    fun a_blocked_describe_is_answered_cancelled_after_a_cancel_and_does_not_starve_the_next_share() {
        val release = gate()
        describer.release = { waitIgnoringInterrupts(release) }
        describer.blocked += "content://a/0"
        describer.meta["content://b/0"] = ItemMetadata("B.jpg", 5)
        val calls = ShareCalls(ShareWorkers.newPool(2, 2), main::post)
        val ch = channel(describeOpener = BoundedOpener(2), calls = calls)
        val a = arrive(ch, "content://a/0")
        val bArrived = ch.onIntent(send("content://b/0"))
        ch.call("markEligible", mapOf("shareId" to a))
        val describeA = replies()
        calls.handle(ch, "describe", mapOf("shareId" to a)) { describeA += it }
        assertTrue(describer.entered.tryAcquire(5, TimeUnit.SECONDS))

        ch.call("cancel", mapOf("shareId" to a))

        eventually("describe A is answered") { describeA.isNotEmpty() }
        assertEquals(ChannelReply.Error("cancelled"), describeA.single())

        ch.call("finish", mapOf("shareId" to a))
        val b = ((ch.call("activeShare", emptyMap()) as ChannelReply.Ok).value as Map<*, *>)["shareId"] as Long
        assertTrue(b != a)
        ch.call("markEligible", mapOf("shareId" to b))
        serve("content://b/0")
        val describeB = replies()
        calls.handle(ch, "describe", mapOf("shareId" to b)) { describeB += it }
        eventually("describe B is answered while A's read is still blocked") { describeB.isNotEmpty() }
        assertEquals(
            ChannelReply.Ok(listOf(mapOf("index" to 0, "displayName" to "B.jpg", "mediaType" to "image/jpeg", "size" to 5L))),
            describeB.single(),
        )
        val copyB = replies()
        calls.handle(ch, "copyItem", copyArgs(b, 0, "b0")) { copyB += it }
        eventually("copy B proceeds") { copyB.isNotEmpty() }
        assertEquals(ChannelReply.Ok(mapOf("outcome" to "copied", "size" to 10L)), copyB.single())
        assertNotNull(bArrived)
    }

    @Test
    fun describes_past_the_bound_are_busy_and_recover_when_a_blocked_read_returns() {
        val release = gate()
        describer.release = { waitIgnoringInterrupts(release) }
        val calls = ShareCalls(ShareWorkers.newPool(4, 4), main::post)
        val ch = channel(describeOpener = BoundedOpener(1), calls = calls)
        describer.blocked += "content://a/0"
        val a = arrive(ch, "content://a/0")
        ch.call("markEligible", mapOf("shareId" to a))
        val first = replies()
        calls.handle(ch, "describe", mapOf("shareId" to a)) { first += it }
        assertTrue(describer.entered.tryAcquire(5, TimeUnit.SECONDS))
        ch.call("cancel", mapOf("shareId" to a))
        eventually("answered cancelled") { first.isNotEmpty() }
        ch.call("finish", mapOf("shareId" to a))

        val b = arrive(ch, "content://b/0")
        ch.call("markEligible", mapOf("shareId" to b))
        val second = replies()
        calls.handle(ch, "describe", mapOf("shareId" to b)) { second += it }
        eventually("answered") { second.isNotEmpty() }
        // No place is free: the item is left out as one that took too long, the share goes on.
        assertEquals(listOf(timeoutItem()), (second.single() as ChannelReply.Ok).value)

        release.countDown()
        val third = replies()
        eventually("recovered") {
            third.clear()
            calls.handle(ch, "describe", mapOf("shareId" to b)) { third += it }
            eventually("answered") { third.isNotEmpty() }
            (third.single() as? ChannelReply.Ok)?.value != listOf(timeoutItem())
        }
    }

    // ---- no reply to a detached engine ----

    @Test
    fun nothing_is_posted_to_an_engine_that_was_detached() {
        val release = gate()
        val entered = java.util.concurrent.Semaphore(0)
        val calls = ShareCalls(helpers, main::post)
        val ch = channel(calls = calls)
        val id = arrive(ch, "content://p/0")
        ch.call("markEligible", mapOf("shareId" to id))
        provider.make["content://p/0"] = {
            entered.release()
            waitIgnoringInterrupts(release)
            ByteArrayInputStream(ByteArray(10))
        }
        val out = replies()
        calls.handle(ch, "copyItem", copyArgs(id, 0, "s0")) { out += it }
        assertTrue(entered.tryAcquire(5, TimeUnit.SECONDS))

        calls.detach()
        release.countDown()
        Thread.sleep(200)
        main.drain()

        assertTrue("no reply reaches the dead engine", out.isEmpty())
        calls.postLive { pings += "late" to emptyMap() }
        main.drain()
        assertTrue("no ping either", pings.none { it.first == "late" })
    }

    @Test
    fun a_post_that_waits_on_the_main_thread_is_dropped_when_the_engine_goes_before_it_runs() {
        val calls = ShareCalls(helpers, main::post)
        var ran = false
        calls.postLive { ran = true }

        calls.detach()
        main.drain()

        assertFalse(ran)
    }

    @Test
    fun live_posts_run() {
        val calls = ShareCalls(helpers, main::post)
        var ran = false
        calls.postLive { ran = true }

        main.drain()

        assertTrue(ran)
    }

    @Test
    fun the_bounds_of_the_process_wide_workers_are_small_and_fixed() {
        assertTrue(ShareWorkers.THREADS in 1..8)
        assertTrue(ShareWorkers.QUEUE in 1..32)
        assertTrue(ShareWorkers.DESCRIBES in 1..8)
    }

    @Test
    fun the_default_pool_refuses_past_its_queue() {
        val release = gate()
        val pool = ShareWorkers.newPool(1, 1)
        val started = CountDownLatch(1)
        pool.execute { started.countDown(); waitIgnoringInterrupts(release) }
        assertTrue(started.await(5, TimeUnit.SECONDS))
        pool.execute { }
        try {
            pool.execute { }
            throw AssertionError("a third task was taken")
        } catch (_: java.util.concurrent.RejectedExecutionException) {
            // refused
        }
    }

    @Test
    fun a_cancel_interrupts_a_metadata_read_that_honours_it_and_gives_its_place_back() {
        val never = gate()
        describer.release = { never.await(30, TimeUnit.SECONDS) }
        describer.blocked += "content://a/0"
        val opener = BoundedOpener(1)
        val calls = ShareCalls(helpers, main::post)
        val ch = channel(describeOpener = opener, calls = calls)
        val id = arrive(ch, "content://a/0")
        ch.call("markEligible", mapOf("shareId" to id))
        val out = replies()
        calls.handle(ch, "describe", mapOf("shareId" to id)) { out += it }
        assertTrue(describer.entered.tryAcquire(5, TimeUnit.SECONDS))
        assertEquals(1, opener.outstanding)

        ch.call("cancel", mapOf("shareId" to id))

        eventually("the interrupted read returned and freed its place") { opener.outstanding == 0 }
        eventually("answered") { out.isNotEmpty() }
        assertEquals(ChannelReply.Error("cancelled"), out.single())
    }

    @Test
    fun a_metadata_read_that_dies_with_an_error_is_no_metadata_and_never_a_hang() {
        val calls = ShareCalls(helpers, main::post)
        val throwing = object : ShareDescriber {
            override fun describe(uri: String): ItemMetadata? = throw NoClassDefFoundError("/secret/Class")
        }
        val ch = ShareChannel(holder, { ShareCopy(provider, false) }, throwing, { listOf(root) }, { _, _ -> }, BoundedOpener(2))
        val id = arrive(ch, "content://a/0")
        ch.call("markEligible", mapOf("shareId" to id))
        val out = replies()

        calls.handle(ch, "describe", mapOf("shareId" to id)) { out += it }

        eventually("answered, not hung") { out.isNotEmpty() }
        assertEquals(
            ChannelReply.Ok(listOf(mapOf("index" to 0, "displayName" to "shared", "mediaType" to "image/jpeg", "size" to -1L))),
            out.single(),
        )
    }
}
