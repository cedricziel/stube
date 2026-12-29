---
description: Photograph a paper letter and find it again by any printed word.
slug: paper-letters
---

# Keep a paper letter

**Add paperwork** in Stube Files turns the photos of a letter into one PDF and keeps it in a folder you choose. A little later, Search finds the letter by the words printed on it. It works the same on the web and in Stube Hub.

![A letter of two pages, ready to be added to Home / Paperwork on a phone](images/files/add-paperwork-phone.png)

All sample content in this guide is synthetic.

## Add a letter

If your phone has a document scanner, use it and save the letter as a PDF. A scanner straightens the page and evens out the light, so more words are read. Otherwise take a photo of each page, in good light and from straight above.

1. In Files, open **Upload** and choose **Add paperwork**. On a phone, open **Add**.
2. Select **Choose photos or a PDF**. On a phone, the same button offers the camera where the browser or the app allows it. An older version of Hub on an iPhone offers photos and files only.
3. Check the order of the pages. Move a page with the arrows, or remove it.
4. Change the name if you like. Stube proposes `Letter` and today's date.
5. Look at the folder and the line below it, which says who can see what is in there. Select **Choose another folder** to change it. Stube remembers your choice on this device.
6. Select **Add letter**.

Stube proposes the folder **Paperwork** in your own Home, which only you can see, and makes it with your first letter. If you share that folder later, you share every letter in it.

A letter has at most 30 pages and 100 MiB. A PDF is added on its own and stays exactly as it is.

## What happens to your photos

The PDF is made on your device. It holds the pictures and nothing else that the camera wrote: no place, no camera, no date. Your photos stay where they are on your phone. Delete them there if you no longer need them.

A picture that your browser cannot show is named and left out, and the other pages stay.

## Find it again

Type a word from the letter in Search. The server reads new letters in the background, usually within a few minutes. The file's **Details** say whether it was read. [Find a PDF or letter by the words inside it](files-search.md#scanned-pdfs) says what is read and how to turn it off.

Clear print is read well, also from a photo with a shadow or taken at a slight angle. Handwriting, small or faint print and crumpled pages are read badly or not at all. The letter is always found by its name.

## Who can read it

The people who can see the folder can read the letter. So can whoever runs your server, because the server needs readable text to search it. This includes the backups.

If the person who runs the server must not read a bill, use **Private bills** in Files instead. It locks the bill on your computer with a key that only you have. The server cannot search such a bill, and nobody can open it without the key.

<!-- contributors -->

The words that are read from a straight, a shaded and a skewed photo are checked with `cargo test -p stube-files --test scan_text real_photographed -- --ignored`, inside the server image. All 31 longer words of the synthetic letter are read from each.

The picture uses synthetic data. To render it again, run this from the repository root:

```sh
make web
GUIDE_SHOTS="$PWD/docs/images" \
  pnpm exec vitest run --project module-host-page-e2e guide-pictures -t paper-letters
```

<!-- /contributors -->
