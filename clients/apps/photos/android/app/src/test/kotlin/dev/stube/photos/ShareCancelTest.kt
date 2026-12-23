package dev.stube.photos

import java.io.ByteArrayInputStream
import java.io.File
import java.io.FileNotFoundException
import java.io.InputStream
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.TimeUnit
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * A cancel is sticky for the active share until its finish (photos-share-import 4.2b): it is not
 * lost because the share was not yet eligible, and once it is made no provider is asked anything
 * more for that share, however slow a query already running is.
 */
class ShareCancelTest {
    @get:org.junit.Rule
    val freshBlocked = FreshBlockedProviders()

    @get:Rule
    val folder = TemporaryFolder()

    private val workers = Executors.newCachedThreadPool { r -> Thread(r, "test-describe").apply { isDaemon = true } }
    private val gates = CopyOnWriteArrayList<CountDownLatch>()

    @After
    fun tidy() {
        gates.forEach { it.countDown() }
        workers.shutdownNow()
    }

    private fun gate() = CountDownLatch(1).also { gates += it }

    private fun parsed(count: Int, prefix: String = "p") = ParsedShare(
        (0 until count).map { IncomingMedia(it, "content://$prefix/$it", "image/jpeg") },
        emptyList(),
        0,
        null,
    )

    // ---- the holder ----

    @Test
    fun a_cancel_before_eligibility_is_remembered_and_answers_true() {
        val holder = ShareHolder()
        val share = (holder.offer(parsed(2)) as Offer.Active).share

        assertTrue(holder.cancel(share.id))

        assertNull("no permit is granted to a cancelled share", holder.markEligible(share.id))
        assertNull(holder.permitOf(share.id))
        assertTrue("a second cancel is the same answer", holder.cancel(share.id))
        assertNull(holder.markEligible(share.id))
        assertEquals("the share stays held until its finish", share, holder.active)
    }

    @Test
    fun a_cancel_after_the_permit_also_refuses_every_later_markEligible() {
        val holder = ShareHolder()
        val share = (holder.offer(parsed(1)) as Offer.Active).share
        val permit = holder.markEligible(share.id)!!

        assertTrue(holder.cancel(share.id))

        assertFalse(permit.isValid())
        assertNull("not the cancelled permit again", holder.markEligible(share.id))
    }

    @Test
    fun a_cancel_of_an_unknown_finished_or_waiting_share_is_false_and_changes_nothing() {
        val holder = ShareHolder()
        val first = (holder.offer(parsed(1)) as Offer.Active).share
        val second = (holder.offer(parsed(1, "q")) as Offer.Queued).share

        assertFalse(holder.cancel(99))
        assertFalse("a waiting share is not the active one", holder.cancel(second.id))
        assertNotNull("the waiting share's turn is not cancelled", holder.markEligible(first.id))
        holder.finish(first.id)
        assertFalse("a finished share", holder.cancel(first.id))
        assertNotNull(holder.markEligible(second.id))
    }

    @Test
    fun the_finish_clears_the_cancel_and_the_promoted_share_is_eligible() {
        val holder = ShareHolder()
        val first = (holder.offer(parsed(1)) as Offer.Active).share
        val second = (holder.offer(parsed(2, "q")) as Offer.Queued).share
        assertTrue(holder.cancel(first.id))
        assertNull(holder.markEligible(first.id))

        val promoted = holder.finish(first.id)

        assertEquals(second, promoted)
        val permit = holder.markEligible(second.id)
        assertNotNull(permit)
        assertTrue(permit!!.isValid())
        assertEquals(setOf("content://q/0", "content://q/1"), (0..1).map { permit.uriFor(second.id, it) }.toSet())
    }

    @Test
    fun a_share_offered_after_a_cancelled_one_finished_is_not_born_cancelled() {
        val holder = ShareHolder()
        val first = (holder.offer(parsed(1)) as Offer.Active).share
        assertTrue(holder.cancel(first.id))
        holder.finish(first.id)

        val next = (holder.offer(parsed(1, "r")) as Offer.Active).share

        assertNotNull(holder.markEligible(next.id))
    }

    // ---- the channel ----

    private class Provider : ShareProvider {
        val opened = java.util.Collections.synchronizedList(mutableListOf<String>())
        val bytes = java.util.concurrent.ConcurrentHashMap<String, Int>()
        override fun open(uri: String, requireOriginal: Boolean): InputStream {
            opened += uri
            val size = bytes[uri] ?: throw FileNotFoundException(uri)
            return ByteArrayInputStream(ByteArray(size) { 5 })
        }
    }

    /** A describer whose answer for chosen URIs waits for a gate (a provider query that is held). */
    private inner class Describer : ShareDescriber {
        val asked = CopyOnWriteArrayList<String>()
        val returned = CopyOnWriteArrayList<String>()
        val entered = java.util.concurrent.Semaphore(0)
        val held = java.util.concurrent.ConcurrentHashMap<String, CountDownLatch>()
        val during = java.util.concurrent.ConcurrentHashMap<String, () -> Unit>()

        override fun describe(uri: String): ItemMetadata? {
            asked += uri
            entered.release()
            during[uri]?.invoke()
            held[uri]?.let { latch ->
                val end = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
                while (System.nanoTime() < end) {
                    try {
                        if (latch.await(20, TimeUnit.MILLISECONDS)) break
                    } catch (_: InterruptedException) {
                        // A provider that does not honour an interrupt goes on waiting.
                    }
                }
            }
            returned += uri
            return ItemMetadata("n", 1)
        }
    }

    private val provider = Provider()
    private val describer = Describer()
    private val holder = ShareHolder()
    private val pings = java.util.Collections.synchronizedList(mutableListOf<Pair<String, Map<String, Any?>>>())
    private val root: File by lazy { folder.newFolder("staging") }
    private val batch: File by lazy { File(root, "batch").also { it.mkdirs() } }
    private val channel = ShareChannel(
        holder,
        { ShareCopy(provider, false) },
        describer,
        { listOf(root) },
        { m, a -> pings += m to a },
    )

    private fun send(prefix: String, count: Int) = IntentSnapshot(
        ShareIntake.ACTION_SEND_MULTIPLE,
        "image/jpeg",
        (0 until count).map { IntentStream("content://$prefix/$it", null) },
        emptyList(),
    )

    private fun arrive(prefix: String, count: Int): Long {
        channel.onIntent(send(prefix, count))
        return holder.pending.lastOrNull()?.id ?: holder.active!!.id
    }

    private fun id(n: Long) = mapOf("shareId" to n)
    private fun code(r: ChannelReply) = (r as ChannelReply.Error).code

    @Test
    fun the_channel_reports_a_cancel_truthfully() {
        val first = arrive("p", 1)

        assertEquals(ChannelReply.Ok(null), channel.call("cancel", id(first)))

        assertEquals("unknown_share", code(channel.call("cancel", id(99))))
        channel.call("finish", id(first))
        assertEquals("a finished share", "unknown_share", code(channel.call("cancel", id(first))))
    }

    @Test
    fun a_cancel_before_eligibility_refuses_markEligible_then_the_next_share_is_eligible_and_copyable() {
        val first = arrive("p", 2)
        val second = arrive("q", 1)
        provider.bytes["content://q/0"] = 7
        assertEquals(ChannelReply.Ok(null), channel.call("cancel", id(first)))

        assertEquals("not_active", code(channel.call("markEligible", id(first))))
        assertEquals("not_eligible", code(channel.call("describe", id(first))))
        assertTrue("no provider was asked", provider.opened.isEmpty() && describer.asked.isEmpty())
        assertEquals(ChannelReply.Ok(null), channel.call("finish", id(first)))
        assertEquals("the next share is announced", "shareArrived", pings.last().first)
        assertEquals(second, pings.last().second["shareId"])

        assertEquals(ChannelReply.Ok(1), channel.call("markEligible", id(second)))
        val reply = channel.call(
            "copyItem",
            mapOf(
                "shareId" to second,
                "index" to 0L,
                "directory" to batch.path,
                "name" to "s0",
                "capRoom" to 1_000_000L,
                "spaceRoom" to 1_000_000L,
                "declaredSize" to 7L,
            ),
        )
        assertEquals(ChannelReply.Ok(mapOf("outcome" to "copied", "size" to 7L)), reply)
        assertEquals(listOf("content://q/0"), provider.opened)
    }

    @Test
    fun a_cancel_after_eligibility_refuses_markEligible_too() {
        val first = arrive("p", 1)
        assertEquals(ChannelReply.Ok(1), channel.call("markEligible", id(first)))
        channel.call("cancel", id(first))

        assertEquals("not_active", code(channel.call("markEligible", id(first))))
    }

    // ---- no provider query after a cancel ----

    private fun describeOnAThread(shareId: Long): Future<ChannelReply> = workers.submit<ChannelReply> { channel.call("describe", id(shareId)) }

    private fun eventually(what: String, check: () -> Boolean) {
        val end = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (System.nanoTime() < end) {
            if (check()) return
            Thread.sleep(5)
        }
        throw AssertionError("not within 5 s: $what")
    }

    @Test
    fun a_describe_after_a_cancel_makes_no_provider_call() {
        val share = arrive("p", 3)
        channel.call("markEligible", id(share))
        channel.call("cancel", id(share))

        assertEquals("cancelled", code(channel.call("describe", id(share))))

        assertTrue(describer.asked.isEmpty())
    }

    @Test
    fun a_describe_after_the_finish_makes_no_provider_call() {
        val share = arrive("p", 3)
        channel.call("markEligible", id(share))
        channel.call("finish", id(share))

        assertEquals("not_eligible", code(channel.call("describe", id(share))))

        assertTrue(describer.asked.isEmpty())
    }

    @Test
    fun a_cancel_during_a_held_first_query_stops_the_second_and_drops_the_held_result() {
        val share = arrive("p", 3)
        channel.call("markEligible", id(share))
        val first = gate()
        describer.held["content://p/0"] = first
        val reply = describeOnAThread(share)
        assertTrue(describer.entered.tryAcquire(5, TimeUnit.SECONDS))

        channel.call("cancel", id(share))

        assertEquals("the reply does not wait for the held query", "cancelled", code(reply.get(3, TimeUnit.SECONDS)))
        first.countDown()
        eventually("the held query returns") { describer.returned.contains("content://p/0") }
        Thread.sleep(100)
        assertEquals("the second and third item were never queried", listOf("content://p/0"), describer.asked.toList())
    }

    @Test
    fun a_finish_during_a_held_first_query_stops_the_second() {
        val share = arrive("p", 3)
        channel.call("markEligible", id(share))
        val first = gate()
        describer.held["content://p/0"] = first
        val reply = describeOnAThread(share)
        assertTrue(describer.entered.tryAcquire(5, TimeUnit.SECONDS))

        channel.call("finish", id(share))

        assertEquals("cancelled", code(reply.get(3, TimeUnit.SECONDS)))
        first.countDown()
        eventually("the held query returns") { describer.returned.contains("content://p/0") }
        Thread.sleep(100)
        assertEquals(listOf("content://p/0"), describer.asked.toList())
    }

    @Test
    fun a_cancel_made_by_the_first_query_itself_stops_the_second() {
        val share = arrive("p", 3)
        channel.call("markEligible", id(share))
        describer.during["content://p/0"] = { holder.cancel(share) }

        assertEquals("cancelled", code(channel.call("describe", id(share))))

        assertEquals(listOf("content://p/0"), describer.asked.toList())
    }

    @Test
    fun a_cancel_of_one_share_leaves_the_next_shares_queries_alone() {
        val first = arrive("p", 2)
        val second = arrive("q", 2)
        channel.call("markEligible", id(first))
        val held = gate()
        describer.held["content://p/0"] = held
        val stuck = describeOnAThread(first)
        assertTrue(describer.entered.tryAcquire(5, TimeUnit.SECONDS))
        channel.call("cancel", id(first))
        assertEquals("cancelled", code(stuck.get(3, TimeUnit.SECONDS)))
        channel.call("finish", id(first))
        channel.call("markEligible", id(second))

        val reply = channel.call("describe", id(second)) as ChannelReply.Ok

        assertEquals(2, (reply.value as List<*>).size)
        assertEquals(listOf("content://p/0", "content://q/0", "content://q/1"), describer.asked.toList())
    }
}
