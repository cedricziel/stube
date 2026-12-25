package dev.stube.photos

import android.content.Context
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequest
import androidx.work.WorkManager
import java.util.concurrent.TimeUnit

// The work that goes on with an unfinished share once Photos is closed (photos-share-import 7.4).
// It is BackupWorker under a name of its own, so that turning backup off cancels nothing of it, and
// WorkManager keeps it over a restart of the phone.
object ShareWork {
    const val NAME = "dev.stube.photos.share"
    private const val PREFERENCES = "share_work"
    private const val ANY_NETWORK = "anyNetwork"
    private const val BACKOFF_MINUTES = 1L

    fun networkTypeFor(anyNetwork: Boolean) =
        if (anyNetwork) NetworkType.NOT_ROAMING else NetworkType.UNMETERED

    // One work serves every account, so it takes the widest network any of them asked for; the
    // queue's send gate still judges each file by its own share.
    fun widened(before: Boolean?, now: Boolean) = now || before == true

    // A successor, not KEEP: a run that is just finishing would swallow the request. A wider
    // network replaces, or the work there is would go on waiting for Wi-Fi.
    fun policyFor(before: Boolean?, now: Boolean) =
        if (now && before != true) ExistingWorkPolicy.REPLACE
        else ExistingWorkPolicy.APPEND_OR_REPLACE

    fun schedule(context: Context, anyNetwork: Boolean) {
        val saved = preferences(context)
        val before =
            if (saved.contains(ANY_NETWORK)) saved.getBoolean(ANY_NETWORK, false) else null
        val wide = widened(before, anyNetwork)
        saved.edit().putBoolean(ANY_NETWORK, wide).apply()
        enqueue(context, wide, policyFor(before, wide))
    }

    // Nothing is left: the next share chooses its network afresh.
    fun finished(context: Context) {
        preferences(context).edit().putBoolean(ANY_NETWORK, false).apply()
    }

    // The app was swiped away while a share went. Do not remove this: Android ends the process
    // and takes the running work for a system stop, which it batches for minutes (seen on
    // Android 16: over 4 minutes without this, 70 to 90 seconds with it). The fresh request made
    // here, before the process is gone, is what starts it.
    fun runSoon(context: Context) {
        val saved = preferences(context)
        if (!saved.contains(ANY_NETWORK)) return
        enqueue(context, saved.getBoolean(ANY_NETWORK, false), ExistingWorkPolicy.REPLACE)
    }

    private fun enqueue(context: Context, anyNetwork: Boolean, policy: ExistingWorkPolicy) {
        WorkManager.getInstance(context)
            .enqueueUniqueWork(
                NAME,
                policy,
                OneTimeWorkRequest.Builder(BackupWorker::class.java)
                    .setConstraints(
                        Constraints.Builder()
                            .setRequiredNetworkType(networkTypeFor(anyNetwork))
                            .build(),
                    )
                    .setBackoffCriteria(BackoffPolicy.LINEAR, BACKOFF_MINUTES, TimeUnit.MINUTES)
                    .addTag(NAME)
                    .build(),
            )
    }

    private fun preferences(context: Context) =
        context.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)
}
