package dev.stube.photos

import java.io.FileNotFoundException
import java.io.InputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * A share intent whose extras cannot be read (photos-share-import 4.2b): the Android `Intent` is
 * faked behind [IntentSource], and what the snapshot says goes through the real channel with a
 * recording provider, so "no provider call" and "the next share is not poisoned" are checked on
 * the same path the activity uses.
 */
class IntentSnapshotReaderTest {
    @get:Rule
    val folder = TemporaryFolder()

    /** A stand-in for the platform's `Uri`: [FakeSource.uriText] is the only thing that knows it. */
    private class FakeUri(val text: String)

    private class FakeSource(
        var action: () -> String? = { ShareIntake.ACTION_SEND },
        var type: () -> String? = { "image/jpeg" },
        var extra: () -> Any? = { null },
        var extras: () -> List<*>? = { null },
        var clip: () -> List<String?>? = { null },
    ) : IntentSource {
        override fun action() = action.invoke()
        override fun type() = type.invoke()
        override fun streamExtra() = extra.invoke()
        override fun streamExtras() = extras.invoke()
        override fun clipUris() = clip.invoke()
        override fun uriText(value: Any?): String? = (value as? FakeUri)?.text
    }

    private class Provider : ShareProvider {
        val opened = java.util.Collections.synchronizedList(mutableListOf<String>())
        override fun open(uri: String, requireOriginal: Boolean): InputStream {
            opened += uri
            throw FileNotFoundException()
        }
    }

    private class Describer : ShareDescriber {
        val asked = java.util.Collections.synchronizedList(mutableListOf<String>())
        override fun describe(uri: String): ItemMetadata? {
            asked += uri
            return null
        }
    }

    private val provider = Provider()
    private val describer = Describer()
    private val holder = ShareHolder()
    private val pings = java.util.Collections.synchronizedList(mutableListOf<Pair<String, Map<String, Any?>>>())
    private val channel = ShareChannel(
        holder,
        { ShareCopy(provider, false) },
        describer,
        { listOf(folder.root) },
        { m, a -> pings += m to a },
    )

    private val actions = listOf(ShareIntake.ACTION_SEND, ShareIntake.ACTION_SEND_MULTIPLE)

    private fun boom(): Nothing = throw SecurityException("/data/user/0/secret/path content://p/secret")

    private fun arrive(source: IntentSource) {
        val snapshot = IntentSnapshotReader.read(source)
        assertNotNull(snapshot)
        channel.onIntent(snapshot!!)
    }

    private fun urisOf(source: IntentSource): List<String?> {
        val snapshot = IntentSnapshotReader.read(source)!!
        return (snapshot.extraStreams + snapshot.clipItems).map { it.uri }
    }

    private fun assertRefusedEmptyWithoutAnyProviderCall() {
        assertEquals(listOf("shareRefused" to mapOf<String, Any?>("reason" to "empty")), pings)
        assertNull(holder.active)
        assertTrue(holder.pending.isEmpty())
        assertTrue("no provider call", provider.opened.isEmpty() && describer.asked.isEmpty())
    }

    // ---- unreadable extras: an empty share, never a crash ----

    @Test
    fun every_part_throwing_is_an_empty_share_refused_without_a_provider_call() {
        for (action in actions) {
            pings.clear()
            val source = FakeSource(
                action = { action },
                type = { boom() },
                extra = { boom() },
                extras = { boom() },
                clip = { boom() },
            )

            arrive(source)

            assertRefusedEmptyWithoutAnyProviderCall()
        }
    }

    @Test
    fun the_failure_never_leaves_the_reader_not_even_for_a_runtime_exception_of_another_kind() {
        val failures = listOf<() -> Nothing>(
            { throw ClassCastException("String cannot be cast to Uri") },
            { throw IllegalStateException() },
            { throw NullPointerException() },
            { throw UnsupportedOperationException() },
            { throw IndexOutOfBoundsException() },
            { throw SecurityException("grant") },
        )
        for (action in actions) for (fail in failures) {
            val snapshot = IntentSnapshotReader.read(
                FakeSource(action = { action }, extra = { fail() }, extras = { fail() }, clip = { fail() }),
            )
            assertEquals(emptyList<IntentStream>(), snapshot!!.extraStreams)
            assertEquals(emptyList<IntentStream>(), snapshot.clipItems)
        }
    }

    @Test
    fun an_action_that_cannot_be_read_is_not_a_share_and_not_a_crash() {
        assertNull(IntentSnapshotReader.read(FakeSource(action = { boom() })))
        assertNull(IntentSnapshotReader.read(FakeSource(action = { null })))
        assertNull(IntentSnapshotReader.read(FakeSource(action = { "android.intent.action.MAIN" })))
    }

    @Test
    fun a_type_that_cannot_be_read_is_no_declared_type_and_the_items_still_arrive() {
        val snapshot = IntentSnapshotReader.read(
            FakeSource(type = { boom() }, extra = { FakeUri("content://p/1") }),
        )!!

        assertNull(snapshot.type)
        assertEquals(listOf<String?>("content://p/1"), snapshot.extraStreams.map { it.uri })
    }

    // ---- the next valid share is not poisoned by the refused one ----

    @Test
    fun the_next_valid_share_is_accepted_after_refused_ones_and_nothing_is_held_meanwhile() {
        for (action in actions) {
            arrive(FakeSource(action = { action }, extra = { boom() }, extras = { boom() }, clip = { boom() }))
        }
        arrive(FakeSource(action = { ShareIntake.ACTION_SEND }, extra = { boom() }, clip = { null }))
        assertEquals(3, pings.size)
        assertNull(holder.active)
        assertTrue(holder.pending.isEmpty())
        pings.clear()

        arrive(
            FakeSource(
                action = { ShareIntake.ACTION_SEND_MULTIPLE },
                extras = { listOf(FakeUri("content://p/1"), FakeUri("content://p/2")) },
            ),
        )

        assertEquals(listOf("shareArrived"), pings.map { it.first })
        assertEquals(listOf("content://p/1", "content://p/2"), holder.active!!.parsed.items.map { it.uri })
        assertTrue("no provider call", provider.opened.isEmpty() && describer.asked.isEmpty())
    }

    @Test
    fun refused_empty_shares_do_not_count_against_the_bounds_or_take_the_waiting_place() {
        repeat(300) { arrive(FakeSource(extra = { boom() }, clip = { boom() })) }
        pings.clear()

        arrive(FakeSource(extra = { FakeUri("content://p/first") }))
        arrive(FakeSource(extra = { FakeUri("content://p/second") }))
        assertEquals(listOf("shareArrived"), pings.map { it.first })
        assertEquals(1, holder.pending.size)

        val first = holder.active!!
        channel.call("finish", mapOf("shareId" to first.id))
        assertEquals(listOf("shareArrived", "shareArrived"), pings.map { it.first })
        assertEquals(listOf("content://p/second"), holder.active!!.parsed.items.map { it.uri })
    }

    @Test
    fun the_active_share_and_its_permit_are_untouched_by_a_refused_one() {
        arrive(FakeSource(extra = { FakeUri("content://p/live") }))
        val live = holder.active!!
        assertNotNull(holder.markEligible(live.id))
        pings.clear()

        arrive(FakeSource(extra = { boom() }, clip = { boom() }))

        assertEquals(listOf("shareRefused"), pings.map { it.first })
        assertEquals(live.id, holder.active!!.id)
        assertNotNull("the permit is still there", holder.markEligible(live.id))
        assertTrue(holder.pending.isEmpty())
    }

    // ---- the typed getters may answer null while the ClipData carries the URIs ----

    @Test
    fun a_typed_extra_that_answers_null_with_a_valid_clip_is_accepted_from_the_clip() {
        for (action in actions) {
            pings.clear()
            val source = FakeSource(
                action = { action },
                extra = { null },
                extras = { null },
                clip = { listOf("content://p/1", "content://p/2") },
            )

            assertEquals(listOf<String?>("content://p/1", "content://p/2"), urisOf(source))
            arrive(source)

            assertEquals(listOf("shareArrived"), pings.map { it.first })
            assertEquals(listOf("content://p/1", "content://p/2"), holder.active!!.parsed.items.map { it.uri })
            channel.call("finish", mapOf("shareId" to holder.active!!.id))
            pings.clear()
        }
    }

    @Test
    fun a_typed_extra_that_throws_with_a_valid_clip_is_accepted_from_the_clip() {
        for (action in actions) {
            val source = FakeSource(
                action = { action },
                extra = { throw ClassCastException() },
                extras = { throw android_bad_parcel() },
                clip = { listOf("content://p/1") },
            )

            assertEquals(listOf<String?>("content://p/1"), urisOf(source))
        }
    }

    @Test
    fun a_wrong_type_extra_with_a_valid_clip_is_accepted_from_the_clip() {
        for (action in actions) {
            val source = FakeSource(
                action = { action },
                extra = { "not a uri" },
                extras = { listOf("not a uri", 5) },
                clip = { listOf("content://p/1") },
            )

            assertEquals(listOf<String?>("content://p/1"), urisOf(source))
        }
    }

    @Test
    fun a_wrong_type_extra_with_no_usable_clip_is_empty() {
        for (action in actions) {
            for (clip in listOf<() -> List<String?>?>({ null }, { emptyList() }, { boom() })) {
                pings.clear()
                val source = FakeSource(
                    action = { action },
                    extra = { "not a uri" },
                    extras = { listOf("not a uri", 5, null) },
                    clip = clip,
                )

                arrive(source)

                assertRefusedEmptyWithoutAnyProviderCall()
            }
        }
    }

    @Test
    fun wrong_typed_elements_are_dropped_and_the_uris_among_them_stay() {
        val source = FakeSource(
            action = { ShareIntake.ACTION_SEND_MULTIPLE },
            extras = { listOf(FakeUri("content://p/1"), "x", null, FakeUri("content://p/2")) },
        )

        assertEquals(listOf<String?>("content://p/1", "content://p/2"), urisOf(source))
    }

    @Test
    fun a_clip_that_cannot_be_read_does_not_hide_a_readable_extra() {
        for (action in actions) {
            val source = FakeSource(
                action = { action },
                extra = { FakeUri("content://p/1") },
                extras = { listOf(FakeUri("content://p/1")) },
                clip = { boom() },
            )

            assertEquals(listOf<String?>("content://p/1"), urisOf(source))
        }
    }

    @Test
    fun an_extra_and_a_clip_that_repeat_each_other_are_one_item() {
        val source = FakeSource(
            extra = { FakeUri("content://p/1") },
            clip = { listOf("content://p/1") },
        )

        arrive(source)

        assertEquals(listOf("content://p/1"), holder.active!!.parsed.items.map { it.uri })
    }

    @Test
    fun a_failure_says_nothing_of_the_cause_in_any_ping() {
        arrive(FakeSource(extra = { boom() }, clip = { boom() }))

        assertTrue(!pings.toString().contains("secret") && !pings.toString().contains("content://"))
    }

    private fun android_bad_parcel(): RuntimeException = RuntimeException("Parcelable encountered ClassNotFoundException")
}
