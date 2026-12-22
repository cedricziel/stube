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

    /**
     * [call] on [preferred] while it is attached, else on the newest attached engine: what the
     * platform tells about the process's share (the one promoted when another ended) goes to the
     * engine that ended the old one while it is still there, since that engine had the account's
     * import and can take the next share; when it is going, to the engine that is. With none
     * attached nothing is told: an engine that attaches asks for the share.
     */
    fun announce(preferred: T? = null, call: (T) -> Unit) = synchronized(lock) {
        (preferred?.takeIf { it in attached } ?: attached.lastOrNull())?.let(call)
        Unit
    }
}

/**
 * The engines of one process and how they are tied together: what an engine does when it comes,
 * when it goes, and when it ends a share that another waits behind. Kept apart from the Flutter
 * plugin so the JVM tests cover the wiring, not only the parts.
 */
class ShareEngines(private val route: ShareRoute<ShareChannel> = ShareRoute()) {
    /**
     * An engine arrived: its channel is made over the process's [holder], with the way a share
     * promoted when one ends is told to the engines, and attached as the newest.
     */
    fun attach(
        holder: ShareHolder,
        copier: () -> ShareCopy,
        describer: ShareDescriber,
        roots: () -> List<java.io.File>,
        notify: (method: String, args: Map<String, Any?>) -> Unit,
    ): ShareChannel {
        lateinit var channel: ShareChannel
        channel = ShareChannel(
            holder,
            copier,
            describer,
            roots,
            notify,
            promote = { told -> route.announce(channel) { it.announce(told) } },
        )
        route.attach(channel)
        return channel
    }

    /**
     * [channel] is gone: what it copied is stopped and given back, and the engine that is left is
     * told of the share that is active, which may be that one, so it can take or end it.
     */
    fun detach(channel: ShareChannel) {
        route.detach(channel)
        channel.detach()
        route.announce { it.announceActive() }
    }

    /** A share arrived: it goes to the newest engine, or waits for one. */
    fun deliver(intent: IntentSnapshot) = route.deliver(intent)
}
