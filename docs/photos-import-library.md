# Import a photo library you exported from another service

Many photo services let you download your library as ZIP files. Next to each picture lies a small JSON file with its date, place and caption, and folders stand for albums. Photos on the web can read such an export and bring all of it into your own private library.

All sample content in this guide is synthetic.

## Before you start

- Use a computer. The Stube apps do not offer this.
- Download every part of the export. You can leave the ZIP files packed.
- Check in Files that you do not share your home space. Stube imports nothing while other people can see it.

## Import

1. Open **Photos** and choose **Import an exported library**. It is at the bottom of the sidebar, or below your albums in a narrow window.
2. Choose **Choose ZIP files** and select all parts together, or **Choose folder** for the unpacked export.
3. Wait while your browser reads the export and Stube looks up which pictures it already has. Nothing is stored yet.
4. Check the preview. Open **Albums** and **Needs attention** for the names.
5. Choose **Import**. You can close the dialog, but keep the browser tab open.

![The preview of a synthetic export: 3 photos, 1 album, 3 new. It says that only you can see the imported photos, that 1 item from the trash is left out and that 1 archived item is imported. Below are Albums, Needs attention and the button Import 3 items.](images/photos-import-library/preview.png)

## What you get

- **Pictures and videos** in the folder **Imported library** of your home space, unchanged. Identical files are stored once.
- **Dates, places and captions** from the export, where a picture has none of its own. They are kept in an `.xmp` file beside the picture. What you edit later in Stube stays, also after another import.
- **Albums** that only you can see. An album of yours with the same title is added to, unless you share it. Then you get a new one.

Pictures in the trash of the export are left out. Archived pictures are imported like the others.

## If it stops

Choose **Continue**. After closing the tab, choose the same export again: the preview shows the finished part as **Already in Stube**, and only the rest is imported.

## The receipt

At the end you see how every file in the export was handled. **Save receipt** stores the list on your computer. These need attention:

| Note | What it means |
| --- | --- |
| No details found in the export | The picture is imported. Its date comes from the picture or its file. |
| No picture for these details | A part of the export is probably missing. Choose all parts together. |
| Photos cannot show this type | The file is in **Imported library** in Files. |
| Unsafe path, Encrypted or Unpacks to far more than its size | Stube did not read this entry. |

## Limits

- Photos shows the date of a video from the export, but not its place or caption yet. They are kept in the file beside it.
- Photos that were in Stube before the import keep their details as they are.
- A picture you deleted or hid in Stube comes back when you import the same export again.
- Times from the export are in UTC.
- Favourites, people, comments and sharing are not carried over.
- Only folders and ZIP files can be read.

## Make the capture again

The browser test of the import draws the dialog from made-up files and saves the picture:

```bash
pnpm exec vitest run server/crates/stube-photos/web/tests/browser/library-import.browser.test.ts
cp .vitest/library-preview-1200.png docs/images/photos-import-library/preview.png
```
