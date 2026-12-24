package dev.stube.photos

import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.OutputStream
import java.io.SyncFailedException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The all-or-nothing contract of [PhotoSaver.copyThenPublish], on the JVM with fake output. */
class PhotoSaverTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val bytes = ByteArray(4096) { (it % 251).toByte() }
    private fun source(): File = folder.newFile("original.jpg").also { it.writeBytes(bytes) }

    private class Item(val out: OutputStream?, val publishes: Boolean = true) {
        var published = 0
        var discarded = 0
        fun run(source: File, sync: (OutputStream) -> Unit) = PhotoSaver.copyThenPublish(
            source = source,
            open = { out },
            publish = { published++; publishes },
            discard = { discarded++ },
            sync = sync,
        )
    }

    private fun failureOf(item: Item, source: File, sync: (OutputStream) -> Unit): PhotoSaveFailure =
        try {
            item.run(source, sync)
            fail("expected the save to fail")
            throw AssertionError()
        } catch (error: PhotoSaveException) {
            error.failure
        }

    @Test
    fun publishesTheOriginalBytesAfterASuccessfulSync() {
        val out = ByteArrayOutputStream()
        val item = Item(out)
        var synced = 0
        item.run(source()) { synced++ }
        assertArrayEquals(bytes, out.toByteArray())
        assertEquals(1, synced)
        assertEquals(1, item.published)
        assertEquals(0, item.discarded)
    }

    @Test
    fun aDelayedWriteErrorAtSyncNeverPublishesAndDiscardsTheItem() {
        val item = Item(ByteArrayOutputStream())
        val failure = failureOf(item, source()) { throw SyncFailedException("sync failed") }
        assertEquals(PhotoSaveFailure.Other, failure)
        assertEquals(0, item.published)
        assertEquals(1, item.discarded)
    }

    @Test
    fun aDelayedNoSpaceAtSyncIsReportedAsNoSpace() {
        val item = Item(ByteArrayOutputStream())
        val failure = failureOf(item, source()) { throw IOException("write failed: ENOSPC") }
        assertEquals(PhotoSaveFailure.NoSpace, failure)
        assertEquals(0, item.published)
        assertEquals(1, item.discarded)
    }

    @Test
    fun aStreamThatCannotBeSyncedFailsClosed() {
        // The default sync only accepts a file stream; anything else must not publish.
        val item = Item(ByteArrayOutputStream())
        try {
            PhotoSaver.copyThenPublish(
                source = source(),
                open = { item.out },
                publish = { item.published++; true },
                discard = { item.discarded++ },
            )
            fail("expected the save to fail")
        } catch (error: PhotoSaveException) {
            assertEquals(PhotoSaveFailure.Other, error.failure)
        }
        assertEquals(0, item.published)
        assertEquals(1, item.discarded)
    }

    @Test
    fun aWriteErrorDiscardsTheItem() {
        val broken = object : OutputStream() {
            override fun write(b: Int) = throw IOException("ENOSPC")
        }
        val item = Item(broken)
        assertEquals(PhotoSaveFailure.NoSpace, failureOf(item, source()) {})
        assertEquals(0, item.published)
        assertEquals(1, item.discarded)
    }

    @Test
    fun aFailingCloseNeverPublishes() {
        val closing = object : ByteArrayOutputStream() {
            override fun close() = throw IOException("EIO")
        }
        val item = Item(closing)
        assertEquals(PhotoSaveFailure.Other, failureOf(item, source()) {})
        assertEquals(0, item.published)
        assertEquals(1, item.discarded)
    }

    @Test
    fun aRefusedPublishDiscardsTheItem() {
        val item = Item(ByteArrayOutputStream(), publishes = false)
        assertEquals(PhotoSaveFailure.Other, failureOf(item, source()) {})
        assertEquals(1, item.discarded)
    }

    @Test
    fun anItemThatCannotBeOpenedIsDiscarded() {
        val item = Item(null)
        assertEquals(PhotoSaveFailure.Other, failureOf(item, source()) {})
        assertEquals(0, item.published)
        assertEquals(1, item.discarded)
    }

    @Test
    fun aFailingDiscardStillReportsTheOriginalFailure() {
        val item = Item(ByteArrayOutputStream())
        try {
            PhotoSaver.copyThenPublish(
                source = source(),
                open = { item.out },
                publish = { true },
                discard = { throw IOException("cannot delete") },
                sync = { throw SyncFailedException("sync failed") },
            )
            fail("expected the save to fail")
        } catch (error: PhotoSaveException) {
            assertTrue(error.cause is SyncFailedException)
        }
        assertFalse(item.published > 0)
    }

    @Test
    fun aMotionClipGoesToMoviesAndAPhotoToPictures() {
        assertEquals(PhotoPlace.Video, PhotoPlace.of("video/quicktime"))
        assertEquals(PhotoPlace.Video, PhotoPlace.of("video/mp4"))
        assertEquals(PhotoPlace.Picture, PhotoPlace.of("image/jpeg"))
        assertEquals(PhotoPlace.Picture, PhotoPlace.of("image/heic"))
    }
}
