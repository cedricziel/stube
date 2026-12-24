package dev.stube.photos

import android.app.Application

class PhotosApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        // After a restart of the phone WorkManager starts the process; the watch of the library,
        // which Android keeps over no restart, is armed with it instead of an hour later.
        BackgroundBackup.watchLibrary(this)
    }
}
