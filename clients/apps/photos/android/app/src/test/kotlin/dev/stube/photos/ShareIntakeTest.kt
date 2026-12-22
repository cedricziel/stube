package dev.stube.photos

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The intent as plain values (photos-share-import 4.2a): what is read from the
 * intent alone, before any provider is asked anything (design D14).
 */
class ShareIntakeTest {
    private fun share(
        vararg streams: IntentStream,
        action: String? = ShareIntake.ACTION_SEND_MULTIPLE,
        type: String? = "image/*",
        clip: List<IntentStream> = emptyList(),
        ownPackage: String = "",
    ) = IntentSnapshot(action, type, streams.toList(), clip, ownPackage)

    private fun jpeg(n: Int) = IntentStream("content://media/external/images/media/$n", "image/jpeg")

    @Test
    fun one_image_is_one_plain_item() {
        val parsed = ShareIntake.parse(share(jpeg(1), action = ShareIntake.ACTION_SEND))
        assertNull(parsed.refusal)
        assertEquals(listOf(IncomingMedia(0, "content://media/external/images/media/1", "image/jpeg")), parsed.items)
        assertTrue(parsed.refused.isEmpty())
        assertEquals(0, parsed.leftOut)
    }

    @Test
    fun still_and_video_in_one_send_are_two_plain_items() {
        val parsed = ShareIntake.parse(
            share(
                IntentStream("content://media/external/images/media/7", "image/jpeg"),
                IntentStream("content://media/external/video/media/7", "video/mp4"),
                type = "*/*",
            ),
        )
        assertEquals(listOf("image/jpeg", "video/mp4"), parsed.items.map { it.type })
        assertEquals(listOf(0, 1), parsed.items.map { it.index })
        assertEquals(2, parsed.items.size)
    }

    @Test
    fun motion_photo_is_one_file() {
        // A motion photo is one JPEG that carries its video: one URI, one item.
        val parsed = ShareIntake.parse(
            share(IntentStream("content://media/external/images/media/9", "image/jpeg"), action = ShareIntake.ACTION_SEND),
        )
        assertEquals(1, parsed.items.size)
    }

    @Test
    fun the_declared_type_of_the_intent_stands_in_for_an_item_without_one() {
        val parsed = ShareIntake.parse(
            share(IntentStream("content://p/1", null), type = "video/*"),
        )
        assertEquals("video/*", parsed.items.single().type)
    }

    @Test
    fun an_items_own_type_wins_over_the_intents() {
        val parsed = ShareIntake.parse(
            share(IntentStream("content://p/1", "image/png"), type = "video/*"),
        )
        assertEquals("image/png", parsed.items.single().type)
    }

    @Test
    fun a_type_is_read_case_insensitively_and_without_parameters() {
        val parsed = ShareIntake.parse(
            share(IntentStream("content://p/1", " Image/JPEG; charset=x ")),
        )
        assertEquals("image/jpeg", parsed.items.single().type)
    }

    @Test
    fun non_media_item_is_rejected() {
        val parsed = ShareIntake.parse(
            share(
                IntentStream("content://p/1", "application/pdf"),
                IntentStream("content://p/2", "text/plain"),
                IntentStream("content://p/3", "audio/mpeg"),
                IntentStream("content://p/4", "image/jpeg"),
            ),
        )
        assertEquals(listOf(3), parsed.items.map { it.index })
        // Kept to be named once the permit exists; never copied.
        assertEquals(listOf(0, 1, 2), parsed.unsupported.map { it.index })
        assertEquals(
            listOf("application/pdf", "text/plain", "audio/mpeg"),
            parsed.unsupported.map { it.type },
        )
        assertEquals(
            listOf(0 to ItemRefusal.NotMedia, 1 to ItemRefusal.NotMedia, 2 to ItemRefusal.NotMedia),
            parsed.refused.map { it.index to it.reason },
        )
    }

    @Test
    fun items_of_another_type_are_kept_for_naming_only_up_to_the_same_cap() {
        // Each one kept takes a grant and a provider query for its name: the bound is the items'.
        val streams = (0 until 150).map { IntentStream("content://p/$it", "application/pdf") }
        val parsed = ShareIntake.parse(share(*streams.toTypedArray()))

        assertEquals(ShareIntake.MAX_ITEMS, parsed.unsupported.size)
        assertEquals((0 until ShareIntake.MAX_ITEMS).toList(), parsed.unsupported.map { it.index })
        assertTrue(parsed.items.isEmpty())
        assertEquals(3, ShareIntake.parse(share(*streams.toTypedArray()), maxItems = 3).unsupported.size)
    }

    @Test
    fun a_malformed_type_is_refused_not_guessed() {
        val parsed = ShareIntake.parse(
            share(
                IntentStream("content://p/1", ""),
                IntentStream("content://p/3", "image"),
                IntentStream("content://p/4", "image/"),
                IntentStream("content://p/5", "image/jp eg"),
                type = null,
            ),
        )
        assertTrue(parsed.items.isEmpty())
        assertEquals(List(4) { ItemRefusal.TypeUnknown }, parsed.refused.map { it.reason })
    }

    @Test
    fun a_mixed_selection_declares_a_wildcard_and_each_item_waits_for_the_provider() {
        // Pictures and a video, or pictures and a PDF, arrive as `*/*`: nothing here may ask the
        // provider, so every item is kept as undecided and the channel decides after the permit.
        val parsed = ShareIntake.parse(
            share(
                IntentStream("content://p/1", null),
                IntentStream("content://p/2", null),
                IntentStream("content://p/3", "*/*"),
                type = "*/*",
            ),
        )
        assertNull(parsed.refusal)
        assertTrue(parsed.refused.isEmpty())
        assertEquals(List(3) { ShareIntake.UNDECIDED }, parsed.items.map { it.type })
    }

    @Test
    fun an_item_with_no_declared_type_at_all_waits_for_the_provider_too() {
        val parsed = ShareIntake.parse(share(IntentStream("content://p/1", null), type = null))
        assertEquals(listOf(ShareIntake.UNDECIDED), parsed.items.map { it.type })
    }

    @Test
    fun the_providers_type_decides_an_undecided_item_only_when_it_is_an_image_or_a_video() {
        assertEquals("image/jpeg", ShareIntake.mediaTypeOf("Image/JPEG; x=y"))
        assertEquals("video/mp4", ShareIntake.mediaTypeOf("video/mp4"))
        assertNull(ShareIntake.mediaTypeOf("application/pdf"))
        assertNull(ShareIntake.mediaTypeOf("audio/mpeg"))
        assertNull(ShareIntake.mediaTypeOf("*/*"))
        assertNull(ShareIntake.mediaTypeOf(null))
        assertNull(ShareIntake.mediaTypeOf("garbage"))
    }

    @Test
    fun only_content_uris_are_accepted() {
        val uris = listOf(
            "file:///sdcard/DCIM/a.jpg",
            "http://example.test/a.jpg",
            "https://example.test/a.jpg",
            "android.resource://dev.stube.photos/1",
            "intent:#Intent;end",
            "/sdcard/a.jpg",
            "content:/missing-authority",
            "content:///no-host",
            "javascript:alert(1)",
            "data:image/png;base64,AAAA",
            "ftp://x/a.jpg",
        )
        val parsed = ShareIntake.parse(share(*uris.map { IntentStream(it, "image/jpeg") }.toTypedArray()))
        assertTrue(parsed.items.isEmpty())
        assertEquals(List(uris.size) { ItemRefusal.NotContentUri }, parsed.refused.map { it.reason })
    }

    @Test
    fun the_content_scheme_is_matched_without_regard_to_case() {
        val parsed = ShareIntake.parse(share(IntentStream("CONTENT://Media/external/1", "image/jpeg")))
        assertEquals(1, parsed.items.size)
    }

    @Test
    fun an_item_without_a_uri_is_refused_and_the_rest_go_on() {
        val parsed = ShareIntake.parse(share(IntentStream(null, "image/jpeg"), IntentStream("  ", "image/jpeg"), jpeg(3)))
        assertEquals(listOf(ItemRefusal.NoUri, ItemRefusal.NoUri), parsed.refused.map { it.reason })
        assertEquals(listOf(2), parsed.items.map { it.index })
    }

    @Test
    fun a_refusal_never_echoes_the_uri() {
        val parsed = ShareIntake.parse(share(IntentStream("file:///secret/name.jpg", "image/jpeg")))
        assertFalse(parsed.refused.toString().contains("secret"))
        assertFalse(parsed.toString().contains("secret"))
    }

    @Test
    fun the_same_uri_twice_is_one_item() {
        val parsed = ShareIntake.parse(share(jpeg(1), jpeg(1), jpeg(2)))
        assertEquals(listOf(0, 2), parsed.items.map { it.index })
        assertEquals(listOf(ItemRefusal.Duplicate), parsed.refused.map { it.reason })
    }

    @Test
    fun clip_data_is_read_after_the_stream_extra_and_never_twice() {
        val parsed = ShareIntake.parse(
            share(jpeg(1), clip = listOf(jpeg(1), jpeg(2))),
        )
        assertEquals(
            listOf("content://media/external/images/media/1", "content://media/external/images/media/2"),
            parsed.items.map { it.uri },
        )
        assertTrue("a repeat across the two is not an error", parsed.refused.isEmpty())
    }

    @Test
    fun clip_data_alone_is_enough() {
        val parsed = ShareIntake.parse(share(clip = listOf(jpeg(5)), action = ShareIntake.ACTION_SEND))
        assertEquals(1, parsed.items.size)
    }

    @Test
    fun other_actions_are_refused_whole() {
        for (action in listOf(null, "android.intent.action.VIEW", "android.intent.action.MAIN", "android.intent.action.SENDTO")) {
            val parsed = ShareIntake.parse(share(jpeg(1), action = action))
            assertEquals(ShareRefusal.UnsupportedAction, parsed.refusal)
            assertTrue(parsed.items.isEmpty())
        }
    }

    @Test
    fun a_share_with_no_uri_at_all_is_empty() {
        val parsed = ShareIntake.parse(share())
        assertEquals(ShareRefusal.Empty, parsed.refusal)
    }

    @Test
    fun a_share_past_the_cap_is_cut_and_counts_what_it_left_out() {
        val many = (1..7).map { jpeg(it) }
        val parsed = ShareIntake.parse(share(*many.toTypedArray()), maxItems = 5)
        assertEquals(5, parsed.items.size)
        assertEquals(2, parsed.leftOut)
        assertEquals((0..4).toList(), parsed.items.map { it.index })
    }

    @Test
    fun refused_items_do_not_use_up_the_cap() {
        val streams = listOf(IntentStream("file:///x", "image/jpeg")) + (1..3).map { jpeg(it) }
        val parsed = ShareIntake.parse(share(*streams.toTypedArray()), maxItems = 3)
        assertEquals(3, parsed.items.size)
        assertEquals(0, parsed.leftOut)
    }

    @Test
    fun the_default_cap_is_the_staging_areas_item_cap() {
        // StagingBounds.maxItems in lib/import/staging_area.dart.
        assertEquals(100, ShareIntake.MAX_ITEMS)
    }

    @Test
    fun a_display_name_is_never_a_path() {
        assertEquals("a.jpg", ShareIntake.sanitizedName("../../etc/a.jpg"))
        assertEquals("a.jpg", ShareIntake.sanitizedName("dir\\sub\\a.jpg"))
        assertEquals("shared", ShareIntake.sanitizedName(".."))
        assertEquals("shared", ShareIntake.sanitizedName("."))
        assertEquals("shared", ShareIntake.sanitizedName("   "))
        assertEquals("shared", ShareIntake.sanitizedName(null))
        assertEquals("shared", ShareIntake.sanitizedName("/"))
        assertEquals("ab.jpg", ShareIntake.sanitizedName("a\u0000b\n.jpg"))
        assertFalse(ShareIntake.sanitizedName("x".repeat(500)).length > 128)
        assertEquals("IMG 1 (2).jpg", ShareIntake.sanitizedName("IMG 1 (2).jpg"))
    }

    @Test
    fun an_address_of_the_apps_own_providers_is_refused() {
        // Another app can name one of this app's providers; the app's own read right would open it.
        val own = "dev.stube.photos"
        val streams = arrayOf(
            IntentStream("content://dev.stube.photos.flutter.share_provider/cache/a.jpg", "image/jpeg"),
            IntentStream("content://dev.stube.photos/x/1", "image/jpeg"),
            IntentStream("content://DEV.Stube.Photos.flutter.share_provider/cache/b.jpg", "image/jpeg"),
            IntentStream("content://someone@dev.stube.photos.androidx-startup/y", "image/jpeg"),
            IntentStream("content://dev.stube.photos.other:8080/z", "image/jpeg"),
            jpeg(5),
        )
        val parsed = ShareIntake.parse(share(*streams, ownPackage = own))
        assertEquals(listOf(5), parsed.items.map { it.index })
        assertEquals(listOf(0, 1, 2, 3, 4), parsed.refused.map { it.index })
        assertTrue(parsed.refused.all { it.reason == ItemRefusal.OwnContent })
        assertTrue(parsed.unsupported.isEmpty())
    }

    @Test
    fun another_apps_provider_that_only_looks_alike_is_taken() {
        val parsed = ShareIntake.parse(
            share(
                IntentStream("content://dev.stube.photosx/a", "image/jpeg"),
                IntentStream("content://dev.stube/a", "image/jpeg"),
                ownPackage = "dev.stube.photos",
            ),
        )
        assertEquals(2, parsed.items.size)
    }

    @Test
    fun an_encoded_address_of_the_apps_own_providers_is_refused_too() {
        // Android looks a provider up by the decoded authority: an encoded dot, letter, at sign or
        // colon names the same provider.
        val own = "dev.stube.photos"
        val encoded = listOf(
            "content://dev%2Estube.photos.flutter.share_provider/cache/a.jpg",
            "content://dev%2estube.photos.flutter.share_provider/cache/a.jpg",
            "content://%64ev.stube.photos.flutter.share_provider/cache/a.jpg",
            "content://dev.stube.photos%2Eflutter.share_provider/cache/a.jpg",
            "content://someone%40dev.stube.photos/y",
            "content://dev.stube.photos%3A8080/z",
            "content://dev%252Estube.photos.flutter.share_provider/cache/a.jpg",
            "content://dev%25252Estube.photos.flutter.share_provider/cache/a.jpg",
            "content://%44EV.stube.photos/x",
        )
        val parsed = ShareIntake.parse(
            share(*encoded.map { IntentStream(it, "image/jpeg") }.toTypedArray(), jpeg(7), ownPackage = own),
        )
        assertEquals(listOf(encoded.size), parsed.items.map { it.index })
        assertTrue(parsed.refused.all { it.reason == ItemRefusal.OwnContent })
        assertEquals(encoded.size, parsed.refused.size)
    }

    @Test
    fun an_encoded_address_of_another_app_is_taken() {
        val parsed = ShareIntake.parse(
            share(
                IntentStream("content://dev%2Estube.photosx/a", "image/jpeg"),
                IntentStream("content://com%2Eexample.files/b", "image/jpeg"),
                IntentStream("content://dev.stube.photos%zz/c", "image/jpeg"),
                ownPackage = "dev.stube.photos",
            ),
        )
        assertEquals("a malformed escape is left as it is", 3, parsed.items.size)
    }

    @Test
    fun the_last_gate_before_the_bytes_refuses_an_own_address_that_got_past_the_parser() {
        val opened = ArrayList<String>()
        val inner = object : ShareProvider {
            override fun open(uri: String, requireOriginal: Boolean): java.io.InputStream {
                opened += uri
                return java.io.ByteArrayInputStream(ByteArray(0))
            }
        }
        val guarded = GuardedProvider(inner, "dev.stube.photos")

        guarded.open("content://other.app/1", false)
        for (own in listOf("content://dev%2Estube.photos.flutter.share_provider/a", "content://dev.stube.photos/b")) {
            try {
                guarded.open(own, false)
                org.junit.Assert.fail("opened $own")
            } catch (e: java.io.FileNotFoundException) {
                // The item is the one that cannot be read.
            }
        }
        assertEquals(listOf("content://other.app/1"), opened)
    }

    @Test
    fun an_authority_that_ends_at_a_backslash_is_read_both_ways() {
        // Android may end an authority at a backslash where the parse reads on to the next slash:
        // an address that names the app's own provider either way is refused.
        val own = listOf(
            "content://dev.stube.photos.flutter.share_provider\\x@evil/cache/a.jpg",
            "content://dev.stube.photos.flutter.share_provider%5Cx@evil/cache/a.jpg",
            "content://dev.stube.photos\\.evil/a.jpg",
        )
        val parsed = ShareIntake.parse(
            share(
                *own.map { IntentStream(it, "image/jpeg") }.toTypedArray(),
                IntentStream("content://evil\\dev.stube.photos/a.jpg", "image/jpeg"),
                ownPackage = "dev.stube.photos",
            ),
        )
        assertEquals(listOf(0, 1, 2), parsed.refused.map { it.index })
        assertTrue(parsed.refused.all { it.reason == ItemRefusal.OwnContent })
        assertEquals("another app's address stays", listOf(3), parsed.items.map { it.index })
    }

    @Test
    fun an_authority_as_android_parsed_it_is_judged_the_same() {
        val own = "dev.stube.photos"
        assertTrue(ShareIntake.isOwnAuthority("dev.stube.photos.flutter.share_provider", own))
        assertTrue(ShareIntake.isOwnAuthority("x@DEV.stube.photos:80", own))
        assertTrue(ShareIntake.isOwnAuthority("dev.stube.photos\\x@evil", own))
        assertFalse(ShareIntake.isOwnAuthority("dev.stube.photosx", own))
        assertFalse(ShareIntake.isOwnAuthority(null, own))
        assertFalse(ShareIntake.isOwnAuthority("dev.stube.photos", ""))
    }
}
