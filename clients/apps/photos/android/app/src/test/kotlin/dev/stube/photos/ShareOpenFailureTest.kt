package dev.stube.photos

import java.io.ByteArrayInputStream
import java.io.File
import java.io.InputStream
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * A provider that fails with something that is not an `Exception` (photos-share-import 4.2b): an
 * `AssertionError` or a `LinkageError` from a content provider's code, even an `OutOfMemoryError`.
 * The caller gets one prompt, path-free answer, the place of the open comes back, and the next
 * call works.
 */
class ShareOpenFailureTest {
    @get:org.junit.Rule
    val freshBlocked = FreshBlockedProviders()

    @get:Rule
    val folder = TemporaryFolder()

    private val calls: ExecutorService = Executors.newCachedThreadPool { r -> Thread(r, "test-call").apply { isDaemon = true } }

    @After
    fun tidy() {
        calls.shutdownNow()
    }

    private val secret = "/data/user/0/dev.stube.photos/secret content://p/secret-name"

    /** A provider whose open of a bad URI throws what [fail] makes; the rest serve 10 bytes. */
    private class Provider(var fail: () -> Throwable) : ShareProvider {
        val opens = AtomicInteger()
        override fun open(uri: String, requireOriginal: Boolean): InputStream {
            opens.incrementAndGet()
            if (uri.startsWith("content://bad/")) throw fail()
            return ByteArrayInputStream(ByteArray(10) { 3 })
        }
    }

    private val fatals = CopyOnWriteArrayList<Throwable>()
    private val opener = BoundedOpener(2) { r ->
        Thread(r, "share-open").apply {
            isDaemon = true
            setUncaughtExceptionHandler { _, e -> fatals += e }
        }
    }
    private val admission = StreamAdmission(4)
    private val closers = ShareClosers.newPool(2, 4)

    private val dir: File by lazy { folder.newFolder("batch") }

    private fun holder() = ShareHolder(closer = closers)

    private fun permitFor(vararg uris: String, holder: ShareHolder = holder()): EligibilityPermit {
        val parsed = ParsedShare(uris.mapIndexed { i, u -> IncomingMedia(i, u, "image/jpeg") }, emptyList(), 0, null)
        return holder.markEligible((holder.offer(parsed) as Offer.Active).share.id)!!
    }

    private fun copier() = ShareCopy(Provider0(), false, opener = opener, closer = closers, admission = admission)

    private lateinit var provider: Provider
    private fun Provider0(): ShareProvider = provider

    private fun copy(permit: EligibilityPermit, name: String, budget: ShareBudget = ShareBudget(1000, 1000)): Future<List<ItemOutcome>> =
        calls.submit<List<ItemOutcome>> { copier().copy(permit, dir, listOf(CopyRequest(permit.shareId, 0, name)), budget) }

    private fun eventually(what: String, check: () -> Boolean) {
        val end = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (System.nanoTime() < end) {
            if (check()) return
            Thread.sleep(5)
        }
        throw AssertionError("not within 5 s: $what")
    }

    private fun assertFailsOnceWithNothingLeft(error: () -> Throwable) {
        provider = Provider(error)
        val budget = ShareBudget(1000, 1000)
        val permit = permitFor("content://bad/0")

        // A bounded wait: a call that hangs is the failure.
        val outcome = copy(permit, "s0", budget).get(3, TimeUnit.SECONDS)

        assertEquals("a failure of the provider, said without its words", listOf<ItemOutcome>(ItemOutcome.Unreadable(0, UnreadableCause.Io)), outcome)
        assertFalse("nothing of the cause in the outcome", outcome.toString().contains("secret"))
        eventually("the place of the open is back") { opener.outstanding == 0 }
        eventually("the place of the stream is back") { admission.outstanding == 0 }
        assertEquals("the budget is untouched", 0L, budget.spent)
        assertTrue("nothing is left in the batch", dir.list()!!.isEmpty())
        assertEquals(1, provider.opens.get())
    }

    // ---- the copy ----

    @Test
    fun an_assertion_error_from_the_provider_is_one_prompt_failure_and_frees_the_place() {
        assertFailsOnceWithNothingLeft { AssertionError(secret) }
    }

    @Test
    fun a_linkage_error_from_the_provider_is_one_prompt_failure_and_frees_the_place() {
        assertFailsOnceWithNothingLeft { NoClassDefFoundError(secret) }
    }

    @Test
    fun the_next_open_and_the_next_share_work_after_such_a_failure() {
        provider = Provider { AssertionError(secret) }
        repeat(3) { n ->
            assertEquals(
                listOf<ItemOutcome>(ItemOutcome.Unreadable(0, UnreadableCause.Io)),
                copy(permitFor("content://bad/$n"), "b$n").get(3, TimeUnit.SECONDS),
            )
        }
        eventually("every place is back") { opener.outstanding == 0 && admission.outstanding == 0 }

        val next = copy(permitFor("content://good/0"), "ok").get(3, TimeUnit.SECONDS)

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Copied(0, 10)), next)
        assertEquals(10L, File(dir, "ok").length())
    }

    @Test
    fun a_failing_open_does_not_stop_the_items_after_it_in_the_same_share() {
        provider = Provider { AssertionError(secret) }
        val permit = permitFor("content://bad/0", "content://good/1")

        val outcomes = calls.submit<List<ItemOutcome>> {
            copier().copy(permit, dir, listOf(CopyRequest(permit.shareId, 0, "a"), CopyRequest(permit.shareId, 1, "b")), ShareBudget(1000, 1000))
        }.get(3, TimeUnit.SECONDS)

        assertEquals(listOf(ItemOutcome.Unreadable(0, UnreadableCause.Io), ItemOutcome.Copied(1, 10)), outcomes)
    }

    @Test
    fun a_fatal_error_still_frees_the_waiter_the_place_and_is_then_left_to_the_thread() {
        provider = Provider { OutOfMemoryError(secret) }
        val budget = ShareBudget(1000, 1000)

        val outcome = copy(permitFor("content://bad/0"), "s0", budget).get(3, TimeUnit.SECONDS)

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Unreadable(0, UnreadableCause.Io)), outcome)
        eventually("the opener's place is back") { opener.outstanding == 0 }
        eventually("the stream's place is back") { admission.outstanding == 0 }
        eventually("the error went on to the thread, after the release") { fatals.isNotEmpty() }
        assertTrue(fatals.single() is OutOfMemoryError)
        assertEquals(0L, budget.spent)
        assertEquals(
            listOf<ItemOutcome>(ItemOutcome.Copied(0, 10)),
            copy(permitFor("content://good/0"), "after").get(3, TimeUnit.SECONDS),
        )
    }

    @Test
    fun an_error_that_is_not_fatal_is_not_passed_to_the_thread() {
        provider = Provider { AssertionError(secret) }
        copy(permitFor("content://bad/0"), "s0").get(3, TimeUnit.SECONDS)
        eventually("the place is back") { opener.outstanding == 0 }

        assertTrue(fatals.isEmpty())
    }

    @Test
    fun a_failure_after_the_waiter_gave_up_frees_the_place_too() {
        val gate = java.util.concurrent.CountDownLatch(1)
        val entered = java.util.concurrent.CountDownLatch(1)
        provider = Provider {
            entered.countDown()
            gate.await(5, TimeUnit.SECONDS)
            AssertionError(secret)
        }
        val permit = permitFor("content://bad/0")
        val running = copy(permit, "s0")
        assertTrue(entered.await(5, TimeUnit.SECONDS))

        permit.cancel()
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), running.get(3, TimeUnit.SECONDS))
        gate.countDown()

        eventually("the opener's place is back") { opener.outstanding == 0 }
        eventually("the stream's place is back") { admission.outstanding == 0 }
    }

    @Test
    fun the_opener_place_of_a_failing_open_is_given_back_exactly_once() {
        for (error in listOf<() -> Throwable>({ AssertionError(secret) }, { NoClassDefFoundError(secret) }, { OutOfMemoryError(secret) })) {
            val bounded = BoundedOpener(2) { r -> Thread(r, "share-open").apply { isDaemon = true; setUncaughtExceptionHandler { _, _ -> } } }
            provider = Provider(error)
            val failing = ShareCopy(provider, false, opener = bounded, closer = closers, admission = StreamAdmission(8))
            repeat(3) { n ->
                val permit = permitFor("content://bad/$n")
                val outcome = calls.submit<List<ItemOutcome>> {
                    failing.copy(permit, dir, listOf(CopyRequest(permit.shareId, 0, "f$n")), ShareBudget(1000, 1000))
                }.get(3, TimeUnit.SECONDS)
                assertEquals(listOf<ItemOutcome>(ItemOutcome.Unreadable(0, UnreadableCause.Io)), outcome)
            }
            eventually("the place is back") { bounded.outstanding == 0 }

            // Not one place more than the bound: two blocked opens fill it and the third is refused.
            val hold = java.util.concurrent.CountDownLatch(1)
            val started = java.util.concurrent.CountDownLatch(2)
            repeat(2) { bounded.execute { started.countDown(); hold.await(10, TimeUnit.SECONDS) } }
            assertTrue(started.await(5, TimeUnit.SECONDS))
            assertEquals(2, bounded.outstanding)
            try {
                bounded.execute { }
                throw AssertionError("a third open was admitted: the places were given back more than once")
            } catch (_: java.util.concurrent.RejectedExecutionException) {
                // The bound holds.
            } finally {
                hold.countDown()
            }
            eventually("both places back, never below none") { bounded.outstanding == 0 }
        }
    }

    // ---- through the channel: what goes on the wire ----

    private val pings = java.util.Collections.synchronizedList(mutableListOf<Pair<String, Map<String, Any?>>>())
    private val describer = object : ShareDescriber {
        var fail: (() -> Throwable)? = null
        override fun describe(uri: String): ItemMetadata? {
            fail?.let { throw it() }
            return ItemMetadata("n", 1)
        }
    }

    private val staging: File by lazy { folder.newFolder("staging") }

    private fun channel(): Pair<ShareChannel, ShareHolder> {
        val holder = holder()
        return ShareChannel(holder, { copier() }, describer, { listOf(staging) }, { m, a -> pings += m to a }) to holder
    }

    private fun arrive(channel: ShareChannel, holder: ShareHolder, vararg uris: String): Long {
        channel.onIntent(IntentSnapshot(ShareIntake.ACTION_SEND_MULTIPLE, "image/jpeg", uris.map { IntentStream(it, null) }, emptyList()))
        return holder.active!!.id
    }

    @Test
    fun the_wire_reply_to_a_copy_whose_open_throws_an_error_is_the_existing_io_code_and_path_free() {
        for (error in listOf<() -> Throwable>({ AssertionError(secret) }, { NoClassDefFoundError(secret) }, { OutOfMemoryError(secret) })) {
            provider = Provider(error)
            val (channel, holder) = channel()
            val id = arrive(channel, holder, "content://bad/0")
            channel.call("markEligible", mapOf("shareId" to id))
            val target = File(staging, "b${System.nanoTime()}").also { it.mkdirs() }

            val reply = calls.submit<ChannelReply> {
                channel.call(
                    "copyItem",
                    mapOf("shareId" to id, "index" to 0L, "directory" to target.path, "name" to "s0", "capRoom" to 1000L, "spaceRoom" to 1000L, "declaredSize" to -1L),
                )
            }.get(3, TimeUnit.SECONDS)

            assertEquals(ChannelReply.Ok(mapOf("outcome" to "unreadable", "cause" to "io")), reply)
            assertFalse(reply.toString().contains("secret"))
            assertTrue("nothing is left in the batch", target.list()!!.isEmpty())
        }
    }

    @Test
    fun a_describer_that_throws_an_error_is_no_metadata_not_a_hang_and_the_next_call_works() {
        provider = Provider { AssertionError() }
        val (channel, holder) = channel()
        val id = arrive(channel, holder, "content://good/0", "content://good/1")
        channel.call("markEligible", mapOf("shareId" to id))
        describer.fail = { AssertionError(secret) }

        val reply = calls.submit<ChannelReply> { channel.call("describe", mapOf("shareId" to id)) }.get(3, TimeUnit.SECONDS)

        assertEquals(2, ((reply as ChannelReply.Ok).value as List<*>).size)
        assertFalse(reply.toString().contains("secret"))
        describer.fail = null
        val again = calls.submit<ChannelReply> { channel.call("describe", mapOf("shareId" to id)) }.get(3, TimeUnit.SECONDS)
        assertEquals("n", (((again as ChannelReply.Ok).value as List<*>)[0] as Map<*, *>)["displayName"])
    }
}
