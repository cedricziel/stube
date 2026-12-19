package dev.stube.photos

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A second intent while a share is active (singleTop, `onNewIntent`): kept
 * beside it within a bound, never in its place.
 */
class ShareHolderTest {
    private fun parsed(count: Int, from: Int = 0) = ParsedShare(
        items = (from until from + count).map { IncomingMedia(it, "content://p/$it", "image/jpeg") },
        refused = emptyList(),
        leftOut = 0,
        refusal = null,
    )

    private fun active(offer: Offer) = (offer as Offer.Active).share
    private fun queued(offer: Offer) = (offer as Offer.Queued).share

    @Test
    fun the_first_share_is_active() {
        val holder = ShareHolder()
        val first = active(holder.offer(parsed(2)))
        assertSame(first, holder.active)
        assertTrue(holder.pending.isEmpty())
    }

    @Test
    fun a_second_share_is_kept_and_the_active_one_is_untouched() {
        val holder = ShareHolder()
        val first = active(holder.offer(parsed(2)))
        val permit = holder.markEligible(first.id)!!
        val second = queued(holder.offer(parsed(1, from = 10)))
        assertSame(first, holder.active)
        assertEquals(listOf(second), holder.pending)
        assertEquals(parsed(2), holder.active!!.parsed)
        assertTrue("the active share keeps its permit", permit.isValid())
        assertNotEquals(first.id, second.id)
    }

    private fun assertNotEquals(a: Long, b: Long) = assertFalse(a == b)

    @Test
    fun a_third_share_over_the_bound_is_refused_with_a_reason() {
        val holder = ShareHolder(maxPending = 1)
        val first = active(holder.offer(parsed(1)))
        val second = queued(holder.offer(parsed(1, 10)))
        val third = holder.offer(parsed(1, 20))
        assertEquals(Offer.Refused(HoldRefusal.TooManyShares), third)
        assertSame(first, holder.active)
        assertEquals(listOf(second), holder.pending)
    }

    @Test
    fun the_total_item_count_is_bounded_across_active_and_pending() {
        val holder = ShareHolder(maxPending = 3, maxItems = 5)
        active(holder.offer(parsed(3)))
        assertEquals(Offer.Refused(HoldRefusal.TooManyItems), holder.offer(parsed(3, 10)))
        assertTrue(holder.pending.isEmpty())
        queued(holder.offer(parsed(2, 20)))
        assertEquals(Offer.Refused(HoldRefusal.TooManyItems), holder.offer(parsed(1, 30)))
    }

    @Test
    fun a_refusal_changes_nothing() {
        val holder = ShareHolder(maxPending = 0)
        val first = active(holder.offer(parsed(1)))
        assertEquals(Offer.Refused(HoldRefusal.TooManyShares), holder.offer(parsed(1, 5)))
        assertSame(first, holder.active)
        assertTrue(holder.pending.isEmpty())
    }

    @Test
    fun a_share_that_is_refused_whole_is_not_held() {
        val holder = ShareHolder()
        val whole = ParsedShare(emptyList(), emptyList(), 0, ShareRefusal.UnsupportedAction)
        assertEquals(Offer.Refused(HoldRefusal.NothingToShare), holder.offer(whole))
        assertNull(holder.active)
    }

    @Test
    fun finishing_the_active_share_promotes_the_oldest_pending_one() {
        val holder = ShareHolder(maxPending = 2)
        val first = active(holder.offer(parsed(1)))
        val second = queued(holder.offer(parsed(1, 10)))
        val third = queued(holder.offer(parsed(1, 20)))
        assertEquals(listOf(second, third), holder.pending)

        assertSame(second, holder.finish(first.id))

        assertSame(second, holder.active)
        assertEquals(listOf(third), holder.pending)
        assertSame(third, holder.finish(second.id))
        assertNull(holder.finish(third.id))
        assertNull(holder.active)
    }

    @Test
    fun the_ids_only_go_up_and_are_not_reused() {
        val holder = ShareHolder()
        val a = active(holder.offer(parsed(1)))
        holder.finish(a.id)
        val b = active(holder.offer(parsed(1)))
        assertTrue(b.id > a.id)
    }

    @Test
    fun only_the_active_share_gets_a_permit() {
        val holder = ShareHolder()
        val first = active(holder.offer(parsed(1)))
        val second = queued(holder.offer(parsed(1, 10)))
        assertNull(holder.markEligible(second.id))
        assertNull(holder.markEligible(999))
        assertNotNull(holder.markEligible(first.id))
    }

    @Test
    fun finishing_a_share_revokes_its_permit() {
        val holder = ShareHolder()
        val first = active(holder.offer(parsed(1)))
        val permit = holder.markEligible(first.id)!!
        holder.finish(first.id)
        assertFalse(permit.isValid())
        assertNull("nothing to decide for a finished share", holder.markEligible(first.id))
    }

    @Test
    fun finishing_a_pending_share_removes_it_and_leaves_the_active_one() {
        val holder = ShareHolder(maxPending = 2)
        val first = active(holder.offer(parsed(1)))
        val second = queued(holder.offer(parsed(1, 10)))
        assertNull(holder.finish(second.id))
        assertSame(first, holder.active)
        assertTrue(holder.pending.isEmpty())
    }

    @Test
    fun finishing_an_unknown_share_changes_nothing() {
        val holder = ShareHolder()
        val first = active(holder.offer(parsed(1)))
        assertNull(holder.finish(12345))
        assertSame(first, holder.active)
    }

    @Test
    fun the_default_bound_is_one_active_and_one_pending() {
        val holder = ShareHolder()
        assertEquals(1, holder.maxPending)
        // Two default-size shares fit, as the staging area takes 100 items a share.
        assertEquals(200, holder.maxItems)
    }
}
