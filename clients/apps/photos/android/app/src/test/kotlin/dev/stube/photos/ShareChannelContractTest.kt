package dev.stube.photos

import java.io.ByteArrayInputStream
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * The Kotlin half of the channel contract (photos-share-import 4.2b): the dispatcher accepts exactly
 * the requests of `test/fixtures/share_channel_contract.json` and answers, or pings, exactly what
 * it says. The Dart adapter test reads the same file. Every case has its set-up here, by id, and a
 * case without one (or a set-up without a case) fails, so the two sides cannot drift apart.
 */
class ShareChannelContractTest {
    @get:org.junit.Rule
    val freshBlocked = FreshBlockedProviders()

    @get:Rule
    val folder = TemporaryFolder()

    private val root: File by lazy { folder.newFolder("staging") }
    private var made = 0
    private val outside: File by lazy { folder.newFolder("elsewhere") }

    private val fixture: Map<String, Any?> by lazy {
        val file = generateSequence(File(".").canonicalFile) { it.parentFile }
            .map { File(it, "test/fixtures/share_channel_contract.json") }
            .first { it.isFile }
        @Suppress("UNCHECKED_CAST")
        MiniJson.parse(file.readText()) as Map<String, Any?>
    }

    @Suppress("UNCHECKED_CAST")
    private val cases: List<Map<String, Any?>> get() = fixture["cases"] as List<Map<String, Any?>>

    @Suppress("UNCHECKED_CAST")
    private val codes: Map<String, Any?> get() = fixture["codes"] as Map<String, Any?>

    private fun codeList(key: String): List<String> = (codes[key] as List<*>).map { it as String }

    // ---- the world each case runs in ----

    private class Provider : ShareProvider {
        val make = java.util.concurrent.ConcurrentHashMap<String, () -> InputStream>()
        override fun open(uri: String, requireOriginal: Boolean): InputStream =
            (make[uri] ?: throw FileNotFoundException(uri))()
    }

    private class Describer : ShareDescriber {
        val meta = HashMap<String, ItemMetadata?>()
        override fun describe(uri: String): ItemMetadata? = meta[uri]
    }

    private inner class Env(
        val files: ShareFiles = RealShareFiles,
        val opener: java.util.concurrent.Executor? = null,
        maxItems: Int = 200,
        val workers: java.util.concurrent.Executor = java.util.concurrent.Executor { it.run() },
        describeOpener: java.util.concurrent.Executor = java.util.concurrent.Executor { it.run() },
        roots: (() -> List<File>)? = null,
    ) {
        /** A directory of its own for each case: nothing one case wrote is there for the next. */
        val batch: File = File(root, "batch${made++}").also { it.mkdirs() }
        val provider = Provider()
        val describer = Describer()
        val holder = ShareHolder(maxItems = maxItems)
        val pings: MutableList<Map<String, Any?>> = java.util.Collections.synchronizedList(mutableListOf())
        val channel = ShareChannel(
            holder,
            { if (opener == null) ShareCopy(provider, false, files) else ShareCopy(provider, false, files, opener = opener) },
            describer,
            roots ?: { listOf(root) },
            { method, args -> pings += mapOf("method" to method, "args" to args) },
            describeOpener,
        )

        /** The calls go through the same [ShareCalls] the plugin uses; here the main thread is the caller. */
        val calls = ShareCalls(workers) { it.run() }

        fun call(method: String, args: Map<String, Any?>): ChannelReply {
            var reply: ChannelReply? = null
            calls.handle(channel, method, args) { reply = it }
            return reply!!
        }

        fun send(vararg uris: String, type: String = "image/jpeg") = IntentSnapshot(
            ShareIntake.ACTION_SEND_MULTIPLE,
            type,
            uris.map { IntentStream(it, null) },
            emptyList(),
        )

        fun three() = channel.onIntent(send("content://p/0", "content://p/1", "content://p/2"))
        fun mixed() = channel.onIntent(
            IntentSnapshot(
                ShareIntake.ACTION_SEND_MULTIPLE,
                null,
                listOf(IntentStream("content://p/0", "image/png"), IntentStream("file:///etc/passwd", "image/png"), IntentStream("content://p/2", "application/pdf")),
                emptyList(),
            ),
        )

        fun eligible() = channel.call("markEligible", mapOf("shareId" to 1L))
        fun serve(uri: String = "content://p/0", size: Int = 100) {
            provider.make[uri] = { ByteArrayInputStream(ByteArray(size) { 7 }) }
        }
        fun fail(uri: String, with: () -> Exception) {
            provider.make[uri] = { throw with() }
        }
    }

    private fun spec(
        files: ShareFiles = RealShareFiles,
        opener: java.util.concurrent.Executor? = null,
        maxItems: Int = 200,
        workers: java.util.concurrent.Executor = java.util.concurrent.Executor { it.run() },
        describeOpener: java.util.concurrent.Executor = java.util.concurrent.Executor { it.run() },
        roots: (() -> List<File>)? = null,
        given: Env.() -> Unit = {},
        trigger: (Env.() -> Unit)? = null,
    ): (Unit) -> Pair<Env, (() -> Unit)?> = {
        val env = Env(files, opener, maxItems, workers, describeOpener, roots).also(given)
        env to trigger?.let { t -> { env.t() } }
    }

    private val specs: Map<String, (Unit) -> Pair<Env, (() -> Unit)?>> by lazy {
        val readThenFail = {
            object : InputStream() {
                var n = 0
                override fun read(): Int = throw UnsupportedOperationException()
                override fun read(b: ByteArray, off: Int, len: Int): Int {
                    if (n >= 70_000) throw IOException("read failed")
                    val k = minOf(len, 70_000 - n)
                    n += k
                    return k
                }
            }
        }
        val deleteFails = object : ShareFiles by RealShareFiles {
            override fun delete(file: File) = false
        }
        val createFails = object : ShareFiles by RealShareFiles {
            override fun createExclusive(file: File): java.nio.channels.FileChannel = throw IOException("disk")
        }
        mapOf(
            "active_share_none" to spec(),
            "active_share_held" to spec(given = { mixed() }),
            "active_share_over_the_item_cap" to spec(given = { channel.onIntent(send(*Array(102) { "content://p/$it" })) }),
            "mark_eligible_ok" to spec(given = { three() }),
            "mark_eligible_not_active" to spec(given = { three() }),
            "mark_eligible_cancelled_share" to spec(given = { three(); channel.call("cancel", mapOf("shareId" to 1L)) }),
            "mark_eligible_bad_args" to spec(given = { three() }),
            "describe_ok" to spec(given = {
                three()
                eligible()
                describer.meta["content://p/0"] = ItemMetadata("../../etc/IMG_1.jpg", 1234)
                describer.meta["content://p/1"] = null
                describer.meta["content://p/2"] = ItemMetadata("IMG_3.mp4", -5)
            }),
            "describe_ok_silent_item" to spec(given = {
                channel.onIntent(send("content://p/0", "content://q/1", "content://p/2"))
                eligible()
                describer.meta["content://p/0"] = ItemMetadata("IMG_1.jpg", 1234)
                describer.meta["content://p/2"] = ItemMetadata("IMG_3.mp4", -5)
                holder.permitOf(1L)!!.silence.metadataSilent("content://q/1")
            }),
            "describe_not_eligible" to spec(given = { three() }),
            "describe_unknown_share" to spec(given = { three(); eligible() }),
            "describe_bad_args" to spec(given = { three(); eligible() }),
            "describe_error_cancelled" to spec(given = { three(); eligible(); channel.call("cancel", mapOf("shareId" to 1L)) }),
            "describe_ok_busy_item" to spec(describeOpener = BoundedOpener(0), given = { three(); eligible() }),
            "copy_copied" to spec(given = { three(); eligible(); serve() }),
            "copy_unreadable_denied" to spec(given = { three(); eligible(); fail("content://p/0") { SecurityException("grant") } }),
            "copy_unreadable_missing" to spec(given = { three(); eligible() }),
            "copy_unreadable_io" to spec(given = { three(); eligible(); fail("content://p/0") { IOException("io") } }),
            "copy_unreadable_busy" to spec(opener = BoundedOpener(0), given = { three(); eligible(); serve() }),
            "copy_unreadable_timeout" to spec(given = {
                three()
                eligible()
                serve()
                holder.permitOf(1L)!!.silence.metadataSilent("content://p/0")
            }),
            "copy_refused_bad_name" to spec(given = { three(); eligible(); serve() }),
            "copy_refused_name_taken" to spec(given = { three(); eligible(); serve(); File(batch, "s0").writeText("x") }),
            "copy_refused_not_in_share" to spec(given = { three(); eligible() }),
            "copy_budget_cap" to spec(given = { three(); eligible(); serve() }),
            "copy_budget_no_space" to spec(given = { three(); eligible(); serve() }),
            "copy_cancelled" to spec(given = { three(); eligible(); serve(); channel.call("cancel", mapOf("shareId" to 1L)) }),
            "copy_error_bad_args" to spec(given = { three(); eligible() }),
            "copy_error_not_eligible" to spec(given = { three(); serve() }),
            "copy_error_bad_directory" to spec(given = { three(); eligible(); serve() }),
            "copy_error_write_failed" to spec(files = createFails, given = { three(); eligible(); serve() }),
            "copy_error_cleanup_failed" to spec(files = deleteFails, given = {
                three()
                eligible()
                provider.make["content://p/0"] = readThenFail
            }),
            "copy_error_busy" to spec(
                workers = java.util.concurrent.Executor { throw java.util.concurrent.RejectedExecutionException() },
                given = { three(); eligible(); serve() },
            ),
            "copy_error_internal" to spec(
                roots = { throw SecurityException("/data/user/0/dev.stube/secret") },
                given = { three(); eligible(); serve() },
            ),
            "cancel_ok" to spec(given = { three(); eligible() }),
            "cancel_unknown_share" to spec(given = { three(); eligible() }),
            "cancel_bad_args" to spec(given = { three(); eligible() }),
            "finish_ok" to spec(given = { three(); eligible() }),
            "finish_promotes_the_next_share" to spec(given = {
                three()
                eligible()
                channel.onIntent(send("content://q/0"))
            }),
            "finish_bad_args" to spec(given = { three(); eligible() }),
            "release_ends_a_share_nobody_copies" to spec(given = { three() }),
            "release_leaves_a_share_that_is_copied" to spec(given = { three(); eligible() }),
            "release_unknown_share" to spec(given = { three() }),
            "release_bad_args" to spec(given = { three() }),
            "unknown_method" to spec(given = { three() }),
            "ping_share_arrived" to spec(trigger = { three() }),
            "ping_share_arrived_with_refusals" to spec(trigger = { mixed() }),
            "ping_share_refused_empty" to spec(trigger = { channel.onIntent(IntentSnapshot(ShareIntake.ACTION_SEND, "image/png", emptyList(), emptyList())) }),
            "ping_share_refused_too_many_shares" to spec(
                given = { three(); channel.onIntent(send("content://q/0")) },
                trigger = { channel.onIntent(send("content://r/0")) },
            ),
            "ping_share_refused_too_many_items" to spec(
                maxItems = 3,
                given = { three() },
                trigger = { channel.onIntent(send("content://q/0")) },
            ),
            "ping_progress" to spec(
                given = { three(); eligible(); serve() },
                trigger = {
                    channel.call(
                        "copyItem",
                        mapOf("shareId" to 1L, "index" to 0L, "directory" to batch.path, "name" to "s0", "capRoom" to 1048576L, "spaceRoom" to 1048576L, "declaredSize" to 100L),
                    )
                },
            ),
        )
    }

    private fun substitute(value: Any?, batch: File): Any? = when (value) {
        "\$batch" -> batch.path
        "\$outside" -> outside.path
        is Map<*, *> -> value.entries.associate { it.key.toString() to substitute(it.value, batch) }
        is List<*> -> value.map { substitute(it, batch) }
        else -> value
    }

    private fun json(v: Any?) = MiniJson.render(v)

    private fun asJson(reply: ChannelReply): Any? = when (reply) {
        is ChannelReply.Ok -> mapOf("ok" to reply.value)
        is ChannelReply.Error -> mapOf(
            "error" to (mapOf<String, Any?>("code" to reply.code) + (reply.details?.let { mapOf("details" to it) } ?: emptyMap())),
        )
    }

    // ---- the tests ----

    @Test
    fun every_case_has_its_setup_and_every_setup_its_case() {
        assertEquals(cases.map { it["id"] as String }.sorted(), specs.keys.sorted())
        assertEquals("ids are unique", cases.size, cases.map { it["id"] }.toSet().size)
    }

    @Test
    fun the_dispatcher_answers_every_request_of_the_fixture_exactly() {
        for (case in cases.filter { it.containsKey("request") }) {
            val id = case["id"] as String
            val (env, _) = specs.getValue(id)(Unit)
            val request = case["request"] as Map<*, *>
            val args = substitute(request["args"], env.batch) as Map<*, *>
            env.pings.clear()

            val reply = env.call(request["method"] as String, args.entries.associate { it.key.toString() to it.value })

            assertEquals("reply of $id", json(case["reply"]), json(asJson(reply)))
            assertEquals("pings of $id", json(case["pings"] ?: emptyList<Any?>()), json(env.pings.toList()))
        }
    }

    @Test
    fun the_dispatcher_sends_every_ping_of_the_fixture_exactly() {
        for (case in cases.filter { it.containsKey("ping") }) {
            val id = case["id"] as String
            val (env, trigger) = specs.getValue(id)(Unit)
            env.pings.clear()

            trigger!!.invoke()

            assertEquals("ping of $id", json(listOf(case["ping"])), json(env.pings.toList()))
        }
    }

    @Test
    fun the_codes_of_the_fixture_are_the_codes_of_the_dispatcher() {
        assertEquals(codeList("unreadableCauses"), UnreadableCause.values().map { it.code })
        assertEquals(codeList("refusals"), CopyRefusal.values().map { it.code })
        assertEquals(codeList("budgetWhich"), Overrun.values().map { it.code })
        assertEquals(codeList("itemRefusals"), ItemRefusal.values().map { it.code })
        val held = HoldRefusal.values().map { it.code } + ShareRefusal.values().map { it.code }
        assertTrue(codeList("shareRefusals").all { it in held })
        assertEquals(
            "the outcomes of an item",
            codeList("outcomes").sorted(),
            listOf("copied", "unreadable", "refused", "budget", "cancelled").sorted(),
        )
    }

    @Test
    fun the_fixture_uses_each_of_its_codes_and_no_other() {
        val replies = cases.mapNotNull { it["reply"] as? Map<*, *> }
        val requestOf = { c: Map<String, Any?> -> (c["request"] as Map<*, *>)["method"] as String }
        val methods = cases.filter { it.containsKey("request") }.map(requestOf).toSet()
        assertEquals(codeList("methods").sorted(), (methods - "openUri").sorted())
        assertEquals(codeList("pings").sorted(), cases.mapNotNull { (it["ping"] as? Map<*, *>)?.get("method") as? String }.toSet().sorted())

        val outcomes = replies.mapNotNull { ((it["ok"] as? Map<*, *>)?.get("outcome")) as? String }.toSet()
        assertEquals(codeList("outcomes").sorted(), outcomes.sorted())
        fun seen(outcome: String, key: String) = replies.mapNotNull { it["ok"] as? Map<*, *> }
            .filter { it["outcome"] == outcome }.map { it[key] as String }.toSet().sorted()
        assertEquals(codeList("unreadableCauses").sorted(), seen("unreadable", "cause"))
        assertEquals(codeList("refusals").sorted(), seen("refused", "reason"))
        assertEquals(codeList("budgetWhich").sorted(), seen("budget", "which"))

        @Suppress("UNCHECKED_CAST")
        val errors = codes["errors"] as Map<String, List<String>>
        for (case in cases.filter { it.containsKey("request") }) {
            val error = (case["reply"] as Map<*, *>)["error"] as? Map<*, *> ?: continue
            val method = requestOf(case)
            val allowed = (errors[method] ?: emptyList()) + errors.getValue("any")
            assertTrue("${case["id"]}: ${error["code"]} is not an error of $method", error["code"] in allowed)
        }
        val seenErrors = cases.filter { it.containsKey("request") }
            .mapNotNull { c -> ((c["reply"] as Map<*, *>)["error"] as? Map<*, *>)?.let { requestOf(c) to it["code"] as String } }
        errors.forEach { (method, list) ->
            list.forEach { code ->
                assertTrue("$method: $code has no case", seenErrors.any { it.second == code && (method == "any" || it.first == method) })
            }
        }

        @Suppress("UNCHECKED_CAST")
        val details = codes["errorDetails"] as Map<String, List<String>>
        for (case in cases.filter { it.containsKey("request") }) {
            val error = (case["reply"] as Map<*, *>)["error"] as? Map<*, *> ?: continue
            val keys = (error["details"] as? Map<*, *>)?.keys?.map { it.toString() }?.sorted()
            assertEquals("details of ${case["id"]}", details[error["code"]]?.sorted(), keys)
        }
        val refusalPings = cases.mapNotNull { (it["ping"] as? Map<*, *>)?.takeIf { p -> p["method"] == "shareRefused" } }
            .map { ((it["args"] as Map<*, *>)["reason"]) as String }
        assertEquals(codeList("shareRefusals").sorted(), refusalPings.sorted())
    }
}
