package dev.stube.photos

import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream
import java.security.MessageDigest
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The streaming copy into the directory the staging area hands over (photos-share-import 4.2a). */
class ShareCopyTest {
    @get:org.junit.Rule
    val freshBlocked = FreshBlockedProviders()

    @get:Rule
    val folder = TemporaryFolder()

    private val dir: File by lazy { folder.newFolder("batch") }

    /** Bytes made on demand: nothing holds the whole file. */
    private class Generated(
        private val size: Long,
        private val seed: Int = 1,
        private val failAt: Long = -1,
        private val failWith: () -> IOException = { IOException("read failed") },
        private val denyAt: Long = -1,
        private val onRead: (position: Long) -> Unit = {},
    ) : InputStream() {
        @Volatile
        var position = 0L
            private set
        var maxRequest = 0
        @Volatile
        var reads = 0
        @Volatile
        var closed = false
        var closes = 0
        override fun read(): Int {
            val one = ByteArray(1)
            return if (read(one, 0, 1) < 0) -1 else one[0].toInt() and 0xff
        }

        override fun read(b: ByteArray, off: Int, len: Int): Int {
            reads++
            if (len > maxRequest) maxRequest = len
            onRead(position)
            if (denyAt in 0..position) throw SecurityException("grant expired")
            if (failAt in 0..position) throw failWith()
            if (position >= size) return -1
            val n = minOf(len.toLong(), size - position).toInt()
            for (i in 0 until n) b[off + i] = byteAt(position + i, seed)
            position += n
            return n
        }

        override fun close() {
            closed = true
            closes++
        }
    }

    private class Fake : ShareProvider {
        /** `open` runs on an opener thread, so everything it records is safe to read from a test. */
        val opened: MutableList<String> = java.util.Collections.synchronizedList(mutableListOf<String>())
        val flags: MutableList<Boolean> = java.util.Collections.synchronizedList(mutableListOf<Boolean>())
        val streams = java.util.concurrent.ConcurrentHashMap<String, Generated>()
        val make = java.util.concurrent.ConcurrentHashMap<String, () -> InputStream>()
        override fun open(uri: String, requireOriginal: Boolean): InputStream {
            opened += uri
            flags += requireOriginal
            val factory = make[uri] ?: throw FileNotFoundException("no $uri")
            return factory().also { if (it is Generated) streams[uri] = it }
        }

        fun serve(uri: String, size: Long, seed: Int = 1) {
            make[uri] = { Generated(size, seed) }
        }
    }

    private val provider = Fake()
    private val holder = ShareHolder()
    private fun permitOf(vararg uris: String): EligibilityPermit {
        val parsed = ParsedShare(
            uris.mapIndexed { i, u -> IncomingMedia(i, u, "image/jpeg") },
            emptyList(),
            0,
            null,
        )
        val share = (holder.offer(parsed) as Offer.Active).share
        return holder.markEligible(share.id)!!
    }

    /** The active share: items 0..19 are `content://p/<index>`. */
    private var permitCache: EligibilityPermit? = null
    private val permit: EligibilityPermit
        get() = permitCache ?: permitOf(*(0..19).map { "content://p/$it" }.toTypedArray()).also { permitCache = it }
    private fun copier(
        granted: Boolean = false,
        sync: (java.nio.channels.FileChannel) -> Unit = { it.force(true) },
        files: ShareFiles = RealShareFiles,
    ) = ShareCopy(provider, granted, files, sync)

    /** The closers close a stream off the copying thread: wait (at most 5 s) for that. */
    private fun assertClosedSoon(isClosed: () -> Boolean) {
        val end = System.nanoTime() + java.util.concurrent.TimeUnit.SECONDS.toNanos(5)
        while (!isClosed() && System.nanoTime() < end) Thread.sleep(2)
        assertTrue("the stream was closed", isClosed())
    }

    private fun req(i: Int, name: String = "item$i", declared: Long = -1) =
        CopyRequest(permit.shareId, i, name, declared)

    private fun big() = ShareBudget(capRoom = Long.MAX_VALUE / 4, spaceRoom = Long.MAX_VALUE / 4)

    private fun sha(stream: InputStream): String {
        val md = MessageDigest.getInstance("SHA-256")
        val buf = ByteArray(8192)
        while (true) {
            val n = stream.read(buf)
            if (n < 0) break
            md.update(buf, 0, n)
        }
        return md.digest().joinToString("") { "%02x".format(it) }
    }

    private fun expectedSha(size: Long, seed: Int = 1) = sha(Generated(size, seed))
    private fun fileSha(f: File) = f.inputStream().use { sha(it) }
    private fun names() = dir.list()!!.sorted()

    companion object {
        fun byteAt(pos: Long, seed: Int): Byte = ((pos * 31 + seed) % 251).toByte()
    }

    @Test
    fun copy_is_byte_identical_to_the_source() {
        val sizes = listOf(0L, 1L, 65_535L, 65_536L, 65_537L, 300_001L)
        sizes.forEachIndexed { i, size -> provider.serve("content://p/$i", size, seed = i + 3) }

        val out = copier().copy(permit, dir, sizes.indices.map { req(it) }, big())

        assertEquals(sizes.indices.map { ItemOutcome.Copied(it, sizes[it]) }, out)
        sizes.forEachIndexed { i, size ->
            val f = File(dir, "item$i")
            assertEquals(size, f.length())
            assertEquals("size $size", expectedSha(size, i + 3), fileSha(f))
        }
        assertEquals("no partial file is left", sizes.indices.map { "item$it" }.sorted(), names())
    }

    @Test
    fun copies_a_large_uri_in_chunks_without_loading_it() {
        val size = 12L * 1024 * 1024
        provider.serve("content://p/0", size)
        val progress = mutableListOf<Long>()

        val out = copier().copy(permit, dir, listOf(req(0)), big(), onProgress = { _, b -> progress += b })

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Copied(0, size)), out)
        val source = provider.streams.getValue("content://p/0")
        assertTrue("no read asks for more than 64 KiB: ${source.maxRequest}", source.maxRequest <= ShareCopy.CHUNK)
        assertTrue("read in many chunks: ${source.reads}", source.reads >= size / ShareCopy.CHUNK)
        assertEquals(expectedSha(size), fileSha(File(dir, "item0")))
        assertTrue("progress comes while copying, not once at the end", progress.size >= 12 * 2 - 1)
        assertEquals(size, progress.last())
        assertEquals(progress.sorted(), progress)
        assertClosedSoon { source.closed }
    }

    @Test
    fun the_chunk_is_64_kib() {
        assertEquals(64 * 1024, ShareCopy.CHUNK)
    }

    @Test
    fun unreadable_uri_marks_the_item_and_continues() {
        provider.make["content://p/0"] = { throw SecurityException("no grant") }
        provider.make["content://p/1"] = { throw FileNotFoundException("gone") }
        provider.make["content://p/2"] = { throw IOException("io") }
        provider.make["content://p/3"] = { throw IllegalStateException("provider died") }
        provider.serve("content://p/4", 100)

        val out = copier().copy(permit, dir, (0..4).map { req(it) }, big())

        assertEquals(
            listOf(
                ItemOutcome.Unreadable(0, UnreadableCause.Denied),
                ItemOutcome.Unreadable(1, UnreadableCause.Missing),
                ItemOutcome.Unreadable(2, UnreadableCause.Io),
                ItemOutcome.Unreadable(3, UnreadableCause.Io),
                ItemOutcome.Copied(4, 100),
            ),
            out,
        )
        assertEquals(listOf("item4"), names())
    }

    @Test
    fun a_grant_that_expires_while_reading_loses_only_that_item() {
        provider.make["content://p/0"] = { Generated(500_000, denyAt = 200_000) }
        provider.make["content://p/1"] = { Generated(500_000, failAt = 70_000) }
        provider.serve("content://p/2", 10)
        val budget = ShareBudget(1_000_000, 1_000_000)

        val out = copier().copy(permit, dir, (0..2).map { req(it) }, budget)

        assertEquals(
            listOf(
                ItemOutcome.Unreadable(0, UnreadableCause.Denied),
                ItemOutcome.Unreadable(1, UnreadableCause.Io),
                ItemOutcome.Copied(2, 10),
            ),
            out,
        )
        assertEquals("no partial file of either", listOf("item2"), names())
        assertEquals("what the failed items spent is given back", 10L, budget.spent)
        assertClosedSoon { provider.streams.getValue("content://p/0").closed }
        assertClosedSoon { provider.streams.getValue("content://p/1").closed }
    }

    @Test
    fun a_lying_declared_size_cannot_get_past_the_budget() {
        // Declared 10 bytes; the stream really has 5 MiB.
        provider.make["content://p/0"] = { Generated(5L * 1024 * 1024) }
        provider.serve("content://p/1", 50)
        val budget = ShareBudget(capRoom = 1024 * 1024, spaceRoom = Long.MAX_VALUE / 4)

        val out = copier().copy(permit, dir, listOf(req(0, declared = 10), req(1)), budget)

        assertEquals(listOf(ItemOutcome.BudgetExceeded(0, Overrun.Cap), ItemOutcome.Copied(1, 50)), out)
        assertEquals(listOf("item1"), names())
        assertEquals(50L, budget.spent)
        val source = provider.streams.getValue("content://p/0")
        assertTrue("the read stopped at the budget: ${source.position}", source.position <= 1024 * 1024 + ShareCopy.CHUNK)
        assertClosedSoon { source.closed }
    }

    @Test
    fun an_endless_stream_stops_at_the_budget() {
        provider.make["content://p/0"] = { Generated(Long.MAX_VALUE / 2) }
        val budget = ShareBudget(capRoom = 200_000, spaceRoom = 10_000_000)

        val out = copier().copy(permit, dir, listOf(req(0)), budget)

        assertEquals(listOf<ItemOutcome>(ItemOutcome.BudgetExceeded(0, Overrun.Cap)), out)
        assertTrue(dir.list()!!.isEmpty())
        assertEquals(0L, budget.spent)
    }

    @Test
    fun the_budget_counts_every_item_of_the_call() {
        provider.serve("content://p/0", 60_000)
        provider.serve("content://p/1", 60_000)
        provider.serve("content://p/2", 30_000)
        val budget = ShareBudget(capRoom = 100_000, spaceRoom = 1_000_000)

        val out = copier().copy(permit, dir, (0..2).map { req(it) }, budget)

        assertEquals(
            listOf(
                ItemOutcome.Copied(0, 60_000),
                ItemOutcome.BudgetExceeded(1, Overrun.Cap),
                ItemOutcome.Copied(2, 30_000),
            ),
            out,
        )
        assertEquals(90_000L, budget.spent)
        assertEquals(listOf("item0", "item2"), names())
    }

    @Test
    fun no_space_is_told_apart_from_the_account_cap_and_comes_first() {
        provider.serve("content://p/0", 50_000)
        provider.serve("content://p/1", 50_000)

        val space = copier().copy(permit, dir, listOf(req(0)), ShareBudget(capRoom = 10_000, spaceRoom = 10_000))
        assertEquals(listOf<ItemOutcome>(ItemOutcome.BudgetExceeded(0, Overrun.NoSpace)), space)

        val cap = copier().copy(permit, dir, listOf(req(1)), ShareBudget(capRoom = 10_000, spaceRoom = 100_000))
        assertEquals(listOf<ItemOutcome>(ItemOutcome.BudgetExceeded(1, Overrun.Cap)), cap)
    }

    @Test
    fun a_declared_size_that_cannot_fit_is_refused_without_reading() {
        provider.serve("content://p/0", 10)
        val out = copier().copy(
            permit,
            dir,
            listOf(req(0, declared = 5_000_000)),
            ShareBudget(capRoom = 1_000, spaceRoom = 1_000_000_000),
        )
        assertEquals(listOf<ItemOutcome>(ItemOutcome.BudgetExceeded(0, Overrun.Cap)), out)
        assertTrue("nothing was opened for a size that was only a hint", provider.opened.isEmpty())
    }

    @Test
    fun a_declared_size_is_judged_against_what_the_call_already_spent() {
        provider.serve("content://p/0", 60_000)
        provider.serve("content://p/1", 10)
        val budget = ShareBudget(capRoom = 100_000, spaceRoom = 1_000_000)

        val out = copier().copy(permit, dir, listOf(req(0), req(1, declared = 60_000)), budget)

        assertEquals(listOf(ItemOutcome.Copied(0, 60_000), ItemOutcome.BudgetExceeded(1, Overrun.Cap)), out)
        assertEquals("the second was refused on its hint, unread", listOf("content://p/0"), provider.opened)
    }

    @Test
    fun a_declared_size_past_the_free_space_is_no_space() {
        provider.serve("content://p/0", 10)
        val out = copier().copy(
            permit,
            dir,
            listOf(req(0, declared = 50_000)),
            ShareBudget(capRoom = 1_000_000, spaceRoom = 10_000),
        )
        assertEquals(listOf<ItemOutcome>(ItemOutcome.BudgetExceeded(0, Overrun.NoSpace)), out)
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun a_cancel_that_was_seen_once_stays_seen() {
        var fired = false
        provider.serve("content://p/0", 10)
        provider.serve("content://p/1", 10)
        provider.serve("content://p/2", 10)

        // True once, at the first question after the first item was published, and false again afterwards.
        val out = copier().copy(
            permit,
            dir,
            (0..2).map { req(it) },
            big(),
            isCancelled = {
                val now = !fired && File(dir, "item0").exists()
                if (now) fired = true
                now
            },
        )

        assertEquals(listOf(ItemOutcome.Copied(0, 10), ItemOutcome.Cancelled(1), ItemOutcome.Cancelled(2)), out)
    }

    @Test
    fun a_cancel_seen_inside_an_item_stays_seen_for_the_rest() {
        var fired = false
        provider.serve("content://p/0", 10)
        provider.serve("content://p/1", 10)

        // True once, at the first question after the first item was opened, and false again afterwards.
        val out = copier().copy(
            permit,
            dir,
            (0..1).map { req(it) },
            big(),
            isCancelled = {
                val now = !fired && provider.opened.isNotEmpty()
                if (now) fired = true
                now
            },
        )

        assertEquals(listOf(ItemOutcome.Cancelled(0), ItemOutcome.Cancelled(1)), out)
        assertEquals(listOf("content://p/0"), provider.opened)
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun a_name_taken_while_copying_is_not_overwritten() {
        provider.serve("content://p/0", 1_000)
        val budget = big()

        val out = copier(sync = {
            it.force(true)
            File(dir, "item0").writeText("theirs")
        }).copy(permit, dir, listOf(req(0)), budget)

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Refused(0, CopyRefusal.NameTaken)), out)
        assertEquals("theirs", File(dir, "item0").readText())
        assertEquals(listOf("item0"), names())
        assertEquals(0L, budget.spent)
    }

    @Test
    fun the_last_progress_report_is_the_whole_item() {
        provider.serve("content://p/0", 700_000)
        val progress = mutableListOf<Long>()
        copier().copy(permit, dir, listOf(req(0)), big(), onProgress = { _, b -> progress += b })
        assertEquals(listOf(524_288L, 700_000L), progress)
    }

    @Test
    fun the_outcome_reports_the_bytes_written_not_the_declared_size() {
        provider.serve("content://p/0", 1_234)
        val out = copier().copy(permit, dir, listOf(req(0, declared = 999_999)), big())
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Copied(0, 1_234)), out)
    }

    @Test
    fun cancelling_mid_copy_removes_the_partial_file_and_stops_reading() {
        var cancelled = false
        provider.make["content://p/0"] = { Generated(5_000_000, onRead = { if (it >= 300_000) cancelled = true }) }
        provider.serve("content://p/1", 10)
        provider.serve("content://p/2", 10)
        val budget = big()

        val out = copier().copy(permit, dir, (0..2).map { req(it) }, budget, isCancelled = { cancelled })

        assertEquals((0..2).map { ItemOutcome.Cancelled(it) }, out)
        assertTrue("no partial output at all", dir.list()!!.isEmpty())
        assertEquals(0L, budget.spent)
        val source = provider.streams.getValue("content://p/0")
        assertTrue(source.position < 400_000)
        assertClosedSoon { source.closed }
        assertEquals("later items were never opened", listOf("content://p/0"), provider.opened)
    }

    @Test
    fun items_finished_before_a_cancel_stay_copied() {
        var cancelled = false
        provider.serve("content://p/0", 100)
        provider.make["content://p/1"] = { Generated(1_000_000, onRead = { if (it >= 100_000) cancelled = true }) }
        provider.serve("content://p/2", 10)

        val out = copier().copy(permit, dir, (0..2).map { req(it) }, big(), isCancelled = { cancelled })

        assertEquals(
            listOf(ItemOutcome.Copied(0, 100), ItemOutcome.Cancelled(1), ItemOutcome.Cancelled(2)),
            out,
        )
        assertEquals(listOf("item0"), names())
    }

    @Test
    fun a_cancel_before_the_start_opens_nothing() {
        provider.serve("content://p/0", 10)
        val out = copier().copy(permit, dir, listOf(req(0)), big(), isCancelled = { true })
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        assertTrue(provider.opened.isEmpty())
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun a_revoked_permit_stops_the_copy_like_a_cancel() {
        provider.serve("content://p/0", 10)
        provider.serve("content://p/1", 10)
        val live = permit
        holder.finish(live.shareId)

        val out = copier().copy(live, dir, listOf(req(0), req(1)), big())

        assertEquals(listOf(ItemOutcome.Cancelled(0), ItemOutcome.Cancelled(1)), out)
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun the_bytes_are_written_into_one_file_that_is_synced_then_renamed() {
        provider.serve("content://p/0", 200_000)
        val seen = mutableListOf<List<String>>()
        val synced = mutableListOf<Long>()

        copier(sync = {
            it.force(true)
            seen += dir.list()!!.sorted()
            synced += dir.listFiles()!!.single().length()
        }).copy(permit, dir, listOf(req(0)), big())

        assertEquals("one temporary file, never a second full copy", listOf(listOf("item0.tmp")), seen)
        assertEquals("all the bytes were in it when it was synced", listOf(200_000L), synced)
        assertEquals(listOf("item0"), names())
    }

    @Test
    fun a_failed_sync_throws_and_leaves_no_partial_file() {
        provider.serve("content://p/0", 1_000)
        provider.serve("content://p/1", 1_000)
        val budget = big()
        try {
            copier(sync = { throw IOException("EIO") }).copy(permit, dir, listOf(req(0), req(1)), budget)
            fail("a write that cannot be made durable is not a copy")
        } catch (e: ShareWriteFailed) {
            assertEquals("write_failed", e.message)
        }
        assertTrue(dir.list()!!.isEmpty())
        assertEquals(0L, budget.spent)
        assertEquals("the next item was not started", listOf("content://p/0"), provider.opened)
    }

    @Test
    fun a_directory_that_is_not_there_fails_before_anything_is_opened() {
        provider.serve("content://p/0", 10)
        try {
            copier().copy(permit, File(folder.root, "missing"), listOf(req(0)), big())
            fail("expected a write failure")
        } catch (e: ShareWriteFailed) {
            // expected
        }
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun a_name_that_is_not_a_safe_staging_id_is_refused_without_opening() {
        provider.serve("content://p/0", 10)
        val bad = listOf("../x", "a/b", "", "lease", "LEASE", "manifest.json", "a.b", "x".repeat(65), "a b", "a\u0000", "é")
        val out = copier().copy(permit, dir, bad.mapIndexed { i, n -> CopyRequest(permit.shareId, i, n) }, big())

        assertEquals(bad.indices.map { ItemOutcome.Refused(it, CopyRefusal.BadName) }, out)
        assertTrue(provider.opened.isEmpty())
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun safe_names_are_the_staging_areas_rule() {
        // _safe in lib/import/staging_area.dart: ^[A-Za-z0-9_-]{1,64}$, not `lease` or `manifest.json`.
        assertTrue(ShareCopy.isSafeName("a"))
        assertTrue(ShareCopy.isSafeName("A_b-9"))
        assertTrue(ShareCopy.isSafeName("x".repeat(64)))
        assertFalse(ShareCopy.isSafeName("x".repeat(65)))
        assertFalse(ShareCopy.isSafeName("a.tmp"))
        assertFalse(ShareCopy.isSafeName("Lease"))
    }

    @Test
    fun a_name_already_taken_is_refused_and_the_file_is_not_touched() {
        File(dir, "item0").writeText("theirs")
        provider.serve("content://p/0", 10)
        provider.serve("content://p/1", 10)

        val out = copier().copy(permit, dir, listOf(req(0), req(1, name = "ITEM0")), big())

        assertEquals(
            listOf(ItemOutcome.Refused(0, CopyRefusal.NameTaken), ItemOutcome.Refused(1, CopyRefusal.NameTaken)),
            out,
        )
        assertEquals("theirs", File(dir, "item0").readText())
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun names_that_differ_only_by_case_are_one_name_within_a_call() {
        provider.serve("content://p/0", 10)
        provider.serve("content://p/1", 10)
        val out = copier().copy(permit, dir, listOf(req(0, "Aa"), req(1, "aA")), big())
        assertEquals(listOf(ItemOutcome.Copied(0, 10), ItemOutcome.Refused(1, CopyRefusal.NameTaken)), out)
    }

    @Test
    fun require_original_is_not_used_without_media_location_grant() {
        provider.serve("content://media/external/images/media/1", 10)
        provider.serve("content://media/external/video/media/2", 10)
        provider.serve("content://com.example.files/doc/3", 10)
        val own = permitOf(
            "content://media/external/images/media/1",
            "content://media/external/video/media/2",
            "content://com.example.files/doc/3",
        )
        val requests = listOf(
            CopyRequest(own.shareId, 0, "a"),
            CopyRequest(own.shareId, 1, "b"),
            CopyRequest(own.shareId, 2, "c"),
        )

        copier(granted = false).copy(own, dir, requests, big())
        assertEquals(listOf(false, false, false), provider.flags)
    }

    @Test
    fun require_original_is_used_only_under_the_grant_and_for_a_media_store_uri() {
        provider.serve("content://media/external/images/media/1", 10)
        provider.serve("content://com.example.files/doc/3", 10)
        provider.serve("content://media.evil/external/images/media/4", 10)
        val own = permitOf(
            "content://media/external/images/media/1",
            "content://com.example.files/doc/3",
            "content://media.evil/external/images/media/4",
        )
        val requests = listOf(
            CopyRequest(own.shareId, 0, "a"),
            CopyRequest(own.shareId, 1, "c"),
            CopyRequest(own.shareId, 2, "d"),
        )

        copier(granted = true).copy(own, dir, requests, big())

        assertEquals(listOf(true, false, false), provider.flags)
    }

    @Test
    fun a_media_store_uri_is_content_media_and_nothing_near_it() {
        assertTrue(ShareCopy.isMediaStoreUri("content://media/external/images/media/1"))
        assertTrue(ShareCopy.isMediaStoreUri("CONTENT://MEDIA/external/video/media/1"))
        assertFalse(ShareCopy.isMediaStoreUri("content://media.evil/x"))
        assertFalse(ShareCopy.isMediaStoreUri("content://com.android.providers.media.documents/document/image:1"))
        assertFalse(ShareCopy.isMediaStoreUri("content://x@media/1"))
        assertFalse(ShareCopy.isMediaStoreUri("file:///media/1"))
        assertFalse(ShareCopy.isMediaStoreUri("content:media/1"))
    }

    @Test
    fun no_provider_call_is_made_before_the_eligibility_permit() {
        // Parsing and holding take no provider at all; only a copy with a permit opens anything.
        val holder = ShareHolder()
        val parsed = ShareIntake.parse(
            IntentSnapshot(
                ShareIntake.ACTION_SEND_MULTIPLE,
                "image/*",
                listOf(IntentStream("content://p/0", "image/jpeg"), IntentStream("content://p/1", null)),
                listOf(IntentStream("content://p/2", "video/mp4")),
            ),
        )
        val share = (holder.offer(parsed) as Offer.Active).share
        holder.offer(parsed)
        ShareIntake.sanitizedName("a.jpg")
        holder.finish(holder.pending.firstOrNull()?.id ?: -1)

        assertTrue("parse, hold and queue asked the provider nothing", provider.opened.isEmpty())

        provider.serve("content://p/0", 5)
        val granted = holder.markEligible(share.id)!!
        copier().copy(granted, dir, listOf(CopyRequest(granted.shareId, 0, "item0")), big())
        assertEquals(listOf("content://p/0"), provider.opened)
    }

    // ---- a cancel or a finish seen late: after every blocking read, and before the move ----

    @Test
    fun a_cancel_during_the_read_that_returns_eof_publishes_nothing() {
        var cancelled = false
        provider.make["content://p/0"] = { Generated(1_000, onRead = { if (it >= 1_000) cancelled = true }) }
        val budget = big()

        var synced = 0
        val out = copier(sync = { synced++ }).copy(permit, dir, listOf(req(0)), budget, isCancelled = { cancelled })

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        assertTrue("no final file and no partial one", dir.list()!!.isEmpty())
        assertEquals(0L, budget.spent)
        assertEquals("a cancelled item is not even synced", 0, synced)
    }

    @Test
    fun a_finish_during_the_read_that_returns_eof_publishes_nothing() {
        provider.make["content://p/0"] = { Generated(1_000, onRead = { if (it >= 1_000) holder.finish(permit.shareId) }) }
        provider.serve("content://p/1", 10)

        var synced = 0
        val out = copier(sync = { synced++ }).copy(permit, dir, listOf(req(0), req(1)), big())

        assertEquals(listOf(ItemOutcome.Cancelled(0), ItemOutcome.Cancelled(1)), out)
        assertTrue(dir.list()!!.isEmpty())
        assertEquals(listOf("content://p/0"), provider.opened)
        assertEquals(0, synced)
    }

    @Test
    fun a_finish_during_a_read_that_returns_bytes_stops_the_copy_there() {
        provider.make["content://p/0"] = {
            Generated(5_000_000, onRead = { if (it >= 100_000) holder.finish(permit.shareId) })
        }

        val out = copier().copy(permit, dir, listOf(req(0)), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        assertTrue(dir.list()!!.isEmpty())
        val position = provider.streams.getValue("content://p/0").position
        assertTrue("stopped near the finish, not at the end: $position", position <= 100_000 + 2 * ShareCopy.CHUNK)
    }

    @Test
    fun a_cancel_during_a_read_that_returns_bytes_is_seen_before_the_next_write() {
        var cancelled = false
        provider.make["content://p/0"] = { Generated(1_000_000, onRead = { if (it >= 100_000) cancelled = true }) }

        val out = copier().copy(permit, dir, listOf(req(0)), big(), isCancelled = { cancelled })

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        assertTrue(dir.list()!!.isEmpty())
        // The chunk that was in flight when the cancel arrived is not written: the file never grows past it.
        assertTrue(provider.streams.getValue("content://p/0").position <= 100_000 + ShareCopy.CHUNK + ShareCopy.CHUNK)
    }

    @Test
    fun a_cancel_while_the_file_is_being_synced_publishes_nothing() {
        var cancelled = false
        provider.serve("content://p/0", 5_000)
        val budget = big()

        val out = copier(sync = {
            it.force(true)
            cancelled = true
        }).copy(permit, dir, listOf(req(0)), budget, isCancelled = { cancelled })

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        assertTrue("no final file, no temporary one", dir.list()!!.isEmpty())
        assertEquals(0L, budget.spent)
    }

    @Test
    fun a_finish_while_the_file_is_being_synced_publishes_nothing() {
        provider.serve("content://p/0", 5_000)
        provider.serve("content://p/1", 5_000)
        val budget = big()

        val out = copier(sync = {
            it.force(true)
            holder.finish(permit.shareId)
        }).copy(permit, dir, listOf(req(0), req(1)), budget)

        assertEquals(listOf(ItemOutcome.Cancelled(0), ItemOutcome.Cancelled(1)), out)
        assertTrue(dir.list()!!.isEmpty())
        assertEquals(0L, budget.spent)
        assertEquals(listOf("content://p/0"), provider.opened)
    }

    // ---- the partial file's bytes are refunded only once the file is gone ----

    private class FailingDelete(val real: ShareFiles = RealShareFiles) : ShareFiles by RealShareFiles {
        var deletes = 0
        override fun delete(file: File): Boolean {
            deletes++
            return false
        }
    }

    private fun expectFailure(code: String, body: () -> Unit): ShareWriteFailed {
        try {
            body()
        } catch (e: ShareWriteFailed) {
            assertEquals(code, e.code)
            return e
        }
        fail("expected ShareWriteFailed($code)")
        throw IllegalStateException()
    }

    @Test
    fun a_partial_file_that_cannot_be_deleted_fails_the_batch_and_keeps_its_bytes_charged_after_a_cancel() {
        var cancelled = false
        provider.make["content://p/0"] = { Generated(5_000_000, onRead = { if (it >= 300_000) cancelled = true }) }
        val budget = big()
        val files = FailingDelete()

        val failure = expectFailure("cleanup_failed") {
            copier(files = files).copy(permit, dir, listOf(req(0)), budget, isCancelled = { cancelled })
        }

        assertEquals(1, files.deletes)
        val leftover = File(dir, "item0.tmp")
        assertTrue("the partial file is still there", leftover.exists())
        assertEquals("what it still occupies stays charged", leftover.length(), budget.spent)
        assertEquals("and the failure says how much", leftover.length(), failure.retainedBytes)
        assertTrue(budget.spent > 0)
    }

    @Test
    fun a_partial_file_that_cannot_be_deleted_fails_the_batch_after_a_read_failure() {
        provider.make["content://p/0"] = { Generated(500_000, failAt = 70_000) }
        val budget = big()

        val failure = expectFailure("cleanup_failed") {
            copier(files = FailingDelete()).copy(permit, dir, listOf(req(0)), budget)
        }

        assertTrue("the partial file is still there", File(dir, "item0.tmp").exists())
        assertEquals(File(dir, "item0.tmp").length(), budget.spent)
        assertEquals(budget.spent, failure.retainedBytes)
        assertTrue(budget.spent > 0)
    }

    @Test
    fun a_partial_file_that_cannot_be_deleted_fails_the_batch_after_a_budget_stop() {
        provider.make["content://p/0"] = { Generated(5_000_000) }
        val budget = ShareBudget(capRoom = 200_000, spaceRoom = 10_000_000)

        val failure = expectFailure("cleanup_failed") {
            copier(files = FailingDelete()).copy(permit, dir, listOf(req(0)), budget)
        }

        assertTrue("the partial file is still there", File(dir, "item0.tmp").exists())
        assertEquals(File(dir, "item0.tmp").length(), budget.spent)
        assertEquals(budget.spent, failure.retainedBytes)
        assertTrue(budget.spent > 0)
    }

    @Test
    fun a_failed_deletion_stops_every_later_call_with_the_same_permit() {
        provider.make["content://p/0"] = { Generated(500_000, failAt = 70_000) }
        provider.serve("content://p/1", 10)
        val live = permit
        val budget = big()
        expectFailure("cleanup_failed") { copier(files = FailingDelete()).copy(live, dir, listOf(req(0)), budget) }
        val leftover = File(dir, "item0.tmp")
        val length = leftover.length()
        val spent = budget.spent

        val again = copier().copy(live, dir, listOf(req(1)), budget)

        assertEquals("the second call sees the abort", listOf<ItemOutcome>(ItemOutcome.Cancelled(1)), again)
        assertFalse(live.isValid())
        assertEquals("nothing else was opened", listOf("content://p/0"), provider.opened)
        assertEquals("the leaked bytes are neither refunded nor grown", spent, budget.spent)
        assertEquals(length, leftover.length())
    }

    @Test
    fun a_retry_over_a_leaked_temporary_file_is_name_taken_and_leaves_it_alone() {
        provider.make["content://p/0"] = { Generated(500_000, failAt = 70_000) }
        expectFailure("cleanup_failed") { copier(files = FailingDelete()).copy(permit, dir, listOf(req(0)), big()) }
        val leftover = File(dir, "item0.tmp")
        val before = leftover.readBytes()
        holder.finish(permit.shareId)
        provider.serve("content://p/0", 1_000)
        val fresh = permitOf("content://p/0")

        val out = copier().copy(fresh, dir, listOf(CopyRequest(fresh.shareId, 0, "item0")), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Refused(0, CopyRefusal.NameTaken)), out)
        assertArrayEquals("never truncated or replaced", before, leftover.readBytes())
        assertEquals("the provider was not asked for it again", listOf("content://p/0"), provider.opened)
    }

    @Test
    fun a_retry_over_an_existing_final_name_never_replaces_it() {
        provider.serve("content://p/0", 100, seed = 5)
        copier().copy(permit, dir, listOf(req(0)), big())
        val before = File(dir, "item0").readBytes()
        provider.serve("content://p/0", 300, seed = 9)

        val out = copier().copy(permit, dir, listOf(req(0)), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Refused(0, CopyRefusal.NameTaken)), out)
        assertArrayEquals(before, File(dir, "item0").readBytes())
        assertEquals(listOf("content://p/0"), provider.opened)
    }

    @Test
    fun a_deleted_partial_file_gives_its_bytes_back() {
        var cancelled = false
        provider.make["content://p/0"] = { Generated(5_000_000, onRead = { if (it >= 300_000) cancelled = true }) }
        val budget = big()
        copier().copy(permit, dir, listOf(req(0)), budget, isCancelled = { cancelled })
        assertEquals(0L, budget.spent)
    }

    // ---- exclusive creation: nothing existing is opened, truncated, followed or deleted ----

    private fun sentinel(name: String = "sentinel"): File =
        File(folder.root, name).also { it.writeText("do not touch") }

    private fun link(at: File, to: File) = java.nio.file.Files.createSymbolicLink(at.toPath(), to.toPath())

    @Test
    fun an_existing_temporary_file_is_neither_truncated_nor_deleted() {
        val theirs = File(dir, "item0.tmp").also { it.writeText("sentinel bytes") }
        provider.serve("content://p/0", 1_000)
        provider.serve("content://p/1", 10)

        val out = copier().copy(permit, dir, listOf(req(0), req(1)), big())

        assertEquals(listOf(ItemOutcome.Refused(0, CopyRefusal.NameTaken), ItemOutcome.Copied(1, 10)), out)
        assertEquals("sentinel bytes", theirs.readText())
        assertFalse("no final file for it", File(dir, "item0").exists())
        assertEquals(listOf("item0.tmp", "item1"), names())
    }

    @Test
    fun a_link_at_the_temporary_name_is_not_written_through() {
        val outside = sentinel()
        link(File(dir, "item0.tmp"), outside)
        provider.serve("content://p/0", 1_000)

        val out = copier().copy(permit, dir, listOf(req(0)), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Refused(0, CopyRefusal.NameTaken)), out)
        assertEquals("do not touch", outside.readText())
        assertTrue("the link is still theirs", java.nio.file.Files.isSymbolicLink(File(dir, "item0.tmp").toPath()))
        assertFalse(File(dir, "item0").exists())
    }

    @Test
    fun a_dangling_link_at_the_temporary_name_is_not_created_through() {
        val outside = File(folder.root, "not-there")
        link(File(dir, "item0.tmp"), outside)
        provider.serve("content://p/0", 1_000)

        val out = copier().copy(permit, dir, listOf(req(0)), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Refused(0, CopyRefusal.NameTaken)), out)
        assertFalse("nothing was created where the link points", outside.exists())
    }

    @Test
    fun a_link_or_file_at_the_final_name_is_never_overwritten_or_followed() {
        val outside = sentinel()
        link(File(dir, "item0"), outside)
        File(dir, "item1").writeText("theirs")
        link(File(dir, "item2"), File(folder.root, "not-there"))
        (0..2).forEach { provider.serve("content://p/$it", 100) }

        val out = copier().copy(permit, dir, (0..2).map { req(it) }, big())

        assertEquals((0..2).map { ItemOutcome.Refused(it, CopyRefusal.NameTaken) }, out)
        assertEquals("do not touch", outside.readText())
        assertEquals("theirs", File(dir, "item1").readText())
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun a_link_that_appears_at_the_final_name_while_copying_is_not_overwritten() {
        val outside = sentinel()
        provider.serve("content://p/0", 1_000)
        val budget = big()

        val out = copier(sync = {
            it.force(true)
            link(File(dir, "item0"), outside)
        }).copy(permit, dir, listOf(req(0)), budget)

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Refused(0, CopyRefusal.NameTaken)), out)
        assertEquals("do not touch", outside.readText())
        assertTrue(java.nio.file.Files.isSymbolicLink(File(dir, "item0").toPath()))
        assertFalse("our own partial file is gone", File(dir, "item0.tmp").exists())
        assertEquals(0L, budget.spent)
    }

    @Test
    fun a_dangling_link_that_appears_at_the_final_name_while_copying_is_not_replaced() {
        provider.serve("content://p/0", 1_000)

        val out = copier(sync = {
            it.force(true)
            link(File(dir, "item0"), File(folder.root, "not-there"))
        }).copy(permit, dir, listOf(req(0)), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Refused(0, CopyRefusal.NameTaken)), out)
        assertTrue(java.nio.file.Files.isSymbolicLink(File(dir, "item0").toPath()))
        assertFalse(File(dir, "item0.tmp").exists())
    }

    @Test
    fun a_link_as_the_directory_is_refused_before_anything_is_opened_or_written() {
        val real = folder.newFolder("real")
        val linked = File(folder.root, "linked")
        link(linked, real)
        provider.serve("content://p/0", 10)

        try {
            copier().copy(permit, linked, listOf(req(0)), big())
            fail("a link is not a batch directory")
        } catch (e: ShareWriteFailed) {
            assertEquals("bad_directory", e.code)
        }
        assertTrue(provider.opened.isEmpty())
        assertTrue("nothing was written through the link", real.list()!!.isEmpty())
    }

    @Test
    fun a_file_as_the_directory_is_refused() {
        val notDir = sentinel("plain-file")
        provider.serve("content://p/0", 10)
        try {
            copier().copy(permit, notDir, listOf(req(0)), big())
            fail("a file is not a batch directory")
        } catch (e: ShareWriteFailed) {
            assertEquals("bad_directory", e.code)
        }
        assertEquals("do not touch", notDir.readText())
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun a_temporary_file_that_is_ours_is_created_before_anything_is_opened() {
        // A source that cannot be opened leaves no file, and one that can be opened is opened only
        // once the temporary file is ours.
        File(dir, "item0.tmp").writeText("theirs")
        provider.serve("content://p/0", 10)
        copier().copy(permit, dir, listOf(req(0)), big())
        assertTrue(provider.opened.isEmpty())
    }

    // ---- the permit is for the active share's accepted items and nothing else ----

    @Test
    fun a_queued_shares_items_cannot_be_opened_with_the_active_permit() {
        val active = permit
        val queued = (holder.offer(
            ParsedShare(listOf(IncomingMedia(0, "content://queued/0", "image/jpeg")), emptyList(), 0, null),
        ) as Offer.Queued).share
        provider.serve("content://queued/0", 10)
        provider.serve("content://p/0", 10)

        val out = copier().copy(active, dir, listOf(CopyRequest(queued.id, 0, "stolen")), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Refused(0, CopyRefusal.NotInShare)), out)
        assertTrue("zero provider calls", provider.opened.isEmpty())
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun an_item_of_a_queued_share_with_the_same_index_opens_the_active_shares_uri_only() {
        val active = (holder.offer(
            ParsedShare(listOf(IncomingMedia(0, "content://active/0", "image/jpeg")), emptyList(), 0, null),
        ) as Offer.Active).share
        holder.offer(
            ParsedShare(listOf(IncomingMedia(0, "content://queued/0", "image/jpeg")), emptyList(), 0, null),
        )
        val own = holder.markEligible(active.id)!!
        provider.serve("content://active/0", 10)
        provider.serve("content://queued/0", 10)

        copier().copy(own, dir, listOf(CopyRequest(active.id, 0, "a")), big())

        assertEquals(listOf("content://active/0"), provider.opened)
    }

    @Test
    fun an_index_that_is_not_in_the_share_is_refused_without_a_provider_call() {
        provider.serve("content://p/0", 10)
        val shareId = permit.shareId
        val out = copier().copy(
            permit,
            dir,
            listOf(
                CopyRequest(shareId, 20, "a"),
                CopyRequest(shareId, 1000, "b"),
                CopyRequest(shareId, -1, "c"),
                CopyRequest(shareId + 1, 0, "d"),
                CopyRequest(0, 0, "e"),
            ),
            big(),
        )

        assertEquals(
            listOf(20, 1000, -1, 0, 0).map { ItemOutcome.Refused(it, CopyRefusal.NotInShare) },
            out,
        )
        assertTrue(provider.opened.isEmpty())
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun an_item_refused_at_parse_cannot_be_copied() {
        val parsed = ShareIntake.parse(
            IntentSnapshot(
                ShareIntake.ACTION_SEND_MULTIPLE,
                null,
                listOf(
                    IntentStream("file:///sdcard/secret.jpg", "image/jpeg"),
                    IntentStream("content://p/1", "application/pdf"),
                    IntentStream("content://p/2", "image/jpeg"),
                ),
                emptyList(),
            ),
        )
        val share = (holder.offer(parsed) as Offer.Active).share
        val own = holder.markEligible(share.id)!!
        provider.serve("content://p/2", 10)
        provider.make["file:///sdcard/secret.jpg"] = { Generated(10) }
        provider.make["content://p/1"] = { Generated(10) }

        val out = copier().copy(own, dir, (0..2).map { CopyRequest(share.id, it, "n$it") }, big())

        assertEquals(
            listOf(
                ItemOutcome.Refused(0, CopyRefusal.NotInShare),
                ItemOutcome.Refused(1, CopyRefusal.NotInShare),
                ItemOutcome.Copied(2, 10),
            ),
            out,
        )
        assertEquals(listOf("content://p/2"), provider.opened)
    }

    @Test
    fun the_uri_is_the_one_the_intent_gave_never_one_the_caller_supplies() {
        // A request carries a share id, an index and a staging name, and no URI at all.
        assertEquals(
            listOf("shareId", "index", "name", "declaredSize"),
            CopyRequest::class.java.declaredFields.map { it.name },
        )
    }

    @Test
    fun after_finish_the_permit_opens_nothing() {
        provider.serve("content://p/0", 10)
        val finished = permit
        holder.finish(finished.shareId)

        val out = copier().copy(finished, dir, listOf(req(0)), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        assertTrue(provider.opened.isEmpty())
    }

    @Test
    fun a_permit_for_the_next_share_does_not_open_the_one_before() {
        val first = permit
        val second = (holder.offer(
            ParsedShare(listOf(IncomingMedia(0, "content://next/0", "image/jpeg")), emptyList(), 0, null),
        ) as Offer.Queued).share
        holder.finish(first.shareId)
        val nextPermit = holder.markEligible(second.id)!!
        provider.serve("content://next/0", 10)
        provider.serve("content://p/0", 10)

        val out = copier().copy(
            nextPermit,
            dir,
            listOf(CopyRequest(first.shareId, 0, "old"), CopyRequest(second.id, 0, "new")),
            big(),
        )

        assertEquals(
            listOf(ItemOutcome.Refused(0, CopyRefusal.NotInShare), ItemOutcome.Copied(0, 10)),
            out,
        )
        assertEquals(listOf("content://next/0"), provider.opened)
    }

    // ---- a copy blocked in the provider is stopped by a cancel or a finish ----

    private val pool = java.util.concurrent.Executors.newCachedThreadPool { r -> Thread(r).apply { isDaemon = true } }

    @org.junit.After
    fun stopPool() {
        pool.shutdownNow()
    }

    private fun <T> async(body: () -> T): java.util.concurrent.Future<T> = pool.submit(java.util.concurrent.Callable { body() })

    private fun <T> java.util.concurrent.Future<T>.result(): T = get(10, java.util.concurrent.TimeUnit.SECONDS)

    /** How a blocked read ends once the stream is closed under it. */
    private enum class EndsWith { IoError, ChannelClosed, Interrupted, EndOfStream, Runtime }

    /** Serves [prefix] bytes, then blocks in `read` until it is closed. */
    private class Blocking(private val prefix: Int = 0, private val ends: EndsWith = EndsWith.IoError) : InputStream() {
        val blocked = java.util.concurrent.CountDownLatch(1)
        private val released = java.util.concurrent.CountDownLatch(1)
        @Volatile
        var closed = false
        @Volatile
        var reads = 0
        private var served = 0
        override fun read(): Int = throw UnsupportedOperationException()
        override fun read(b: ByteArray, off: Int, len: Int): Int {
            reads++
            if (served < prefix) {
                val n = minOf(len, prefix - served)
                served += n
                return n
            }
            blocked.countDown()
            released.await()
            return when (ends) {
                EndsWith.IoError -> throw IOException("stream closed")
                EndsWith.ChannelClosed -> throw java.nio.channels.ClosedChannelException()
                EndsWith.Interrupted -> throw java.io.InterruptedIOException("interrupted")
                EndsWith.EndOfStream -> -1
                EndsWith.Runtime -> throw IllegalStateException("stream closed")
            }
        }

        override fun close() {
            closed = true
            released.countDown()
        }
    }

    private fun await(latch: java.util.concurrent.CountDownLatch) =
        assertTrue("never got there", latch.await(10, java.util.concurrent.TimeUnit.SECONDS))

    private fun blockedRead(ends: EndsWith, stop: () -> Unit) {
        val source = Blocking(prefix = 100_000, ends = ends)
        provider.make["content://p/0"] = { source }
        provider.serve("content://p/1", 10)
        val budget = big()
        val running = async { copier().copy(permit, dir, listOf(req(0), req(1)), budget) }
        await(source.blocked)

        stop()

        assertEquals(
            "$ends: cancelled, not unreadable or io",
            listOf(ItemOutcome.Cancelled(0), ItemOutcome.Cancelled(1)),
            running.result(),
        )
        assertClosedSoon { source.closed }
        assertTrue("$ends: nothing left", dir.list()!!.isEmpty())
        assertEquals(0L, budget.spent)
        assertEquals(listOf("content://p/0"), provider.opened)
    }

    @Test
    fun a_cancel_releases_a_read_that_is_blocked() {
        EndsWith.values().forEach { ends ->
            blockedRead(ends) { assertTrue(holder.cancel(permit.shareId)) }
            tearDownBatch()
        }
    }

    @Test
    fun a_finish_releases_a_read_that_is_blocked() {
        EndsWith.values().forEach { ends ->
            blockedRead(ends) { holder.finish(permit.shareId) }
            tearDownBatch()
        }
    }

    /** Lets the next round of a looping test start from a fresh share and an empty directory. */
    private fun tearDownBatch() {
        holder.active?.let { holder.finish(it.id) }
        provider.opened.clear()
        provider.make.clear()
        dir.listFiles()!!.forEach { it.delete() }
        permitCache = null
    }

    /** An open that waits until [release]; with [honoursInterrupt] an interrupt ends it with an I/O error. */
    private class HeldOpen(private val stream: () -> InputStream, private val honoursInterrupt: Boolean) {
        val entered = java.util.concurrent.CountDownLatch(1)
        val release = java.util.concurrent.CountDownLatch(1)
        @Volatile
        var interrupted = false
        @Volatile
        var returned: InputStream? = null

        fun open(): InputStream {
            entered.countDown()
            while (true) {
                try {
                    release.await()
                    break
                } catch (e: InterruptedException) {
                    interrupted = true
                    if (honoursInterrupt) throw java.io.InterruptedIOException("open interrupted")
                }
            }
            return stream().also { returned = it }
        }
    }

    @Test
    fun a_cancel_interrupts_an_open_that_is_blocked() {
        val held = HeldOpen({ Generated(10) }, honoursInterrupt = true)
        provider.make["content://p/0"] = { held.open() }
        provider.serve("content://p/1", 10)
        val budget = big()
        val running = async { copier().copy(permit, dir, listOf(req(0), req(1)), budget) }
        await(held.entered)

        permit.cancel()

        assertEquals(listOf(ItemOutcome.Cancelled(0), ItemOutcome.Cancelled(1)), running.result())
        assertTrue("the provider thread was interrupted", held.interrupted)
        assertTrue(dir.list()!!.isEmpty())
        assertEquals(0L, budget.spent)
    }

    @Test
    fun a_finish_stops_an_open_that_is_blocked() {
        val held = HeldOpen({ Generated(10) }, honoursInterrupt = true)
        provider.make["content://p/0"] = { held.open() }
        val running = async { copier().copy(permit, dir, listOf(req(0)), big()) }
        await(held.entered)

        holder.finish(permit.shareId)

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), running.result())
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun an_open_that_ignores_the_interrupt_and_returns_late_is_closed_and_never_read() {
        val held = HeldOpen({ Generated(1_000_000) }, honoursInterrupt = false)
        provider.make["content://p/0"] = { held.open() }
        val running = async { copier().copy(permit, dir, listOf(req(0)), big()) }
        await(held.entered)
        permit.cancel()
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), running.result())

        held.release.countDown()
        val deadline = System.nanoTime() + 10_000_000_000L
        while (held.returned == null && System.nanoTime() < deadline) Thread.sleep(5)
        val late = held.returned as Generated
        while (!late.closed && System.nanoTime() < deadline) Thread.sleep(5)

        assertTrue("the stream that came back late was closed", late.closed)
        assertEquals("and never read", 0, late.reads)
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun a_cancel_that_comes_while_the_open_returns_closes_the_stream_unread() {
        // The cancel lands inside the open, before it hands the stream back: registration sees it.
        provider.make["content://p/0"] = {
            permit.cancel()
            Generated(1_000_000)
        }
        val out = copier().copy(permit, dir, listOf(req(0)), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        val stream = provider.streams.getValue("content://p/0")
        val end = System.nanoTime() + java.util.concurrent.TimeUnit.SECONDS.toNanos(5)
        while (!stream.closed && System.nanoTime() < end) Thread.sleep(5)
        assertTrue("the closers close it", stream.closed)
        assertEquals(0, stream.reads)
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun a_cancel_before_the_open_opens_nothing_even_after_the_file_was_created() {
        provider.serve("content://p/0", 10)
        val files = object : ShareFiles by RealShareFiles {
            override fun createExclusive(file: File): java.nio.channels.FileChannel {
                val channel = RealShareFiles.createExclusive(file)
                permit.cancel()
                return channel
            }
        }

        val out = copier(files = files).copy(permit, dir, listOf(req(0)), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        assertTrue("the provider was never asked", provider.opened.isEmpty())
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun a_cancel_after_the_open_and_before_the_first_read_reads_nothing() {
        provider.make["content://p/0"] = { Generated(1_000_000) }
        val out = copier().copy(permit, dir, listOf(req(0)), big(), isCancelled = { provider.opened.isNotEmpty() })

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        val stream = provider.streams.getValue("content://p/0")
        assertEquals(0, stream.reads)
        assertClosedSoon { stream.closed }
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun a_cancel_that_comes_with_the_progress_report_reads_nothing_more() {
        provider.make["content://p/0"] = { Generated(5_000_000) }
        var cancelled = false
        var readsAtReport = -1
        val out = copier().copy(
            permit,
            dir,
            listOf(req(0)),
            big(),
            isCancelled = { cancelled },
            onProgress = { _, _ ->
                cancelled = true
                readsAtReport = provider.streams.getValue("content://p/0").reads
            },
        )

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        assertTrue(readsAtReport > 0)
        assertEquals("no read after the cancel", readsAtReport, provider.streams.getValue("content://p/0").reads)
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun a_finish_that_comes_with_the_progress_report_reads_nothing_more() {
        provider.make["content://p/0"] = { Generated(5_000_000) }
        var readsAtReport = -1
        val out = copier().copy(permit, dir, listOf(req(0)), big(), onProgress = { _, _ ->
            holder.finish(permit.shareId)
            readsAtReport = provider.streams.getValue("content://p/0").reads
        })

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        assertEquals(readsAtReport, provider.streams.getValue("content://p/0").reads)
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun no_read_is_made_after_a_cancel_seen_in_a_read() {
        var cancelled = false
        var readsAtCancel = -1
        provider.make["content://p/0"] = {
            Generated(1_000_000, onRead = {
                if (it >= 100_000 && !cancelled) {
                    cancelled = true
                    readsAtCancel = provider.streams["content://p/0"]?.reads ?: -1
                }
            })
        }
        copier().copy(permit, dir, listOf(req(0)), big(), isCancelled = { cancelled })
        assertEquals(readsAtCancel, provider.streams.getValue("content://p/0").reads)
    }

    @Test
    fun an_error_without_a_cancel_is_still_unreadable() {
        provider.make["content://p/0"] = { Generated(500_000, failAt = 70_000) }
        val out = copier().copy(permit, dir, listOf(req(0)), big())
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Unreadable(0, UnreadableCause.Io)), out)
    }


    @Test
    fun an_open_that_fails_after_an_outside_cancel_is_cancelled_not_unreadable() {
        provider.make["content://p/0"] = { throw SecurityException("grant gone") }
        val out = copier().copy(permit, dir, listOf(req(0)), big(), isCancelled = { provider.opened.isNotEmpty() })

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        assertTrue(dir.list()!!.isEmpty())
    }

    /** One thread that keeps its interrupt flag between tasks, as a plain looper thread would. */
    private class KeepsFlag : java.util.concurrent.Executor {
        private val queue = java.util.concurrent.LinkedBlockingQueue<Runnable>()

        init {
            Thread {
                while (true) {
                    // Polls, never blocks in a call that an interrupt flag would make throw.
                    val task = queue.poll()
                    if (task == null) java.util.concurrent.locks.LockSupport.parkNanos(1_000_000) else task.run()
                }
            }.apply { isDaemon = true }.start()
        }

        override fun execute(command: Runnable) {
            queue.put(command)
        }
    }

    @Test
    fun the_interrupt_that_abandoned_an_open_does_not_reach_the_next_open_on_the_same_thread() {
        val thread = KeepsFlag()
        val entered = java.util.concurrent.CountDownLatch(1)
        val returned = java.util.concurrent.CountDownLatch(1)
        // Waits for the interrupt without clearing it, and returns with the flag still set.
        provider.make["content://p/0"] = {
            entered.countDown()
            while (!Thread.currentThread().isInterrupted) Thread.yield()
            returned.countDown()
            Generated(10)
        }
        val first = async { ShareCopy(provider, false, RealShareFiles, { it.force(true) }, thread).copy(permit, dir, listOf(req(0)), big()) }
        await(entered)
        permit.cancel()
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), first.result())
        await(returned)
        var sawInterrupt = true
        provider.make["content://p/1"] = {
            sawInterrupt = Thread.currentThread().isInterrupted
            Generated(10)
        }
        holder.finish(permit.shareId)
        permitCache = null

        val nextDir = folder.newFolder("next")
        val next = async { ShareCopy(provider, false, RealShareFiles, { it.force(true) }, thread).copy(permit, nextDir, listOf(req(1)), big()) }
            .result()

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Copied(1, 10)), next)
        assertFalse("the opener thread starts its next task clean", sawInterrupt)
    }

    @Test
    fun targets_that_differ_only_by_case_are_one_target_while_written() {
        val source = Blocking(prefix = 70_000)
        provider.make["content://p/0"] = { source }
        provider.serve("content://p/1", 10)
        val first = async { copier().copy(permit, dir, listOf(req(0, "Dup")), big()) }
        await(source.blocked)

        val creates = mutableListOf<String>()
        val watching = object : ShareFiles by RealShareFiles {
            override fun createExclusive(file: File): java.nio.channels.FileChannel {
                creates += file.name
                return RealShareFiles.createExclusive(file)
            }
        }
        val second = copier(files = watching).copy(permit, dir, listOf(req(1, "dup")), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Refused(1, CopyRefusal.NameTaken)), second)
        assertTrue("one target whatever the case: $creates", creates.isEmpty())
        permit.cancel()
        first.result()
    }


    @Test
    fun an_outside_cancel_that_comes_once_the_file_exists_opens_nothing() {
        provider.serve("content://p/0", 10)
        val out = copier().copy(permit, dir, listOf(req(0)), big(), isCancelled = { File(dir, "item0.tmp").exists() })

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        assertTrue(provider.opened.isEmpty())
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun a_cancel_that_lands_between_the_last_check_and_the_open_still_opens_nothing() {
        provider.serve("content://p/0", 10)
        var landed = false
        // The callback is asked last: the permit is cancelled after it was seen valid, before the open starts.
        val out = copier().copy(permit, dir, listOf(req(0)), big(), isCancelled = {
            if (!landed && File(dir, "item0.tmp").exists()) {
                landed = true
                permit.cancel()
            }
            false
        })

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        assertTrue("the provider was never asked", provider.opened.isEmpty())
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun a_result_that_is_ready_when_the_cancel_comes_is_closed_unread() {
        provider.make["content://p/0"] = { Generated(1_000_000) }
        // Runs the open on the calling thread, then cancels before the caller takes its result.
        val inline = java.util.concurrent.Executor {
            it.run()
            permit.cancel()
        }

        val out = ShareCopy(provider, false, RealShareFiles, { it.force(true) }, inline)
            .copy(permit, dir, listOf(req(0)), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), out)
        val stream = provider.streams.getValue("content://p/0")
        assertClosedSoon { stream.closed }
        assertEquals(0, stream.reads)
    }

    @Test
    fun a_finished_copy_leaves_nothing_registered_to_close_again() {
        provider.serve("content://p/0", 100)
        val live = permit
        copier().copy(live, dir, listOf(req(0)), big())
        val stream = provider.streams.getValue("content://p/0")
        // The closers close it, off this thread: wait for that, then ask again after a cancel.
        val end = System.nanoTime() + java.util.concurrent.TimeUnit.SECONDS.toNanos(5)
        while (stream.closes == 0 && System.nanoTime() < end) Thread.sleep(5)
        assertEquals(1, stream.closes)

        live.cancel()
        Thread.sleep(100)

        assertEquals("a finished stream is not closed again by a later cancel", 1, stream.closes)
    }

    // ---- one writer per target ----

    @Test
    fun a_second_copy_of_a_target_that_is_being_written_is_refused_and_opens_nothing() {
        val source = Blocking(prefix = 70_000)
        provider.make["content://p/0"] = { source }
        provider.serve("content://p/1", 10)
        val first = async { copier().copy(permit, dir, listOf(req(0, "dup")), big()) }
        await(source.blocked)

        val creates = mutableListOf<String>()
        val watching = object : ShareFiles by RealShareFiles {
            override fun createExclusive(file: File): java.nio.channels.FileChannel {
                creates += file.name
                return RealShareFiles.createExclusive(file)
            }
        }
        val second = copier(files = watching).copy(permit, dir, listOf(req(1, "dup")), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Refused(1, CopyRefusal.NameTaken)), second)
        assertTrue("the second writer never touched the target: $creates", creates.isEmpty())
        assertEquals("only the first was opened", listOf("content://p/0"), provider.opened)
        val inFlight = File(dir, "dup.tmp")
        assertTrue("the first writer's file is untouched", inFlight.exists())

        permit.cancel()
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Cancelled(0)), first.result())
    }

    @Test
    fun the_same_name_in_another_directory_is_not_in_the_way() {
        val other = folder.newFolder("other")
        val source = Blocking(prefix = 70_000)
        provider.make["content://p/0"] = { source }
        provider.serve("content://p/1", 10)
        val first = async { copier().copy(permit, dir, listOf(req(0, "dup")), big()) }
        await(source.blocked)

        val second = copier().copy(permit, other, listOf(req(1, "dup")), big())

        assertEquals(listOf<ItemOutcome>(ItemOutcome.Copied(1, 10)), second)
        permit.cancel()
        first.result()
    }

    @Test
    fun the_target_is_free_again_once_its_writer_is_done() {
        provider.serve("content://p/0", 10)
        provider.make["content://p/1"] = { Generated(500_000, failAt = 70_000) }
        provider.serve("content://p/2", 10)

        val failed = copier().copy(permit, dir, listOf(req(1, "again")), big())
        assertEquals(listOf<ItemOutcome>(ItemOutcome.Unreadable(1, UnreadableCause.Io)), failed)
        val retry = copier().copy(permit, dir, listOf(req(2, "again")), big())

        assertEquals("a failed writer left nothing and released the target", listOf<ItemOutcome>(ItemOutcome.Copied(2, 10)), retry)
    }

    // ---- the control that carries the cancel ----

    private class Spy : java.io.Closeable {
        var closes = 0
        override fun close() {
            closes++
        }
    }

    @Test
    fun a_cancel_closes_what_was_registered_once() {
        val control = CopyControl { it.run() }
        val a = Spy()
        val b = Spy()
        assertTrue(control.register(a))
        assertTrue(control.register(b))
        control.unregister(b)

        control.cancel()
        control.cancel()

        assertEquals(1, a.closes)
        assertEquals("what was unregistered is left to its owner", 0, b.closes)
        assertTrue(control.isCancelled)
    }

    @Test
    fun registering_after_the_cancel_closes_at_once_and_says_no() {
        val control = CopyControl { it.run() }
        control.cancel()
        val late = Spy()

        assertFalse(control.register(late))

        assertEquals(1, late.closes)
    }

    @Test
    fun a_closer_that_throws_does_not_stop_the_others() {
        val control = CopyControl { it.run() }
        val bad = java.io.Closeable { throw IOException("stuck") }
        val good = Spy()
        control.register(bad)
        control.register(good)

        control.cancel()

        assertEquals(1, good.closes)
    }
}
