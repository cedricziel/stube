package dev.stube.photos

import android.app.Activity
import android.content.ComponentName
import android.content.Intent
import android.os.Bundle

/*
 * Takes a share and gets out of the way (photos-share-import 4.2, design D8).
 *
 * The share filters live here and not on `MainActivity`, so that a share never decides what happens
 * to the app's own task: a sign-in page that is open in it stays open, and nothing starts a second
 * engine above it. This activity hands the intent to the share intake (which keeps it in the process,
 * whether or not an engine runs, and takes the app's own read right on its items, since the sender's
 * ends with this activity), then starts `MainActivity` with exactly the intent the launcher uses:
 * Android brings the existing task to the front as it is, or starts the app if there is none.
 *
 * It lives in a task of its own (see the manifest), is translucent, keeps no history and is never in
 * Recents, so nothing of it is seen.
 */
class ShareReceiverActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // A recreation never reads the same intent again.
        if (savedInstanceState == null) {
            ProcessGrants.attach(this)
            if (ShareIntakePlugin.deliver(intent, packageName)) startActivity(launcher())
        }
        finish()
    }

    private fun launcher(): Intent = Intent(Intent.ACTION_MAIN)
        .addCategory(Intent.CATEGORY_LAUNCHER)
        .setComponent(ComponentName(this, MainActivity::class.java))
        .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED)
}
