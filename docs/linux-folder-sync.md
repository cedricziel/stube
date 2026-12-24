# Edit a document offline on Linux

This developer pilot runs in a Linux terminal with glibc, GLib 2, procfs, xdg-open and a desktop browser. It needs a filesystem that supports atomic exchange. Windows, macOS, phones and browser-only sessions cannot run the command. Use synthetic documents until Home file history and recovery have been verified.

## Take a folder with you

1. In Files, put a small document in a folder directly inside Home. From the repository with its Flutter SDK installed, run the following commands. Substitute your server's HTTPS address.

   ```sh
   cd clients/apps/desktop
   flutter pub get
   dart run bin/stube.dart https://home.example
   ```

2. Sign in through the browser. Enter the number of the folder you want. The terminal prints the new local folder under `~/.stube-linux`. Press Ctrl+H in your file manager to show hidden folders.
3. Wait for **Verified** beside the document. Open the local copy in your usual editor. You can close the command and work offline. On return, run it again and sign in to the same account and household. While running it checks every 30 seconds. Verify the saved document from Files on another device.

Only existing regular documents up to 16 MiB in that folder participate. Subfolders, new files, hidden entries, ambiguous names, links and external storage are excluded. Keep the originals. Moving, renaming or deleting a document never removes the other copy. Restore the original name and location before resuming.

## Keep both drafts

If you see **Conflict**, press Ctrl+C. From the same directory run the following command with the document name exactly as displayed.

```sh
dart run bin/stube.dart https://home.example compare 'Trip.txt'
```

Open the separate Files draft at the printed path. Save the contents you want to keep in your paired local document. Close the editor. The following command confirms publication of that local document against the version you compared.

```sh
dart run bin/stube.dart https://home.example publish 'Trip.txt'
```

If Files changed again, repeat the comparison. Restart the regular command after resolving the conflict.

## Stop or recover

Press Ctrl+C to pause. Run `dart run bin/stube.dart disconnect` to forget the pairing offline. Confirm only after saving any unsent work. This discards the queued upload snapshot. Both the local documents and the files on the server remain. Access revocation also leaves local copies on this computer.

After a remote update, check the printed `Previous-` folder for late saves from an editor that was already open. An interrupted exchange pauses that document. Copy both drafts somewhere safe, disconnect and pair again. Keep enough free space for snapshots and previous copies. Remove old comparison and previous copies manually only after closing editors and checking the contents.

If the server was rebuilt and the browser no longer recognizes the command, run `dart run bin/stube.dart reset-login` and sign in again.

## Include new documents from Files

After pairing, stop the command and run `dart run bin/stube.dart https://home.example tree`. Type `include` to receive new documents and managed subfolders and sync edits inside them. This choice persists. Resolve a nested conflict with its relative path, such as `compare 'Plans/Trip.txt'`. Restore a missing or renamed item to resume discovery. A link or unsupported item can also block a path. Names that collide after Unicode normalization or case folding, or contain characters unknown to the installed GLib, pause the check.
