---
description: Picture previews and opening files in place.
slug: file-previews
---

# Pictures and previews in Files

A folder in the web app shows a small preview in place of the icon for your pictures (JPEG, PNG, WebP, GIF, AVIF and HEIC), the first page of your PDFs and a picture from your videos, in the list and, larger, in the grid. A small icon at the corner of each preview still tells you what kind of file it is.

![The folder Summer trip as a grid: three pictures, one of them from an iPhone, show a large preview with a picture icon at its corner, a video shows a picture with a video icon, a PDF shows its first page with a PDF icon, a note keeps its icon](images/files/previews.png)

A preview is made when a file first comes into view, so the icon stays for a moment on new files. Some keep their icon: files in mounted folders, pictures, PDFs and videos the server cannot read, pictures and PDFs that are too large, PDFs with a password, and other documents.

Only people who can view a file see its preview. People who open a view link see previews of pictures only; PDFs and videos keep their icon there.

## Open a file

Open a file to look at it without saving it first. **Download** saves the original.

![An iPhone photo open in Files, with its name, its size and Download above it](images/files/open-photo.png)

| File | What you see |
| --- | --- |
| Photos and pictures, also HEIC from an iPhone | The picture. A HEIC photo opens as a copy of up to 2048 pixels on its longer side, sharp enough to read a sign; the first time it can take a moment. |
| CSV and TSV files up to 1 MiB | A table. **Source** shows the text as it is stored. |
| JSON, YAML, code, logs, settings, calendar (ICS) and contact (VCF) files up to 1 MiB | The text as it is stored. Nothing in it runs. |
| Audio and video | A player. If the browser can't play the format, Files says so and offers the download. |
| PDF up to 64 MB | The pages, on the web and in Stube Hub. See [Read a PDF](#read-a-pdf). |
| Letters (DOCX, ODT) and presentations (PPTX, ODP) up to 50 MB | The text, without pictures and page layout. |
| Spreadsheets (XLSX, ODS) up to 50 MB | Each sheet as a table of its values. |
| SVG, HTML, older office files (DOC, XLS, PPT), archives and other files | **Download** only. |

People who open a view link see common pictures, HEIC photos from an iPhone, plain text, notes and recordings. They download everything else, PDFs included. A HEIC photo opens as the same copy you see, which holds no place or other details from the original, so a relative without an Apple device can look at it too. **Download** still saves the original with everything in it.

![An iPhone photo open on the page behind a view link, on a phone, with its name and Download above it](images/files/shared-photo-phone.png)

![The same photo opened from the shared folder Summer trip on a computer, with a Back arrow before its name](images/files/shared-photo.png)

## Read a PDF

Open a PDF, or select it and press **Space**, to read its pages under each other. **Space** or **Escape** closes it again.

![The PDF Ferry tickets open in Files: its first page fits the window, and below it are the page number and the zoom](images/files/read-pdf.png)

- The page fits the width. Use **−** and **+** to zoom, or those keys. The percentage between them, or the **0** key, fits the page again.
- You can select and copy text. A scan is a picture, so it has no text to select.
- A link asks first and shows where it leads. Links to another place in the same PDF do nothing.
- Nothing in a PDF runs, and you can't fill in a form. Download the file for that.

Files says so when a PDF is damaged, needs a password, is too large or takes too long. **Download** always gives you the original.

## Read a letter

Open a DOCX or ODT file to read its words without another program: headings, paragraphs, lists and tables, in the order of the letter.

![The letter School trip open in Files: a note that only the text is shown, two headings, a list of things to bring and a table with two dates](images/files/read-letter.png)

Pictures, page layout, headers, footers, footnotes and the numbers of numbered lists are missing. **Download** saves the original with all of it. If a letter is too long to show in full, Files says so at the top and where the text ends.

Files loads nothing a letter names and runs nothing in it. A web address in a letter is plain text. A letter that needs a password, or that Files can't read, offers **Download** only.

## Read a presentation

Open a PPTX or ODP file to read the words on its slides, in their order. The title of a slide is a heading. Pictures, the notes to a slide and hidden slides are left out.

## Check a number in a table

Open an XLSX or ODS file to see each sheet under its name as a table.

![The spreadsheet Household 2027 open in Files: a note that only values are shown, a table of monthly costs and a table of yearly costs](images/files/read-spreadsheet.png)

- Files shows the values the file was saved with. It computes no formula and shows no chart.
- In an XLSX file, a number shows as it is stored: `84.2` for a cell that shows `84,20 €`. A date shows as `2026-12-29`.
- Hidden sheets are left out. Hidden rows and columns are shown.
- If the first row names every column, it is the head of the table. Otherwise the columns are called A, B, C and so on. Empty rows are left out.
- A long file shows its first rows, and Files says so at the top and at the end.
- On a phone, each row is a list of its values.

A CSV or TSV file opens as a table too. Files finds out whether commas, semicolons or tabs separate the values. If it can't read the file as a table, it shows the text as it is stored. Umlauts are right in files from older programs too, which often don't save in UTF-8.

Nothing in a table runs, and a web address in it is plain text.

## Read a note

Open a Markdown file of up to 1 MiB to read it in Files, with its headings, lists, checkboxes and tables. **Source** shows the text as typed. A larger note offers **Download** only.

![The note Moving house open in Files: a heading, a list with two ticked boxes, a small table and a link](images/files/read-note.png)

Another person may have written the note, so Files keeps it to text:

- A link opens outside the note. When you only read, Files shows where it leads behind its words, such as "booking (vans.example)". Where you can write, the address shows when the mouse rests on the link or the cursor is in it, and **Open** beside it follows the link. If the words name another address than the real one, the real one always shows.
- A picture from the internet is not loaded, because loading it would tell its owner when you read the note. It shows as a link.
- HTML in a note shows as typed, and nothing in it runs.
- A block of properties at the top shows as plain text.

If you may edit the note, its page is where you write. Click or tap anywhere in the text and type; the signs of the Markdown show only where the cursor is. Tick or clear a box with a click or a tap. Files saves by itself a few seconds after you stop typing, and when you leave the note or switch to another app. The line with the name says **Saving…**, **Saved** or **Not saved**. Every save stays under the versions of the file. People who may only view the note read it and see which boxes are ticked.

![The note on a phone while someone writes in it: the line with the name says Saved, and Source, Share and Download sit below it](images/files/note-phone.png)

If someone else changes other lines of the note while you write, Files puts both changes together. If you both changed the same place, their text stays, and yours goes on in a separate file beside it. If you can add no file there, as with a note shared with you on its own, your text stays on the page and **Save a copy in my Home** puts it in the folder **Notes** in your Home.

If a save does not go through, your text stays on the page and Files says why. Without a connection, or without enough storage space, it tries again by itself. **Save note** tries again at once. Files asks before you leave the note without your text.

![The question Leave without saving? on a phone: there is not enough storage space, with the buttons Keep editing and Leave without saving](images/files/note-leave.png)

If you may share the note, **Share** lets you choose who can view or edit it. To write without a connection for longer, open the note with **Edit note** in the list of files, as in [Take directions offline](offline-directions.md).

A note that is nested very deeply or has very many parts shows as its source.

People who open a view link read the note formatted too, and **Source** shows them the text as typed. They can't tick a box or change anything. A link to another file works for them only if that file is in the folder you shared. Any other link to a file is plain text, and pictures in the note show as their description.

<!-- contributors -->

The pictures use synthetic data. To render them again, run this from the repository root:

```sh
make web
GUIDE_SHOTS="$PWD/docs/images" \
  pnpm exec vitest run --project module-host-page-e2e guide-pictures
```

To check PDFs in another browser, start a page with synthetic files and the policies of the web app and Hub, then open the addresses it prints. It needs `make web` and nothing else:

```sh
node clients/packages/stube_module/web/e2e/pdf-check.ts
```

<!-- /contributors -->
