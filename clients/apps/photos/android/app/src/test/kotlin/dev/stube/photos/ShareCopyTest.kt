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
        var position = 0L
            private set
        var maxRequest = 0
        var reads = 0
        var closed = false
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
        }
    }

    private class Fake : ShareProvider {
        val opened = mutableListOf<String>()
        val flags = mutableListOf<Boolean>()
        val streams = mutableMapOf<String, Generated>()
        val make = mutableMapOf<String, () -> InputStream>()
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
    private val permit = EligibilityPermit(1)
    private fun copier(granted: Boolean = false, sync: (java.io.FileOutputStream) -> Unit = { it.fd.sync() }) =
        ShareCopy(provider, granted, sync)

    private fun req(i: Int, name: String = "item$i", declared: Long = -1) =
        CopyRequest(i, "content://p/$i", name, declared)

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
        assertTrue(source.closed)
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
        assertTrue(provider.streams.getValue("content://p/0").closed)
        assertTrue(provider.streams.getValue("content://p/1").closed)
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
        assertTrue(source.closed)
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
        var asked = 0
        provider.serve("content://p/0", 10)
        provider.serve("content://p/1", 10)
        provider.serve("content://p/2", 10)

        // True once, at the start of the second item, and false again afterwards.
        val out = copier().copy(permit, dir, (0..2).map { req(it) }, big(), isCancelled = { ++asked == 4 })

        assertEquals(listOf(ItemOutcome.Copied(0, 10), ItemOutcome.Cancelled(1), ItemOutcome.Cancelled(2)), out)
    }

    @Test
    fun a_cancel_seen_inside_an_item_stays_seen_for_the_rest() {
        var asked = 0
        provider.serve("content://p/0", 10)
        provider.serve("content://p/1", 10)

        // True once, inside the first item, and false again afterwards.
        val out = copier().copy(permit, dir, (0..1).map { req(it) }, big(), isCancelled = { ++asked == 3 })

        assertEquals(listOf(ItemOutcome.Cancelled(0), ItemOutcome.Cancelled(1)), out)
        assertEquals(listOf("content://p/0"), provider.opened)
        assertTrue(dir.list()!!.isEmpty())
    }

    @Test
    fun a_name_taken_while_copying_is_not_overwritten() {
        provider.serve("content://p/0", 1_000)
        val budget = big()

        val out = copier(sync = {
            it.fd.sync()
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
        assertTrue(source.closed)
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
        val holder = ShareHolder()
        val share = (holder.offer(ParsedShare(listOf(IncomingMedia(0, "content://p/0", "image/jpeg")), emptyList(), 0, null)) as Offer.Active).share
        val live = holder.markEligible(share.id)!!
        holder.finish(share.id)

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
            it.fd.sync()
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
        val out = copier().copy(permit, dir, bad.mapIndexed { i, n -> CopyRequest(i, "content://p/0", n) }, big())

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
        val requests = listOf(
            CopyRequest(0, "content://media/external/images/media/1", "a"),
            CopyRequest(1, "content://media/external/video/media/2", "b"),
            CopyRequest(2, "content://com.example.files/doc/3", "c"),
        )

        copier(granted = false).copy(permit, dir, requests, big())
        assertEquals(listOf(false, false, false), provider.flags)
    }

    @Test
    fun require_original_is_used_only_under_the_grant_and_for_a_media_store_uri() {
        provider.serve("content://media/external/images/media/1", 10)
        provider.serve("content://com.example.files/doc/3", 10)
        provider.serve("content://media.evil/external/images/media/4", 10)
        val requests = listOf(
            CopyRequest(0, "content://media/external/images/media/1", "a"),
            CopyRequest(1, "content://com.example.files/doc/3", "c"),
            CopyRequest(2, "content://media.evil/external/images/media/4", "d"),
        )

        copier(granted = true).copy(permit, dir, requests, big())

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
        val permit = holder.markEligible(share.id)!!
        copier().copy(permit, dir, listOf(req(0)), big())
        assertEquals(listOf("content://p/0"), provider.opened)
    }
}
