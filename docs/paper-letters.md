---
description: Photograph a paper letter and find it again by any printed word, its sender, date or amount.
slug: paper-letters
---

# Keep a paper letter

**Add paperwork** in Stube Files turns the photos of a letter into one PDF and keeps it in a folder you choose. A little later, Search finds the letter by the words printed on it. If you write down the sender, date and amount, Search finds it by them too. It works the same on the web and in Stube Hub.

![A letter of two pages, ready to be added to Home / Paperwork on a phone](images/files/add-paperwork-phone.png)

All sample content in this guide is synthetic.

## Add a letter

If your phone has a document scanner, use it and save the letter as a PDF. A scanner straightens the page and evens out the light, so more words are read. Otherwise take a photo of each page, in good light and from straight above.

1. In Files, open **Upload** and choose **Add paperwork**. On a phone, open **Add**.
2. Select **Choose photos or a PDF**. On a phone, the same button offers the camera where the browser or the app allows it. An older version of Hub on an iPhone offers photos and files only.
3. Check the order of the pages. Move a page with the arrows, or remove it.
4. Change the name if you like. Stube proposes `Letter` and today's date.
5. Fill in **Sender**, **Date on it** and **Amount** if you like. All three are optional, see [Sender, date and amount](#sender-date-and-amount).
6. Look at the folder and the line below it, which says who can see what is in there. Select **Choose another folder** to change it. Stube remembers your choice on this device.
7. Select **Add letter**.

Stube proposes the folder **Paperwork** in your own Home, which only you can see, and makes it with your first letter. If you share that folder later, you share every letter in it.

A letter has at most 30 pages and 100 MiB. A PDF is added on its own and stays exactly as it is.

## Sender, date and amount

You can add these to any file later, not only to a letter. Select the file, open **Details** and select **Add sender, date and amount**, or **Edit** when it has some. You need the right to change the file.

- Write an amount as you are used to: `84,20`, `84.20` or `1.234,50`. When an amount could be read in two ways, the form shows how it was read before you save.
- Put a minus sign in front of the amount of a credit note.
- Once Stube has read the letter, the empty form is filled with what it found, and each field says **Suggested**. Check them, correct them or clear them. Nothing is stored until you select **Save**. Stube suggests nothing in **Add paperwork**, because it reads a letter only after it was added, and nothing once a value is saved.
- If someone else changed the file meanwhile, the form shows what it says now and keeps what you typed.
- **Remove from paperwork** clears all three. The file stays. Select **Undo** right after it to bring them back. Once you close the details, they cannot be brought back.
- If a letter was saved but its sender, date and amount were not, the message says so. Select **Try again** in it, or add them in **Details** at any time. In the apps the message has no button.

The values belong to the file in Stube and are not written into the PDF. They stay when you rename, move or share the file. A copy starts without them.

## What happens to your photos

The PDF is made on your device. It holds the pictures and nothing else that the camera wrote: no place, no camera, no date. Your photos stay where they are on your phone. Delete them there if you no longer need them.

A picture that your browser cannot show is named and left out, and the other pages stay.

## Find it again

Type a word from the letter in Search. A sender, date or amount that you saved is found as well, usually within seconds: `Stadtwerke`, `2026-11-03` or `03.11.2026`, `84,20` or `84.20`. Search for a credit note without the minus sign, because Search reads a minus as "without this word". The server reads new letters in the background, usually within a few minutes. The file's **Details** say whether it was read. [Find a document by the words inside it](files-search.md#scanned-pdfs) says what is read and how to turn it off.

Clear print is read well, also from a photo with a shadow or taken at a slight angle. Handwriting, small or faint print and crumpled pages are read badly or not at all. The letter is always found by its name.

## See all your paperwork

Select **Paperwork** at the side of Files. On a phone, open **More** in Files. You see every letter and bill that you can open, whatever folder it is in, with its sender, date and amount.

![The paperwork of 2026 on a phone, the newest letter first](images/files/paperwork-list-phone.png)

- Choose a **Year** to see only the letters of that year, sorted by the date on them. Letters without a date are under **All years**.
- Type in **Search paperwork** to find a sender, an amount or words in a letter. The list then holds the 200 best matches at most.
- Select a name to open the letter, or the folder beside it to see the letter in its folder. There you can change its values in **Details**.
- Select **Without details** to see only the letters that have no sender, date and amount yet. It is there only while you have such letters.

  ![Three scanned letters without sender, date and amount, each with Add details](images/files/paperwork-without-details.png)

- Select **Add details** beside such a letter to fill them in. Stube suggests what it found in the letter. **Show the letter** lets you check it when it is a PDF or a picture. Open an office document from the list instead. Nothing is saved until you select **Save**, or **Save and next** to go on with the next letter.

  ![A scanned letter on a phone, above the suggested sender, date and amount](images/files/paperwork-details-phone.png)

- To take a file out of the list, open its **Details**, select **Edit** and then **Remove from paperwork**.

**Download list** saves what the list shows as a table (`.csv`) that you can open in a spreadsheet: name, folder, sender, date, amount, currency and a link to the file. The amounts are written in the language of Stube: `84.20` with commas between the columns in English, `84,20` with semicolons in German. If the numbers look wrong in your spreadsheet, open the file again and choose the language you use in Stube in the import window. The table is a copy: it does not change later, and anyone you send it to can read it.

In a browser, **Download list** downloads the file as usual. In Stube Hub on an iPhone or Android, open **Paperwork**, select **Download list**, then choose where to save the `.csv` file in the system dialog. Hub on a Mac and older versions of Hub cannot save the table; open Files in a browser there.

## Who can read it

The people who can see the folder can read the letter, with its sender, date and amount. Someone who opens it through a share link sees the letter without these. So can whoever runs your server, because the server needs readable text to search it. This includes the backups.

If the person who runs the server must not read a bill, use **Private bills** in Files instead. It locks the bill on your computer with a key that only you have. The server cannot search such a bill, and nobody can open it without the key.

<!-- contributors -->

The words that are read from a straight, a shaded and a skewed photo are checked with `cargo test -p stube-files --test scan_text real_photographed -- --ignored`, inside the server image. All 31 longer words of the synthetic letter are read from each.

The pictures use synthetic data. To render them again, run this from the repository root:

```sh
make web
GUIDE_SHOTS="$PWD/docs/images" \
  pnpm exec vitest run --project module-host-page-e2e guide-pictures -t paper-letters
```

<!-- /contributors -->
