# Edit a document offline on Linux

This developer pilot runs on Linux with glibc, GLib 2, procfs, xdg-open and a desktop browser. It needs a filesystem that supports atomic exchange. Windows, macOS, phones and browser-only sessions cannot run the command. Use synthetic documents until Home file history and recovery have been verified.

## Use the Stube Files window

1. Open **stube_desktop** from the Linux bundle. Close any running terminal pilot first. They share the same local pairing.
2. Enter the HTTPS address of your Stube server and choose **Sign in**. Approve access in the system browser and return to the window. An existing pairing resumes only for its original account and household.
3. For a new pairing, choose a folder directly in Files → Home. Name a new folder directly inside your Linux home. Existing folders and links are refused. Review what stays on the laptop, then choose **Pair folder**.
4. Wait for **Verified** beside each document. Choose **Open local folder**. Save an edit offline and reconnect. Leave the window open for the 30-second check or choose **Check now**. Verify the edit from another device.
5. Choose **Disconnect** and confirm to stop transfers. Local drafts remain. After loss of access, the window stops checking. Close it and sign in again after access is restored.

To build the bundle from source, install the Flutter Linux toolchain and the GTK 3, WebKitGTK 4.1 and libsecret development packages. From `clients/apps/desktop`, run `flutter pub get` and `flutter build linux`. Keep the entire release bundle together. No packaged installer is provided yet.

## Use the terminal pilot

1. In Files, put a small document in a folder directly inside Home. From the repository with its Flutter SDK installed, run the following commands. Substitute your server's HTTPS address.

   ```sh
   cd clients/apps/desktop
   flutter pub get
   dart run bin/stube.dart https://home.example
   ```

2. Sign in through the browser. Enter the number of the folder you want. The terminal prints the new local folder under `~/.stube-linux`. Press Ctrl+H in your file manager to show hidden folders.
3. Wait for **Verified** beside the document. Open the local copy in your usual editor. You can close the command and work offline. On return, run it again and sign in to the same account and household. While running it checks every 30 seconds. Verify the saved document from Files on another device.

By default, only existing regular documents up to 16 MiB in that folder participate. Subfolders, new files, hidden entries, ambiguous names, links and external storage are excluded. Keep the originals. Moving, renaming or deleting a document never removes the other copy. Restore the original name and location before resuming.

## Keep both drafts

In the window, choose **Save Files copy** beside the conflicted name. Checks pause while you compare the separate Files copy with your local draft. Use the displayed path to find the comparison file. Choose **Keep both and resume checks** to leave the conflict unresolved. To publish, edit the document in your local folder, then choose **Publish my local copy**. If Files changed again, save a fresh comparison before publishing.

In the terminal, if you see **Conflict**, press Ctrl+C. From the same directory run the following command with the document name exactly as displayed.

```sh
dart run bin/stube.dart https://home.example compare 'Trip.txt'
```

Open the separate Files draft at the printed path. Save the contents you want to keep in your paired local document. Close the editor. The following command confirms publication of that local document against the version you compared.

```sh
dart run bin/stube.dart https://home.example publish 'Trip.txt'
```

If Files changed again, repeat the comparison. Restart the regular command after resolving the conflict.

## Stop or recover

If Files refused an edit, restore the file from Trash or ask for access again before restarting sync. Keep the existing pairing so Stube can send the queued draft. If the edit was already stuck before you updated the Linux app, the server may repeat the earlier refusal once. Check that you can edit the file in Files, then restart sync one more time. If it still stops, keep your local copy and check that the file is still in its original folder with its original name.

Press Ctrl+C to pause. Run `dart run bin/stube.dart disconnect` to forget the pairing offline. Confirm only after saving any unsent work. Any queued upload snapshots are saved in separate `Unsent-` folders under `~/.stube-linux`. Both the local documents and the files on the server remain. Access revocation also leaves local copies on this computer.

After a remote update, check the printed `Previous-` folder for late saves from an editor that was already open. An interrupted exchange pauses that document. Copy both drafts somewhere safe, disconnect and pair again. Keep enough free space for snapshots and previous copies. Remove old comparison and previous copies manually only after closing editors and checking the contents.

If you see **Changed in Files during download. Will check again**, you can leave the folder connected. Stube checks the new version automatically on the next pass.

If the server was rebuilt and the browser no longer recognizes the command, run `dart run bin/stube.dart reset-login` and sign in again.

## Include new documents from Files

After pairing, stop the command and run `dart run bin/stube.dart https://home.example tree`. Type `include` to receive new documents and managed subfolders and sync edits inside them. This choice persists. Resolve a nested conflict with its relative path, such as `compare 'Plans/Trip.txt'`. Restore a missing or renamed item to resume discovery. A link or unsupported item can also block a path. Names that collide after Unicode normalization or case folding, or contain characters unknown to the installed GLib, pause the check.

## Send new documents from the laptop

Review everything already in your paired folder. Move anything private outside it before enabling this option. In the window choose **Include new files and subfolders**, then **Send and receive new files**. Confirm that **Two-way creation is on** appears on each laptop.

In the terminal, stop the command, run `dart run bin/stube.dart https://home.example both` and type `include`. This includes the tree option and **uploads existing local-only documents** as well as future additions. Disconnect to stop this pairing.

Try it with two synthetic documents. Offline on one laptop, create `Plans/Route.txt`. On the other, create `Plans/Stops.txt`. Reconnect and open Stube Files on both laptops. Wait for both files to show **Verified** on each. If two people choose the same name for different documents, compare the drafts before publishing. A rejected upload may also leave an `Unsent-` copy outside the pairing.

Renames and deletions still need manual attention. Restore missing names first. Links, hidden names, local names outside Unicode NFC, special files and documents above 16 MiB stay excluded. Keep those originals separately.

## Check a desktop report from another client

In Files on the web or inside General, open the folder in Home, choose **Details**, then **Check desktop sync**. Repeat to refresh. The latest report for that folder can come from any of your reporting clients. It has no computer name or local path. Clients without reporting support leave no report.

After two minutes the report is marked out of date. A completed check describes what the client reported at the time. It cannot confirm that every edit has arrived. Keep your local copies until you have checked the files themselves.
