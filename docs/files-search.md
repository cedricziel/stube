---
description: Search the text of PDFs, scanned pages and office documents.
slug: search-pdfs
---

# Find a document by the words inside it

Search in Stube Files finds a PDF by its name and by the words in its text, including the printed words on a scanned page. It finds letters, spreadsheets and presentations from an office program the same way. Type a word from a letter, a bill or a manual in Search or in **Launcher** (**Ctrl+K** or **Command+K**) and the file appears under the usual results, with a short sentence around the match.

![A search for insurance finds Letter 2026-11.pdf by a sentence inside it](images/files/search.png)

All sample content in this guide is synthetic.

## What is read

The server reads a PDF or office document in the background after you upload or change it, so a new file is found by its name at once and by its words a little later, usually within a minute or two. A big backlog, such as the first run on an existing library, takes longer: the server reads up to 20 files a minute and pauses when its working space is nearly full.

- Only the text layer is read this way. The words are what a PDF viewer would let you select and copy. A PDF without any is a scan, see [Scanned PDFs](#scanned-pdfs).
- A word split at the end of a line, such as `Nebenkosten-` followed by `abrechnung`, is found as `Nebenkostenabrechnung` and also by `Nebenkosten` and `abrechnung`.
- Umlauts and other accented letters are found as you type them.
- Only the first 200 pages of a PDF are read, and only the first 256 KiB of its text is kept. Anything past that is not found.
- A PDF over 100 MiB is not read.

## Office documents

The server reads letters (DOCX, ODT), spreadsheets (XLSX, ODS) and presentations (PPTX, ODP). This needs no setup, and documents that are already in Files are read after the update.

- Only the first 256 KiB of the words in a document are kept. Anything past that is not found.
- A document over 50 MiB is not read, and one document gets 10 seconds.
- Words in a picture, header or footer, a comment, the notes to a slide, a hidden slide or a hidden sheet are not found. Words in hidden rows and columns are.
- A number in an XLSX file is found as it is stored: type `84.2` for a cell that shows `84,20 €`. A date is found as `2026-12-29`. In an ODS file, both are found as the sheet shows them.
- A document with a password is found by its name only.

## Scanned PDFs

A scan is a PDF that holds pictures of paper and no text layer. The server renders its pages and recognizes the printed words with [Tesseract](https://github.com/tesseract-ocr/tesseract). This is on for every household. A scan is found by its name at once and by its words later. The server reads one scan at a time, so an existing library takes a while: newest files first.

- German and English print is read. A page that lies sideways or upside down is turned first, and a crooked one of up to 7 degrees is straightened.
- Only the first 30 pages of a scan are read. One file gets 5 minutes, and only the first 256 KiB of its text is kept.
- Only PDFs are read. A photo or a `.jpg` of a letter is found by its name. **Add paperwork** makes a PDF from photos, see [Keep a paper letter](paper-letters.md). There you can also save the sender, date and amount of any file and find it by them.
- A PDF with any text layer counts as text, so a scan with a typed cover page is found by the cover page only.
- Recognition makes mistakes. Small or faint print, stamps over text, handwriting and old German typefaces (Fraktur) are read badly or not at all. If a word is not found, try another one from the page.

To see whether a scan was read, select it and open **Details**. The line **Scan** says one of these:

| Details says | What it means |
| ------------ | ------------- |
| Waiting to be read | The server has not read it yet, or will try again. |
| Read. Search finds its words | Every page within the limits was read. |
| Partly read. Search finds the words of some pages | A page could not be read, or the scan is over a limit. |
| No words found | The pages were read and hold no print. |
| Could not be read. Search finds it by name | No page could be read. It is not tried again until the file changes. |
| Not read. Reading scans is off | A household owner or admin turned reading off. |

Only a scan has this line, and only people who can see the file see it. It changes when the folder is loaded again. A folder that you opened through a view link does not show it.

Nothing leaves your server. The pages are read by programs in the server image, inside the sandbox described under [Keeping the server safe](#keeping-the-server-safe).

The two programs add about 61 MiB to the server image. Reading takes one page at a time on one processor core, mostly a second or two a page, and up to about 180 MB of memory while it works. It waits its turn behind other background work and pauses when the working space is nearly full.

A household owner or admin turns reading off with **Read scans** in Files, on the web or in Hub: open **Upload**, or **More** in a narrow window, choose **Read scans** and use the switch. A program does the same by sending `{"read_scans": false}` to `/api/v1/settings/files/household` with the `PATCH` method. No further scan is read, and the words already read from scans are erased and leave search within minutes. The scans stay findable by name. Turning reading on again reads them anew. Backups made earlier still hold the words until they expire.

The `stube_files_scan_text_total{status}` counter on the metrics listener counts the scans by outcome: `read`, `partial` (more pages or text than the limits), `no-words`, `protected` (encrypted), `failed`, `later` (to be tried again) and `off` (erased). The counter carries no household label.

## What is not read

- **Photographs of paper.** Only PDFs are read, so a picture of a letter is found by its name. Add it with [**Add paperwork**](paper-letters.md) instead.
- **Protected PDFs.** An encrypted PDF is never read, even if it opens without a password, for example one that only restricts printing or copying. A PDF that needs a password is not read either, and Stube never asks for it. That holds for scans too, and the file is found by its name. Words that an earlier version of Stube read from such a file are removed after the update.
- **Files that only end in `.pdf`, `.docx` or the like.** The server reads a file only when its first bytes fit. A renamed text file, an encrypted file or any other content is left alone, and it is not reported as an error.
- **Older office documents.** Older DOC, XLS and PPT files are found by their names only.

A file the reader could not make sense of (a damaged PDF or office document, a crash of the reader) is not read again until it changes. A file that could not be read from storage, for example while a disk or mount was away, or that kept the reader from starting, is tried again after about an hour, behind the files that were never tried. Every such file stays findable by name.

## Who finds it

The words follow the file's access, whether they came from a PDF, a scan or an office document. Whoever can see the file finds it; a person who cannot see it finds nothing, not even a hint that a match exists. Ending a share hides the file and its sentence from that person at once. Another household's copy of an identical file is never found through yours.

## What it costs

The words are stored next to the file, at most 256 KiB of them per distinct file and only once for identical copies. They are not counted in your household's storage figure. Once no file outside the trash holds them, because the last one was deleted, moved to the trash on its own or with its folder, or got new content, the server deletes them in the background, up to 200 a minute. A file restored from the trash is read again. Search never writes your query anywhere, and the server's log never holds a document's text or name.

## Keeping the server safe

The server hands each PDF to the `pdftotext` program from `poppler-utils`, inside the same sandbox that decodes photos: no network, a read-only view of the file, a temporary folder for the output, and limits on time (30 seconds), memory and output size. One PDF is read at a time on the whole server, and reading never holds up the decoding of a photo or a video. A PDF that crashes or exceeds its limits is stopped and marked unreadable.

An office document goes to `stube-document-text`, a small program of Stube, in the same sandbox and the same queue. It gets 10 seconds and 256 MiB of memory, runs no macro and loads nothing that the document links to. One that unpacks to far more than its size is stopped.

The `stube_files_pdf_text_total{status}` counter on the metrics listener counts the PDFs and office documents read by outcome: `text`, `no-text` (scans and empty documents), `protected`, `not-pdf` (the content is not a PDF, whatever the name says), `too-big` (a read that hit its time, memory or output limit), `failed` and `later` (to be tried again). For a file named as an office document, `not-pdf` means that it is none either. A PDF over 100 MiB is never given to the reader, so it is not counted at all. Neither is an office document over 50 MiB. The counter carries no household label.

A scanned page goes through `pdftoppm` and then `tesseract` in the same sandbox, with 20 seconds to render a page, 60 seconds to read it and 512 MiB of memory for each program.

To stop all new reading on the whole server, remove the sandbox launcher from the image. Removing `poppler-utils` stops only the reading of PDFs and scans, `tesseract-ocr` only that of scans, and `stube-document-text` only that of office documents. The server then says so once in the log. Words that were read already stay searchable, and search by name keeps working.

<!-- contributors -->

Check the behaviour with `cargo test -p stube -p stube-files --test pdf_text --test scan_text --test files_office_search`. Against the real launcher, `pdftotext`, `pdftoppm`, `tesseract` and `stube-document-text` the same files also have ignored tests: add `-- --ignored` inside the server image.

<!-- /contributors -->

## Going back to an older version

An older version of Stube does not read the words of a PDF, and it refuses to start on a database that a newer version has already changed. The way back is the copy that an update makes before it changes the database, restored as the guide describes and followed by the older image: see [Going back to an older version](operations/backup.md#going-back-to-an-older-version). Files and photos in that copy are as they were, and every PDF is found by its name. Its words are found again once you update to a version with this feature and the server has read the PDFs again. The same holds for the words of office documents.

<!-- contributors -->

The picture uses synthetic data. To render it again, run this from the repository root:

```sh
make web
GUIDE_SHOTS="$PWD/docs/images" \
  pnpm exec vitest run --project module-host-page-e2e guide-pictures
```

<!-- /contributors -->
