package dev.stube.photos

import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import kotlin.concurrent.withLock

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
 * synced, and renamed to `<name>`, as the staging area does. The temporary file is created
 * exclusively, so an existing file or link at that name is never opened, truncated or followed, and
 * only a file this call created is ever deleted. The URI of an item is never taken from the caller:
 * a request names a share, an index and a staging name, and the URI is the one the intent gave for
 * that item of the share the permit is for. The real bytes are counted against
 * the budget as they are read: a declared size is only a hint to refuse the obvious early, and a
 * source that lies about it stops at the budget and leaves nothing behind.
 */

/**
 * The last gate before the bytes: an address of one of the app's own providers is the item that
 * cannot be read, whatever got it past the intent's parse. The app's own read right would open it.
 */
class GuardedProvider(private val inner: ShareProvider, private val ownPackage: String) : ShareProvider {
    @Throws(IOException::class)
    override fun open(uri: String, requireOriginal: Boolean): InputStream {
        if (ShareIntake.isOwnContent(uri, ownPackage)) throw FileNotFoundException()
        return inner.open(uri, requireOriginal)
    }
}

/** Opens the content behind a shared URI; the Android adapter is `ContentResolver` (4.2b). */
interface ShareProvider {
    /**
     * Called on a worker thread, never the one that reads, so a cancel can stop a call that blocks:
     * the worker is interrupted, and a stream that is returned after the cancel is closed unread.
     * Throws [SecurityException] when the grant is denied or gone, [FileNotFoundException] when the
     * content is, and [IOException] otherwise. With [requireOriginal] the stream is of the original
     * bytes (`MediaStore.setRequireOriginal`); it is set only under a location grant the app
     * already holds, and nothing here ever asks for a permission.
     */
    @Throws(IOException::class)
    fun open(uri: String, requireOriginal: Boolean): InputStream
}

/** One item to copy: [name] is the staging id the Dart side chose, never a sender's file name. */
data class CopyRequest(val shareId: Long, val index: Int, val name: String, val declaredSize: Long = -1)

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

    /** Too many opens are still blocked in the provider (see [BoundedOpener]); a later try can work. */
    Busy("busy"),

    /** The provider said nothing for longer than its limit (design D15), or is still blocked in an earlier call. */
    Silent("timeout"),
}

enum class CopyRefusal(val code: String) {
    BadName("bad_name"),
    NotInShare("not_in_share"),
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

    /** The real bytes did not fit: the partial file is removed and, once it is gone, its bytes given back. */
    data class BudgetExceeded(override val index: Int, val which: Overrun) : ItemOutcome()

    /** Stopped by a cancel or a revoked permit; the item and every later one left nothing. */
    data class Cancelled(override val index: Int) : ItemOutcome()
}

/** The device could not write or make durable what was read: the share is lost, as in Dart. */
class ShareWriteFailed(
    val code: String = "write_failed",
    cause: Throwable? = null,
    /** Bytes still on disk that could not be removed (`cleanup_failed`): the caller must not refund them. */
    val retainedBytes: Long = 0,
) : IOException(code, cause)

class ShareCopy(
    private val provider: ShareProvider,
    private val mediaLocationGranted: Boolean,
    private val files: ShareFiles = RealShareFiles,
    private val sync: (java.nio.channels.FileChannel) -> Unit = { it.force(true) },
    private val opener: java.util.concurrent.Executor = defaultOpener,
    private val closer: java.util.concurrent.Executor = ShareClosers.default,
    private val admission: StreamAdmission = ShareClosers.admission,
    private val limits: SilenceLimits = SilenceLimits(),
    private val blocked: BlockedProviders = BlockedProviders.process,
) {
    /**
     * Copies [requests] in order into [directory], one outcome each. A failed item never stops the
     * next; a cancel ([isCancelled] or a revoked [permit]) ends the call, and every item not
     * finished is [ItemOutcome.Cancelled]. [onProgress] is told the item's bytes so far about every
     * [PROGRESS_EVERY] bytes and at the end (the caller keeps the batch's lease alive with it).
     *
     * A cancel is seen before an open, before every read (the first one and the one after a
     * progress report included), after every read, and before the move; a call blocked in an open or a read is ended by
     * [EligibilityPermit.cancel] (or the finish of the share), which closes the stream under it,
     * and the item is [ItemOutcome.Cancelled] even when the close made the read fail. Only one
     * call at a time writes a target: a second one for the same directory and name is refused.
     *
     * Throws [ShareWriteFailed], after removing the partial file, when [directory] is not there or
     * a write, sync or rename fails; items already copied stay, and the caller deletes the batch.
     * When the partial file itself cannot be removed the code is `cleanup_failed`, its bytes stay
     * charged ([ShareWriteFailed.retainedBytes]) and the permit is cancelled for good.
     */
    fun copy(
        permit: EligibilityPermit,
        directory: File,
        requests: List<CopyRequest>,
        budget: ShareBudget,
        isCancelled: () -> Boolean = { false },
        onProgress: (index: Int, bytes: Long) -> Unit = { _, _ -> },
    ): List<ItemOutcome> {
        if (!files.isPlainDirectory(directory)) throw ShareWriteFailed("bad_directory")
        val taken = HashSet<String>()
        files.names(directory).forEach { taken += it.lowercase() }
        val outcomes = ArrayList<ItemOutcome>(requests.size)
        var stopped = false
        for (request in requests) {
            if (!stopped && stopped(permit, isCancelled)) stopped = true
            if (stopped) {
                outcomes += ItemOutcome.Cancelled(request.index)
                continue
            }
            val outcome = one(request, directory, taken, budget, permit, isCancelled, onProgress)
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
        permit: EligibilityPermit,
        isCancelled: () -> Boolean,
        onProgress: (Int, Long) -> Unit,
    ): ItemOutcome {
        val index = request.index
        // The URI is the one the intent gave for this item of this share; a request names none.
        val uri = permit.uriFor(request.shareId, index) ?: return ItemOutcome.Refused(index, CopyRefusal.NotInShare)
        if (!isSafeName(request.name)) return ItemOutcome.Refused(index, CopyRefusal.BadName)
        if (!taken.add(request.name.lowercase())) return ItemOutcome.Refused(index, CopyRefusal.NameTaken)
        budget.roomFor(request.declaredSize)?.let { return ItemOutcome.BudgetExceeded(index, it) }
        // A provider that went silent in this share, or still holds an abandoned call, is not asked.
        if (permit.silence.isSilent(uri) || blocked.isBlocked(uri)) return ItemOutcome.Unreadable(index, UnreadableCause.Silent)
        // One writer per target, across calls and threads: the second is refused, never started.
        val key = directory.absolutePath + "/" + request.name.lowercase()
        if (!inFlight.add(key)) return ItemOutcome.Refused(index, CopyRefusal.NameTaken)
        try {
            return write(request, uri, directory, budget, permit, isCancelled, onProgress)
        } finally {
            inFlight.remove(key)
        }
    }

    private fun write(
        request: CopyRequest,
        uri: String,
        directory: File,
        budget: ShareBudget,
        permit: EligibilityPermit,
        isCancelled: () -> Boolean,
        onProgress: (Int, Long) -> Unit,
    ): ItemOutcome {
        val index = request.index
        val target = File(directory, request.name)
        val temp = File(directory, request.name + ".tmp")
        // Exclusive creation: an existing entry at the name, a link included, is never opened,
        // truncated or followed. From here the temporary file is ours, and only ours is ever deleted.
        val sink = try {
            files.createExclusive(temp)
        } catch (e: java.nio.file.FileAlreadyExistsException) {
            return ItemOutcome.Refused(index, CopyRefusal.NameTaken)
        } catch (e: IOException) {
            throw ShareWriteFailed("write_failed", e)
        }
        var written = 0L
        var input: InputStream? = null
        var reader: ReadWorker? = null
        var stopReading: java.io.Closeable? = null
        var finished = false

        try {
            // The file exists now; whatever was cancelled meanwhile never reaches the provider.
            if (stopped(permit, isCancelled)) return ItemOutcome.Cancelled(index)
            val stream = when (val opened = openStopping(uri, permit)) {
                is Opened.Stream -> opened.stream
                Opened.Stopped -> return ItemOutcome.Cancelled(index)
                Opened.Busy -> return ItemOutcome.Unreadable(index, UnreadableCause.Busy)
                Opened.Silent -> return ItemOutcome.Unreadable(index, UnreadableCause.Silent)
                is Opened.Failed -> {
                    if (stopped(permit, isCancelled)) return ItemOutcome.Cancelled(index)
                    return ItemOutcome.Unreadable(index, causeOf(opened.error))
                }
            }
            input = stream
            var sinceProgress = 0
            // The reads are made on a thread of their own, into its own buffer, and waited for here:
            // a read that the close of its stream does not wake costs that thread and nothing else.
            val worker = ReadWorker(stream)
            reader = worker
            val stop = java.io.Closeable { worker.abandon() }
            stopReading = stop
            if (!permit.control.register(stop, quick = true)) return ItemOutcome.Cancelled(index)
            while (true) {
                if (stopped(permit, isCancelled)) return ItemOutcome.Cancelled(index)
                // Silence is the time between two reads that return, never the time a file takes:
                // every read that returns starts the limit over. A read that stays silent is given up
                // on, and its authority is not asked until the read returns.
                val track = blocked.call(uri)
                val done = when (val waited = worker.read(limits.readMs, track)) {
                    // Ended by a cancel or a finish: the read may still be in the provider.
                    ReadWorker.Waited.Abandoned -> {
                        track.cancelled()
                        return ItemOutcome.Cancelled(index)
                    }
                    ReadWorker.Waited.TimedOut -> {
                        track.timedOut()
                        worker.abandon()
                        permit.silence.copySilent(uri)
                        return ItemOutcome.Unreadable(index, UnreadableCause.Silent)
                    }
                    is ReadWorker.Waited.Got -> waited.done
                }
                done.failure?.let {
                    // A close made by the cancel fails the read: that is the cancel, not a bad source.
                    if (stopped(permit, isCancelled)) return ItemOutcome.Cancelled(index)
                    return ItemOutcome.Unreadable(index, causeOf(it))
                }
                val read = done.count
                // A read can block for long: a cancel or a finish that came meanwhile is seen now,
                // also on the read that returns the end of the stream.
                if (stopped(permit, isCancelled)) return ItemOutcome.Cancelled(index)
                if (read < 0) break
                if (read == 0) continue
                budget.charge(read)?.let { return ItemOutcome.BudgetExceeded(index, it) }
                written += read
                try {
                    val bytes = java.nio.ByteBuffer.wrap(worker.buffer, 0, read)
                    while (bytes.hasRemaining()) sink.write(bytes)
                } catch (e: IOException) {
                    throw ShareWriteFailed("write_failed", e)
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
            } catch (e: IOException) {
                throw ShareWriteFailed("write_failed", e)
            }
            // The sync can block too: nothing is published for a share that ended or was cancelled.
            if (stopped(permit, isCancelled)) return ItemOutcome.Cancelled(index)
            if (files.exists(target)) return ItemOutcome.Refused(index, CopyRefusal.NameTaken)
            try {
                files.moveAtomic(temp, target)
            } catch (e: IOException) {
                throw ShareWriteFailed("write_failed", e)
            }
            finished = true
            permit.silence.heard(uri)
            onProgress(index, written)
            return ItemOutcome.Copied(index, written)
        } finally {
            // The one that ends the stream closes it, once: a cancel that took it has handed it to the
            // closers already; otherwise it goes there now. Never on this thread, which a close that
            // blocks would hold.
            stopReading?.let { permit.control.unregister(it) }
            reader?.abandon()
            input?.let { if (permit.control.unregister(it)) closeSoon(closer, it) }
            if (!finished) {
                // Every way out but a finished copy ends here. The partial file is ours: it goes, and
                // its bytes are given back only once it is gone.
                try {
                    sink.close()
                } catch (_: IOException) {
                    // The failure being handled is the one to report.
                }
                if (files.delete(temp)) {
                    budget.release(written)
                } else {
                    // A file that could not be removed may still occupy the room: its bytes stay charged
                    // and the batch is lost (its cleanup removes the directory). Nothing else of this
                    // share is opened, and the caller must not refund the bytes.
                    permit.cancel()
                    throw ShareWriteFailed("cleanup_failed", retainedBytes = written)
                }
            }
        }
    }

    private fun stopped(permit: EligibilityPermit, isCancelled: () -> Boolean): Boolean =
        !permit.isValid() || isCancelled()

    private fun causeOf(e: Throwable): UnreadableCause = when (e) {
        is SecurityException -> UnreadableCause.Denied
        is FileNotFoundException -> UnreadableCause.Missing
        else -> UnreadableCause.Io
    }

    private sealed class Opened {
        class Stream(val stream: InputStream) : Opened()
        class Failed(val error: Throwable) : Opened()
        object Stopped : Opened()
        object Busy : Opened()

        /** The provider said nothing within the limit; its call is abandoned. */
        object Silent : Opened()
    }

    /**
     * Opens [uri] on a worker thread and waits for it here, so the permit's cancel can end the wait:
     * the worker is interrupted and a stream it returns later is closed unread. A stream that comes
     * back is registered with the permit before it is handed on, so a cancel that came in between
     * has already closed it and says [Opened.Stopped]. When [opener] has no thread to give (too many
     * opens are still blocked in the provider) nothing is opened and the answer is [Opened.Busy].
     */
    private fun openStopping(uri: String, permit: EligibilityPermit): Opened {
        val call = OpenCall(closer)
        val track = blocked.call(uri)
        val abandon = java.io.Closeable { call.abandon() }
        if (!permit.control.register(abandon, quick = true)) return Opened.Stopped
        try {
            // A place for the stream, before the provider is asked for it: when the streams that are
            // open or waiting to be closed are too many, nothing is opened.
            if (!admission.tryAcquire()) return Opened.Busy
            val place = Place(admission)
            try {
                opener.execute {
                    try {
                        val asked = call.run {
                            try {
                                PlacedStream(provider.open(uri, mediaLocationGranted && isMediaStoreUri(uri)), place)
                            } catch (t: Throwable) {
                                place.release()
                                throw t
                            }
                        }
                        if (!asked) place.release()
                    } finally {
                        track.returned()
                    }
                }
            } catch (e: java.util.concurrent.RejectedExecutionException) {
                place.release()
                call.abandon()
                return Opened.Busy
            }
            val result = when (val waited = call.awaitFor(limits.openMs)) {
                OpenCall.Waited.Abandoned -> {
                    // Cancelled while the provider may still hold the call: its place stays taken.
                    track.cancelled()
                    return Opened.Stopped
                }
                OpenCall.Waited.TimedOut -> {
                    // Given up on: the thread stays in the provider until it returns, and until then
                    // nothing else is asked of this authority.
                    track.timedOut()
                    call.abandon()
                    permit.silence.copySilent(uri)
                    return Opened.Silent
                }
                is OpenCall.Waited.Got -> waited.result
            }
            result.error?.let { return Opened.Failed(it) }
            val stream = result.stream ?: return Opened.Stopped
            return if (permit.control.register(stream)) Opened.Stream(stream) else Opened.Stopped
        } finally {
            permit.control.unregister(abandon)
        }
    }

    companion object {
        /** Opens that may be blocked in the provider at once, abandoned ones included. */
        const val MAX_OPENS = 8

        private val defaultOpener: java.util.concurrent.Executor = BoundedOpener(MAX_OPENS)

        /** Bytes read, and so held, at a time. */
        const val CHUNK = 64 * 1024

        /** About how often [copy] reports an item's progress. */
        const val PROGRESS_EVERY = 512 * 1024

        /** The targets a copy is writing now, process wide: `<directory>/<lowercased name>`. */
        private val inFlight: MutableSet<String> = java.util.concurrent.ConcurrentHashMap.newKeySet()

        private val MEDIA_STORE = Regex("^content://media([/?#].*)?$", setOf(RegexOption.IGNORE_CASE, RegexOption.DOT_MATCHES_ALL))
        private val SAFE_NAME = Regex("[A-Za-z0-9_-]{1,64}")

        /** `content://media/...`: the only authority `setRequireOriginal` takes. */
        fun isMediaStoreUri(uri: String): Boolean = MEDIA_STORE.matches(uri)

        /** The staging area's id rule (`_safe` and `_reserved` in `staging_area.dart`). */
        fun isSafeName(name: String): Boolean = SAFE_NAME.matches(name) && name.lowercase() != "lease"
    }
}

/**
 * Reads one stream on a thread of its own, one read at a time, into [buffer]: the copy waits for a
 * read with a limit and gives up on it ([abandon]) when it does not come, or when the share ends.
 * A read that the close of its stream does not wake costs this thread and nothing more: when it
 * returns it tells its [BlockedProviders.Call], touches nothing of the copy (not its sink, not its
 * buffers, not its admission) and the thread ends.
 */
internal class ReadWorker(private val stream: InputStream) {
    class Done(val count: Int, val failure: Throwable?)

    sealed class Waited {
        class Got(val done: Done) : Waited()
        object Abandoned : Waited()
        object TimedOut : Waited()
    }

    /** What the last read put in, valid until the next one is asked for. */
    val buffer = ByteArray(ShareCopy.CHUNK)

    private val lock = java.util.concurrent.locks.ReentrantLock()
    private val changed = lock.newCondition()
    private var asked: BlockedProviders.Call? = null
    private var done: Done? = null
    private var ended = false
    private var thread: Thread? = null

    /** The next read, waited for at most [ms]; [track] is told when the provider returns from it. */
    fun read(ms: Long, track: BlockedProviders.Call): Waited {
        lock.lock()
        try {
            if (ended) {
                // No read was started: nothing is in the provider, so nothing is held.
                track.returned()
                return Waited.Abandoned
            }
            done = null
            asked = track
            if (thread == null) {
                try {
                    thread = Thread(::loop, "share-read").apply {
                        isDaemon = true
                        start()
                    }
                } catch (e: Throwable) {
                    asked = null
                    track.returned()
                    return Waited.Got(Done(-1, IOException("no thread", e)))
                }
            }
            changed.signalAll()
            var left = java.util.concurrent.TimeUnit.MILLISECONDS.toNanos(ms)
            while (true) {
                done?.let { return Waited.Got(it) }
                if (ended) return Waited.Abandoned
                if (left <= 0) return Waited.TimedOut
                left = changed.awaitNanos(left)
            }
        } finally {
            lock.unlock()
        }
    }

    /** Stops waiting and ends the thread once its read returns; a read that is back later is dropped. */
    fun abandon() {
        lock.withLock {
            if (ended) return
            ended = true
            changed.signalAll()
            thread?.interrupt()
        }
    }

    private fun loop() {
        while (true) {
            var unasked: BlockedProviders.Call? = null
            val track = lock.withLock {
                while (asked == null && !ended) changed.awaitUninterruptibly()
                if (ended) {
                    // Ended before this read began: it never reaches the provider, so it holds nothing.
                    unasked = asked
                    asked = null
                    null
                } else {
                    asked!!.also { asked = null }
                }
            }
            if (track == null) {
                unasked?.returned()
                return
            }
            val result = try {
                Done(stream.read(buffer, 0, ShareCopy.CHUNK), null)
            } catch (t: Throwable) {
                Done(-1, t)
            }
            track.returned()
            lock.withLock {
                if (ended) {
                    // The interrupt that abandoned the call must not outlive it.
                    Thread.interrupted()
                    return
                }
                done = result
                changed.signalAll()
            }
        }
    }
}

/**
 * One open call that can be abandoned: what comes back after that is closed. Nothing is closed
 * under [lock] and no close is waited for: a slow close costs a thread of [closer], not the
 * thread that abandons, not the waiter and not the worker.
 */
internal class OpenCall(private val closer: java.util.concurrent.Executor) {
    class Result(val stream: InputStream?, val error: Throwable?)

    private val lock = java.util.concurrent.locks.ReentrantLock()
    private val changed = lock.newCondition()
    private var result: Result? = null

    /** The waiter has the result: a stream in it is the waiter's to close, not [abandon]'s. */
    private var taken = false
    private var abandoned = false
    private var worker: Thread? = null

    /** Whether [open] was called: false when the call was abandoned before it began. */
    fun run(open: () -> InputStream): Boolean {
        lock.withLock {
            if (abandoned) return false
            worker = Thread.currentThread()
        }
        // Whatever the provider's code throws, an Error included, is this call's failure and the
        // waiter is told: a worker that left without a word would hold the waiter for good. A fatal
        // error (the VM's) goes on to this thread once the waiter and the place are released.
        var fatal: Throwable? = null
        val outcome = try {
            Result(open(), null)
        } catch (t: Throwable) {
            if (t is VirtualMachineError) fatal = t
            Result(null, t)
        }
        var late: InputStream? = null
        lock.withLock {
            worker = null
            if (abandoned) {
                // The interrupt that abandoned the call must not reach the next task of this thread.
                Thread.interrupted()
                late = outcome.stream
            } else {
                result = outcome
                changed.signalAll()
            }
        }
        late?.let { closeSoon(closer, it) }
        fatal?.let { throw it }
        return true
    }

    /** The result, or none when the call was abandoned. */
    fun await(): Result? = lock.withLock {
        while (result == null && !abandoned) changed.awaitUninterruptibly()
        if (abandoned) null else result.also { taken = true }
    }

    /** How a wait with a limit ended. */
    sealed class Waited {
        class Got(val result: Result) : Waited()
        object Abandoned : Waited()
        object TimedOut : Waited()
    }

    /** [await] for at most [ms] milliseconds; on a timeout the call is still waiting for its provider. */
    fun awaitFor(ms: Long): Waited = lock.withLock {
        var left = java.util.concurrent.TimeUnit.MILLISECONDS.toNanos(ms)
        while (result == null && !abandoned) {
            if (left <= 0) return Waited.TimedOut
            left = changed.awaitNanos(left)
        }
        if (abandoned) Waited.Abandoned else Waited.Got(result!!.also { taken = true })
    }

    fun abandon() {
        var stream: InputStream? = null
        lock.withLock {
            if (abandoned) return
            abandoned = true
            worker?.interrupt()
            stream = if (taken) null else result?.stream
            changed.signalAll()
        }
        stream?.let { closeSoon(closer, it) }
    }
}

/**
 * Runs each open on a thread of its own, at most [max] at a time. An open that nobody waits for any
 * more (cancelled) but that the provider does not return from keeps its thread, and so its place;
 * past [max] a new open is refused at once ([java.util.concurrent.RejectedExecutionException]) and
 * never queued, so threads cannot pile up without limit. A place is free again when its open returns.
 */
class BoundedOpener(
    val max: Int,
    private val newThread: (Runnable) -> Thread = { Thread(it, "share-open").apply { isDaemon = true } },
) : java.util.concurrent.Executor {
    private val running = java.util.concurrent.atomic.AtomicInteger()

    /** Opens that hold a thread now. */
    val outstanding: Int get() = running.get()

    override fun execute(command: Runnable) {
        while (true) {
            val now = running.get()
            if (now >= max) throw java.util.concurrent.RejectedExecutionException("busy")
            if (running.compareAndSet(now, now + 1)) break
        }
        try {
            newThread {
                try {
                    command.run()
                } finally {
                    running.decrementAndGet()
                }
            }.start()
        } catch (e: Throwable) {
            running.decrementAndGet()
            throw java.util.concurrent.RejectedExecutionException("no thread", e)
        }
    }
}

/** The file system calls the copy makes, so tests can make one of them fail. */
interface ShareFiles {
    /** A real directory: not a link, not a file, not missing. */
    fun isPlainDirectory(dir: File): Boolean

    /** The names in [dir], links included. */
    fun names(dir: File): List<String>

    /** Creates [file], which must not exist (not even as a link), for writing; throws [java.nio.file.FileAlreadyExistsException]. */
    @Throws(IOException::class)
    fun createExclusive(file: File): java.nio.channels.FileChannel

    /** Whether anything is at [file], a dangling link included, without following it. */
    fun exists(file: File): Boolean

    /** Removes the entry at [file] itself (never what a link points to); whether it is gone. */
    fun delete(file: File): Boolean

    @Throws(IOException::class)
    fun moveAtomic(from: File, to: File)
}

object RealShareFiles : ShareFiles {
    override fun isPlainDirectory(dir: File) = Files.isDirectory(dir.toPath(), java.nio.file.LinkOption.NOFOLLOW_LINKS)

    override fun names(dir: File): List<String> = dir.list()?.toList() ?: emptyList()

    override fun createExclusive(file: File): java.nio.channels.FileChannel = java.nio.channels.FileChannel.open(
        file.toPath(),
        java.nio.file.StandardOpenOption.CREATE_NEW,
        java.nio.file.StandardOpenOption.WRITE,
    )

    override fun exists(file: File) = Files.exists(file.toPath(), java.nio.file.LinkOption.NOFOLLOW_LINKS)

    override fun delete(file: File): Boolean = try {
        Files.deleteIfExists(file.toPath())
        true
    } catch (e: IOException) {
        false
    }

    override fun moveAtomic(from: File, to: File) {
        Files.move(from.toPath(), to.toPath(), StandardCopyOption.ATOMIC_MOVE)
    }
}
