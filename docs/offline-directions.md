---
description: Keep a note readable and editable without a connection.
slug: offline-notes
---

# Take directions offline

## Start from a shared note

Save work in every browser tab before signing out or changing households.
The other tabs restart too, so no one can keep using the previous desktop.

In Files on the web or in Hub, open the shared folder while online.
Select a `.md` or `.markdown` file and choose **Edit note**. On iPhone
or iPad, touch and hold the row to find **Edit note**. The editor reads
UTF-8 Markdown up to 1 MiB from managed storage. External disks stay read-only.

Wait for the text to appear before disconnecting. You can add a downloaded
map for reference using **Map or photo**. Keep the window open. Nothing is
sent until you choose one of these:

- **Save note** updates the note you opened. Saving again updates it again.
- **Save a copy** adds a separate file and leaves the note unchanged.

![The note Directions.md open in the editor, with Save note and Save a copy below the text](images/files/note.png)

If someone else changed the note since you opened it, **Save note**
overwrites nothing. Your text is saved as a separate file, such as
`directions (1).md`, Files tells you the name, and the editor continues with
that file. Compare both and agree on the route. If the note was renamed or
moved, Files saves to it and tells you.

Closing the editor saves your changes in the same way. So does closing the
window or switching to another app while you write. An unchanged note is not
saved again. To close without saving, choose **Discard draft**.

When a save does not go through, your text stays in the editor. Choose
**Save note** again once you are back online or have freed space. If you can
no longer open or change the note, nothing is written; copy your text or try
**Save a copy**.

Files keeps every earlier save of the note. **Details** lists them under
**Versions**. Choose **Show** to read one, then **Restore** to bring it back. The
saves of one person with less than 30 minutes between them are one line, which
opens to the single saves. See
[Use Files in Hub](general-modules.md#use-files-in-hub) for who can see them.

![Details of Directions.md: under Versions, the current save by Sam, one line for five saves by Grace in one evening, and an earlier save by Sam](images/files/versions.png)

Each Files window holds one draft that is not saved. **Resume note** brings it
back even when you select another note, and Files asks before the window
closes without it. To start another, save it and close the editor, or
choose **Discard draft** and confirm. Discarding clears only the local draft.

## Write a new note

Open the folder in Files on the web or in Hub and choose **New note**. In a
narrow window, it is under **Add** (the plus button). In a mid-sized window,
it may be under **Upload**. Enter a name, choose **Write note**, type the note
and choose **Create note**. Files saves it as `<name>.md` in that folder. If
the name is taken, both files are kept and Files tells you the new name. To
change it later, choose **Edit note** and **Save note**.

![Files on a phone: the plus button is open and offers New folder, New note and two uploads](images/files/new-note-phone.png)

**New note** is unavailable where you cannot add files. A window holds one
draft: if you have one, **New note** reopens it. Create or discard it first.

## Keep a locked copy on this device

Choose **Keep on device**, enter a long passphrase different from your
account password and choose **Lock draft**. Wait for confirmation before
closing Files. This saves one snapshot per folder for your account and
household. Later edits and the map are excluded. If the controls are
unavailable, keep Files open, reconnect and choose **Retry device storage**.

To recover, reopen the same folder online in the same browser or app.
Choose **Upload → Edit offline note** (**More → Edit offline note** on a phone), enter the passphrase and choose
**Unlock draft**. **Save note** or closing the editor then saves it, if you
may still edit the note.

The locked copy remembers which note and version you started from, so
**Save note** still overwrites nothing that changed meanwhile. A copy locked
before Files kept versions can only be uploaded as a separate file.

After saving or unlocking, choose **Update locked copy**, enter the passphrase
to use for the new copy and choose **Confirm replacement**. A failed save
leaves the previous copy intact. **Remove locked copy** deletes the snapshot
after confirmation. Use it before leaving a shared device. Discarding the
editor draft, signing out or losing folder access does not erase the locked
copy. Keep the originals. Clearing site data or losing your passphrase can
make recovery impossible.

## Open downloaded directions while offline

In a web browser or Hub, open the shared **Trip** folder while
online. Open `directions.md` and choose **Download**, then do the same for
`map.png`. Save both on the device where you can find them without network
access. Keep the originals together so relative links still work.

The steps below name the buttons of a wide window. On a phone or in a narrow
window, choose **More** for **Edit offline note**, **Resume note** and
**Details**, and **Add** (the plus button) for **Upload files**.

1. Leave **Trip** open and turn on airplane mode. Choose **Upload → Edit
   offline note**. Choose the local Markdown file (UTF-8, up to 1 MiB).
2. Choose **Map or photo** to see a local image up to 16 MiB. Edit the
   Markdown directly. Links are plain text. The map stays on the device.
3. **Close** hides the draft. **Upload → Resume note** brings it back.
   Keep the Files window open. Reloading, leaving the module or the phone
   stopping the app can lose the draft. The downloaded originals stay intact.
4. Reconnect. Check the destination shown in the editor and choose
   **Upload copy** once. Check **Uploads** for completion. If the name
   exists, Files tells you the new name. Compare both notes before discarding
   the draft. Use **Retry** on a failed upload.
5. To test with another traveler, have them edit the original on another
   device during step 2. Verify both texts and the map after step 4.
   Repeat with access revoked before reconnecting. Check that the upload
   fails and the owner sees no new file. If the folder becomes unavailable,
   choose **Resume note** above the error to copy your draft. Delete device
   copies when finished.

<!-- contributors -->

The Chromium tests exercise the Hub host page with a simulated device picker,
touch input at phone and tablet widths, and a synthetic API. Run `make web` then
`pnpm exec vitest run clients/packages/stube_module/web/e2e/{files,files-link}.test.ts`.
Physical phone picker and app suspension checks remain outstanding.

<!-- /contributors -->

## Keep both copies through the API or MCP

In an authorized integration, request `on_conflict: "rename"` on
`POST /api/files/v1/files` or `files_write`. Use the original folder’s global
ID and note name. Check the returned `name` for the copy to open in Files.
Retry the same request with the same REST `Idempotency-Key` or MCP
`idempotency_key`. A new key can create another copy. `files_write` refuses
collisions by default, never replaces and requires the default policy for
private Home imports.

## Replace a note through the API or MCP

Read the note with `files_read`, then call `files_replace` with its ID, the
new text, the returned `content_etag` as `if_match` and a new
`idempotency_key`. Over REST, send `PUT /api/files/v1/files/{id}/content`
with `If-Match`. A note that changed meanwhile answers
`precondition-failed` and keeps its text: read it again and merge.

## Take a ZIP for use with another editor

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

<!-- contributors -->

These pictures use synthetic data. To render them again, run this from the repository root:

```sh
make web
GUIDE_SHOTS="$PWD/docs/images" \
  pnpm exec vitest run --project module-host-page-e2e guide-pictures
```

<!-- /contributors -->
