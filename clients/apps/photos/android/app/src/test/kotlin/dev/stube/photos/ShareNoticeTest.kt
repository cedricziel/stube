package dev.stube.photos

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ShareNoticeTest {
    @Test
    fun a_notice_belongs_to_its_account_only() {
        val tag = ShareNotice.tag("https://home|alex", "b1")

        assertTrue(ShareNotice.isOf(tag, "https://home|alex"))
        assertFalse(ShareNotice.isOf(tag, "https://home|al"))
        assertFalse(ShareNotice.isOfNone(tag, listOf("https://home|alex")))
        assertTrue(ShareNotice.isOfNone(tag, emptyList()))
    }
}
