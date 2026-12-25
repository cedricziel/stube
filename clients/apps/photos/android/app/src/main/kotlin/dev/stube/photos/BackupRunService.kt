package dev.stube.photos

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import android.os.PowerManager

// Keeps the process, and with it the Dart run, working while a backup or a share goes and the
// person has left the app (mobile-apps D7, photos-share-import 7.1). It does none of the work
// itself. It has two owners, "backup" and "share", and stays up while either holds it.
class BackupRunService : Service() {
    private var wakeLock: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // A started foreground service must call startForeground, also when the run is
        // already over by the time this runs.
        try {
            startForeground(ID, notification(this), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } catch (refused: RuntimeException) {
            lose()
            return START_NOT_STICKY
        }
        if (wanted.isEmpty()) {
            stopSelf()
            return START_NOT_STICKY
        }
        foreground = true
        if (wakeLock == null) {
            wakeLock =
                (getSystemService(Context.POWER_SERVICE) as PowerManager)
                    .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "stube:backup")
                    .apply { acquire(MAX_HOLD_MILLIS) }
        }
        return START_NOT_STICKY
    }

    // Swiped away from the recent apps: the run goes with the app.
    override fun onTaskRemoved(rootIntent: Intent?) = stopSelf()

    // Android 15 ends a dataSync service after 6 hours in a day.
    override fun onTimeout(startId: Int, fgsType: Int) = lose()

    override fun onDestroy() {
        foreground = false
        wakeLock?.takeIf { it.isHeld }?.release()
        wakeLock = null
        super.onDestroy()
    }

    private fun lose() {
        wanted.clear()
        onLost?.invoke()
        stopSelf()
    }

    companion object {
        const val BACKUP = "backup"
        const val SHARE = "share"
        private const val ID = 1
        private const val MAX_HOLD_MILLIS = 6 * 60 * 60 * 1000L
        private val wanted = mutableSetOf<String>()
        private var foreground = false

        // What each owner last said: how far it is, of how many when it knows.
        private val progress = mutableMapOf<String, Pair<Int, Int?>>()
        var onLost: (() -> Unit)? = null

        // Only allowed while the app is in front; false when Android refuses.
        fun start(context: Context, owner: String): Boolean {
            val before = foreground
            // A service still up from the last run says nothing about this start: stop() may
            // not stop the service until this start's own onStartCommand has run.
            foreground = false
            wanted.add(owner)
            progress.remove(owner)
            return try {
                context.startForegroundService(Intent(context, BackupRunService::class.java))
                true
            } catch (refused: RuntimeException) {
                wanted.remove(owner)
                if (wanted.isEmpty()) {
                    if (before) context.stopService(Intent(context, BackupRunService::class.java))
                } else {
                    // The other owner's service is untouched.
                    foreground = before
                }
                false
            }
        }

        fun show(context: Context, owner: String, done: Int, total: Int?) {
            progress[owner] = done to total
            if (foreground && owner in wanted) manager(context).notify(ID, notification(context))
        }

        // Before onStartCommand has run, stopping the service would crash the app: it stops
        // itself there instead.
        fun stop(context: Context, owner: String) {
            wanted.remove(owner)
            if (!foreground) return
            if (wanted.isEmpty()) {
                context.stopService(Intent(context, BackupRunService::class.java))
            } else {
                manager(context).notify(ID, notification(context))
            }
        }

        fun stopAll(context: Context) {
            stop(context, BACKUP)
            stop(context, SHARE)
        }

        private fun manager(context: Context) =
            context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

        private fun notification(context: Context): Notification {
            val backup = BACKUP in wanted
            val share = SHARE in wanted
            // A share alone has its own channel; with a backup the one notification says both.
            val alone = share && !backup
            val channel = if (alone) "share" else "backup"
            manager(context).createNotificationChannel(
                NotificationChannel(
                    channel,
                    if (alone) "Shared photos" else "Backup",
                    NotificationManager.IMPORTANCE_LOW,
                ),
            )
            val open =
                PendingIntent.getActivity(
                    context,
                    0,
                    // The launcher's own intent brings the app's task forward as it is.
                    context.packageManager.getLaunchIntentForPackage(context.packageName)!!,
                    PendingIntent.FLAG_IMMUTABLE,
                )
            val title =
                when {
                    backup && share -> "Backing up and adding shared photos"
                    share -> "Adding shared photos"
                    else -> "Backing up your photos"
                }
            val owner = if (alone) SHARE else BACKUP
            val done = progress[owner]?.first ?: 0
            val count = progress[owner]?.second
            val text =
                if (backup && share) "Backup: ${counted(BACKUP)} · Shared: ${counted(SHARE)}"
                else counted(owner)
            return Notification.Builder(context, channel)
                .setSmallIcon(android.R.drawable.stat_sys_upload)
                .setContentTitle(title)
                .setContentText(text)
                // Two runs have no one bar.
                .setProgress(count ?: 0, done, count == null || (backup && share))
                .setContentIntent(open)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .build()
        }

        private fun counted(owner: String): String {
            val done = progress[owner]?.first ?: 0
            return progress[owner]?.second?.let { "$done of $it" } ?: "$done done so far"
        }
    }
}
