package dev.stube.photos

/*
 * What a share intent says, read from the intent alone (photos-share-import 4.2a, design D8 and D14).
 *
 * Nothing here knows Android or asks a content provider anything: no `getType`, no query, no
 * `openInputStream`. The type is the one the sender declared in the intent. Whether the share may
 * be read at all is Dart's answer (the eligibility gate, D14); only a copy that holds an
 * [EligibilityPermit] touches a provider ([ShareCopy]).
 */

/** One shared URI as the intent states it: the URI text and the type the sender declared. */
data class IntentStream(val uri: String?, val type: String?)

/** What an Intent says, as plain values: nothing here asks a provider anything. */
data class IntentSnapshot(
    val action: String?,
    val type: String?,
    val extraStreams: List<IntentStream>,
    val clipItems: List<IntentStream>,
    /**
     * The package of this app. Another app can name this app's own providers in a share; the app's
     * own read right on the items of a share would open them. Empty: nothing is known, nothing is
     * refused for it (a test, never the app).
     */
    val ownPackage: String = "",
)

enum class ItemRefusal(val code: String) {
    NoUri("no_uri"),
    NotContentUri("not_content_uri"),
    OwnContent("own_content"),
    TypeUnknown("type_unknown"),
    NotMedia("not_media"),
    Duplicate("duplicate"),
}

enum class ShareRefusal(val code: String) {
    UnsupportedAction("unsupported_action"),
    Empty("empty"),
}

data class IncomingMedia(val index: Int, val uri: String, val type: String)

data class RefusedMedia(val index: Int, val reason: ItemRefusal)

data class ParsedShare(
    val items: List<IncomingMedia>,
    val refused: List<RefusedMedia>,
    val leftOut: Int,
    val refusal: ShareRefusal?,
    /**
     * The items whose declared type says they are not a picture or a video. They are never copied;
     * they are kept so the person can be told, by name, that they were left out (the name is asked
     * of the provider only once the permit exists).
     */
    val unsupported: List<IncomingMedia> = emptyList(),
)

object ShareIntake {
    const val ACTION_SEND = "android.intent.action.SEND"
    const val ACTION_SEND_MULTIPLE = "android.intent.action.SEND_MULTIPLE"
    const val MAX_ITEMS = 100

    /**
     * The type of an item whose sender declared none, or the wildcard of every type (star slash star):
     * Android declares that for a selection of mixed kinds (pictures with a video, pictures with a PDF). Nothing here may ask
     * the provider, so the item is kept and the channel reads its type once the permit exists.
     */
    const val UNDECIDED = "*/*"

    private const val MAX_NAME = 128
    private val SCHEME = Regex("^[A-Za-z][A-Za-z0-9+.-]*:")
    private val TYPE = Regex("^([a-z0-9][a-z0-9!#$&^_.+-]*)/(\\*|[a-z0-9][a-z0-9!#$&^_.+-]*)$")

    /**
     * The items of [intent] that can be copied, the ones refused with a reason and how many were
     * left out past [maxItems] (the staging area's cap, 100). A URI must be a `content:` URI with
     * an authority; the type is the declared one (the item's, else the intent's) and must be an
     * image or a video, or be left open ([UNDECIDED]) for the provider to say later; the same URI
     * twice is one item. A refusal never repeats the URI.
     */
    fun parse(intent: IntentSnapshot, maxItems: Int = MAX_ITEMS): ParsedShare {
        if (intent.action != ACTION_SEND && intent.action != ACTION_SEND_MULTIPLE) {
            return ParsedShare(emptyList(), emptyList(), 0, ShareRefusal.UnsupportedAction)
        }
        val extras = intent.extraStreams
        val extraUris = extras.mapNotNull { it.uri?.trim() }.toSet()
        // The clip repeats the stream extra on most senders: read it only for what the extra lacks.
        val clip = intent.clipItems.filter { it.uri?.trim() !in extraUris }
        val all = extras + clip
        if (all.isEmpty()) return ParsedShare(emptyList(), emptyList(), 0, ShareRefusal.Empty)

        val items = ArrayList<IncomingMedia>()
        val unsupported = ArrayList<IncomingMedia>()
        val refused = ArrayList<RefusedMedia>()
        val seen = HashSet<String>()
        var leftOut = 0
        all.forEachIndexed { index, stream ->
            val uri = stream.uri?.trim()
            val reason = when {
                uri.isNullOrEmpty() -> ItemRefusal.NoUri
                !isContentUri(uri) -> ItemRefusal.NotContentUri
                isOwnContent(uri, intent.ownPackage) -> ItemRefusal.OwnContent
                !seen.add(uri) -> ItemRefusal.Duplicate
                else -> null
            }
            if (reason != null) {
                refused += RefusedMedia(index, reason)
                return@forEachIndexed
            }
            val type = mediaType(stream.type ?: intent.type)
            if (type is TypeCheck.Refused) {
                refused += RefusedMedia(index, type.reason)
                if (type.reason == ItemRefusal.NotMedia && unsupported.size < maxItems) unsupported += IncomingMedia(index, uri!!, type.declared)
            } else if (items.size >= maxItems) {
                leftOut++
            } else {
                items += IncomingMedia(index, uri!!, (type as TypeCheck.Media).type)
            }
        }
        return ParsedShare(items, refused, leftOut, null, unsupported)
    }

    private sealed class TypeCheck {
        class Media(val type: String) : TypeCheck()
        class Refused(val reason: ItemRefusal, val declared: String = "") : TypeCheck()
    }

    /**
     * Whether [uri]'s authority is one of this app's: the package name or the package name and a
     * dot and more, whatever the case, user info or port (the providers the app and its libraries
     * declare are all named that way). Android looks a provider up by the decoded authority, so an
     * authority is looked at as written and at every stage of percent-decoding (an encoded dot,
     * letter, at sign or colon, even encoded twice, names the same provider); one that is still
     * changing after [MAX_DECODES] stages is refused.
     */
    fun isOwnContent(uri: String, ownPackage: String): Boolean {
        if (ownPackage.isEmpty()) return false
        val scheme = SCHEME.find(uri)?.value ?: return false
        return isOwnAuthority(authorityOf(uri.substring(scheme.length)), ownPackage)
    }

    /**
     * [isOwnContent] for an authority already cut out of an address, such as the one Android's own
     * parse of it gives: the last gate in front of the provider reads the address that way too.
     */
    fun isOwnAuthority(authority: String?, ownPackage: String): Boolean {
        if (authority == null || ownPackage.isEmpty()) return false
        val own = ownPackage.lowercase()
        var current = authorityOf(authority)
        repeat(MAX_DECODES + 1) {
            if (readings(current).any { names(it, own) }) return true
            val decoded = authorityOf(percentDecoded(current))
            if (decoded == current) return false
            current = decoded
        }
        return true
    }

    /** Whether the host of [authority] (past user info, before a port) is [own] or one of its dotted children. */
    private fun names(authority: String, own: String): Boolean {
        val host = authority.substringAfterLast('@').substringBefore(':').lowercase()
        return host == own || host.startsWith("$own.")
    }

    /** The authority as a parser that ends it at a slash reads it, and as one that also ends it at a backslash does. */
    private fun readings(authority: String): List<String> = listOf(authority, authority.substringBefore('\\'))

    private const val MAX_DECODES = 4

    /**
     * The provider an address names, spelled one way: the host of its authority as written and as
     * percent-decoded (to a fixed point), lower case, without user info or port, cut at a backslash.
     * Spellings of one authority are one key.
     */
    fun authorityKey(uri: String): String {
        val scheme = SCHEME.find(uri)?.value ?: return uri.lowercase()
        var authority = authorityOf(uri.substring(scheme.length))
        for (stage in 0 until MAX_DECODES) {
            val decoded = authorityOf(percentDecoded(authority))
            if (decoded == authority) break
            authority = decoded
        }
        return authority.substringBefore('\\').substringAfterLast('@').substringBefore(':').lowercase()
    }

    private fun authorityOf(afterScheme: String): String =
        afterScheme.removePrefix("//").takeWhile { it != '/' && it != '?' && it != '#' }

    /** [text] with every well-formed `%XX` read as one byte of UTF-8; a malformed escape stays as it is. */
    private fun percentDecoded(text: String): String {
        if ('%' !in text) return text
        val out = java.io.ByteArrayOutputStream()
        var i = 0
        while (i < text.length) {
            val c = text[i]
            val hi = if (c == '%' && i + 2 < text.length) Character.digit(text[i + 1], 16) else -1
            val lo = if (hi >= 0) Character.digit(text[i + 2], 16) else -1
            if (hi >= 0 && lo >= 0) {
                out.write(hi * 16 + lo)
                i += 3
            } else {
                out.write(c.toString().toByteArray(Charsets.UTF_8))
                i += 1
            }
        }
        return String(out.toByteArray(), Charsets.UTF_8)
    }

    private fun isContentUri(uri: String): Boolean {
        val scheme = SCHEME.find(uri)?.value ?: return false
        if (!scheme.equals("content:", ignoreCase = true)) return false
        val rest = uri.substring(scheme.length)
        if (!rest.startsWith("//")) return false
        val authority = rest.substring(2).takeWhile { it != '/' && it != '?' && it != '#' }
        return authority.isNotEmpty()
    }

    private fun mediaType(declared: String?): TypeCheck {
        val type = declared?.substringBefore(';')?.trim()?.lowercase() ?: return TypeCheck.Media(UNDECIDED)
        if (type == UNDECIDED) return TypeCheck.Media(UNDECIDED)
        val match = TYPE.matchEntire(type) ?: return TypeCheck.Refused(ItemRefusal.TypeUnknown)
        return when (match.groupValues[1]) {
            "image", "video" -> TypeCheck.Media(type)
            else -> TypeCheck.Refused(ItemRefusal.NotMedia, type)
        }
    }

    /** Whether [type] names a whole family of types (any subtype, or every type) and not one type. */
    fun isOpen(type: String): Boolean = type.substringAfter('/', "") == "*"

    /**
     * The image or video type [providerType] names, for an item whose declared type was left open;
     * null when the provider says something else (a PDF, audio), says nothing, or names only a
     * family. The result is always one concrete type.
     */
    fun mediaTypeOf(providerType: String?): String? =
        (mediaType(providerType ?: return null) as? TypeCheck.Media)?.type?.takeIf { !isOpen(it) }

    /** What an item whose declared type is [declared] is, once the provider says [providerType]. */
    sealed class Resolved {
        /** A picture or a video; [type] is empty when it is one but no concrete type is known. */
        class Media(val type: String) : Resolved()
        object NotMedia : Resolved()
        object Unknown : Resolved()
    }

    fun resolve(declared: String, providerType: String?): Resolved {
        if (!isOpen(declared)) return Resolved.Media(declared)
        mediaTypeOf(providerType)?.let { return Resolved.Media(it) }
        // The provider names a concrete type that is neither: it knows better than the sender.
        val named = providerType?.substringBefore(';')?.trim()?.lowercase()
        if (named != null && TYPE.matchEntire(named) != null && !isOpen(named)) return Resolved.NotMedia
        // The provider names no type, or only a family: the sender's kind stands, and no type is made up.
        return when (declared.substringBefore('/')) {
            "image", "video" -> Resolved.Media("")
            else -> Resolved.Unknown
        }
    }

    /**
     * A sender's file name made fit to show: the last path segment, no control characters, at most
     * 128 characters, and `shared` when nothing is left. It is a label only; staging names are the
     * staging area's own ids, and nothing here ever becomes part of a path.
     */
    fun sanitizedName(raw: String?): String {
        val last = (raw ?: "").replace('\\', '/').substringAfterLast('/')
        val clean = last.filter { it.code >= 0x20 && it.code != 0x7f }.trim()
        if (clean.isEmpty() || clean == "." || clean == "..") return "shared"
        if (clean.length <= MAX_NAME) return clean
        val cut = clean.substring(0, MAX_NAME)
        return if (cut.last().isHighSurrogate()) cut.dropLast(1) else cut
    }
}
