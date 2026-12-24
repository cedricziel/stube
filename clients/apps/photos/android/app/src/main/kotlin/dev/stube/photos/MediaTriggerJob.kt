package dev.stube.photos

import android.app.job.JobParameters
import android.app.job.JobService

// Started by Android when the photo library changed: it asks WorkManager for a run and arms the
// watch again. It backs up nothing itself (see BackgroundBackup).
class MediaTriggerJob : JobService() {
    override fun onStartJob(parameters: JobParameters): Boolean {
        val context = applicationContext
        if (!BackgroundBackup.isOn(context)) return false
        BackgroundBackup.runForChange(context) {
            // Before this job is finished, so that changes seen meanwhile carry over.
            BackgroundBackup.watchLibrary(context, again = true)
            jobFinished(parameters, false)
        }
        return true
    }

    // Arming again replaces this job; there is nothing to do over.
    override fun onStopJob(parameters: JobParameters) = false
}
