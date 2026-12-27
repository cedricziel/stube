# Find a PDF by the words inside it

Search in Stube Files finds a PDF by its name and by the words in its text. Type a word from a letter, a bill or a manual in Search or in **Launcher** (**Ctrl+K** or **Command+K**) and the file appears under the usual results, with a short sentence around the match.

All sample content in this guide is synthetic.

## What is read

The server reads a PDF in the background after you upload or change it, so a new file is found by its name at once and by its words a little later, usually within a minute or two. A big backlog, such as the first run on an existing library, takes longer: the server reads up to 20 files a minute and pauses when its working space is nearly full.

- Only the text layer is read. The words are what a PDF viewer would let you select and copy.
- A word split at the end of a line, such as `Nebenkosten-` followed by `abrechnung`, is found as `Nebenkostenabrechnung` and also by `Nebenkosten` and `abrechnung`.
- Umlauts and other accented letters are found as you type them.
- Only the first 200 pages of a PDF are read, and only the first 256 KiB of its text is kept. Anything past that is not found.
- A PDF over 100 MiB is not read.

## What is not read

- **Scans and photographs of paper.** A PDF that only holds pictures has no text layer, so only its name is searched. Reading scans is a separate, later change.
- **Protected PDFs.** A PDF that needs a password to open is not read, and Stube never asks for the password.
- **Files that only end in `.pdf`.** The server reads a file only when its first bytes say it is a PDF. A renamed text file, an encrypted file or any other content is left alone, and it is not reported as an error.
- **Other documents.** Word, Excel and OpenDocument files are not read yet.

A file the reader could not make sense of (a damaged PDF, a crash of the reader) is not read again until it changes. A file that could not be read from storage, for example while a disk or mount was away, or that kept the reader from starting, is tried again after about an hour, behind the files that were never tried. Every such file stays findable by name.

## Who finds it

The words follow the file's access. Whoever can see the file finds it; a person who cannot see it finds nothing, not even a hint that a match exists. Ending a share hides the file and its sentence from that person at once. Another household's copy of an identical file is never found through yours.

## What it costs

The words are stored next to the file, at most 256 KiB per distinct PDF and only once for identical copies. They are not counted in your household's storage figure. They are deleted with the last file that holds them. Search never writes your query anywhere, and the server's log never holds a document's text or name.

## Keeping the server safe

The server hands each PDF to the `pdftotext` program from `poppler-utils`, inside the same sandbox that decodes photos: no network, a read-only view of the file, a temporary folder for the output, and limits on time (30 seconds), memory and output size. One PDF is read at a time on the whole server, and reading never holds up the decoding of a photo or a video. A PDF that crashes or exceeds its limits is stopped and marked unreadable.

The `stube_files_pdf_text_total{status}` counter on the metrics listener counts the files read by outcome: `text`, `no-text` (scans), `protected`, `not-pdf` (the content is not a PDF, whatever the name says), `too-big` (a read that hit its time, memory or output limit), `failed` and `later` (to be tried again). A PDF over 100 MiB is never given to the reader, so it is not counted at all. The counter carries no household label.

To turn this off, remove `poppler-utils` or the sandbox launcher from the image; the job pauses and says so once in the log. Search by name keeps working.

Check the behaviour with `cargo test -p stube-files --test pdf_text`. Against the real launcher and `pdftotext` the same file also has ignored tests: `cargo test -p stube-files --test pdf_text -- --ignored` inside the server image.

## Going back to an older version

An older version of Stube does not read the words of a PDF, and it refuses to start on a database that a newer version has already changed. The way back is the copy that an update makes before it changes the database, restored as the guide describes and followed by the older image: see [Going back to an older version](operations/backup.md#going-back-to-an-older-version). Files and photos in that copy are as they were, and every PDF is found by its name. Its words are found again once you update to a version with this feature and the server has read the PDFs again.
