package dev.stube.photos

/** Takes the intents of shares: the share intake of one Flutter engine. */
interface ShareSink {
    fun onIntent(intent: IntentSnapshot)
}

/**
 * Where the shares that arrive in this process go. The holder is the process's, but each engine
 * has its own channel, and a second engine can start beside the first one: a share goes to the
 * newest attached engine, to the one that is left when that detaches, and is held until one
 * attaches when none is. Nothing here knows Android.
 */
class ShareRoute<T : ShareSink> {
    private val lock = Any()
    private val attached = ArrayList<T>()
    private val held = ArrayList<IntentSnapshot>()

    /** [target] is the newest engine; what was held while there was none goes to it. */
    fun attach(target: T) = synchronized(lock) {
        attached += target
        held.forEach { target.onIntent(it) }
        held.clear()
    }

    /** [target] is gone; the newest of the others, if any, takes its place. */
    fun detach(target: T) = synchronized(lock) {
        attached.remove(target)
        Unit
    }

    /** [intent] to the newest attached engine, or held for the next one. */
    fun deliver(intent: IntentSnapshot) = synchronized(lock) {
        val target = attached.lastOrNull()
        if (target == null) held += intent else target.onIntent(intent)
    }
}
