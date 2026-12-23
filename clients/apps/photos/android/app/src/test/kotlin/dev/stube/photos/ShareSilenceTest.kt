package dev.stube.photos

import java.io.ByteArrayInputStream
import java.io.File
import java.io.FileNotFoundException
import java.io.InputStream
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * A provider that is slow or does not answer (photos-share-import design D15): silence is bounded,
 * never the total time; only the silent item is lost; a blocked provider is not asked again and
 * cannot use up the places of the good ones.
 */
class ShareSilenceTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val limits = SilenceLimits(metadataMs = 80, openMs = 80, readMs = 80)
    private val gates = CopyOnWriteArrayList<CountDownLatch>()
    private val blocked = BlockedProviders()

    @After
    fun tidy() = gates.forEach { it.countDown() }

    private fun BlockedProviders.holds(uri: String) = held(uri) > 0

    private fun gate() = CountDownLatch(1).also { gates += it }

    /** A wait that ignores interrupts, as a call blocked in a provider does. */
    private fun CountDownLatch.stubborn() {
        var interrupted = false
        while (count > 0) {
            try {
                await()
            } catch (e: InterruptedException) {
                interrupted = true
            }
        }
        if (interrupted) Thread.currentThread().interrupt()
    }

    private fun parsed(vararg uris: String) = ParsedShare(
        uris.mapIndexed { i, u -> IncomingMedia(i, u, "image/jpeg") },
        emptyList(),
        0,
        null,
    )

    private fun permitOf(vararg uris: String): Pair<EligibilityPermit, Long> {
        val holder = ShareHolder()
        val share = (holder.offer(parsed(*uris)) as Offer.Active).share
        return holder.markEligible(share.id)!! to share.id
    }

    // ---- the copy ----

    private class Provider(val behave: (String) -> InputStream) : ShareProvider {
        val opened = CopyOnWriteArrayList<String>()
        override fun open(uri: String, requireOriginal: Boolean): InputStream {
            opened += uri
            return behave(uri)
        }
    }

    private fun bytes(n: Int) = ByteArrayInputStream(ByteArray(n) { 7 })

    private fun copy(provider: ShareProvider, permit: EligibilityPermit, id: Long, count: Int, opener: java.util.concurrent.Executor = BoundedOpener(8)): List<ItemOutcome> {
        val dir = folder.newFolder()
        return ShareCopy(provider, false, opener = opener, limits = limits, blocked = blocked)
            .copy(permit, dir, (0 until count).map { CopyRequest(id, it, "s$it") }, ShareBudget(1_000_000, 1_000_000))
    }

    @Test
    fun an_open_that_says_nothing_leaves_out_that_item_and_the_next_one_goes_on() {
        val stuck = gate()
        val provider = Provider { uri -> if (uri.startsWith("content://slow/")) { stuck.stubborn(); bytes(1) } else bytes(10) }
        val (permit, id) = permitOf("content://slow/0", "content://good/1")

        val outcomes = copy(provider, permit, id, 2)

        assertEquals(ItemOutcome.Unreadable(0, UnreadableCause.Silent), outcomes[0])
        assertEquals(ItemOutcome.Copied(1, 10), outcomes[1])
    }

    @Test
    fun a_provider_that_keeps_sending_is_never_cut_off_however_long_it_takes() {
        // 12 reads, 30 ms apart: 360 ms in all, over four times the 80 ms limit, none silent.
        val provider = Provider {
            object : InputStream() {
                var left = 12
                override fun read() = -1
                override fun read(b: ByteArray, off: Int, len: Int): Int {
                    if (left == 0) return -1
                    left--
                    Thread.sleep(30)
                    b[off] = 1
                    return 1
                }
            }
        }
        val (permit, id) = permitOf("content://cloud/0")

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Copied(0, 12)), copy(provider, permit, id, 1))
    }

    @Test
    fun a_read_that_goes_silent_ends_that_item_and_closes_its_stream() {
        val stuck = gate()
        val closed = CountDownLatch(1)
        val provider = Provider {
            object : InputStream() {
                override fun read() = -1
                override fun read(b: ByteArray, off: Int, len: Int): Int {
                    stuck.stubborn()
                    return -1
                }

                override fun close() {
                    closed.countDown()
                    stuck.countDown()
                }
            }
        }
        val (permit, id) = permitOf("content://cloud/0")

        val outcomes = copy(provider, permit, id, 1)

        assertEquals(ItemOutcome.Unreadable(0, UnreadableCause.Silent), outcomes.single())
        assertTrue("the stream was closed under the blocked read", closed.await(2, TimeUnit.SECONDS))
    }

    @Test
    fun two_silent_copies_in_a_row_end_the_asking_of_that_provider_for_the_rest_of_the_share() {
        // The open ends when it is abandoned (it can be interrupted), so the provider holds no call
        // afterwards and only the two silent copies in a row end the asking.
        val provider = Provider { Thread.sleep(2_000); bytes(1) }
        val (permit, id) = permitOf("content://slow/0", "content://slow/1", "content://slow/2", "content://slow/3")

        val dir = folder.newFolder()
        val outcomes = (0 until 4).map { index ->
            val outcome = ShareCopy(provider, false, limits = limits, blocked = blocked)
                .copy(permit, dir, listOf(CopyRequest(id, index, "s$index")), ShareBudget(1_000_000, 1_000_000))
                .single()
            // The abandoned open returns on its interrupt, a moment later: nothing holds the provider.
            val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(2)
            while (blocked.holds("content://slow/0") && System.nanoTime() < deadline) Thread.sleep(2)
            outcome
        }

        assertTrue(outcomes.all { it == ItemOutcome.Unreadable(it.index, UnreadableCause.Silent) })
        assertEquals("the third and the fourth were never asked", 2, provider.opened.size)
    }

    @Test
    fun a_provider_that_still_holds_a_call_gets_no_place_from_a_later_share_and_the_good_ones_still_work() {
        val stuck = gate()
        val provider = Provider { uri -> if (uri.startsWith("content://slow/")) { stuck.stubborn(); bytes(1) } else bytes(10) }
        // Two places only: more repeats of the same broken share than there are places.
        val opener = BoundedOpener(2)
        repeat(6) {
            val (permit, id) = permitOf("content://slow/0")
            val outcome = copy(provider, permit, id, 1, opener).single()
            assertEquals(ItemOutcome.Unreadable(0, UnreadableCause.Silent), outcome)
        }
        assertEquals("one call is stuck in the provider, no more were started", 1, provider.opened.size)
        assertEquals(1, opener.outstanding)

        val (permit, id) = permitOf("content://good/0")
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Copied(0, 10)), copy(provider, permit, id, 1, opener))
    }

    @Test
    fun the_provider_is_asked_again_once_its_blocked_call_has_returned() {
        val stuck = gate()
        val provider = Provider { stuck.stubborn(); bytes(5) }
        val (first, firstId) = permitOf("content://slow/0")
        assertEquals(ItemOutcome.Unreadable(0, UnreadableCause.Silent), copy(provider, first, firstId, 1).single())

        stuck.countDown()
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(2)
        while (blocked.holds("content://slow/0") && System.nanoTime() < deadline) Thread.sleep(5)
        assertFalse(blocked.holds("content://slow/0"))

        val (second, secondId) = permitOf("content://slow/0")
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Copied(0, 5)), copy(provider, second, secondId, 1))
    }

    @Test
    fun spellings_of_one_authority_are_one_provider() {
        val stuck = gate()
        val provider = Provider { uri -> if (uri.contains("slow", ignoreCase = true)) { stuck.stubborn(); bytes(1) } else bytes(10) }
        val (first, firstId) = permitOf("content://slow.example/0")
        copy(provider, first, firstId, 1)

        for (alias in listOf("content://SLOW.example/1", "content://user@slow.example:80/1", "content://slow%2Eexample/1", "content://sl%6Fw.example/1")) {
            assertTrue(alias, blocked.isBlocked(alias))
        }
    }

    // ---- the description ----

    private class Describer(val behave: (String) -> ItemMetadata?) : ShareDescriber {
        val asked = CopyOnWriteArrayList<String>()
        override fun describe(uri: String): ItemMetadata? {
            asked += uri
            return behave(uri)
        }
    }

    private fun channel(holder: ShareHolder, describer: ShareDescriber, opener: java.util.concurrent.Executor = BoundedOpener(4)) = ShareChannel(
        holder,
        { ShareCopy(Provider { bytes(1) }, false, limits = limits, blocked = blocked) },
        describer,
        { listOf(folder.root) },
        { _, _ -> },
        describeOpener = opener,
        limits = limits,
        blocked = blocked,
    )

    private fun describe(channel: ShareChannel, holder: ShareHolder, vararg uris: String): List<Map<*, *>> {
        val share = (holder.offer(parsed(*uris)) as Offer.Active).share
        holder.markEligible(share.id)!!
        val reply = channel.call("describe", mapOf("shareId" to share.id)) as ChannelReply.Ok
        holder.finish(share.id)
        @Suppress("UNCHECKED_CAST")
        return reply.value as List<Map<*, *>>
    }

    @Test
    fun a_silent_name_leaves_out_that_item_and_the_rest_of_its_provider_is_not_asked() {
        val stuck = gate()
        val describer = Describer { uri -> if (uri.startsWith("content://slow/")) { stuck.stubborn(); null } else ItemMetadata("good.jpg", 3, "image/jpeg") }
        val holder = ShareHolder()

        val items = describe(channel(holder, describer), holder, "content://slow/0", "content://good/1", "content://slow/2", "content://slow/3")

        assertEquals(listOf("timeout", null, "timeout", "timeout"), items.map { it["leftOut"] })
        assertEquals("only the first of the silent provider was asked", listOf("content://slow/0", "content://good/1"), describer.asked.toList())
        assertEquals("good.jpg", items[1]["displayName"])
    }

    @Test
    fun a_blocked_name_query_is_not_repeated_by_later_shares_and_good_providers_still_describe() {
        val stuck = gate()
        val describer = Describer { uri -> if (uri.startsWith("content://slow/")) { stuck.stubborn(); null } else ItemMetadata("good.jpg", 3, "image/jpeg") }
        val holder = ShareHolder()
        val opener = BoundedOpener(2)
        val channel = channel(holder, describer, opener)

        repeat(6) { describe(channel, holder, "content://slow/0") }
        assertEquals("one call is stuck, no more were started", 1, describer.asked.size)
        assertEquals(1, opener.outstanding)

        val items = describe(channel, holder, "content://good/0")
        assertEquals(listOf<Any?>(null), items.map { it["leftOut"] })
        assertEquals("good.jpg", items.single()["displayName"])
    }

    // ---- a read that no close wakes, and the calls that are still in a provider ----

    /** A stream that gives [first] bytes, then blocks in its next read and ignores close, as a proxy file descriptor's does. */
    private fun deaf(stuck: CountDownLatch, first: Int = 5, late: () -> Unit = {}) = object : InputStream() {
        private var gave = false
        override fun read() = -1
        override fun read(b: ByteArray, off: Int, len: Int): Int {
            if (!gave) {
                gave = true
                java.util.Arrays.fill(b, off, off + first, 9)
                return first
            }
            stuck.stubborn()
            late()
            java.util.Arrays.fill(b, off, off + 3, 9)
            return 3
        }
    }

    private fun waitUnblocked(uri: String) {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (blocked.holds(uri) && System.nanoTime() < deadline) Thread.sleep(2)
        assertFalse("the provider still holds a call: $uri", blocked.holds(uri))
    }

    @Test
    fun a_read_that_no_close_wakes_leaves_out_that_item_and_the_share_goes_on() {
        val stuck = gate()
        var touched = false
        val provider = Provider { uri -> if (uri.startsWith("content://deaf/")) deaf(stuck) { touched = true } else bytes(10) }
        val holder = ShareHolder()
        val share = (holder.offer(parsed("content://deaf/0", "content://good/1")) as Offer.Active).share
        val permit = holder.markEligible(share.id)!!
        val dir = folder.newFolder()
        val budget = ShareBudget(1_000_000, 1_000_000)

        val outcomes = ShareCopy(provider, false, limits = limits, blocked = blocked)
            .copy(permit, dir, listOf(CopyRequest(share.id, 0, "s0"), CopyRequest(share.id, 1, "s1")), budget)

        assertEquals(listOf(ItemOutcome.Unreadable(0, UnreadableCause.Silent), ItemOutcome.Copied(1, 10)), outcomes)
        assertEquals("only the good item is in the batch", listOf("s1"), dir.list()!!.toList())
        assertEquals("only the good item is charged", 10L, budget.spent)
        holder.finish(share.id)

        // The read that comes back late touches nothing: no byte reaches the batch or the budget.
        stuck.countDown()
        waitUnblocked("content://deaf/0")
        assertTrue(touched)
        assertEquals(listOf("s1"), dir.list()!!.toList())
        assertEquals(10L, budget.spent)
    }

    @Test
    fun a_cancel_frees_the_wait_of_a_read_that_no_close_wakes_and_the_provider_stays_blocked_until_it_returns() {
        val stuck = gate()
        val provider = Provider { deaf(stuck) }
        val (permit, id) = permitOf("content://deaf/0")
        val running = java.util.concurrent.Executors.newSingleThreadExecutor { Thread(it).apply { isDaemon = true } }
        val dir = folder.newFolder()
        val result = running.submit<List<ItemOutcome>> {
            ShareCopy(provider, false, limits = SilenceLimits(metadataMs = 80, openMs = 80, readMs = 60_000), blocked = blocked)
                .copy(permit, dir, listOf(CopyRequest(id, 0, "s0")), ShareBudget(1_000_000, 1_000_000))
        }
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (provider.opened.isEmpty() && System.nanoTime() < deadline) Thread.sleep(2)
        Thread.sleep(100)

        permit.cancel()

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), result.get(5, TimeUnit.SECONDS))
        assertTrue("the thread is still in the provider", blocked.holds("content://deaf/0"))
        stuck.countDown()
        waitUnblocked("content://deaf/0")
        assertEquals(emptyList<String>(), dir.list()!!.toList())
    }

    @Test
    fun a_cancelled_open_keeps_its_provider_blocked_until_the_open_returns() {
        val stuck = gate()
        val provider = Provider { stuck.stubborn(); bytes(1) }
        val (permit, id) = permitOf("content://slow/0")
        val running = java.util.concurrent.Executors.newSingleThreadExecutor { Thread(it).apply { isDaemon = true } }
        val result = running.submit<List<ItemOutcome>> {
            ShareCopy(provider, false, limits = SilenceLimits(metadataMs = 80, openMs = 60_000, readMs = 80), blocked = blocked)
                .copy(permit, folder.newFolder(), listOf(CopyRequest(id, 0, "s0")), ShareBudget(1_000_000, 1_000_000))
        }
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (provider.opened.isEmpty() && System.nanoTime() < deadline) Thread.sleep(2)

        permit.cancel()

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), result.get(5, TimeUnit.SECONDS))
        assertTrue("four cancels must not use up every place", blocked.holds("content://slow/0"))
        stuck.countDown()
        waitUnblocked("content://slow/0")
    }

    @Test
    fun a_cancelled_name_query_keeps_its_provider_blocked_until_it_returns() {
        val stuck = gate()
        val describer = Describer { stuck.stubborn(); null }
        val holder = ShareHolder()
        val channel = ShareChannel(
            holder, { ShareCopy(Provider { bytes(1) }, false) }, describer, { listOf(folder.root) }, { _, _ -> },
            describeOpener = BoundedOpener(4),
            limits = SilenceLimits(metadataMs = 60_000, openMs = 80, readMs = 80),
            blocked = blocked,
        )
        val share = (holder.offer(parsed("content://slow/0")) as Offer.Active).share
        holder.markEligible(share.id)!!
        val running = java.util.concurrent.Executors.newSingleThreadExecutor { Thread(it).apply { isDaemon = true } }
        val reply = running.submit<ChannelReply> { channel.call("describe", mapOf("shareId" to share.id)) }
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (describer.asked.isEmpty() && System.nanoTime() < deadline) Thread.sleep(2)

        holder.cancel(share.id)

        assertEquals(ChannelReply.Error("cancelled"), reply.get(5, TimeUnit.SECONDS))
        assertTrue(blocked.holds("content://slow/0"))
        stuck.countDown()
        waitUnblocked("content://slow/0")
    }

    @Test
    fun a_call_given_up_on_as_it_returns_never_leaves_its_provider_blocked() {
        val pool = java.util.concurrent.Executors.newFixedThreadPool(2) { Thread(it).apply { isDaemon = true } }
        try {
            repeat(150_000) { n ->
                val registry = BlockedProviders()
                val call = registry.call("content://race/$n")
                val barrier = java.util.concurrent.CyclicBarrier(2)
                val giveUp = pool.submit { barrier.await(); call.timedOut() }
                val back = pool.submit { barrier.await(); call.returned() }
                giveUp.get()
                back.get()
                assertFalse("round $n", registry.holds("content://race/$n"))
            }
        } finally {
            pool.shutdownNow()
        }
    }

    @Test
    fun a_busy_place_for_a_name_leaves_out_that_item_without_marking_its_provider() {
        val describer = Describer { ItemMetadata("good.jpg", 3, "image/jpeg") }
        val holder = ShareHolder()

        val items = describe(channel(holder, describer, BoundedOpener(0)), holder, "content://busy/0", "content://busy/1")

        assertEquals(listOf("timeout", "timeout"), items.map { it["leftOut"] })
        assertTrue("nothing was asked of the provider", describer.asked.isEmpty())
        assertFalse("a busy place says nothing of the provider", blocked.holds("content://busy/0"))
    }

    // ---- a cancel that comes before the read has started ----

    @Test
    fun a_read_ended_before_it_started_holds_nothing_in_its_provider() {
        val worker = ReadWorker(bytes(10))
        worker.abandon()
        val call = blocked.call("content://fast/0")

        assertEquals(ReadWorker.Waited.Abandoned, worker.read(1_000, call))
        call.timedOut()

        assertFalse("nothing was ever asked of the provider", blocked.holds("content://fast/0"))
    }

    @Test
    fun a_cancel_at_any_point_of_a_read_leaves_the_provider_free_when_it_returns() {
        val pool = java.util.concurrent.Executors.newCachedThreadPool { Thread(it).apply { isDaemon = true } }
        try {
            repeat(3_000) { n ->
                val uri = "content://fast/$n"
                val worker = ReadWorker(bytes(10))
                val call = blocked.call(uri)
                val barrier = java.util.concurrent.CyclicBarrier(2)
                val cancel = pool.submit { barrier.await(); worker.abandon() }
                barrier.await()
                val waited = worker.read(5_000, call)
                cancel.get()
                if (waited == ReadWorker.Waited.Abandoned) call.cancelled()
                worker.abandon()
                waitUnblocked(uri)
            }
        } finally {
            pool.shutdownNow()
        }
    }

    @Test
    fun a_copy_cancelled_at_any_point_leaves_its_provider_free() {
        val pool = java.util.concurrent.Executors.newCachedThreadPool { Thread(it).apply { isDaemon = true } }
        try {
            repeat(300) { n ->
                val uri = "content://many/$n"
                val provider = Provider { ByteArrayInputStream(ByteArray(40 * ShareCopy.CHUNK) { 3 }) }
                val (permit, id) = permitOf(uri)
                val copy = pool.submit<List<ItemOutcome>> {
                    ShareCopy(provider, false, limits = limits, blocked = blocked)
                        .copy(permit, folder.newFolder(), listOf(CopyRequest(id, 0, "s0")), ShareBudget(Long.MAX_VALUE / 4, Long.MAX_VALUE / 4))
                }
                Thread.sleep(0, (n % 50) * 20_000)
                permit.cancel()
                copy.get(10, TimeUnit.SECONDS)
                waitUnblocked(uri)
            }
        } finally {
            pool.shutdownNow()
        }
    }

    @Test
    fun a_call_that_went_silent_blocks_its_provider_at_once() {
        val registry = BlockedProviders()
        registry.call("content://media/0").timedOut()

        assertTrue(registry.isBlocked("content://media/1"))
    }

    @Test
    fun one_cancelled_call_is_let_to_stand_and_a_second_blocks_and_a_return_frees_it() {
        val registry = BlockedProviders()
        val first = registry.call("content://media/0").also { it.cancelled() }
        assertFalse("a cancel says nothing of the provider", registry.isBlocked("content://media/1"))

        val second = registry.call("content://media/2").also { it.cancelled() }
        assertTrue("four cancels must not use up every place", registry.isBlocked("content://media/3"))

        first.returned()
        assertFalse(registry.isBlocked("content://media/3"))
        second.returned()
        assertEquals(0, registry.held("content://media/3"))
    }

    @Test
    fun a_cancelled_call_that_then_stays_silent_counts_once_as_silent() {
        val registry = BlockedProviders()
        val call = registry.call("content://media/0")
        call.cancelled()
        call.timedOut()
        assertEquals(1, registry.held("content://media/0"))
        assertTrue(registry.isBlocked("content://media/0"))

        call.returned()
        assertEquals(0, registry.held("content://media/0"))
    }

    @Test
    fun a_share_cancelled_in_an_open_does_not_stop_the_next_one_but_a_silent_open_does() {
        val stuck = gate()
        val provider = Provider { stuck.stubborn(); bytes(1) }
        val (permit, id) = permitOf("content://media/0")
        val running = java.util.concurrent.Executors.newSingleThreadExecutor { Thread(it).apply { isDaemon = true } }
        val result = running.submit<List<ItemOutcome>> {
            ShareCopy(provider, false, limits = SilenceLimits(metadataMs = 80, openMs = 60_000, readMs = 80), blocked = blocked)
                .copy(permit, folder.newFolder(), listOf(CopyRequest(id, 0, "s0")), ShareBudget(1_000_000, 1_000_000))
        }
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (provider.opened.isEmpty() && System.nanoTime() < deadline) Thread.sleep(2)
        permit.cancel()
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), result.get(5, TimeUnit.SECONDS))
        assertEquals(1, blocked.held("content://media/0"))
        assertFalse("one cancelled call is let to stand", blocked.isBlocked("content://media/1"))

        // The next share is asked, and when it is silent the provider is blocked from then on.
        val (second, secondId) = permitOf("content://media/1")
        assertEquals(ItemOutcome.Unreadable(0, UnreadableCause.Silent), copy(provider, second, secondId, 1).single())
        assertEquals("the next share was asked", 2, provider.opened.size)
        assertTrue(blocked.isBlocked("content://media/2"))
    }
}
