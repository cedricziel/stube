package dev.stube.photos

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

// "A share needs you" (photos-share-import 7.5): one notification per account and share, told by
// Dart from the app and from the run without it. It asks for no permission of its own: a phone
// that allows no notifications is answered false, and is told again once it does.
object ShareNotice {
    private const val CHANNEL = "shares"
    private const val ID = 7505

    fun tag(account: String, share: String) = "$account\n$share"

    fun isOf(tag: String, account: String) = tag.startsWith("$account\n")

    fun isOfNone(tag: String, accounts: Collection<String>) = accounts.none { isOf(tag, it) }

    fun listen(context: Context, messenger: BinaryMessenger) {
        val app = context.applicationContext
        MethodChannel(messenger, "dev.stube.photos/share_notice")
            .setMethodCallHandler { call, result ->
                val account = call.argument<String>("account").orEmpty()
                val share = call.argument<String>("share").orEmpty()
                when (call.method) {
                    "post" -> result.success(post(app, tag(account, share)))
                    "cancel" -> {
                        manager(app).cancel(tag(account, share), ID)
                        result.success(null)
                    }
                    "forget" -> {
                        cancelWhere(app) { isOf(it, account) }
                        result.success(null)
                    }
                    "retain" -> {
                        val accounts = call.argument<List<String>>("accounts").orEmpty()
                        cancelWhere(app) { isOfNone(it, accounts) }
                        result.success(null)
                    }
                    else -> result.notImplemented()
                }
            }
    }

    private fun post(context: Context, tag: String): Boolean {
        val manager = manager(context)
        if (!manager.areNotificationsEnabled()) return false
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, "Shares", NotificationManager.IMPORTANCE_DEFAULT),
        )
        if (manager.getNotificationChannel(CHANNEL).importance == NotificationManager.IMPORTANCE_NONE) {
            return false
        }
        val open = context.packageManager.getLaunchIntentForPackage(context.packageName)
        manager.notify(
            tag,
            ID,
            Notification.Builder(context, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_sys_warning)
                .setContentTitle("A share needs you")
                .setContentText("Some of it did not finish. Retry or discard it in Shared photos.")
                .setStyle(
                    Notification.BigTextStyle()
                        .bigText("Some of it did not finish. Retry or discard it in Shared photos."),
                )
                .setContentIntent(
                    PendingIntent.getActivity(context, ID, open, PendingIntent.FLAG_IMMUTABLE),
                )
                .setAutoCancel(true)
                .build(),
        )
        return true
    }

    private fun cancelWhere(context: Context, gone: (String) -> Boolean) {
        val manager = manager(context)
        for (shown in manager.activeNotifications) {
            val tag = shown.tag ?: continue
            if (shown.id == ID && gone(tag)) manager.cancel(tag, ID)
        }
    }

    private fun manager(context: Context) =
        context.getSystemService(NotificationManager::class.java)
}
