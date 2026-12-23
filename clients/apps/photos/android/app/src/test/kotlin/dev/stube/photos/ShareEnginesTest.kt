package dev.stube.photos

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * Two engines and one share (design A11): the share belongs to the engine that began to copy it,
 * one that goes away stops what it copied and gives the share back for the next engine to take,
 * and the share that is promoted when one ends is announced to the engine that ended the old one.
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

    private class Engine(holder: ShareHolder, engines: ShareEngines = ShareEngines()) {
        val pings = ArrayList<Pair<String, Map<String, Any?>>>()
        val channel: ShareChannel = engines.attach(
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
    fun a_detached_engine_stops_its_copy_and_gives_the_share_back_so_an_engine_that_is_left_can_end_it() {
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
    fun a_share_whose_only_engine_went_away_is_taken_again_by_the_engine_that_attaches() {
        val holder = ShareHolder()
        val engines = ShareEngines()
        val first = Engine(holder, engines)
        first.channel.onIntent(send(0))
        val id = first.activeId
        first.call("markEligible", id)
        val old = holder.permitOf(id)!!

        // Android destroys the activity while the process lives; a new engine is attached.
        engines.detach(first.channel)
        val second = Engine(holder, engines)

        assertEquals("the share is still the active one", id, second.activeId)
        assertEquals(1, (second.call("markEligible", id) as ChannelReply.Ok).value)
        val fresh = holder.permitOf(id)!!
        assertTrue("a new permit", fresh !== old)
        assertFalse("the old copy stays stopped", old.isValid())
        assertTrue(fresh.isValid())
    }

    @Test
    fun a_late_call_of_the_detached_engine_cannot_touch_the_copy_of_the_next_one() {
        val holder = ShareHolder()
        val engines = ShareEngines()
        val first = Engine(holder, engines)
        first.channel.onIntent(send(0))
        val id = first.activeId
        first.call("markEligible", id)
        engines.detach(first.channel)
        val second = Engine(holder, engines)
        second.call("markEligible", id)
        val fresh = holder.permitOf(id)!!

        assertEquals(ChannelReply.Error("detached"), first.call("cancel", id))
        assertEquals(ChannelReply.Error("detached"), first.call("finish", id))
        assertEquals(ChannelReply.Error("detached"), first.call("markEligible", id))

        assertTrue(fresh.isValid())
        assertEquals(id, second.activeId)
    }

    @Test
    fun abandon_leaves_a_share_that_was_cancelled_cancelled() {
        val holder = ShareHolder()
        val id = (holder.offer(parsed()) as Offer.Active).share.id
        holder.markEligible(id)
        holder.cancel(id)

        holder.abandon(id)

        assertNull("a cancel is not lost", holder.markEligible(id))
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
    fun release_says_false_for_a_share_the_holder_no_longer_has() {
        val holder = ShareHolder()
        val share = (holder.offer(parsed()) as Offer.Active).share
        holder.markEligible(share.id)
        holder.finish(share.id)

        val released = holder.release(share.id)

        assertFalse("it was ended by the one that copied it", released.ended)
        assertNull(released.promoted)
        assertFalse(holder.release(999).ended)
    }

    @Test
    fun release_through_the_channel_says_nothing_ended_for_a_finished_share() {
        val holder = ShareHolder()
        val copier = Engine(holder)
        val waiter = Engine(holder)
        copier.channel.onIntent(send(0))
        val id = copier.activeId
        copier.call("markEligible", id)
        copier.call("finish", id)

        assertEquals(false, (waiter.call("release", id) as ChannelReply.Ok).value)
    }

    // ---- the engines of the process ----

    private class World(val holder: ShareHolder = ShareHolder(), val engines: ShareEngines = ShareEngines()) {
        val older = Engine(holder, engines)
        val newer = Engine(holder, engines)
    }

    private fun Engine.arrived() = pings.filter { it.first == "shareArrived" }.map { it.second["shareId"] }

    @Test
    fun a_promoted_share_goes_to_the_engine_that_ended_the_old_one_while_it_is_attached() {
        // The older engine owns the account: it copies share 1 while share 2 waits, and it is the
        // one that can take share 2 when it ends share 1.
        val world = World()
        val older = world.older
        val newer = world.newer
        older.channel.onIntent(send(0))
        val first = older.activeId
        older.channel.onIntent(send(1))
        older.call("markEligible", first)
        older.pings.clear()
        newer.pings.clear()

        older.call("finish", first)

        assertEquals(listOf<Any?>(older.activeId), older.arrived())
        assertEquals("the newer engine would end it while the older one holds the sheet", emptyList<Any?>(), newer.arrived())
    }

    @Test
    fun the_engine_that_is_left_is_told_of_the_active_share_after_a_detach() {
        val world = World()
        val older = world.older
        val newer = world.newer
        newer.channel.onIntent(send(0))
        val id = newer.activeId
        newer.call("markEligible", id)
        older.pings.clear()

        world.engines.detach(newer.channel)

        assertEquals("it can take or end the share without waiting for a poll", listOf<Any?>(id), older.arrived())
        assertEquals(true, (older.call("release", id) as ChannelReply.Ok).value)
    }

    @Test
    fun an_engine_that_detaches_through_the_engines_stops_its_copy() {
        val holder = ShareHolder()
        val engines = ShareEngines()
        val going = Engine(holder, engines)
        going.channel.onIntent(send(0))
        val id = going.activeId
        going.call("markEligible", id)
        val permit = holder.permitOf(id)!!

        engines.detach(going.channel)

        assertFalse(permit.isValid())
    }

    // ---- the route ----

    @Test
    fun an_announcement_goes_to_the_preferred_engine_while_it_is_attached_else_to_the_newest() {
        val log = ArrayList<String>()
        class Sink(val name: String) : ShareSink {
            override fun onIntent(intent: IntentSnapshot) = Unit
        }
        val route = ShareRoute<Sink>()
        val first = Sink("a")
        val second = Sink("b")
        route.attach(first)
        route.attach(second)

        route.announce(first) { log += it.name }
        route.announce { log += it.name }
        route.detach(first)
        route.announce(first) { log += it.name }

        assertEquals(listOf("a", "b", "b"), log)
    }

    @Test
    fun an_announcement_with_no_engine_is_dropped_because_the_next_engine_asks_for_the_share() {
        val route = ShareRoute<ShareSink>()
        route.announce { throw AssertionError("nobody to tell") }
    }

    @Test
    fun a_detached_channel_answers_every_method_detached_and_changes_nothing() {
        val holder = ShareHolder()
        val engines = ShareEngines()
        val first = Engine(holder, engines)
        first.channel.onIntent(send(0))
        val id = first.activeId
        first.call("markEligible", id)
        val permit = holder.permitOf(id)!!
        val second = Engine(holder, engines)
        engines.detach(first.channel)
        // The next engine takes the share over, as the activity that was recreated does.
        second.call("markEligible", id)
        val fresh = holder.permitOf(id)!!

        val late = mapOf<String, Any?>(
            "shareId" to id,
            "index" to 0,
            "directory" to "/nowhere",
            "name" to "s0",
            "capRoom" to 1_000L,
            "spaceRoom" to 1_000L,
            "declaredSize" to -1L,
        )
        assertEquals(ChannelReply.Error("detached"), first.call("release", id))
        assertEquals(ChannelReply.Error("detached"), first.call("describe", id))
        assertEquals(ChannelReply.Error("detached"), first.channel.call("copyItem", late))
        assertEquals(ChannelReply.Error("detached"), first.channel.call("activeShare", emptyMap()))

        assertFalse("the first engine's copy stays stopped", permit.isValid())
        assertTrue("the second engine's copy is untouched", fresh.isValid())
        assertEquals("the share is still the active one", id, second.activeId)
    }

    @Test
    fun the_engine_that_takes_a_share_after_the_first_detached_finishes_it_alone() {
        val holder = ShareHolder()
        val engines = ShareEngines()
        val first = Engine(holder, engines)
        first.channel.onIntent(send(0))
        val id = first.activeId
        first.call("markEligible", id)
        engines.detach(first.channel)
        val second = Engine(holder, engines)
        assertEquals(id, second.activeId)
        second.call("markEligible", id)

        // The first engine's late release must not end what the second one is copying.
        assertEquals(ChannelReply.Error("detached"), first.call("release", id))
        assertEquals(id, second.activeId)
        assertEquals(false, (Engine(holder, engines).call("release", id) as ChannelReply.Ok).value)

        second.call("finish", id)
        assertNull((second.channel.call("activeShare", emptyMap()) as ChannelReply.Ok).value)
    }
}
