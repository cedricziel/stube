package dev.stube.photos

import org.junit.Assert.assertEquals
import org.junit.Test

class NoticeWordsTest {
    @Test
    fun `the chosen language comes before the phone's`() {
        assertEquals(NoticeLanguage.GERMAN_FORMAL, NoticeLanguage.of("de-x-formal", listOf("en")))
        assertEquals(NoticeLanguage.ENGLISH, NoticeLanguage.of("en", listOf("de")))
        assertEquals(NoticeLanguage.GERMAN, NoticeLanguage.of(null, listOf("fr", "de", "en")))
        assertEquals(NoticeLanguage.ENGLISH, NoticeLanguage.of(null, listOf("fr")))
    }

    @Test
    fun `the running notification is in German`() {
        val says = NoticeWords(NoticeLanguage.GERMAN)
        val backup = RunNotification.Reading(12, 300, words = "Noch 288", bar = 41_000)
        val share = RunNotification.Reading(1, 2)

        val one = RunNotification.text(mapOf("share" to share), says)
        assertEquals("Geteilte Fotos werden hinzugefügt", one.title)
        assertEquals("1 von 2", one.count)
        assertEquals("Fotos werden gesichert", RunNotification.text(mapOf("backup" to backup), says).title)
        val both = RunNotification.text(mapOf("backup" to backup, "share" to share), says)
        assertEquals("Sicherung und geteilte Fotos", both.title)
        assertEquals("Noch 289", both.count)
        assertEquals("Sicherung: Noch 288 · Geteilt: 1 von 2", both.detail)
        val counting = RunNotification.text(mapOf("backup" to RunNotification.Reading(4, null)), says)
        assertEquals("Startet", counting.count)
    }

    @Test
    fun `large numbers are written as in the app`() {
        val english = NoticeWords(NoticeLanguage.ENGLISH)
        assertEquals("1,327 left", english.left(1327))
        assertEquals("12,345 done", english.done(12_345))
        assertEquals("999 of 1,000", english.doneOf(999, 1000))
        for (language in listOf(NoticeLanguage.GERMAN, NoticeLanguage.GERMAN_FORMAL)) {
            val german = NoticeWords(language)
            assertEquals("Noch 1.327", german.left(1327))
            assertEquals("12.345 fertig", german.done(12_345))
            assertEquals("999 von 1.000", german.doneOf(999, 1000))
        }
    }

    @Test
    fun `a share that waits speaks to the person as they chose`() {
        assertEquals("Eine Übertragung braucht dich", NoticeWords(NoticeLanguage.GERMAN).needsYou)
        assertEquals("Eine Übertragung braucht Sie", NoticeWords(NoticeLanguage.GERMAN_FORMAL).needsYou)
        assertEquals("A share needs you", NoticeWords(NoticeLanguage.ENGLISH).needsYou)
    }
}
