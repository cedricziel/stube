package dev.stube.photos

import java.io.File

/*
 * The calls the Dart share intake makes, and what each answers (photos-share-import 4.2b, design D8,
 * D12 and D14), over plain maps so that nothing here needs the Android framework.
 *
 *   activeShare                          what the intent said; no provider is asked
 *   markEligible {shareId}               Dart's yes (the gate passed): the permit exists from here on
 *   describe {shareId}                   the provider's name and size, only once the permit exists
 *   copyItem {shareId, index, directory, name, capRoom, spaceRoom, declaredSize}
 *                                        one item to `<directory>/<name>`; the URI is the intent's
 *   cancel / finish {shareId}            stop the copy / end the share and promote the next one
 *   release {shareId}                    end the share unless another engine is copying it; says whether it did
 *
 * and, from this side, the pings `shareArrived`, `shareRefused` and `progress`.
 *
 * No call carries a URI: the URI of an item is the one the intent gave, found through the permit.
 * The directory is the staging area's, and is refused unless it lies inside the app's own roots.
 */

/** What the content provider says about one shared item; the adapter is `ContentResolver` (4.2b). */
data class ItemMetadata(val displayName: String?, val size: Long?, val mediaType: String? = null)

/** Asks the provider for an item's name, size and type. Called only through a permit. */
interface ShareDescriber {
    /** The metadata, or null when the provider could not say (a denied grant, a missing item). */
    fun describe(uri: String): ItemMetadata?
}

/**
 * What a provider answers about an item, each question on its own: one that fails (a refused
 * query, a type it will not give) does not take the answer to the other with it.
 */
object ItemDescription {
    /** The name and size columns of the item's row. */
    class Row(val displayName: String?, val size: Long?)

    fun of(type: () -> String?, row: () -> Row?): ItemMetadata? {
        val mediaType = attempt(type)
        val columns = attempt(row)
        return when {
            columns != null -> ItemMetadata(columns.displayName, columns.size, mediaType)
            mediaType != null -> ItemMetadata(null, null, mediaType)
            else -> null
        }
    }

    private fun <T> attempt(read: () -> T?): T? = try {
        read()
    } catch (e: Exception) {
        null
    }
}

sealed class ChannelReply {
    data class Ok(val value: Any?) : ChannelReply()

    /** A fixed [code] and, for the few calls that need it, a map of numbers; never a path or a URI. */
    data class Error(val code: String, val details: Map<String, Any?>? = null) : ChannelReply()
}

class ShareChannel(
    private val holder: ShareHolder,
    /** A copier for the grants held now (the media-location grant can change while the app runs). */
    private val copier: () -> ShareCopy,
    private val describer: ShareDescriber,
    private val roots: () -> List<File>,
    private val notify: (method: String, args: Map<String, Any?>) -> Unit,
    private val describeOpener: java.util.concurrent.Executor = ShareWorkers.describes,
    private val limits: SilenceLimits = SilenceLimits(),
    private val blocked: BlockedProviders = BlockedProviders.process,
    /**
     * Tells the process's engines of the share that was promoted when another ended: the route's
     * newest engine, which may not be this one. Without one the share is told through [notify].
     */
    private val promote: ((Map<String, Any?>) -> Unit)? = null,
) : ShareSink {
    // The shares this engine began to copy: they are its own until they end. When the engine goes
    // away its copy is stopped and the share is given back, for the next engine to take (design A11).
    private val copying = java.util.Collections.synchronizedSet(HashSet<Long>())

    /** Another engine took the share that [promote] told of: it is told here, to the app. */
    fun announce(share: Map<String, Any?>) = notify("shareArrived", share)

    /** The active share, again, to the app: an engine that was left by another asks for it. */
    fun announceActive() {
        holder.active?.let { notify("shareArrived", shareMap(it)) }
    }

    @Volatile
    private var detached = false

    /**
     * The engine is gone: what it was copying is stopped and the share given back, not cancelled,
     * so an engine that attaches next (the activity was recreated) can take it. Nothing this
     * channel is asked afterwards reaches the holder.
     */
    fun detach() {
        detached = true
        val ids = synchronized(copying) { copying.toList().also { copying.clear() } }
        ids.forEach { holder.abandon(it) }
    }

    /**
     * A new intent arrived. A share is held (and announced if it became the active one) or refused
     * with a reason; an intent that is not a share (the launcher's) is ignored.
     */
    override fun onIntent(intent: IntentSnapshot) {
        val parsed = ShareIntake.parse(intent)
        if (parsed.refusal == ShareRefusal.UnsupportedAction) return
        parsed.refusal?.let {
            notify("shareRefused", mapOf("reason" to it.code))
            return
        }
        when (val offer = holder.offer(parsed)) {
            is Offer.Active -> notify("shareArrived", shareMap(offer.share))
            is Offer.Queued -> Unit
            is Offer.Refused -> notify("shareRefused", mapOf("reason" to offer.reason.code))
        }
    }

    /**
     * Answers [method]; never throws an exception: what goes wrong inside is the reply `internal`,
     * which says nothing of the cause (it could name a path or a URI).
     */
    fun call(method: String, args: Map<String, Any?>): ChannelReply = if (detached) ChannelReply.Error("detached") else try {
        dispatch(method, args)
    } catch (e: Exception) {
        ChannelReply.Error("internal")
    }

    private fun dispatch(method: String, args: Map<String, Any?>): ChannelReply = when (method) {
        "activeShare" -> ChannelReply.Ok(holder.active?.let { shareMap(it) })
        "markEligible" -> withShare(args) { id ->
            holder.markEligible(id)?.let {
                copying += id
                ChannelReply.Ok(it.size)
            } ?: ChannelReply.Error("not_active")
        }
        "describe" -> withShare(args) { id -> describe(id) }
        "copyItem" -> copyItem(args)
        "cancel" -> withShare(args) { id ->
            if (holder.cancel(id)) ChannelReply.Ok(null) else ChannelReply.Error("unknown_share")
        }
        "finish" -> withShare(args) { id ->
            copying -= id
            holder.finish(id)?.let(::promoted)
            ChannelReply.Ok(null)
        }
        // Ends the share unless another engine is copying it; says whether it did.
        "release" -> withShare(args) { id ->
            val released = holder.release(id)
            if (released.ended) copying -= id
            released.promoted?.let(::promoted)
            ChannelReply.Ok(released.ended)
        }
        else -> ChannelReply.Error("unknown_method")
    }

    private fun promoted(share: HeldShare) {
        val told = shareMap(share)
        promote?.invoke(told) ?: notify("shareArrived", told)
    }

    private fun withShare(args: Map<String, Any?>, body: (Long) -> ChannelReply): ChannelReply {
        val id = number(args["shareId"]) ?: return ChannelReply.Error("bad_args")
        return body(id)
    }

    private fun shareMap(share: HeldShare): Map<String, Any?> = mapOf(
        "shareId" to share.id,
        "itemCount" to share.parsed.items.size,
        "leftOut" to share.parsed.leftOut,
        "refused" to share.parsed.refused.map { mapOf("index" to it.index, "reason" to it.reason.code) },
    )

    private fun describe(id: Long): ChannelReply {
        val permit = holder.permitOf(id) ?: return ChannelReply.Error("not_eligible")
        val share = holder.active?.takeIf { it.id == id } ?: return ChannelReply.Error("not_active")
        val items = ArrayList<Map<String, Any?>>()
        // The items to copy and the ones left out by their declared type, in the order of the share:
        // the person is told what was left out, by name.
        val all = (share.parsed.items.map { it to false } + share.parsed.unsupported.map { it to true })
            .sortedBy { it.first.index }
        for ((item, unsupported) in all) {
            // Asked before every query and again once it returns: a share that was cancelled or
            // finished meanwhile is asked nothing more, and what a held query said is dropped.
            if (!live(id, permit)) return ChannelReply.Error("cancelled")
            val uri = (if (unsupported) permit.unsupportedUriFor(id, item.index) else permit.uriFor(id, item.index))
                ?: return ChannelReply.Error("not_eligible")
            val meta = when (val read = readMetadata(permit, uri)) {
                is Read.Meta -> read.value
                Read.Cancelled -> return ChannelReply.Error("cancelled")
                // Nothing came within the limit, the provider still holds a call, or no place is free
                // for another (the ones of providers that hold them): this item is left out as one that
                // took too long. Only a silent provider is asked no more; a busy place says nothing of one.
                Read.Silent, Read.Busy -> if (unsupported) null else {
                    items += mapOf("index" to item.index, "displayName" to ShareIntake.sanitizedName(null), "mediaType" to "", "size" to -1L, "leftOut" to "timeout")
                    continue
                }
            }
            if (!live(id, permit)) return ChannelReply.Error("cancelled")
            // A selection of mixed kinds declares a whole family (the wildcard of every type, or
            // `image/*`): the provider's own type says what this item is. Only a concrete type is
            // handed on; where none is known the item is still a picture or a video, with no type.
            val resolved = if (unsupported) ShareIntake.Resolved.NotMedia else ShareIntake.resolve(item.type, meta?.mediaType)
            val type = (resolved as? ShareIntake.Resolved.Media)?.type
            // Left out: what the sender or the provider says is not a picture or a video ("not_media"),
            // or what nothing says anything about ("type_unknown": nothing is claimed).
            val leftOut = when (resolved) {
                is ShareIntake.Resolved.Media -> null
                ShareIntake.Resolved.NotMedia -> "not_media"
                ShareIntake.Resolved.Unknown -> "type_unknown"
            }
            items += mapOf(
                "index" to item.index,
                "displayName" to ShareIntake.sanitizedName(meta?.displayName),
                "mediaType" to (type ?: if (unsupported) item.type else ""),
                "size" to (meta?.size?.takeIf { it >= 0 } ?: -1L),
            ) + (if (leftOut == null) emptyMap() else mapOf("leftOut" to leftOut))
        }
        return ChannelReply.Ok(items)
    }

    /** Whether [permit] is still the valid one of the active share [id]. */
    private fun live(id: Long, permit: EligibilityPermit): Boolean = permit.isValid() && holder.permitOf(id) === permit

    private sealed class Read {
        class Meta(val value: ItemMetadata?) : Read()
        object Cancelled : Read()
        object Busy : Read()
        object Silent : Read()
    }

    /**
     * The provider's metadata of one item, read on a thread of [describeOpener] that a cancel or a
     * finish stops waiting for: the read, if it blocks, holds that place until it returns and
     * nothing else. A provider that fails to say is no metadata, not an error.
     */
    private fun readMetadata(permit: EligibilityPermit, uri: String): Read {
        if (permit.silence.isSilent(uri) || blocked.isBlocked(uri)) return Read.Silent
        val call = AbandonableValue<ItemMetadata?>()
        val track = blocked.call(uri)
        val abandon = java.io.Closeable { call.abandon() }
        if (!permit.control.register(abandon, quick = true)) return Read.Cancelled
        try {
            try {
                describeOpener.execute {
                    try {
                        call.run { describer.describe(uri) }
                    } finally {
                        track.returned()
                    }
                }
            } catch (e: java.util.concurrent.RejectedExecutionException) {
                return Read.Busy
            }
            return when (val waited = call.awaitFor(limits.metadataMs)) {
                AbandonableValue.Waited.Abandoned -> {
                    // Cancelled while the provider may still hold the call: its place stays taken.
                    track.cancelled()
                    Read.Cancelled
                }
                AbandonableValue.Waited.TimedOut -> {
                    // The thread stays in the provider until it returns; nothing waits for it.
                    track.timedOut()
                    call.abandon()
                    permit.silence.metadataSilent(uri)
                    Read.Silent
                }
                is AbandonableValue.Waited.Got -> Read.Meta(if (waited.done.error != null) null else waited.done.value)
            }
        } finally {
            permit.control.unregister(abandon)
        }
    }

    private fun copyItem(args: Map<String, Any?>): ChannelReply {
        val id = number(args["shareId"])
        val index = number(args["index"])
        val directory = args["directory"] as? String
        val name = args["name"] as? String
        val capRoom = number(args["capRoom"])
        val spaceRoom = number(args["spaceRoom"])
        val declared = number(args["declaredSize"]) ?: -1L
        if (id == null || index == null || directory == null || name == null || capRoom == null || spaceRoom == null) {
            return ChannelReply.Error("bad_args")
        }
        val permit = holder.permitOf(id) ?: return ChannelReply.Error("not_eligible")
        val target = File(directory)
        if (!inside(target)) return ChannelReply.Error("bad_directory")
        val outcome = try {
            copier().copy(
                permit,
                target,
                listOf(CopyRequest(id, index.toInt(), name, declared)),
                ShareBudget(capRoom, spaceRoom),
                onProgress = { i, bytes -> notify("progress", mapOf("shareId" to id, "index" to i, "bytes" to bytes)) },
            ).single()
        } catch (e: ShareWriteFailed) {
            return ChannelReply.Error(e.code, if (e.retainedBytes > 0) mapOf("retainedBytes" to e.retainedBytes) else null)
        }
        return ChannelReply.Ok(
            when (outcome) {
                is ItemOutcome.Copied -> mapOf("outcome" to "copied", "size" to outcome.size)
                is ItemOutcome.Unreadable -> mapOf("outcome" to "unreadable", "cause" to outcome.cause.code)
                is ItemOutcome.Refused -> mapOf("outcome" to "refused", "reason" to outcome.reason.code)
                is ItemOutcome.BudgetExceeded -> mapOf("outcome" to "budget", "which" to outcome.which.code)
                is ItemOutcome.Cancelled -> mapOf("outcome" to "cancelled")
            },
        )
    }

    // Only a directory inside the app's own roots, links resolved, is ever written to.
    private fun inside(dir: File): Boolean {
        val canonical = try {
            dir.canonicalFile
        } catch (e: java.io.IOException) {
            return false
        }
        return roots().any { canonical.startsWith(it.canonicalFile) && canonical != it.canonicalFile }
    }

    private fun number(value: Any?): Long? = (value as? Number)?.toLong()
}
