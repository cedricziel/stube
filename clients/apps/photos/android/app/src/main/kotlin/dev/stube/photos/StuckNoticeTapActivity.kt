package dev.stube.photos

import android.app.Activity
import android.content.ComponentName
import android.content.Intent
import android.os.Bundle

/*
 * Takes a tap on the stuck notice and gets out of the way (mobile-apps A42), as
 * `ShareReceiverActivity` does for a share: it notes the tap for Dart, then starts `MainActivity`
 * with the intent the launcher uses, so the app's task comes forward as it is (a sign-in page open
 * in it stays) and `MainActivity` reads no intent.
 */
class StuckNoticeTapActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // A recreation is not another tap.
        if (savedInstanceState == null) {
            StuckNotice.tap()
            startActivity(
                Intent(Intent.ACTION_MAIN)
                    .addCategory(Intent.CATEGORY_LAUNCHER)
                    .setComponent(ComponentName(this, MainActivity::class.java))
                    .setFlags(
                        Intent.FLAG_ACTIVITY_NEW_TASK or
                            Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED,
                    ),
            )
        }
        finish()
    }
}
