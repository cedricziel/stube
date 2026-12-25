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

    // [before] is the network choice of the work asked for last, if any. Replacing cancels a run
    // that is going, so it is done only when the choice changed.
    fun policyFor(before: Boolean?, now: Boolean) =
        if (before != null && before != now) ExistingWorkPolicy.REPLACE
        else ExistingWorkPolicy.KEEP

    fun schedule(context: Context, anyNetwork: Boolean) {
        val saved = preferences(context)
        val before =
            if (saved.contains(ANY_NETWORK)) saved.getBoolean(ANY_NETWORK, false) else null
        saved.edit().putBoolean(ANY_NETWORK, anyNetwork).apply()
        enqueue(context, anyNetwork, policyFor(before, anyNetwork))
    }

    // The app was swiped away while a share went: the work there is may be sitting out a backoff.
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
