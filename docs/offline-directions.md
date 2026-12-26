# Take directions offline

Use Hub on Android or iOS, or a phone browser without a directory picker
that can download a ZIP. Have a file manager that extracts ZIPs and a
text editor that can save UTF-8 Markdown. Try this before leaving coverage.

1. In Files, create a small folder called **Trip**. Give the other traveler
   edit access. Everyone who can read the folder can take a copy.
2. Save the following text as `directions.md` in your text editor. Upload it
   and your map image named `map.png` to **Trip** with **Upload → Upload files**.

   ```markdown
   # To the cabin
   Turn left after the bridge.
   [Map](map.png)
   ```

3. Open **Trip** in Files. With no file selected, open **Details**, check
   the folder name and choose **Download ZIP**. In Hub, choose a local
   destination for `Trip.zip` in the system save dialog. Cancel to leave
   Files open without saving. The ZIP can include
   other readable files in this folder and its subfolders, even hidden files.
   Check `_stube-skipped.txt` if present for unreadable external files.
   Files you lack permission to read are omitted without a list.
4. Extract the ZIP into a new folder on your own device. Turn on airplane
   mode. Open `directions.md` in your text editor and `map.png` in your
   image viewer. Check both before leaving. Keep them together so the
   relative link works in a Markdown viewer.
5. Edit the extracted note and save it. Close it and reopen it locally to
   confirm the change. Keep the ZIP as your original.

These are independent copies. Signing out or losing access to the folder
won't erase them. Delete the ZIP and extracted files when you no longer
need them.

## Bring your edit back

1. Reconnect and open **Trip** in the same household. Check the latest note
   in case another traveler changed the route.
2. Choose **Upload → Upload files** and select just your edited
   `directions.md`. Leave `map.png` in place so both notes refer to it.
3. When that name is taken, Files keeps the existing note and tells you
   the new name, for example `directions (1).md`. This also happens when the
   original is unchanged. Check both texts and agree on the route together.
   Uploading again by hand can create another copy.

If the upload fails, keep your local edit. Check your connection and use
**Retry** in Uploads. If you lost access, ask the folder owner before
trying again. Nothing uploads automatically.
