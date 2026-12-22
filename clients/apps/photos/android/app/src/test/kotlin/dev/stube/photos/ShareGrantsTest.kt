package dev.stube.photos

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The app's own read right on a shared URI (photos-share-import 4.2, design D8): taken while the
 * receiving activity still holds the sender's grant, and given back when the share ends however it
 * ends, so none outlives its share.
 */
class ShareGrantsTest {
    private class Recording(var refuse: Set<String> = emptySet()) : UriGrants {
        val taken = ArrayList<String>()
        val released = ArrayList<String>()
        override fun take(uri: String): Boolean {
            taken += uri
            return uri !in refuse
        }

        override fun release(uri: String) {
            released += uri
        }
    }

    private fun parsed(vararg uris: String, refused: Int = 0) = ParsedShare(
        items = uris.mapIndexed { i, u -> IncomingMedia(i, u, "image/jpeg") },
        refused = List(refused) { RefusedMedia(100 + it, ItemRefusal.NotMedia) },
        leftOut = 0,
        refusal = null,
    )

    private fun counted(inner: Recording) = CountedGrants(inner)

    @Test
    fun a_share_takes_a_grant_for_each_of_its_items_and_for_nothing_else() {
        val inner = Recording()
        val holder = ShareHolder(grants = counted(inner))

        holder.take(parsed("content://p/0", "content://p/1", refused = 2))

        assertEquals(listOf("content://p/0", "content://p/1"), inner.taken)
        assertTrue(inner.released.isEmpty())
    }

    @Test
    fun an_item_left_out_by_its_type_is_granted_too_so_it_can_be_named_and_is_given_back() {
        val inner = Recording()
        val holder = ShareHolder(grants = counted(inner))
        val share = ParsedShare(
            items = listOf(IncomingMedia(0, "content://p/0", "image/jpeg")),
            refused = listOf(RefusedMedia(1, ItemRefusal.NotMedia)),
            leftOut = 0,
            refusal = null,
            unsupported = listOf(IncomingMedia(1, "content://p/1", "application/pdf")),
        )
        val held = (holder.offer(share) as Offer.Active).share
        holder.take(share)

        assertEquals(listOf("content://p/0", "content://p/1"), inner.taken)
        holder.finish(held.id)
        assertEquals(listOf("content://p/0", "content://p/1"), inner.released)
    }

    @Test
    fun finishing_the_active_share_gives_its_grants_back_and_not_the_next_ones() {
        val inner = Recording()
        val holder = ShareHolder(grants = counted(inner))
        val first = (holder.offer(parsed("content://p/0")) as Offer.Active).share
        holder.take(parsed("content://p/0"))
        val second = (holder.offer(parsed("content://q/0")) as Offer.Queued).share
        holder.take(parsed("content://q/0"))

        assertEquals(second, holder.finish(first.id))

        assertEquals(listOf("content://p/0"), inner.released)
    }

    @Test
    fun ending_a_waiting_share_gives_its_grants_back() {
        val inner = Recording()
        val holder = ShareHolder(grants = counted(inner))
        holder.offer(parsed("content://p/0"))
        val waiting = (holder.offer(parsed("content://q/0", "content://q/1")) as Offer.Queued).share
        holder.take(parsed("content://q/0", "content://q/1"))

        holder.finish(waiting.id)

        assertEquals(listOf("content://q/0", "content://q/1"), inner.released)
    }

    @Test
    fun a_refused_share_gives_its_grants_back_at_once() {
        val inner = Recording()
        val holder = ShareHolder(maxPending = 0, grants = counted(inner))
        holder.offer(parsed("content://p/0"))
        val over = parsed("content://q/0")
        holder.take(over)

        assertEquals(Offer.Refused(HoldRefusal.TooManyShares), holder.offer(over))

        assertEquals(listOf("content://q/0"), inner.released)
    }

    @Test
    fun a_cancel_alone_keeps_the_grants_until_the_share_is_finished() {
        val inner = Recording()
        val holder = ShareHolder(grants = counted(inner))
        val share = (holder.offer(parsed("content://p/0")) as Offer.Active).share
        holder.take(parsed("content://p/0"))

        holder.cancel(share.id)
        assertTrue(inner.released.isEmpty())

        holder.finish(share.id)
        assertEquals(listOf("content://p/0"), inner.released)
    }

    @Test
    fun one_uri_in_two_shares_is_given_back_when_the_last_of_them_ends() {
        val inner = Recording()
        val holder = ShareHolder(grants = counted(inner))
        val first = (holder.offer(parsed("content://p/0")) as Offer.Active).share
        holder.take(parsed("content://p/0"))
        val second = (holder.offer(parsed("content://p/0")) as Offer.Queued).share
        holder.take(parsed("content://p/0"))
        assertEquals(listOf("content://p/0"), inner.taken)

        holder.finish(first.id)
        assertTrue("the second share still needs it", inner.released.isEmpty())

        holder.finish(second.id)
        assertEquals(listOf("content://p/0"), inner.released)
    }

    @Test
    fun an_item_whose_grant_is_refused_is_still_counted_and_given_back() {
        val inner = Recording(refuse = setOf("content://p/0"))
        val holder = ShareHolder(grants = counted(inner))
        val share = (holder.offer(parsed("content://p/0", "content://p/1")) as Offer.Active).share

        holder.take(parsed("content://p/0", "content://p/1"))
        holder.finish(share.id)

        assertEquals(listOf("content://p/0", "content://p/1"), inner.taken)
        assertEquals(listOf("content://p/0", "content://p/1"), inner.released)
    }

    @Test
    fun a_grant_is_never_given_back_twice() {
        val inner = Recording()
        val holder = ShareHolder(grants = counted(inner))
        val share = (holder.offer(parsed("content://p/0")) as Offer.Active).share
        holder.take(parsed("content://p/0"))

        holder.finish(share.id)
        holder.finish(share.id)

        assertEquals(listOf("content://p/0"), inner.released)
    }

    @Test
    fun a_grant_that_was_refused_is_taken_again_by_the_next_take() {
        val inner = Recording(refuse = setOf("content://p/0"))
        val grants = counted(inner)

        assertEquals(false, grants.take("content://p/0"))
        inner.refuse = emptySet()
        assertEquals(true, grants.take("content://p/0"))
        assertEquals(true, grants.take("content://p/0"))

        assertEquals("asked again until it was taken, then once", listOf("content://p/0", "content://p/0"), inner.taken)
        grants.release("content://p/0")
        grants.release("content://p/0")
        assertTrue("the last of the three takes is still to come", inner.released.isEmpty())
        grants.release("content://p/0")
        assertEquals(listOf("content://p/0"), inner.released)
    }
}
