# Design

## Context

`files-search-pdf-text` runs `pdftotext` in the sandbox launcher (`stube-photos-sandbox`: Landlock, seccomp, memory, CPU, time and output limits) and stores one row per household and content hash in `m_files.content_text`. An image-only PDF gets the status `no-text`. A PDF that needs a password gets `protected`, and content that does not start with `%PDF-`, such as an age-encrypted file named `.pdf`, gets `not-pdf`. The `no-text` rows are the work list of this change.

The import of private bills recognizes text in the browser (`tesseract.js-core` 6.1.2 with English data). That path stays as it is: the server never receives the picture or the words.

## D1: Tesseract from Debian, in the existing sandbox

|                                  | A. Tesseract, Debian packages               | B. PP-OCRv5 mobile (ONNX)                                 | C. OCRmyPDF                                 |
| -------------------------------- | ------------------------------------------- | --------------------------------------------------------- | ------------------------------------------- |
| Where it runs                    | Existing launcher                           | `stube-ml` worker, or a new helper                        | A Python program beside the server          |
| Accuracy, 12 pages, some crooked | 88% of words, 100% after straightening (D3) | 100% on 12 other crooked and noisy pages                  | Same engine as A                            |
| Added size                       | 61 MiB installed, 18 MB download            | Models 12.7 MB, plus ONNX Runtime if the worker is absent | A plus Python and Ghostscript, not measured |
| Peak memory                      | 90 to 180 MB                                | 700 to 900 MB in the RapidOCR trial, not tuned            | Not measured                                |
| Licence                          | Apache-2.0, Leptonica BSD-style             | Apache-2.0                                                | MPL-2.0, plus Ghostscript                   |
| Upkeep                           | Debian updates, one launcher stage          | Our own text-line detection and decoding in Rust          | A second runtime and its packages           |
| Untrusted files                  | Confined by the launcher                    | The worker has no such confinement                        | Many programs to confine                    |

**Choose A.** It fits the memory of a small server, needs no second service and adds no parser to the server process. B reads crooked pages better without help, but the repository builds no `stube-ml` image today, the worker is optional, and the code around the models would be ours to maintain. D3 removes the accuracy gap on the measured pages. C writes a new PDF, which this change does not need. The Rust engine `ocrs` was dropped earlier: its own documentation calls it an early preview for the Latin alphabet "eg. English".

The reader is behind the same kind of trait as `Extract`, so a later change can replace the engine and raise the version.

### What was measured

The Debian trixie packages (`tesseract-ocr` 5.5.0-1+b1, `tesseract-ocr-deu` 1:4.1.0-2, `poppler-utils` 25.03.0) ran on synthetic A4 letters (a German bill with a table, a German letter, an English statement), on one thread of a Ryzen 5 9600X, each program with a 512 MiB address-space limit. The score is the share of distinct printed words of four or more letters found in the output.

- One page takes about 0.1 s to render and 0.7 to 1.2 s to read, with 35 MB and 90 to 110 MB of memory. A page of random noise took 2 s and 178 MB.
- German data alone read all three clean pages completely, the English one included. German and English together missed `überweisen` and `Zählernummer`. **Use `deu` alone.** English data alone lost the words with umlauts.
- Pages scanned sideways or upside down were read, with automatic orientation (`--psm 1`). Without it an upside-down page gave nothing.
- Noise alone did no harm. Crooked pages lost whole paragraphs: 2.5 degrees left 42% and 36% of the words of two letters.
- The larger `tessdata_best` data did not fix a crooked page and took about twice as long, so Debian's `tessdata_fast` stays.

Not measured: real scanners and paper, a small server's processor, ARM, and Tesseract inside the launcher's Landlock and seccomp rules. Group 1 proves the last one in the decoder tests before anything depends on it.

### Packages

`tesseract-ocr` and `tesseract-ocr-deu` join `deploy/image/runtime-packages.txt`. Beside the present packages they install `libtesseract5`, `libleptonica6`, `libicu76` (36 MiB, the largest part), `libgif7`, and the English and orientation data, which Debian makes mandatory.

### Known vulnerabilities

On 2026-12-27 Debian listed 14 open Tesseract issues for trixie, all marked minor. Twelve need a crafted language data file, one a crafted adaptation file with the old engine, and one PAGE XML output of Hebrew or Arabic. Stube passes only Debian's own language data, never one from a user, and asks for plain text. The picture is the untrusted part, and the sandbox contains it.

## D2: From a file to its words

1. Take a content with a `no-text` row, a live managed file and no current `scan_text` row. A file is live when neither it nor a folder above it is in the trash. Newest files first, those never tried before those tried again.
2. Copy it to scratch as the PDF reader does, sharing its code. An encrypted copy ends here as `protected`: no program is given it.
3. For each page, run two sandboxed programs:
   - Stage `page-image`: `pdftoppm -q -gray -scale-to 3508 -f N -l N -singlefile`. The longest side is 3508 pixels (A4 at 300 dpi) whatever page size the file claims, so a page is at most about 12 MB.
   - Stage `page-text`: `tesseract <page> stdout -l deu --psm 1 --dpi 300`. The input is the grey bitmap Stube just rendered, checked for its `P5` header first. Tesseract never opens the original file.
4. Exit code 99 of `pdftoppm` means that the page is past the end.
5. Clean and join the text with the existing `clean`, cut at 256 KiB, store it and enqueue `files.index` for the live files with that hash.

The launcher clears the environment, so it sets `OMP_THREAD_LIMIT=1` for `page-text`. Both runs use `quiet`: no text, file name or program message reaches a log, event, trace or error.

| Limit    | Value                        | When it is reached                            |
| -------- | ---------------------------- | --------------------------------------------- |
| Pages    | 30                           | `partial`, the first 30 are searchable        |
| One page | 20 s to render, 60 s to read | That page is skipped, the file ends `partial` |
| One file | 5 min                        | `partial` with the pages read so far          |
| Memory   | 512 MiB for each program     | That page is skipped                          |
| Text     | 256 KiB                      | Cut, as for text PDFs                         |
| File     | 100 MiB                      | Not selected, as today                        |

A file where no page could be read is `failed`.

## D3: Straighten crooked pages

Between the two stages the launcher itself, already confined, estimates the angle of the text lines on a page reduced to a quarter and rotates the bitmap when it is off by 0.2 degrees or more, up to 7 degrees. It needs no image library: the bitmap is plain grey bytes. In a prototype this estimated 12 pages between -4 and 2.5 degrees to within 0.2 degrees and raised the average from 88% to 100% of the words, with no loss on straight pages.

The launcher does this at the end of the `page-image` stage, when `pdftoppm` succeeded, and rewrites the bitmap in the output directory; a bitmap it cannot parse is left for the reader to refuse, and a failure here counts against the page, never as a missing sandbox. It measures the rows of the print, and the columns for a page scanned on its side, and turns a page only when the lines become at least 5% sharper, so blank, black, noisy and pictured pages stay as they are. The turned page gets a canvas that keeps its corners, so a turned bitmap is at most about 15 MB.

This is its own task group. It raises `READER_VERSION`, so scans read before it are read again and keep their words until then.

## D4: Storage and the search revision

A new table under forced row-level security, by a schema-only migration with the next free Files number (15 today):

`m_files.scan_text(household_id uuid, blob_hash bytea, status text, reader_version smallint, step integer, text text, read_at timestamptz, retry_after timestamptz, PRIMARY KEY (household_id, blob_hash))`

`status` is `read`, `partial`, `no-words`, `protected`, `failed`, `later` or `off`. Text is present only with `read` and `partial`. A separate table keeps the versions of the two readers independent: raising one does not redo the other.

The core replaces a search document only by a higher revision, and today a node version has room for 16. Erasing words must also win, and a household may switch more than once. So `step` rises by one whenever the stored text changes or is erased, and a node version gets room for 1,024 revisions: `version * 1024 + extractor version (0 without a text layer) + step`, with removals at 1,023, the top of the range. Every new revision is above every old one of the same node, so no reindex is needed. The row stays while a live file holds the hash, so `step` never falls back.

The room is bounded on both sides:

- **Large versions:** after a restore, a node version is at least the time in microseconds, about 1.8e15 today. Times 1,024 that is 1.8e18, below the `i64` limit of 9.2e18 until the year 2255. The arithmetic is checked: an overflow is an error, never a saturated or wrapped revision, because two equal revisions would leave erased words in search.
- **Many changes:** the extractor version is at most 15 and `step` at most 1,007, so no document reaches the removal revision. The last step is reserved for erasing: new text is stored only while `step` is at most 1,005 before it. After that, about 500 switches of one unchanged file, its text stays erased and it is found by name until its content changes. Erasing always works.

**Rollback:** the migration only adds a table. An older binary refuses a database with an unknown migration, so the way back is the backup made before the update, restored with the previous image, as for migration 13. The text is derived and is read again after the next update.

No CloudEvent is added, and no event carries text. Files keeps its present subscriptions. The `Module` trait, `ModuleCtx`, the WIT mapping and all contract versions stay the same. On disk the scan stays the plain PDF it was; the text is a rebuildable cache and not part of an export.

## D5: Pace, retries and restarts

The recurring job `files.scan-text` runs per household every minute in its own queue `files-scan`, at priority -1. A run starts new files for 45 s and finishes the one it is on. A process-wide gate lets one page be read at a time on the server, whatever the number of households. The gate is separate from the one for text PDFs, so a long scan never delays them.

A run takes the gate for one page at a time and gives it back, and waiting runs are served in the order they asked. So a household with nothing to read never holds it, and the slow scans of one household delay another by a page, not by a file. A run waits at most five minutes for a page, then leaves the file to a later run. The five minutes of a file count its pages, not the waiting. One run at a time reads the scans of a household.

- **Existing scans** are the first backlog, newest first, with no action by anyone. At 1.3 s a page, 1,000 one-page scans take about 25 minutes on the measured processor. Expect several times that on a small server.
- **Retry:** a file that storage cannot give waits one hour (`later`). Short scratch space or a missing sandbox pauses the job for 15 minutes. `failed`, `partial` and `no-words` are final until the content or `READER_VERSION` changes.
- **Restart:** an interrupted file starts again from its first page, which costs at most five minutes of work. A shutdown stores nothing for the file in hand, also while it looks for a page past the limit.
- **Engine missing:** the job logs once that reading scans is unavailable and idles. Search by name goes on.

The counter `stube_files_scan_text_total{status}` has no household label.

## D6: Who sees it, and when it goes away

The words go only into the file's own search document. The core checks `view` for each query and builds the sentence in that request, so ending a share hides both at once. No route returns the stored text. `household-paperwork` D6 derives at most three short values from it, sender, date and amount, for people who may change the file.

| What happens                         | The recognized text                                                           |
| ------------------------------------ | ----------------------------------------------------------------------------- |
| Share ended                          | Hidden from that person at the next search                                    |
| New version                          | The old words leave with the new search document, the old row at the next run |
| Rename or move                       | Kept                                                                          |
| File or a folder above it to trash   | Out of search at once, the row at the next run. Read again after a restore    |
| Same scan in another household       | Read and stored there separately                                              |
| Files data deleted for the household | Deleted with every Files table                                                |
| Reading turned off                   | Erased within minutes, see D7                                                 |

**Backups** contain the table, like all of the database. Stube does not encrypt a backup, so its storage must be encrypted, as the backup guide already says. Turning reading off does not change older backups; their text goes when they expire. Restoring one brings the text back, and the job erases it again if the restored setting is off.

**Encrypted files:** neither reader gives an encrypted PDF to a program, also one that opens without a password, as a PDF with only an owner password does. Stube recognizes it by the name `/Encrypt`, which every encrypted PDF carries in its trailer, and records it as `protected`. A PDF that only quotes that name is treated the same. The text PDF reader raises its extractor version to 2, so files it read before are checked again and encrypted ones lose their words. `protected` and `not-pdf` are never selected. Private bills are saved as `.age` files and are not PDFs at all.

## D7: The household switch

`read_scans` (boolean, default `true`) joins the Files household settings. The existing route needs `manage` on the household. Files shows the switch **Read scans** to household owners and admins in the folder tools, on the web and in Hub, through the same call. Other members do not see it, and their request is refused.

When it is off, the job reads nothing new and erases stored text in batches of 200 rows (`off`, empty text, next `step`), one transaction per batch, enqueueing the index job for each. One run goes on until no row is left; a shutdown stops it between batches, and the next run goes on. Erasing needs no sandbox, so it also runs while reading is paused or the programs are missing. Turned on again, the files count as never read.

A module reads its settings in a transaction of their own, so a result cannot be stored and the setting checked in one. The setting is checked before a result is stored and again right after. A switch that lands in between erases at once, and every later run erases anything left.

An index job for words that changed while the file did not is never merged into a waiting job: that job may read the old words before the change is committed, and then nothing would ask again.

The job's schedule arrives in the same change as the erasing, so no build reads scans without being able to erase their words.

No MCP tool changes module settings today, for any module, and this change does not add one. An agent sees the effect as `scan_text: "off"`.

## D8: What a person sees

`scan_text` appears on a live managed PDF that has no text layer, and is left out for every other file:

| Value      | Details says                                      |
| ---------- | ------------------------------------------------- |
| `waiting`  | Waiting to be read                                |
| `read`     | Read. Search finds its words                      |
| `partial`  | Partly read. Search finds the words of some pages |
| `no-words` | No words found                                    |
| `failed`   | Could not be read. Search finds it by name        |
| `off`      | Not read. Reading scans is off                    |

`waiting` covers a file with no row and one to be tried again, also after a newer reader or after the household turned reading on again. Words found by an older reader stay `read` or `partial` meanwhile. When the setting is off, the answer is `off` even before the erasing is done. A file whose steps are used up (D4) and that has no words is `failed`: nothing reads it again.

A file whose encryption was noticed only before its pages were read (`protected` in `scan_text`) has no `scan_text`: it is not a scan to the person, and no reader takes it.

A share link's bearer gets no `scan_text`. `off` and `waiting` describe how the household runs its server, which a link must not tell.

It is set by the folder listing and `POST /nodes/stat` in one query for the page, like `child_count`. `GET /nodes/{id}` leaves it out: that answer carries an `ETag` made from the node version, and the status changes without a new version. A folder that is already open shows the new status after its next refresh.

## Risks

- **Everything readable by default.** The user approved the direction; the switch, its erasing and the guide make it reversible.
- **Upgrade load.** One core stays busy until the backlog is done. The lower priority orders jobs only, it does not limit the processor.
- **Few test pages.** Three letters with artificial defects are not real paper. Group 2 records results for a wider synthetic set, and people should try their own scans before anyone promises accuracy.
