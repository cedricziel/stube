---
title: Move your notes in and out
description: Bring a folder of Markdown notes into Stube with pictures and dates, and take it out again.
slug: notes-in-and-out
---

# Move your notes in and out

Notes in Stube are ordinary Markdown files in ordinary folders. If another notes app can save your notes as Markdown files, you can bring them in with their folders, pictures and dates. You can take them out the same way at any time.

Do this on a computer, in a browser or in Hub for Mac.

## Bring your notes in

1. In the other app, export your notes as **Markdown**. Keep the export until you have checked your notes in Stube.
2. If you get a ZIP file, unpack it first. Stube keeps a ZIP as one file and does not open it.
3. Open **Files** and the folder that should hold your notes, such as Home. Select **Upload** and **Upload folder**, and choose the folder with your notes. You can also drag the folder onto the window.
4. Wait until all uploads are finished. If one fails, select **Retry** beside it.

![The folder My notes in Files with its subfolders and the date of each note](images/notes/in-files.png)

Your notes, pictures and other files arrive exactly as they are, each with the date it was last changed. A folder shows the date of the upload.

### If an upload stops halfway

Upload the same folder to the same place again. Files leaves out every file that is there with the same name and the same content, and adds the rest. At the end it tells you, for example, "38 files added, 12 were already here."

This also means that a folder with the same name is not made twice: Files adds your notes to the one that is there. It never writes over a file. If a file of that name has other content, for example because you changed the note in Stube, the new one gets a number, such as `Plan (1).md`. To keep two collections apart, rename one of the folders first.

Stube takes names that differ only in capital letters for the same name. `Plan.md` and `plan.md` can't be in one folder, so the second becomes `plan (1).md`. Two folders named `Trips` and `trips` become one.

### What else comes along

- **A settings folder.** Some notes apps put their settings into a folder whose name starts with a dot, such as `.settings`. It is uploaded too, and it is in the ZIP when you take your notes out. Stube does not use it. Files and Notes do not show it.
- **An empty folder.** It comes along only if you drag the folder onto the window. **Upload folder** leaves empty folders out, because the browser does not name them.

## Open them in Notes

1. Open **Notes** and select the name of the notebook at the top of the list.
2. Select **Use a folder as notebook**, open the folder with your notes and select **Use this folder**.

![Choosing the folder My notes as a notebook](images/notes/use-folder.png)

Nothing in the folder changes. Links such as `[[Lake]]` open the note, and pictures in the folder show in the notes. Notes does not open links such as `[the lake](Trips/Lake.md)` yet. They stay in your notes as they are, so other apps can still follow them. Text in a format that only the other app knows stays as it was typed.

[Write and keep notes](notes.md) tells you what else you can do with them.

## Take your notes out

1. Open the folder in **Files** and select nothing in it.
2. Select **Details** and **Download ZIP**.
3. Unpack the ZIP. Any app that reads Markdown can open the notes.

![Details of the folder My notes with Export folder and Download ZIP](images/notes/download-zip.png)

The ZIP holds every file you may open in that folder, with its folders, its name and the date it was last changed. A note you did not change in Stube is the same as the one you uploaded, down to the last byte.

In Chrome and Edge there are two ways to take a folder out:

| You select | You get |
| --- | --- |
| **Export folder…** | A folder on your computer. Files checks every file after it is saved. Each file gets the date of today. See [Take a checked copy](files-export.md). |
| **Download ZIP** | One file. Your notes keep their dates. |

If you wrote names with umlauts or accents on a Mac, some apps on Linux may not find a note through a link to it afterwards. Stube saves each such letter in file names in its short form and leaves the text of your notes alone. The names look the same.

## What works without a connection

| Without a connection | Works |
| --- | --- |
| Read and edit a note that is already open | Yes |
| Keep what you typed while the window stays open | Yes. Notes saves it once the connection is back. |
| Open another note, create one, share or search | No |
| Close the window and come back to unsaved text | Only with a [locked copy](offline-directions.md) that you made in Files before, one for each folder |
| Read and edit all notes of a folder | Yes, on a computer with a synced folder or from a ZIP you downloaded |

Changes you make in a downloaded ZIP stay on your computer until you upload them.

<!-- contributors -->

The pictures use a made-up export on a real server. The same test follows every step of this guide and compares what comes out with what went in. To draw them again, run this from the repository root:

```sh
make web && cargo build -p stube
GUIDE_SHOTS="$PWD/docs/images" STUBE_LIVE_HOST=localhost python3 scripts/live-server.py target/debug/stube -- \
  pnpm exec vitest run --project module-host-page-e2e clients/packages/stube_module/web/e2e/notes-in-and-out-live.test.ts
```

`an_export_comes_in_and_goes_out_unchanged` in `server/crates/stube/tests/files_notes.rs` checks names, bytes and dates in every run.

<!-- /contributors -->
