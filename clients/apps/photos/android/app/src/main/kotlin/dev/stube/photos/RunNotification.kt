package dev.stube.photos

// What the notification of the running backup and share says (photos-share-import 7.1). Android
// hides the text line of a collapsed notification that has a bar, so the count goes beside the
// title, where it shows without being opened.
object RunNotification {
    // How far one run is: [done] of [total] files, and [bytes] of [bytesTotal] inside them.
    data class Reading(
        val done: Int,
        val total: Int?,
        val bytes: Long = 0,
        val bytesTotal: Long? = null,
    )

    data class Bar(val max: Int, val progress: Int)

    // [count] shows beside the title and [detail] once opened; [bar] is null where there is none
    // to draw.
    data class Text(val title: String, val count: String, val detail: String, val bar: Bar?)

    private const val FINE = 1000

    // [runs] by owner: "backup", "share" or both.
    fun text(runs: Map<String, Reading>): Text {
        val backup = runs[BackupRunService.BACKUP]
        val share = runs[BackupRunService.SHARE]
        if (backup != null && share != null) {
            // Two runs have no one bar.
            // There is room for one short count beside the title.
            val done = backup.done + share.done
            val total = backup.total?.let { first -> share.total?.let { first + it } }
            return Text(
                "Backing up and sharing",
                total?.let { "$done of $it" } ?: "$done done",
                "Backup: ${count(backup)} · Shared: ${count(share)}",
                null,
            )
        }
        val one = share ?: backup ?: Reading(0, null)
        val title = if (share != null) "Adding shared photos" else "Backing up your photos"
        return Text(title, count(one), count(one), bar(one))
    }

    private fun count(run: Reading) =
        run.total?.let { "${run.done} of $it" } ?: "${run.done} done so far"

    // By the bytes where they are known, so that one large video moves it.
    private fun bar(run: Reading): Bar? {
        val bytes = run.bytesTotal
        if (bytes != null && bytes > 0) {
            return Bar(FINE, (run.bytes.coerceIn(0, bytes) * FINE / bytes).toInt())
        }
        return run.total?.let { Bar(it, run.done) }
    }
}
