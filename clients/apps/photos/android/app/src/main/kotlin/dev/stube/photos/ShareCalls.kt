package dev.stube.photos

import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.Executor
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.withLock

/*
 * What stands between the Flutter channel and [ShareChannel] (photos-share-import 4.2b): the
 * threads that wait on a provider, and the one reply every call gets. Nothing here knows Android.
 *
 *  - every call is answered exactly once: whatever the handler throws is one `internal` reply with
 *    no path, no URI and no message in it, and a second attempt to reply is ignored;
 *  - the calls that wait on a provider (`copyItem`, `describe`) run on a few threads with a short
 *    queue, and past that a call is answered `busy` at once, on the calling thread;
 *  - a metadata read that blocks (a `ContentResolver` query) holds a place of its own, never the
 *    thread that waits for it: a cancel ends the wait, and the read keeps only its place until it
 *    returns, so the next share is not starved;
 *  - once the engine is gone ([ShareCalls.detach]) nothing is posted to its messenger.
 */

/** The threads behind the calls, shared by every engine of the process so the bounds hold across rotations. */
object ShareWorkers {
    /** Calls that wait on a provider at once. */
    const val THREADS = 4

    /** Calls waiting for a thread; the next one is refused as busy. */
    const val QUEUE = 8

    /** Metadata reads that may be blocked in a provider at once, abandoned ones included. */
    const val DESCRIBES = 4

    fun newPool(threads: Int, queue: Int): Executor = ThreadPoolExecutor(
        threads,
        threads,
        30,
        TimeUnit.SECONDS,
        ArrayBlockingQueue(queue),
        { r -> Thread(r, "share-call").apply { isDaemon = true } },
        ThreadPoolExecutor.AbortPolicy(),
    ).apply { allowCoreThreadTimeOut(true) }

    val calls: Executor by lazy { newPool(THREADS, QUEUE) }

    val describes: Executor by lazy {
        BoundedOpener(DESCRIBES, newThread = { Thread(it, "share-describe").apply { isDaemon = true } })
    }
}

/** Passes on the first reply only. */
class ReplyOnce(private val sink: (ChannelReply) -> Unit) {
    private val sent = AtomicBoolean(false)

    fun send(reply: ChannelReply) {
        if (sent.compareAndSet(false, true)) sink(reply)
    }
}

class ShareCalls(
    /** Runs the calls that wait on a provider; one that cannot take a call throws [RejectedExecutionException]. */
    private val workers: Executor,
    /** Runs a task on the main thread. */
    private val post: (Runnable) -> Unit,
) {
    @Volatile
    private var detached = false

    /** The engine is gone: what is posted from now on, or still waits to run, is dropped. */
    fun detach() {
        detached = true
    }

    /** Posts [task] to the main thread unless the engine has gone, before or while it waits. */
    fun postLive(task: Runnable) {
        if (detached) return
        post(Runnable { if (!detached) task.run() })
    }

    /**
     * Answers [method] through [sink] exactly once: at once, on this thread, for the calls that do
     * not wait on a provider and for a call that is refused as busy; on the main thread for the others.
     */
    fun handle(channel: ShareChannel, method: String, args: Map<String, Any?>, sink: (ChannelReply) -> Unit) {
        val once = ReplyOnce(sink)
        if (method != "copyItem" && method != "describe") {
            once.send(run(channel, method, args).reply)
            return
        }
        try {
            workers.execute {
                val outcome = run(channel, method, args)
                postLive { once.send(outcome.reply) }
                outcome.fatal?.let { throw it }
            }
        } catch (e: RejectedExecutionException) {
            once.send(ChannelReply.Error("busy"))
        }
    }

    private class Outcome(val reply: ChannelReply, val fatal: Throwable?)

    private fun run(channel: ShareChannel, method: String, args: Map<String, Any?>): Outcome = try {
        Outcome(channel.call(method, args), null)
    } catch (t: Throwable) {
        // Nothing of the failure goes into the reply: it could name a path or a URI.
        Outcome(ChannelReply.Error("internal"), t.takeIf { it is VirtualMachineError })
    }
}

/**
 * A value computed on another thread that the waiter can stop waiting for. A cancel releases the
 * waiter at once; the computation goes on holding only its own thread until it returns.
 */
internal class AbandonableValue<T> {
    class Done<T>(val value: T?, val error: Throwable?)

    private val lock = java.util.concurrent.locks.ReentrantLock()
    private val changed = lock.newCondition()
    private var done: Done<T>? = null
    private var abandoned = false
    private var worker: Thread? = null

    fun run(compute: () -> T) {
        lock.withLock {
            if (abandoned) return
            worker = Thread.currentThread()
        }
        var fatal: Throwable? = null
        val outcome = try {
            Done(compute(), null)
        } catch (t: Throwable) {
            if (t is VirtualMachineError) fatal = t
            Done<T>(null, t)
        }
        lock.withLock {
            worker = null
            if (abandoned) {
                // The interrupt that abandoned the call must not reach the next task of this thread.
                Thread.interrupted()
            } else {
                done = outcome
                changed.signalAll()
            }
        }
        fatal?.let { throw it }
    }

    /** The result, or none when the wait was abandoned. */
    fun await(): Done<T>? = lock.withLock {
        while (done == null && !abandoned) changed.awaitUninterruptibly()
        if (abandoned) null else done
    }

    /** How a wait with a limit ended. */
    sealed class Waited<out T> {
        class Got<T>(val done: Done<T>) : Waited<T>()
        object Abandoned : Waited<Nothing>()
        object TimedOut : Waited<Nothing>()
    }

    /** [await] for at most [ms] milliseconds. */
    fun awaitFor(ms: Long): Waited<T> = lock.withLock {
        var left = java.util.concurrent.TimeUnit.MILLISECONDS.toNanos(ms)
        while (done == null && !abandoned) {
            if (left <= 0) return Waited.TimedOut
            left = changed.awaitNanos(left)
        }
        if (abandoned) Waited.Abandoned else Waited.Got(done!!)
    }

    fun abandon() {
        lock.withLock {
            if (abandoned) return
            abandoned = true
            worker?.interrupt()
            changed.signalAll()
        }
    }
}
