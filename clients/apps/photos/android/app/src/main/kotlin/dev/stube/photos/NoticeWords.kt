package dev.stube.photos

import android.content.Context
import java.util.Locale

// The language of the notifications and of their channels in the phone's settings. Dart tells the
// one chosen for the account and it is kept, because a scheduled run words its notification before
// any Dart runs.
enum class NoticeLanguage {
    ENGLISH,
    GERMAN,
    GERMAN_FORMAL,
    ;

    companion object {
        private const val PREFERENCES = "notices"
        private const val LANGUAGE = "language"

        // [chosen] is what the person chose, null for the first of [phone]'s languages Stube has.
        fun of(chosen: String?, phone: List<String>): NoticeLanguage =
            when (chosen) {
                "en" -> ENGLISH
                "de" -> GERMAN
                "de-x-formal" -> GERMAN_FORMAL
                else -> if (phone.firstOrNull { it == "de" || it == "en" } == "de") GERMAN else ENGLISH
            }

        fun keep(context: Context, chosen: String?) =
            preferences(context).edit().putString(LANGUAGE, chosen).apply()

        fun current(context: Context): NoticeLanguage {
            val locales = context.resources.configuration.locales
            val phone = List(locales.size()) { locales[it].language }
            return of(preferences(context).getString(LANGUAGE, null), phone)
        }

        private fun preferences(context: Context) =
            context.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)
    }
}

class NoticeWords(private val language: NoticeLanguage) {
    constructor(context: Context) : this(NoticeLanguage.current(context))

    private fun say(english: String, du: String, sie: String = du) =
        when (language) {
            NoticeLanguage.ENGLISH -> english
            NoticeLanguage.GERMAN -> du
            NoticeLanguage.GERMAN_FORMAL -> sie
        }

    val backingUp = say("Backing up your photos", "Fotos werden gesichert")
    val addingShared = say("Adding shared photos", "Geteilte Fotos werden hinzugefügt")
    val both = say("Backing up and sharing", "Sicherung und geteilte Fotos")
    val starting = say("Starting", "Startet")
    val backupChannel = say("Backup", "Sicherung")
    val shareChannel = say("Shared photos", "Geteilte Fotos")
    val needsYouChannel = say("Shares", "Übertragungen")
    val needsYou =
        say("A share needs you", "Eine Übertragung braucht dich", "Eine Übertragung braucht Sie")
    val needsYouMeaning =
        say(
            "Some of it did not finish. Retry or discard it in Shared photos.",
            "Ein Teil ist nicht fertig geworden. Versuche es unter „Geteilte Fotos“ noch einmal oder verwirf ihn.",
            "Ein Teil ist nicht fertig geworden. Versuchen Sie es unter „Geteilte Fotos“ noch einmal oder verwerfen Sie ihn.",
        )

    // 1,327 in English and 1.327 in German, as the app writes counts.
    private fun number(count: Int) =
        String.format(
            if (language == NoticeLanguage.ENGLISH) Locale.ENGLISH else Locale.GERMAN,
            "%,d",
            count,
        )

    fun left(count: Int) = say("${number(count)} left", "Noch ${number(count)}")

    fun done(count: Int) = say("${number(count)} done", "${number(count)} fertig")

    fun doneOf(done: Int, total: Int) =
        say("${number(done)} of ${number(total)}", "${number(done)} von ${number(total)}")

    fun each(backup: String, share: String) =
        say("Backup: $backup · Shared: $share", "Sicherung: $backup · Geteilt: $share")
}
