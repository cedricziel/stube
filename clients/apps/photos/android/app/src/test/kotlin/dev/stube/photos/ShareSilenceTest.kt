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
            while (blocked.isBlocked("content://slow/0") && System.nanoTime() < deadline) Thread.sleep(2)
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
        while (blocked.isBlocked("content://slow/0") && System.nanoTime() < deadline) Thread.sleep(5)
        assertFalse(blocked.isBlocked("content://slow/0"))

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
}
