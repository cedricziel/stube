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
    fun `two runs have a short title and both counts`() {
        val text = RunNotification.text(mapOf("backup" to at(4, 6), "share" to at(1, 2)))
        assertEquals("Backing up and sharing", text.title)
        assertEquals("4 of 6 · 1 of 2", text.count)
        assertNull(text.bar)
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
        assertEquals("3 done so far", unknown.count)
    }
}
