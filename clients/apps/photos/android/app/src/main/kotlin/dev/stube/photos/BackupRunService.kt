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

// Keeps the process, and with it the Dart run, working while a backup goes and the person has
// left the app (mobile-apps D7). It does none of the backup itself.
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
        if (!wanted) {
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
        wanted = false
        onLost?.invoke()
        stopSelf()
    }

    companion object {
        private const val ID = 1
        private const val CHANNEL = "backup"
        private const val MAX_HOLD_MILLIS = 6 * 60 * 60 * 1000L

        private var wanted = false
        private var foreground = false
        private var done = 0
        private var total: Int? = null
        var onLost: (() -> Unit)? = null

        // Only allowed while the app is in front; false when Android refuses.
        fun start(context: Context): Boolean {
            val before = foreground
            // A service still up from the last run says nothing about this start: stop() may
            // not stop the service until this start's own onStartCommand has run.
            foreground = false
            wanted = true
            done = 0
            total = null
            return try {
                context.startForegroundService(Intent(context, BackupRunService::class.java))
                true
            } catch (refused: RuntimeException) {
                wanted = false
                if (before) context.stopService(Intent(context, BackupRunService::class.java))
                false
            }
        }

        fun show(context: Context, done: Int, total: Int?) {
            this.done = done
            this.total = total
            if (foreground && wanted) manager(context).notify(ID, notification(context))
        }

        // Before onStartCommand has run, stopping the service would crash the app: it stops
        // itself there instead.
        fun stop(context: Context) {
            wanted = false
            if (foreground) context.stopService(Intent(context, BackupRunService::class.java))
        }

        private fun manager(context: Context) =
            context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

        private fun notification(context: Context): Notification {
            manager(context).createNotificationChannel(
                NotificationChannel(CHANNEL, "Backup", NotificationManager.IMPORTANCE_LOW),
            )
            val open =
                PendingIntent.getActivity(
                    context,
                    0,
                    // The launcher's own intent brings the app's task forward as it is.
                    context.packageManager.getLaunchIntentForPackage(context.packageName)!!,
                    PendingIntent.FLAG_IMMUTABLE,
                )
            val count = total
            return Notification.Builder(context, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_sys_upload)
                .setContentTitle("Backing up your photos")
                .setContentText(count?.let { "$done of $it" } ?: "$done done so far")
                .setProgress(count ?: 0, done, count == null)
                .setContentIntent(open)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .build()
        }
    }
}
