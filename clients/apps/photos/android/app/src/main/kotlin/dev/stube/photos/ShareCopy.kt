package dev.stube.photos

import java.io.File
import java.io.FileNotFoundException
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.nio.file.Files
import java.nio.file.StandardCopyOption

/*
 * The streaming copy of a shared item into the directory the staging area handed over
 * (photos-share-import 4.2a, design D8, D12 and D14).
 *
 * Kotlin writes bytes and reports a result per item: nothing more. The batch, its directory, its
 * item names, the manifest, the phases and the budget numbers all belong to the Dart staging area
 * and arrive as arguments; nothing here writes a manifest or decides whether a share may be read.
 * [copy] needs an [EligibilityPermit], which [ShareHolder] gives only for the active share once
 * Dart has said it is eligible, so no URI is opened before that check.
 *
 * Each item is written straight into `<name>.tmp` in the batch directory (never copied twice),
 * synced, and renamed to `<name>`, as the staging area does. The real bytes are counted against
 * the budget as they are read: a declared size is only a hint to refuse the obvious early, and a
 * source that lies about it stops at the budget and leaves nothing behind.
 */

/** Opens the content behind a shared URI; the Android adapter is `ContentResolver` (4.2b). */
interface ShareProvider {
    /**
     * Throws [SecurityException] when the grant is denied or gone, [FileNotFoundException] when the
     * content is, and [IOException] otherwise. With [requireOriginal] the stream is of the original
     * bytes (`MediaStore.setRequireOriginal`); it is set only under a location grant the app
     * already holds, and nothing here ever asks for a permission.
     */
    @Throws(IOException::class)
    fun open(uri: String, requireOriginal: Boolean): InputStream
}

/** One item to copy: [name] is the staging id the Dart side chose, never a sender's file name. */
data class CopyRequest(val index: Int, val uri: String, val name: String, val declaredSize: Long = -1)

enum class Overrun(val code: String) {
    /** The account's staging cap (`StagingBounds.maxBytes`). */
    Cap("cap"),

    /** The free space above the floor (`StagingBounds.freeSpaceFloor`). */
    NoSpace("no_space"),
}

/**
 * The room the staging area left for this call, in the staging area's terms: [capRoom] is the
 * account's cap less what is staged, [spaceRoom] the free space less the floor. [charge] is called
 * before a chunk is written, so the bytes in the file never pass either number.
 */
class ShareBudget(private val capRoom: Long, private val spaceRoom: Long) {
    var spent: Long = 0
        private set

    /** Spends [bytes]; the overrun, and nothing spent, when they do not fit. No space is judged first. */
    fun charge(bytes: Int): Overrun? {
        if (bytes > spaceRoom - spent) return Overrun.NoSpace
        if (bytes > capRoom - spent) return Overrun.Cap
        spent += bytes
        return null
    }

    /** Gives back what a discarded item had spent. */
    fun release(bytes: Long) {
        spent = maxOf(0, spent - bytes)
    }

    /** Whether a [declared] size cannot fit, without spending; a negative size is no claim. */
    fun roomFor(declared: Long): Overrun? {
        if (declared < 0) return null
        if (declared > spaceRoom - spent) return Overrun.NoSpace
        if (declared > capRoom - spent) return Overrun.Cap
        return null
    }
}

enum class UnreadableCause(val code: String) {
    Denied("denied"),
    Missing("missing"),
    Io("io"),
}

enum class CopyRefusal(val code: String) {
    BadName("bad_name"),
    NameTaken("name_taken"),
}

sealed class ItemOutcome {
    abstract val index: Int

    /** Written whole, synced and renamed; [size] is the bytes really written. */
    data class Copied(override val index: Int, val size: Long) : ItemOutcome()

    /** The source could not be opened or read (grant denied or gone, content missing, I/O): nothing left. */
    data class Unreadable(override val index: Int, val cause: UnreadableCause) : ItemOutcome()

    /** The name is not one the staging area would take; nothing was opened. */
    data class Refused(override val index: Int, val reason: CopyRefusal) : ItemOutcome()

    /** The real bytes did not fit: the partial file is gone and its bytes given back. */
    data class BudgetExceeded(override val index: Int, val which: Overrun) : ItemOutcome()

    /** Stopped by a cancel or a revoked permit; the item and every later one left nothing. */
    data class Cancelled(override val index: Int) : ItemOutcome()
}

/** The device could not write or make durable what was read: the share is lost, as in Dart. */
class ShareWriteFailed(cause: Throwable) : IOException("write_failed", cause)

class ShareCopy(
    private val provider: ShareProvider,
    private val mediaLocationGranted: Boolean,
    private val sync: (FileOutputStream) -> Unit = { it.fd.sync() },
) {
    /**
     * Copies [requests] in order into [directory], one outcome each. A failed item never stops the
     * next; a cancel ([isCancelled] or a revoked [permit]) ends the call, and every item not
     * finished is [ItemOutcome.Cancelled]. [onProgress] is told the item's bytes so far about every
     * [PROGRESS_EVERY] bytes and at the end (the caller keeps the batch's lease alive with it).
     *
     * Throws [ShareWriteFailed], after removing the partial file, when [directory] is not there or
     * a write, sync or rename fails; items already copied stay, and the caller deletes the batch.
     */
    fun copy(
        permit: EligibilityPermit,
        directory: File,
        requests: List<CopyRequest>,
        budget: ShareBudget,
        isCancelled: () -> Boolean = { false },
        onProgress: (index: Int, bytes: Long) -> Unit = { _, _ -> },
    ): List<ItemOutcome> {
        if (!directory.isDirectory) throw ShareWriteFailed(FileNotFoundException("batch directory"))
        val taken = HashSet<String>()
        directory.list()?.forEach { taken += it.lowercase() }
        val buffer = ByteArray(CHUNK)
        val outcomes = ArrayList<ItemOutcome>(requests.size)
        var stopped = false
        for (request in requests) {
            if (!stopped && (isCancelled() || !permit.isValid())) stopped = true
            if (stopped) {
                outcomes += ItemOutcome.Cancelled(request.index)
                continue
            }
            val outcome = one(request, directory, taken, budget, buffer, permit, isCancelled, onProgress)
            if (outcome is ItemOutcome.Cancelled) stopped = true
            outcomes += outcome
        }
        return outcomes
    }

    private fun one(
        request: CopyRequest,
        directory: File,
        taken: MutableSet<String>,
        budget: ShareBudget,
        buffer: ByteArray,
        permit: EligibilityPermit,
        isCancelled: () -> Boolean,
        onProgress: (Int, Long) -> Unit,
    ): ItemOutcome {
        val index = request.index
        if (!isSafeName(request.name)) return ItemOutcome.Refused(index, CopyRefusal.BadName)
        if (!taken.add(request.name.lowercase())) return ItemOutcome.Refused(index, CopyRefusal.NameTaken)
        budget.roomFor(request.declaredSize)?.let { return ItemOutcome.BudgetExceeded(index, it) }

        val input = try {
            provider.open(request.uri, mediaLocationGranted && isMediaStoreUri(request.uri))
        } catch (e: SecurityException) {
            return ItemOutcome.Unreadable(index, UnreadableCause.Denied)
        } catch (e: FileNotFoundException) {
            return ItemOutcome.Unreadable(index, UnreadableCause.Missing)
        } catch (e: IOException) {
            return ItemOutcome.Unreadable(index, UnreadableCause.Io)
        } catch (e: RuntimeException) {
            return ItemOutcome.Unreadable(index, UnreadableCause.Io)
        }

        val target = File(directory, request.name)
        val temp = File(directory, request.name + ".tmp")
        var written = 0L
        var out: FileOutputStream? = null
        var finished = false

        try {
            val sink = try {
                FileOutputStream(temp)
            } catch (e: IOException) {
                throw ShareWriteFailed(e)
            }
            out = sink
            var sinceProgress = 0
            while (true) {
                if (isCancelled() || !permit.isValid()) return ItemOutcome.Cancelled(index)
                val read = try {
                    input.read(buffer, 0, CHUNK)
                } catch (e: SecurityException) {
                    return ItemOutcome.Unreadable(index, UnreadableCause.Denied)
                } catch (e: FileNotFoundException) {
                    return ItemOutcome.Unreadable(index, UnreadableCause.Missing)
                } catch (e: IOException) {
                    return ItemOutcome.Unreadable(index, UnreadableCause.Io)
                } catch (e: RuntimeException) {
                    return ItemOutcome.Unreadable(index, UnreadableCause.Io)
                }
                if (read < 0) break
                if (read == 0) continue
                budget.charge(read)?.let { return ItemOutcome.BudgetExceeded(index, it) }
                written += read
                try {
                    sink.write(buffer, 0, read)
                } catch (e: IOException) {
                    throw ShareWriteFailed(e)
                }
                sinceProgress += read
                if (sinceProgress >= PROGRESS_EVERY) {
                    sinceProgress = 0
                    onProgress(index, written)
                }
            }
            try {
                sync(sink)
                sink.close()
                out = null
                if (target.exists()) return ItemOutcome.Refused(index, CopyRefusal.NameTaken)
                Files.move(temp.toPath(), target.toPath(), StandardCopyOption.ATOMIC_MOVE)
            } catch (e: IOException) {
                throw ShareWriteFailed(e)
            }
            finished = true
            onProgress(index, written)
            return ItemOutcome.Copied(index, written)
        } finally {
            try {
                input.close()
            } catch (_: IOException) {
                // Nothing left to read.
            }
            if (!finished) {
                // Every way out but a finished copy ends here: the partial file goes, and what it
                // had spent is given back.
                try {
                    out?.close()
                } catch (_: IOException) {
                    // The failure being handled is the one to report.
                }
                temp.delete()
                budget.release(written)
            }
        }
    }

    companion object {
        /** Bytes read, and so held, at a time. */
        const val CHUNK = 64 * 1024

        /** About how often [copy] reports an item's progress. */
        const val PROGRESS_EVERY = 512 * 1024

        private val MEDIA_STORE = Regex("^content://media([/?#].*)?$", setOf(RegexOption.IGNORE_CASE, RegexOption.DOT_MATCHES_ALL))
        private val SAFE_NAME = Regex("[A-Za-z0-9_-]{1,64}")

        /** `content://media/...`: the only authority `setRequireOriginal` takes. */
        fun isMediaStoreUri(uri: String): Boolean = MEDIA_STORE.matches(uri)

        /** The staging area's id rule (`_safe` and `_reserved` in `staging_area.dart`). */
        fun isSafeName(name: String): Boolean = SAFE_NAME.matches(name) && name.lowercase() != "lease"
    }
}
