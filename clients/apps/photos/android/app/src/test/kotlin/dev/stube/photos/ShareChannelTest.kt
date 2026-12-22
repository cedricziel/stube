package dev.stube.photos

import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The channel calls over plain maps (photos-share-import 4.2b): no framework, no URI from Dart. */
class ShareChannelTest {
    @get:org.junit.Rule
    val freshBlocked = FreshBlockedProviders()

    @get:Rule
    val folder = TemporaryFolder()

    private class Provider : ShareProvider {
        val opened: MutableList<String> = java.util.Collections.synchronizedList(mutableListOf<String>())
        val bytes = java.util.concurrent.ConcurrentHashMap<String, () -> InputStream>()
        override fun open(uri: String, requireOriginal: Boolean): InputStream {
            opened += uri
            return (bytes[uri] ?: throw FileNotFoundException(uri))()
        }

        fun serve(uri: String, size: Int) {
            bytes[uri] = { java.io.ByteArrayInputStream(ByteArray(size) { 7 }) }
        }
    }

    private class Describer : ShareDescriber {
        val asked: MutableList<String> = java.util.Collections.synchronizedList(mutableListOf<String>())
        val meta = HashMap<String, ItemMetadata?>()
        override fun describe(uri: String): ItemMetadata? {
            asked += uri
            return meta[uri]
        }
    }

    private val provider = Provider()
    private val describer = Describer()
    private val holder = ShareHolder()
    private val pings = java.util.Collections.synchronizedList(mutableListOf<Pair<String, Map<String, Any?>>>())
    private val root: File by lazy { folder.newFolder("staging") }
    private val batch: File by lazy { File(root, "batch").also { it.mkdirs() } }

    private fun channel(h: ShareHolder = holder) = ShareChannel(
        h,
        { ShareCopy(provider, false) },
        describer,
        { listOf(root) },
        { m, a -> pings += m to a },
    )

    private val channel by lazy { channel() }

    private fun send(vararg uris: String, type: String = "image/jpeg") = IntentSnapshot(
        ShareIntake.ACTION_SEND_MULTIPLE,
        type,
        uris.map { IntentStream(it, null) },
        emptyList(),
    )

    private fun arrive(vararg uris: String): Long {
        channel.onIntent(send(*uris))
        return (channel.call("activeShare", emptyMap()) as ChannelReply.Ok).let { (it.value as Map<*, *>)["shareId"] as Long }
    }

    private fun ok(reply: ChannelReply): Any? = (reply as ChannelReply.Ok).value
    private fun err(reply: ChannelReply): String = (reply as ChannelReply.Error).code

    private fun copyArgs(id: Long, index: Int, name: String = "s$index", dir: File = batch, extra: Map<String, Any?> = emptyMap()) =
        mapOf<String, Any?>(
            "shareId" to id,
            "index" to index,
            "directory" to dir.path,
            "name" to name,
            "capRoom" to 1_000_000L,
            "spaceRoom" to 1_000_000L,
            "declaredSize" to -1L,
        ) + extra

    // ---- what the intent says: no provider is asked ----

    @Test
    fun no_active_share_is_null() {
        assertEquals(null, ok(channel.call("activeShare", emptyMap())))
    }

    @Test
    fun an_arriving_share_is_announced_and_asks_the_provider_nothing() {
        val id = arrive("content://p/0", "content://p/1")

        assertEquals(listOf("shareArrived"), pings.map { it.first })
        assertEquals(mapOf("shareId" to id, "itemCount" to 2, "leftOut" to 0, "refused" to emptyList<Any>()), pings.single().second)
        assertTrue(provider.opened.isEmpty())
        assertTrue(describer.asked.isEmpty())
    }

    @Test
    fun items_the_intent_refuses_are_reported_with_their_reason_and_no_uri() {
        channel.onIntent(
            IntentSnapshot(
                ShareIntake.ACTION_SEND_MULTIPLE,
                null,
                listOf(IntentStream("content://p/0", "image/png"), IntentStream("file:///etc/passwd", "image/png"), IntentStream("content://p/2", "application/pdf")),
                emptyList(),
            ),
        )

        val share = ok(channel.call("activeShare", emptyMap())) as Map<*, *>

        assertEquals(1, share["itemCount"])
        assertEquals(
            listOf(mapOf("index" to 1, "reason" to "not_content_uri"), mapOf("index" to 2, "reason" to "not_media")),
            share["refused"],
        )
        assertFalse(share.toString().contains("passwd"))
    }

    @Test
    fun an_intent_that_is_not_a_share_is_ignored() {
        channel.onIntent(IntentSnapshot("android.intent.action.MAIN", null, emptyList(), emptyList()))

        assertTrue(pings.isEmpty())
        assertEquals(null, holder.active)
    }

    @Test
    fun an_empty_share_is_refused_with_its_reason() {
        channel.onIntent(IntentSnapshot(ShareIntake.ACTION_SEND, "image/png", emptyList(), emptyList()))

        assertEquals(listOf("shareRefused" to mapOf<String, Any?>("reason" to "empty")), pings)
        assertEquals(null, holder.active)
    }

    // ---- the eligibility check comes first ----

    @Test
    fun no_uri_is_opened_before_the_eligibility_check() {
        val id = arrive("content://p/0")
        provider.serve("content://p/0", 10)

        assertEquals("not_eligible", err(channel.call("describe", mapOf("shareId" to id))))
        assertEquals("not_eligible", err(channel.call("copyItem", copyArgs(id, 0))))

        assertTrue(provider.opened.isEmpty())
        assertTrue(describer.asked.isEmpty())
        assertTrue("nothing was written", batch.list()!!.isEmpty())
    }

    @Test
    fun the_permit_is_for_the_active_share_only() {
        val first = arrive("content://p/0")
        channel.onIntent(send("content://q/0"))

        assertEquals(1, ok(channel.call("markEligible", mapOf("shareId" to first))))
        assertEquals("not_active", err(channel.call("markEligible", mapOf("shareId" to first + 1))))
        assertEquals("not_active", err(channel.call("markEligible", mapOf("shareId" to 99L))))
        assertEquals("not_eligible", err(channel.call("copyItem", copyArgs(first + 1, 0))))
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun the_metadata_is_read_through_the_permit_and_made_fit_to_show() {
        val id = arrive("content://p/0", "content://p/1", "content://p/2")
        describer.meta["content://p/0"] = ItemMetadata("../../etc/IMG_1.jpg", 1234)
        describer.meta["content://p/1"] = null
        describer.meta["content://p/2"] = ItemMetadata("IMG_3.mp4", -5)
        channel.call("markEligible", mapOf("shareId" to id))

        val items = ok(channel.call("describe", mapOf("shareId" to id))) as List<*>

        assertEquals(
            listOf(
                mapOf("index" to 0, "displayName" to "IMG_1.jpg", "mediaType" to "image/jpeg", "size" to 1234L),
                mapOf("index" to 1, "displayName" to "shared", "mediaType" to "image/jpeg", "size" to -1L),
                mapOf("index" to 2, "displayName" to "IMG_3.mp4", "mediaType" to "image/jpeg", "size" to -1L),
            ),
            items,
        )
        assertEquals(listOf("content://p/0", "content://p/1", "content://p/2"), describer.asked)
        assertTrue("describe never opens the content", provider.opened.isEmpty())
    }

    @Test
    fun an_undecided_item_takes_the_providers_type_and_a_non_media_one_is_named_as_left_out() {
        // A mixed selection declares the wildcard; the provider's own type is read after the permit.
        channel.onIntent(send("content://p/0", "content://p/1", "content://p/2", "content://p/3", type = "*/*"))
        val id = (ok(channel.call("activeShare", emptyMap())) as Map<*, *>)["shareId"] as Long
        describer.meta["content://p/0"] = ItemMetadata("a.jpg", 10, "image/jpeg")
        describer.meta["content://p/1"] = ItemMetadata("b.mp4", 20, "video/mp4")
        describer.meta["content://p/2"] = ItemMetadata("c.pdf", 30, "application/pdf")
        describer.meta["content://p/3"] = ItemMetadata("d.bin", 40, null)
        assertTrue("nothing is asked before the permit", describer.asked.isEmpty())
        channel.call("markEligible", mapOf("shareId" to id))

        val items = ok(channel.call("describe", mapOf("shareId" to id))) as List<*>

        assertEquals(
            listOf(
                mapOf("index" to 0, "displayName" to "a.jpg", "mediaType" to "image/jpeg", "size" to 10L),
                mapOf("index" to 1, "displayName" to "b.mp4", "mediaType" to "video/mp4", "size" to 20L),
                // The provider says it is a PDF: not a photo or video, and the person is told.
                mapOf("index" to 2, "displayName" to "c.pdf", "mediaType" to "", "size" to 30L, "leftOut" to "not_media"),
                // The provider says nothing of its type: not claimed to be anything.
                mapOf("index" to 3, "displayName" to "d.bin", "mediaType" to "", "size" to 40L, "leftOut" to "type_unknown"),
            ),
            items,
        )
        assertTrue("describe never opens the content", provider.opened.isEmpty())
    }

    @Test
    fun an_item_declared_as_something_else_is_named_as_left_out_after_the_permit_and_never_copied() {
        channel.onIntent(
            IntentSnapshot(
                ShareIntake.ACTION_SEND_MULTIPLE,
                null,
                listOf(IntentStream("content://p/0", "image/jpeg"), IntentStream("content://p/1", "application/pdf")),
                emptyList(),
            ),
        )
        val id = (ok(channel.call("activeShare", emptyMap())) as Map<*, *>)["shareId"] as Long
        describer.meta["content://p/0"] = ItemMetadata("a.jpg", 10, "image/jpeg")
        describer.meta["content://p/1"] = ItemMetadata("../c.pdf", 30, "application/pdf")
        assertTrue("nothing is asked before the permit", describer.asked.isEmpty())
        channel.call("markEligible", mapOf("shareId" to id))

        val items = ok(channel.call("describe", mapOf("shareId" to id))) as List<*>

        assertEquals(
            listOf(
                mapOf("index" to 0, "displayName" to "a.jpg", "mediaType" to "image/jpeg", "size" to 10L),
                mapOf("index" to 1, "displayName" to "c.pdf", "mediaType" to "application/pdf", "size" to 30L, "leftOut" to "not_media"),
            ),
            items,
        )
        val copy = ok(channel.call("copyItem", copyArgs(id, 1))) as Map<*, *>
        assertEquals("refused", copy["outcome"])
        assertTrue("the item left out is never opened", provider.opened.isEmpty())
    }

    @Test
    fun a_declared_kind_with_a_wildcard_takes_the_providers_concrete_type_and_never_reaches_the_app_as_a_wildcard() {
        // Android declares `image/*` for a JPEG and a PNG together, and `video/*` for two videos.
        channel.onIntent(
            IntentSnapshot(
                ShareIntake.ACTION_SEND_MULTIPLE,
                "image/*",
                listOf(
                    IntentStream("content://p/0", null),
                    IntentStream("content://p/1", null),
                    IntentStream("content://p/2", null),
                    IntentStream("content://p/3", null),
                    IntentStream("content://p/4", null),
                ),
                emptyList(),
            ),
        )
        val id = (ok(channel.call("activeShare", emptyMap())) as Map<*, *>)["shareId"] as Long
        describer.meta["content://p/0"] = ItemMetadata("a.jpg", 10, "image/jpeg")
        describer.meta["content://p/1"] = ItemMetadata("b.png", 20, "image/png")
        // The provider names only a wildcard, or nothing: the sender said picture, so it stays one.
        describer.meta["content://p/2"] = ItemMetadata("c.webp", 30, "image/*")
        describer.meta["content://p/3"] = ItemMetadata("d.heic", 40, null)
        // The provider says it is something else: the provider wins.
        describer.meta["content://p/4"] = ItemMetadata("e.pdf", 50, "application/pdf")
        channel.call("markEligible", mapOf("shareId" to id))

        val items = (ok(channel.call("describe", mapOf("shareId" to id))) as List<*>).map { it as Map<*, *> }

        assertEquals(listOf("image/jpeg", "image/png", "", "", ""), items.map { it["mediaType"] })
        assertEquals(listOf(null, null, null, null, "not_media"), items.map { it["leftOut"] })
        assertTrue("no wildcard is ever handed on", items.none { (it["mediaType"] as String).contains("*") })
    }

    @Test
    fun a_wildcard_of_every_type_with_nothing_from_the_provider_is_not_claimed_to_be_media() {
        channel.onIntent(send("content://p/0", "content://p/1", type = "*/*"))
        val id = (ok(channel.call("activeShare", emptyMap())) as Map<*, *>)["shareId"] as Long
        describer.meta["content://p/0"] = ItemMetadata("a", 10, "*/*")
        describer.meta["content://p/1"] = ItemMetadata("b", 10, null)
        channel.call("markEligible", mapOf("shareId" to id))

        val items = (ok(channel.call("describe", mapOf("shareId" to id))) as List<*>).map { it as Map<*, *> }

        assertEquals(listOf("type_unknown", "type_unknown"), items.map { it["leftOut"] })
    }

    @Test
    fun a_declared_type_is_not_asked_of_the_provider() {
        val id = arrive("content://p/0")
        describer.meta["content://p/0"] = ItemMetadata("a.jpg", 10, "application/pdf")
        channel.call("markEligible", mapOf("shareId" to id))

        val items = ok(channel.call("describe", mapOf("shareId" to id))) as List<*>

        assertEquals("image/jpeg", (items.single() as Map<*, *>)["mediaType"])
    }

    @Test
    fun the_media_type_is_the_one_the_sender_declared() {
        channel.onIntent(
            IntentSnapshot(
                ShareIntake.ACTION_SEND_MULTIPLE,
                null,
                listOf(IntentStream("content://p/0", "image/heic"), IntentStream("content://p/1", "video/mp4")),
                emptyList(),
            ),
        )
        val id = (ok(channel.call("activeShare", emptyMap())) as Map<*, *>)["shareId"] as Long
        channel.call("markEligible", mapOf("shareId" to id))

        val items = ok(channel.call("describe", mapOf("shareId" to id))) as List<*>

        assertEquals(listOf("image/heic", "video/mp4"), items.map { (it as Map<*, *>)["mediaType"] })
    }

    @Test
    fun a_describer_that_throws_is_no_metadata_not_a_crash() {
        val id = arrive("content://p/0")
        val boom = ShareChannel(holder, { ShareCopy(provider, false) }, object : ShareDescriber {
            override fun describe(uri: String): ItemMetadata? = throw SecurityException("grant")
        }, { listOf(root) }, { _, _ -> })
        boom.call("markEligible", mapOf("shareId" to id))

        val items = ok(boom.call("describe", mapOf("shareId" to id))) as List<*>

        assertEquals("shared", (items.single() as Map<*, *>)["displayName"])
    }

    // ---- copying ----

    @Test
    fun an_item_is_copied_to_the_name_dart_chose_and_progress_is_pinged() {
        val id = arrive("content://p/0")
        provider.serve("content://p/0", 700_000)
        channel.call("markEligible", mapOf("shareId" to id))
        pings.clear()

        val reply = ok(channel.call("copyItem", copyArgs(id, 0, "s0"))) as Map<*, *>

        assertEquals(mapOf("outcome" to "copied", "size" to 700_000L), reply)
        assertEquals(700_000L, File(batch, "s0").length())
        assertEquals(listOf("s0"), batch.list()!!.toList())
        assertTrue(pings.any { it.first == "progress" && it.second["shareId"] == id && it.second["index"] == 0 })
    }

    @Test
    fun the_uri_is_the_intents_never_one_dart_sends() {
        val id = arrive("content://p/0")
        provider.serve("content://p/0", 10)
        provider.serve("content://evil/0", 10)
        channel.call("markEligible", mapOf("shareId" to id))

        channel.call("copyItem", copyArgs(id, 0, extra = mapOf("uri" to "content://evil/0", "path" to "/etc/passwd")))

        assertEquals(listOf("content://p/0"), provider.opened)
    }

    @Test
    fun an_index_the_intent_did_not_give_is_refused_without_a_provider_call() {
        val id = arrive("content://p/0")
        channel.call("markEligible", mapOf("shareId" to id))

        val reply = ok(channel.call("copyItem", copyArgs(id, 5))) as Map<*, *>

        assertEquals(mapOf("outcome" to "refused", "reason" to "not_in_share"), reply)
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun a_name_that_is_not_a_staging_id_is_refused() {
        val id = arrive("content://p/0")
        channel.call("markEligible", mapOf("shareId" to id))

        val reply = ok(channel.call("copyItem", copyArgs(id, 0, "../escape"))) as Map<*, *>

        assertEquals(mapOf("outcome" to "refused", "reason" to "bad_name"), reply)
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun an_unreadable_item_is_told_with_its_cause() {
        val id = arrive("content://p/0")
        provider.bytes["content://p/0"] = { throw SecurityException("grant") }
        channel.call("markEligible", mapOf("shareId" to id))

        val reply = ok(channel.call("copyItem", copyArgs(id, 0))) as Map<*, *>

        assertEquals(mapOf("outcome" to "unreadable", "cause" to "denied"), reply)
        assertTrue(batch.list()!!.isEmpty())
    }

    @Test
    fun the_room_dart_gives_is_the_room_the_copy_may_use() {
        val id = arrive("content://p/0")
        provider.serve("content://p/0", 5_000)
        channel.call("markEligible", mapOf("shareId" to id))

        val cap = ok(channel.call("copyItem", copyArgs(id, 0, extra = mapOf("capRoom" to 1_000L)))) as Map<*, *>
        val space = ok(channel.call("copyItem", copyArgs(id, 0, "t0", extra = mapOf("spaceRoom" to 1_000L)))) as Map<*, *>

        assertEquals(mapOf("outcome" to "budget", "which" to "cap"), cap)
        assertEquals(mapOf("outcome" to "budget", "which" to "no_space"), space)
        assertTrue(batch.list()!!.isEmpty())
    }

    @Test
    fun a_directory_outside_the_staging_roots_is_refused_before_anything_is_opened() {
        val id = arrive("content://p/0")
        provider.serve("content://p/0", 10)
        channel.call("markEligible", mapOf("shareId" to id))
        val elsewhere = folder.newFolder("elsewhere")

        assertEquals("bad_directory", err(channel.call("copyItem", copyArgs(id, 0, dir = elsewhere))))
        assertEquals("bad_directory", err(channel.call("copyItem", copyArgs(id, 0, dir = root))))
        assertEquals("bad_directory", err(channel.call("copyItem", copyArgs(id, 0, dir = File(batch, "../../elsewhere")))))

        assertTrue(provider.opened.isEmpty())
        assertTrue(elsewhere.list()!!.isEmpty())
    }

    @Test
    fun a_link_out_of_the_roots_is_not_followed() {
        val id = arrive("content://p/0")
        provider.serve("content://p/0", 10)
        channel.call("markEligible", mapOf("shareId" to id))
        val elsewhere = folder.newFolder("outside")
        val link = File(root, "link")
        java.nio.file.Files.createSymbolicLink(link.toPath(), elsewhere.toPath())

        assertEquals("bad_directory", err(channel.call("copyItem", copyArgs(id, 0, dir = link))))

        assertTrue(elsewhere.list()!!.isEmpty())
    }

    @Test
    fun arguments_of_the_wrong_kind_are_bad_args() {
        val id = arrive("content://p/0")
        channel.call("markEligible", mapOf("shareId" to id))

        assertEquals("bad_args", err(channel.call("copyItem", copyArgs(id, 0, extra = mapOf("name" to 5)))))
        assertEquals("bad_args", err(channel.call("copyItem", copyArgs(id, 0, extra = mapOf("capRoom" to "lots")))))
        assertEquals("bad_args", err(channel.call("copyItem", mapOf("shareId" to id))))
        assertEquals("bad_args", err(channel.call("describe", emptyMap())))
        assertEquals("bad_args", err(channel.call("finish", mapOf("shareId" to "x"))))
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun a_failed_deletion_is_the_fixed_code_with_the_bytes_that_stay() {
        val id = arrive("content://p/0")
        provider.bytes["content://p/0"] = {
            object : InputStream() {
                var n = 0
                override fun read(): Int = throw UnsupportedOperationException()
                override fun read(b: ByteArray, off: Int, len: Int): Int {
                    if (n >= 70_000) throw IOException("read failed")
                    val k = minOf(len, 70_000 - n)
                    n += k
                    return k
                }
            }
        }
        val failing = object : ShareFiles by RealShareFiles {
            override fun delete(file: File) = false
        }
        val broken = ShareChannel(holder, { ShareCopy(provider, false, failing) }, describer, { listOf(root) }, { _, _ -> })
        broken.call("markEligible", mapOf("shareId" to id))

        val reply = broken.call("copyItem", copyArgs(id, 0)) as ChannelReply.Error

        assertEquals("cleanup_failed", reply.code)
        assertEquals(mapOf("retainedBytes" to 70_000L), reply.details)
        assertFalse(reply.toString().contains(root.path))
        assertEquals("the share is stopped for good", "cancelled", (ok(broken.call("copyItem", copyArgs(id, 0, "s1"))) as Map<*, *>)["outcome"])
    }

    @Test
    fun a_declared_size_that_cannot_fit_is_told_without_opening() {
        val id = arrive("content://p/0")
        provider.serve("content://p/0", 10)
        channel.call("markEligible", mapOf("shareId" to id))

        val reply = ok(channel.call("copyItem", copyArgs(id, 0, extra = mapOf("capRoom" to 50L, "declaredSize" to 500L)))) as Map<*, *>

        assertEquals(mapOf("outcome" to "budget", "which" to "cap"), reply)
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun items_past_the_cap_are_counted_as_left_out() {
        channel.onIntent(send(*(0..100).map { "content://p/$it" }.toTypedArray()))

        val share = ok(channel.call("activeShare", emptyMap())) as Map<*, *>

        assertEquals(100, share["itemCount"])
        assertEquals(1, share["leftOut"])
    }

    // ---- cancel and finish ----

    private class Held : InputStream() {
        val blocked = CountDownLatch(1)
        private val released = CountDownLatch(1)
        @Volatile
        var closed = false
        override fun read(): Int = throw UnsupportedOperationException()
        override fun read(b: ByteArray, off: Int, len: Int): Int {
            blocked.countDown()
            released.await()
            throw IOException("closed")
        }

        override fun close() {
            closed = true
            released.countDown()
        }
    }

    private fun blockedCopy(stop: (Long) -> Unit): Map<*, *> {
        val id = arrive("content://p/0", "content://p/1")
        val held = Held()
        provider.bytes["content://p/0"] = { held }
        channel.call("markEligible", mapOf("shareId" to id))
        val pool = java.util.concurrent.Executors.newSingleThreadExecutor { r -> Thread(r).apply { isDaemon = true } }
        try {
            val running = pool.submit<ChannelReply> { channel.call("copyItem", copyArgs(id, 0)) }
            assertTrue(held.blocked.await(10, TimeUnit.SECONDS))

            stop(id)

            val reply = ok(running.get(10, TimeUnit.SECONDS)) as Map<*, *>
            assertTrue(held.closed)
            assertTrue(batch.list()!!.isEmpty())
            return reply
        } finally {
            pool.shutdownNow()
        }
    }

    @Test
    fun a_cancel_ends_a_copy_that_is_blocked_in_a_read() {
        val reply = blockedCopy { channel.call("cancel", mapOf("shareId" to it)) }

        assertEquals(mapOf("outcome" to "cancelled"), reply)
        assertEquals("the share is still held until it is finished", 2, ((ok(channel.call("activeShare", emptyMap())) as Map<*, *>)["itemCount"]))
    }

    @Test
    fun a_finish_ends_a_copy_that_is_blocked_in_a_read() {
        val reply = blockedCopy { channel.call("finish", mapOf("shareId" to it)) }

        assertEquals(mapOf("outcome" to "cancelled"), reply)
        assertEquals(null, ok(channel.call("activeShare", emptyMap())))
    }

    @Test
    fun a_finished_share_opens_nothing_more() {
        val id = arrive("content://p/0")
        provider.serve("content://p/0", 10)
        channel.call("markEligible", mapOf("shareId" to id))
        channel.call("finish", mapOf("shareId" to id))

        assertEquals("not_eligible", err(channel.call("copyItem", copyArgs(id, 0))))
        assertEquals("not_eligible", err(channel.call("describe", mapOf("shareId" to id))))
        assertTrue(provider.opened.isEmpty())
    }

    // ---- a second intent is kept apart ----

    @Test
    fun a_second_intent_waits_and_is_announced_when_the_first_is_finished() {
        val first = arrive("content://p/0")
        provider.serve("content://p/0", 10)
        provider.serve("content://q/0", 10)
        channel.onIntent(send("content://q/0", "content://q/1"))
        assertEquals("the waiting share is not announced yet", 1, pings.size)

        // The active share is untouched by the second intent.
        channel.call("markEligible", mapOf("shareId" to first))
        assertEquals(mapOf("outcome" to "copied", "size" to 10L), ok(channel.call("copyItem", copyArgs(first, 0))))
        assertEquals(first, (ok(channel.call("activeShare", emptyMap())) as Map<*, *>)["shareId"])

        channel.call("finish", mapOf("shareId" to first))

        assertEquals("shareArrived", pings.last().first)
        assertEquals(2, pings.last().second["itemCount"])
        assertEquals("the second share's URIs were never opened", listOf("content://p/0"), provider.opened)
        assertTrue(describer.asked.isEmpty())
    }

    @Test
    fun an_intent_past_the_bounds_is_refused_and_the_active_share_stays() {
        val first = arrive("content://p/0")
        channel.onIntent(send("content://q/0"))
        channel.onIntent(send("content://r/0"))

        assertEquals("shareRefused", pings.last().first)
        assertEquals("too_many_shares", pings.last().second["reason"])
        assertEquals(first, (ok(channel.call("activeShare", emptyMap())) as Map<*, *>)["shareId"])
    }

    @Test
    fun a_new_channel_over_the_same_holder_sees_the_held_share() {
        // The plugin is rebuilt on rotation or a new engine; the holder lives on in the process.
        val id = arrive("content://p/0", "content://p/1")

        val again = channel(holder)

        assertEquals(id, (ok(again.call("activeShare", emptyMap())) as Map<*, *>)["shareId"])
    }

    @Test
    fun an_unknown_call_is_refused() {
        assertEquals("unknown_method", err(channel.call("openUri", mapOf("uri" to "content://p/0"))))
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun an_item_keeps_its_type_when_only_the_metadata_query_fails() {
        val failing = { throw SecurityException("query") }
        assertEquals(ItemMetadata(null, null, "image/jpeg"), ItemDescription.of({ "image/jpeg" }, failing))
        assertEquals(
            ItemMetadata("a.jpg", 5L, "image/jpeg"),
            ItemDescription.of({ "image/jpeg" }, { ItemDescription.Row("a.jpg", 5L) }),
        )
        assertEquals(
            ItemMetadata("a.jpg", 5L, null),
            ItemDescription.of({ throw SecurityException("type") }, { ItemDescription.Row("a.jpg", 5L) }),
        )
        assertEquals(ItemMetadata(null, null, "image/jpeg"), ItemDescription.of({ "image/jpeg" }, { null }))
        assertNull(ItemDescription.of({ null }, failing))
    }
}
