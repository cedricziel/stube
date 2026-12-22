package dev.stube.photos

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * Two engines and one share (design A11): the share belongs to the engine that began to copy it,
 * one that goes away cancels what it copied so the engine that is left can end it, and the share
 * that is promoted when one ends is announced to the newest engine.
 */
class ShareEnginesTest {
    @get:Rule
    val freshBlocked = FreshBlockedProviders()

    private fun parsed(from: Int = 0) = ParsedShare(
        items = listOf(IncomingMedia(from, "content://p/$from", "image/jpeg")),
        refused = emptyList(),
        leftOut = 0,
        refusal = null,
    )

    private fun send(i: Int) = IntentSnapshot(
        ShareIntake.ACTION_SEND,
        "image/jpeg",
        listOf(IntentStream("content://p/$i", null)),
        emptyList(),
    )

    private class Engine(holder: ShareHolder, promote: ((Map<String, Any?>) -> Unit)? = null) {
        val pings = ArrayList<Pair<String, Map<String, Any?>>>()
        val channel = ShareChannel(
            holder,
            {
                ShareCopy(
                    object : ShareProvider {
                        override fun open(uri: String, requireOriginal: Boolean): java.io.InputStream = throw java.io.FileNotFoundException()
                    },
                    false,
                )
            },
            object : ShareDescriber {
                override fun describe(uri: String): ItemMetadata? = null
            },
            { emptyList() },
            { m, a -> pings += m to a },
            promote = promote,
        )

        fun call(method: String, id: Long): ChannelReply = channel.call(method, mapOf("shareId" to id))
        val activeId: Long get() = ((channel.call("activeShare", emptyMap()) as ChannelReply.Ok).value as Map<*, *>)["shareId"] as Long
    }

    // ---- the holder ----

    @Test
    fun release_leaves_a_share_that_is_being_copied() {
        val holder = ShareHolder()
        val share = (holder.offer(parsed()) as Offer.Active).share
        val permit = holder.markEligible(share.id)!!

        val released = holder.release(share.id)

        assertFalse(released.ended)
        assertEquals(share, holder.active)
        assertTrue("its copy is not stopped", permit.isValid())
    }

    @Test
    fun release_ends_a_share_nobody_copies_and_promotes_the_next() {
        val holder = ShareHolder()
        val first = (holder.offer(parsed(0)) as Offer.Active).share
        val second = (holder.offer(parsed(1)) as Offer.Queued).share

        val released = holder.release(first.id)

        assertTrue(released.ended)
        assertEquals(second, released.promoted)
        assertEquals(second, holder.active)
    }

    @Test
    fun release_ends_a_cancelled_share() {
        val holder = ShareHolder()
        val share = (holder.offer(parsed()) as Offer.Active).share
        holder.markEligible(share.id)!!
        holder.cancel(share.id)

        val released = holder.release(share.id)

        assertTrue(released.ended)
        assertNull(holder.active)
    }

    // ---- the channel ----

    @Test
    fun release_says_whether_it_ended_the_share() {
        val holder = ShareHolder()
        val copier = Engine(holder)
        copier.channel.onIntent(send(0))
        val id = copier.activeId
        copier.call("markEligible", id)

        val other = Engine(holder)
        assertEquals(false, (other.call("release", id) as ChannelReply.Ok).value)
        assertEquals(id, other.activeId)

        copier.call("cancel", id)
        assertEquals(true, (other.call("release", id) as ChannelReply.Ok).value)
        assertNull((other.channel.call("activeShare", emptyMap()) as ChannelReply.Ok).value)
    }

    @Test
    fun a_detached_engine_cancels_its_copy_so_the_engine_that_is_left_can_end_the_share() {
        val holder = ShareHolder()
        val going = Engine(holder)
        val left = Engine(holder)
        going.channel.onIntent(send(0))
        val id = going.activeId
        going.call("markEligible", id)
        val permit = holder.permitOf(id)!!

        going.channel.detach()

        assertFalse("its copy is stopped", permit.isValid())
        assertEquals(true, (left.call("release", id) as ChannelReply.Ok).value)
    }

    @Test
    fun a_detached_engine_leaves_a_share_it_did_not_copy() {
        val holder = ShareHolder()
        val copier = Engine(holder)
        val bystander = Engine(holder)
        copier.channel.onIntent(send(0))
        val id = copier.activeId
        copier.call("markEligible", id)
        val permit = holder.permitOf(id)!!

        bystander.channel.detach()

        assertTrue(permit.isValid())
    }

    @Test
    fun a_promoted_share_is_announced_through_the_route_not_to_the_engine_that_ended_the_old_one() {
        val holder = ShareHolder()
        val told = ArrayList<Map<String, Any?>>()
        val ending = Engine(holder) { told += it }
        ending.channel.onIntent(send(0))
        val first = ending.activeId
        ending.channel.onIntent(send(1))
        ending.pings.clear()

        ending.call("finish", first)

        assertEquals(1, told.size)
        assertEquals(ending.activeId, told.single()["shareId"])
        assertTrue("not through its own channel", ending.pings.none { it.first == "shareArrived" })
    }

    // ---- the route ----

    @Test
    fun an_announcement_goes_to_the_newest_attached_engine() {
        val log = ArrayList<String>()
        class Sink(val name: String) : ShareSink {
            override fun onIntent(intent: IntentSnapshot) = Unit
        }
        val route = ShareRoute<Sink>()
        val first = Sink("a")
        val second = Sink("b")
        route.attach(first)
        route.attach(second)

        route.announce { log += it.name }
        route.detach(second)
        route.announce { log += it.name }

        assertEquals(listOf("b", "a"), log)
    }

    @Test
    fun an_announcement_with_no_engine_is_dropped_because_the_next_engine_asks_for_the_share() {
        val route = ShareRoute<ShareSink>()
        route.announce { throw AssertionError("nobody to tell") }
    }
}
