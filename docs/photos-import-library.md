---
description: Bring in ZIP files from another photo service.
slug: import-photos
---

# Import a photo library you exported from another service

Many photo services let you download your library as ZIP files. Next to each picture lies a small JSON file with its date, place and caption, and folders stand for albums. Photos on the web can read such an export and bring all of it into your own private library.

All sample content in this guide is synthetic.

## Before you start

- Use a computer. The Stube apps do not offer this.
- Choose ZIP files when you request the export, and wait until every download is finished. You can leave the ZIP files packed.
- Compare your files with the list of parts on the download page. Stube notices a gap in the numbers, but cannot know that the last part is missing.
- Check in Files that you do not share your home space. Stube imports nothing while other people can see it.

## Import

1. Open **Photos** and choose **Import an exported library**. It is at the bottom of the sidebar, or below your albums in a narrow window.
2. Choose **Choose ZIP files** and select all parts together, or **Choose folder** for the unpacked export.
3. Wait while your browser reads the export and Stube looks up which pictures it already has. Nothing is stored yet.
4. Check the preview. A red message means that something is missing, such as a ZIP file that could not be read. Open **Albums** and **Needs attention** for the names.
5. Choose **Import**. You can close the dialog, but keep the browser tab open.

![The preview of a synthetic export: 3 photos, 1 album, 3 new. A red message says that 1 file cannot be imported. The list says that only you can see the imported photos, that 1 item from the trash is left out and that 1 archived item is imported. Below are Albums, Needs attention and the button Import 3 items.](images/photos-import-library/preview.png)

## What you get

- **Pictures and videos** in the folder **Imported library** of your home space, unchanged. Identical files are stored once.
- **Dates, places and captions** from the export, where a picture has none of its own. They are kept in an `.xmp` file beside the picture. What you edit later in Stube stays, also after another import.
- **Details for pictures you already have.** A picture that is in your own space without its details, for example from a phone backup, gets the same `.xmp` file beside it. The preview says how many. The picture itself is not changed.
- **Albums** that only you can see. An album of yours with the same title is added to, unless you share it. Then you get a new one.

Pictures in the trash of the export are left out. Archived pictures are imported like the others.

**Already in Stube** counts pictures and videos that Stube stores in your own space, for example from a phone backup. Files on an external drive that is only connected to your space do not count, and are imported. A picture that you see only because someone shares it with you is imported as your own copy, so it stays when the sharing ends. The preview says how many there are.

## Before you delete the old library

Do this only when the end says **Everything is done** and shows no red message.

- **A part could not be read**: it is damaged, not completely downloaded, or not a ZIP file. Download it again and import all parts together. What is already there is not stored twice.
- **A part is not in this selection**: the numbers of the other parts leave a gap. Choose all parts together.
- **Files were not imported**: look them up under **Needs attention** or in the receipt.
- **Descriptions could not be read**: a JSON file in the export is damaged. A date, a place, a caption or an album title may be missing. Download that part again, or copy the details yourself.
- **Descriptions certainly fit no picture**: a part may be missing. When you chose all parts, the export cut off a long name and Stube cannot tell which picture is meant. The picture is imported without these details.
- **Items already in Stube do not have their details from the export**: Stube did not write them, because another `.xmp` file is beside the picture, because other people can see it, or because the export cut off its name. Look up the reason under **Needs attention**, and copy the date or caption yourself if you need it.
- **Some items are not done yet**: choose **Try again**. Photos may still be working on them.

Even then, look through **Needs attention**: those items are in Stube, but may lack a date, a place or a caption.

## If it stops

Choose **Continue**, or **Try again** when the connection broke before the preview. When your session has ended, reload the page and sign in first. After a reload or after closing the tab, choose the same export again: the preview shows the finished part as **Already in Stube**, and only the rest is imported.

## The receipt

At the end you see how every file in your selection was handled. **Save receipt** stores the list on your computer. These need attention:

| Note | What it means |
| --- | --- |
| No details found in the export | The picture is imported. Its date comes from the picture or its file. |
| No picture certainly fits these details | A part may be missing, or a long name is cut off. |
| This ZIP could not be read | The ZIP file is damaged or incomplete. Download it again. |
| This download is not finished | Finish the download, then choose all parts together. |
| Stube reads only ZIP files | Request the export as ZIP files, or unpack this one and choose the folder. |
| Left out because … is in the trash of the export | A Live Photo's video or an edited copy of a picture you had deleted. |
| Stube does not know this type | The file is left out. Keep it elsewhere if you need it. |
| This file could not be read | The JSON file is damaged. The picture it describes may lack a date, a place or a caption. |
| The export cut its name off | The details may belong to another picture, so Stube does not add them. Compare them yourself. |
| Another XMP file is beside it in Stube | That file stays as it is. The details from the export are not in Stube. |
| Other people can see it in Stube | You share the picture, its folder or an album with it, or it has a link. They would see the place and caption too. Stop sharing and import again, or leave it. |
| Photos keeps the date it has for this picture | The export has another date. It is only in the file beside the picture. |
| Its file in Stube has changed since | Choose the export again. |
| Stube could not say where it is | The server did not answer for this picture. Choose **Try again** or import again later. |
| Photos shows another date for this video | The date from the export is only in the file beside the video. |
| Imported, but not in Photos yet | The file is stored. Choose **Try again** later. |
| Photos cannot show this type | The file is in **Imported library** in Files. |
| Unsafe path, Encrypted or Unpacks to far more than its size | Stube did not read this entry. |

## Limits

- Photos shows the date of a video from the export, but not its place or caption yet. They are kept in the file beside it.
- Stube compares dates only for pictures it already had. A new picture with a date of its own keeps that date without a note.
- Photos that were in Stube before the import keep the dates, places and captions they have. Only gaps are filled.
- When someone shares an identical picture with you, Photos may show theirs, without the details added to yours.
- A picture you deleted in Stube comes back when you import the same export again. One you hid is stored again, stays hidden and is reported as not in Photos yet.
- Choose all parts together where you can. Albums with the same title from different places in the export can otherwise become one album. The preview says when it adds to an album you have.
- While an album is being filled, do not share it in another tab: the people you share it with would see the pictures that are still being added.
- When Stube has only the picture or only the video of a Live Photo, the other half is imported and shown separately.
- Times from the export are in UTC.
- Favourites, people, comments and sharing are not carried over.
- Only folders and ZIP files can be read.
- Stube never says that an export is complete, only that everything in your selection was handled.

<!-- contributors -->

## Make the capture again

The browser test of the import draws the dialog from made-up files and saves the picture:

```bash
pnpm exec vitest run server/crates/stube-photos/web/tests/browser/library-import.browser.test.ts
cp .vitest/library-preview-1200.png docs/images/photos-import-library/preview.png
```

<!-- /contributors -->
