package dev.stube.photos

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class RunNotificationTest {
    private fun at(done: Int, total: Int?, bytes: Long = 0, bytesTotal: Long? = null) =
        RunNotification.Reading(done, total, bytes, bytesTotal)

    @Test
    fun `the count is what shows beside the title`() {
        val text = RunNotification.text(mapOf("share" to at(1, 2)))
        assertEquals("Adding shared photos", text.title)
        assertEquals("1 of 2", text.count)
    }

    @Test
    fun `two runs have one short count, and each its own in the text below`() {
        val text = RunNotification.text(mapOf("backup" to at(4, 6), "share" to at(1, 2)))
        assertEquals("Backing up and sharing", text.title)
        assertEquals("3 left", text.count)
        assertEquals("Backup: 4 of 6 · Shared: 1 of 2", text.detail)
        assertNull(text.bar)
    }

    @Test
    fun `with a total unknown the short count says how many are done`() {
        val text = RunNotification.text(mapOf("backup" to at(4, null), "share" to at(1, 2)))
        assertEquals("5 done", text.count)
        assertEquals("Backup: Starting · Shared: 1 of 2", text.detail)
    }

    @Test
    fun `the bar follows the bytes and the count stays the files`() {
        val text = RunNotification.text(mapOf("share" to at(0, 1, 30, 120)))
        assertEquals("0 of 1", text.count)
        assertEquals(RunNotification.Bar(1000, 250), text.bar)
    }

    @Test
    fun `without bytes the bar follows the files, and without a total there is none`() {
        assertEquals(RunNotification.Bar(6, 4), RunNotification.text(mapOf("backup" to at(4, 6))).bar)
        val unknown = RunNotification.text(mapOf("backup" to at(3, null)))
        assertNull(unknown.bar)
        assertEquals("Starting", unknown.count)
    }

    @Test
    fun `a backup says its own words and its bar moves by them`() {
        val run = RunNotification.Reading(12, 300, words = "288 left", bar = 41_000)
        val text = RunNotification.text(mapOf("backup" to run))
        assertEquals("Backing up your photos", text.title)
        assertEquals("288 left", text.count)
        assertEquals(RunNotification.Bar(1_000_000, 41_000), text.bar)
        val both = RunNotification.text(mapOf("backup" to run, "share" to at(1, 2)))
        assertEquals("289 left", both.count)
        assertEquals("Backup: 288 left · Shared: 1 of 2", both.detail)
    }

    @Test
    fun `a backup that waits before it is counted has words and no bar`() {
        val run = RunNotification.Reading(0, null, words = "Waiting for Wi-Fi")
        val text = RunNotification.text(mapOf("backup" to run))
        assertEquals("Waiting for Wi-Fi", text.count)
        assertNull(text.bar)
    }
}
