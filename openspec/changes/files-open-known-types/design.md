# Design

## D1. The page decides by name and type, and refuses the rest

A file's stored type comes from the client that uploaded it or from its name. Some are misleading: `.ts` is stored as a video type, and some computers send CSV as a spreadsheet type. So the viewer looks at the extension first for text formats and at the type otherwise. An unknown type is still never read.

Browsers report a format they cannot decode and a server they cannot reach with the same error. The viewer then asks the content route for one byte: an answer means the format is the problem, anything else offers a retry.

Text is put on the page as text, never as markup, up to the existing limit of 1 MiB. SVG and HTML stay downloads. A drawn SVG could not run a script, but its address could be opened as a page of its own, and few households keep SVG files.

Everything new in groups 1 to 9 applies to signed-in members only. The share page keeps its rules.

## D2. Hub: the system's viewer

This is for office files, RTF and other types that Files does not show itself. PDFs open in Files (D8).

Apple documents its previewer for office documents, RTF, PDF, images, text and CSV on iPhone and iPad ([QLPreviewController](https://developer.apple.com/documentation/quicklook/qlpreviewcontroller)) and offers the same function on the Mac ([QLPreviewPanel](https://developer.apple.com/documentation/quicklookui/qlpreviewpanel)).

The page calls an optional `ctx.objects.preview(id)`. As with `ctx.objects.save`, it passes a global id and nothing else. The host resolves the object, reads the content with the person's session into a new private cache directory, opens the viewer and deletes the directory when the viewer closes, the person signs out or the household changes. A leftover from a crash is deleted at the next start.

The host, not the page, holds the list of types. It leaves out HTML, SVG and web archives, which may run scripts. OpenDocument, RAW and TIFF are listed only after a check on the simulator shows them. Everything else answers `unsupported` and the page offers **Download**. Editing in the viewer is off, so nobody believes a drawing on the copy was saved.

The file page shows **Open** and its size instead of starting by itself, because the whole file is downloaded first.

This parses an untrusted file on the person's own device, in the system's viewer, as opening a download does today. The rule that files are parsed only in the sandbox is about the server.

## D3. Office documents on the web: the text, not the layout

| | System viewer in Hub | Conversion on the server | Reading the text only |
| --- | --- | --- | --- |
| Fidelity | high; it is the device's own | good, fonts may differ | words, headings, lists and cells |
| Where it works | iPhone, iPad and Mac | everywhere | everywhere |
| Image size | none | about 253 MB installed for letters alone, 323 MB with spreadsheets and presentations (95 MB to download), on top of about 720 MB of system packages | a few MB |
| Memory | on the device | reports range from [140 to 250 MB](https://docs.stirlingpdf.com/Configuration/Operations/LibreOffice-Parallel-Processing/) to [600 MB](https://ask.libreoffice.org/t/excessive-memory-usage-command-line-linux/38450) for one document | at most 256 MB by limit |
| Licence | the system's | MPL-2.0, compatible | our own code, MIT libraries already used |
| Security | the system's updates | a very large parser: its [advisory page](https://www.libreoffice.org/security/) listed 53 entries numbered 2026 when read on 28 December 2026 | a small Rust parser of two file structures |
| Upkeep | one native call on each platform | follow each advisory and rebuild the image; it also needs a profile directory and more open files than the sandbox allows | our own, covered by tests |

The sizes were computed on 28 December 2026 from the Debian trixie amd64 package index: the packages `libreoffice-writer-nogui`, `-calc-nogui` and `-impress-nogui` (25.2.3-2+deb13u9) with their required dependencies, less those the image installs already. Recommended packages and fonts are not counted.

**Decision** (approved on 28 December 2026): the system viewer in Hub and the text on the web. A family reads a letter or checks a number that way, and the original is one click away. Conversion adds almost half of today's system packages and a parser with frequent advisories for one gain, the layout in a browser. It can be added later behind the same button if a household misses it.

Libraries that draw such documents in the browser were left out: they would parse an untrusted file inside the signed-in page, outside the sandbox.

## D4. The reader

A small program, `stube-document-text`, runs through the existing launcher like the PDF text tool. It opens the ZIP container, reads only the named document parts and writes JSON: headings, paragraphs, list items and tables. It resolves no link, loads no picture, runs no macro and refuses a document type declaration in the XML. It shows stored cell values and computes no formula.

A table in a letter is read row by row, because school and club letters put dates in tables. Headers, footers, notes and the numbers of a numbered list are left out. A heading is found through the name of its style, so a letter from a program in another language keeps its headings.

A sheet is a heading with its name and a table, so the answer needs no new form and the viewer for letters can show it. The title of a slide is a heading as well. Empty cells keep the columns in place; empty rows, and what is empty at the end of a row, are left out. Hidden sheets, hidden slides and the notes to a slide are left out, because the person who shares a file often does not know that they are there.

An XLSX file stores a date as a count of days. The reader shows it as `2026-12-29`, a time as `14:30` and a share as `7%`, by the format of the cell. Other numbers are shown as stored, with up to 15 digits. ODS files hold the shown text, which is used. Hidden rows and columns stay in, because a filter hides rows that belong to the table.

On the web a sheet is the shared `Table` without sorting, because the order is the writer's. The first row is its head when it has a word for every column; otherwise the columns are named A, B, C. A page draws at most 20,000 cells and says when a file has more. A CSV file is read in the page, since it is only split into text: the separator is the one that gives most of the first rows the same width. A file that is not valid UTF-8 is read as Windows-1252, or as UTF-16 when it starts with that mark. A quote out of place, or fewer than two columns, means that the file is shown as its source.

The program is found beside the launcher, where the image puts it, or at `[modules.files] document_text_path`.

Limits: files up to 50 MB, 10,000 entries, 64 MB unpacked, 256 MiB of address space, 10 seconds and 1 MiB of output. Longer documents are cut and say so.

The route checks `view` on every request, as the content route does, and then runs the reader. One document is read at a time on the server; another request waits its turn with `202`, `Retry-After` and `{"waiting": true}`, as previews do. The tool answers the same object, because it has no status code. The result is not stored, so there is no table, no cleanup and nothing extra to protect. When the caller leaves, the program is stopped.

| Case | Answer |
| --- | --- |
| Not visible, or a share link | `404` `urn:stube:problem:not-found` |
| A type without a reader, a protected or broken file, a file over a limit, no reader installed | `404` `urn:stube:problem:files:no-text` |
| No room for scratch files | `507` `urn:stube:problem:insufficient-storage` |

Search needs the words of the same files. Group 5 here builds the reader, and [`household-paperwork`](../household-paperwork/design.md) group 5 (design D7) runs it in the job that reads PDFs. There is one reader.

## D5. Larger pictures

`core.thumbnails` is already unique by file, content and size, so a second size of 2048 pixels needs no migration. `stube-sdk` gains `request_sized`, which takes the size, beside `request`, which goes on answering the small preview. One more argument on `request` would break every caller, so the module contract grows by a minor version, 1.34, and the WIT interface by one function. A large picture may use up to 4 MiB; the other limits and the waiting line stay. The first page of a PDF is still drawn at 1024 pixels, because the viewer shows the PDF itself. Photos goes on offering the small size only.

Going back to an earlier version while a large picture still waits makes it at 512 pixels in the large one's place. It stays small until the file's content changes.

Measured on 29 December 2026 with the image's `vips` 8.16.1 and libheif 1.23.6, the service's arguments and its limit of 1 GiB of address space, but outside the sandbox, on a busy computer with 8 cores. Six HEIC and HEIF files come from the public [metadata-extractor test images](https://github.com/drewnoakes/metadata-extractor-images), the other four from Wikimedia Commons. Time is CPU time, memory is the most in use, and each pair is 512, then 2048 pixels.

| Picture | Time (s) | Memory (MB) | Size (KB) |
| --- | --- | --- | --- |
| HEIC, 4032 × 3024 | 0.4, 0.6 | 83, 98 | 27, 274 |
| HEIC, 3024 × 4032 | 0.4, 0.5 | 79, 87 | 16, 90 |
| HEIC, 3024 × 4032, rich in detail | 1.0, 1.2 | 85, 113 | 46, 1034 |
| HEIC, 3024 × 4032 | 0.6, 0.8 | 81, 98 | 53, 564 |
| HEIC, 4000 × 1848, a plain wall | 0.3, 0.4 | 65, 71 | under 1, 48 |
| HEIF of a camera, 7008 × 4672, 10 bits | fails | fails | fails |
| PNG, 5609 × 3597 | 0.5, 0.6 | 44, 51 | 23, 313 |
| JPEG, 7850 × 5233 | 0.2, 0.4 | 46, 84 | 29, 221 |
| JPEG, 8670 × 9552, 74 MB | 0.5, 0.9 | 94, 132 | 67, 747 |
| JPEG, 22524 × 7200 | 0.3, 0.4 | 57, 73 | 11, 113 |

The limits stay. The slowest case tried, the last picture as a PNG of 273 MB, took 2.2 seconds of the 120 allowed. Colour noise of 2048 by 2048 pixels, the hardest picture to compress, came to 2.2 of the 4 MiB.

Two pictures fail in both sizes, so the large one changes nothing for them: the camera's HEIF, and the last picture as a progressive JPEG. Both run out of the 1 GiB of address space, and the viewer offers the download. The HEIF used only 560 MB of memory; the rest was address space that the memory allocator reserves for each thread. With `MALLOC_ARENA_MAX=2`, which a separate fix adds to the launcher, it gets both pictures, of 36 and 280 KB. The progressive JPEG stays a known limit.

## D6. PDFs and videos in lists

The core's decoder gets two more recipes: the first page through `pdftoppm`, and one frame through `ffmpeg`. Both programs are in the image and run confined today. Their result goes through the existing `vips` step, so size, format and removal of metadata stay in one place. An older server answers `no-preview` and the icon stays.

A first page can show private content in a list. It is visible only to people who can open the file.

## D7. Guests

Guests can open the content of a shared file, so a picture of it tells them nothing new. The reason to offer HEIC to them is that a relative without an Apple device cannot see such a photo after downloading it either. Group 10 lets a view link ask for the large picture of a file below the link. Requests without an account share a limit of 50 waiting pictures across all households, so guests cannot fill the line. The request over the limit gets the same `202` as one that waits, which does not reveal that others are waiting.

The large picture is served of a HEIC or HEIF photo only; other photos show in every browser as they are. The small one is served of every photo: JPEG, PNG, WebP, GIF, AVIF, HEIC and HEIF. PDFs, videos and any other type stay `404` for a link. Group 11 changed this on 1 January 2027: before, the small previews were `404` too. The list of the share page shows them to rows in view.

For a small picture the first bytes must be those of one of these formats, and the checks below against a PDF or a video hold as well. A JPEG from a phone can say its size only after the 64 KiB, so the job looks for the size in the first 4 MiB, as it does for members, and decodes nothing without one or over the pixel limit.

A file that does not exist is refused before its access is checked. Measured on 1 January 2027, the refusal of a file outside the link took 6.7 ms and that of no file 5.7 ms (median of 850 each), which tells them apart. This route therefore answers a refusal to a guest after 50 ms or a multiple of it.

Small pictures may take 30 of the 50 waiting places for guests. A long list then never keeps another guest from a photo they opened.

Measured on 1 January 2027 with a shared folder of 1,000 JPEGs of 12 megapixels, a phone window of 390 by 844 with 14 rows in view, and the server on a desktop computer that other work kept busy. Times are until every picture in view is there.

| Step | Time (s) |
| --- | --- |
| Opening the folder | 7.8, 10.3 and 16.0 |
| The end of the list, after 9 s of fast scrolling through all of it | 20.4 and 8.9 |
| Back at the top | 0.1 and 0.3 |
| A new place by a jump, the computer calmer | 6.4, 7.0 and 8.1 |
| A new place after 11 fast steps, the computer calmer | 6.0, 6.1, 6.1 and 7.0 |

Scrolling fast through all of it asked for about 980 pictures per guest, because every row was in view for a moment. Four guests on one link made up to 3,551 requests in 6 s. In one run the server answered 500 and nobody had a picture after a minute: each request for a small picture held one database connection while it waited for a second from the same pool of 10, so ten at once blocked each other until they timed out. The server needs a change of its own for that. In another run it took 29 s, some requests got a 429, and a member's ordinary request took up to 5.9 s. The list therefore asks for a picture only once its row has been in view for 150 ms. Four guests then made 173 requests while scrolling and had every picture in view after 7.3 to 10.5 s, and the member waited 0.4 s at most. With the computer busy it took them 21 to 24 s, and the member 1.2 s. Ten guests who opened the folder at once still ran into the server's timeouts, before they scrolled.

Rows out of view are never asked for. A member's own picture took 0.9 to 1.6 s with no guest there and 0.6 to 1.7 s while the guest scrolled. Requests of rows that have left do not hold up the ones in view on a calm computer, so the order of the line stays. The 20.4 s came up once and is not explained. Most of the 6 s is the page's own waiting: it asks for 12 pictures at a time and again after 3 s, so 14 rows take two turns.

The stored type can be a guess from the file's name, so the content decides. After the link's `view` check, and before a finished picture is given or a new one is queued, the core reads the first 64 KiB. It goes on only when every brand in them is one of a still HEIC or HEIF photo, the size of the picture is known, and the job would draw no page of a PDF and no frame of a video. A file that also names a brand of a video, or one the core does not know, counts as no photo. The job for a guest asks the same function again before it starts a program. A refusal looks like that of any other type, `404` `urn:stube:problem:not-found`, and leaves nothing on the row, which members share. A photo whose boxes do not fit into 64 KiB stays a download for guests; members still see it.

A guest's picture has its own job kind, `core.thumbnails.render-guest`, with a lower priority, because the priority belongs to the kind. A member's picture therefore goes before the waiting pictures of guests, also on a server with one household. Guests still get their turn: the queue is fair between the two. When a member asks for a picture that waits for a guest, the same job moves to the members' line, so it is still made once.

An earlier version does not know the kind. After going back, up to 50 photos that waited for guests stay pending, also for a member who opens one: the viewer says "Preparing the picture…" and **Download** saves the original. They are made after the next update. Without one, an operator hands them to the kind the earlier version knows, as the database's administrator:

```sql
UPDATE core.jobs SET kind = 'core.thumbnails.render', priority = 0
WHERE kind = 'core.thumbnails.render-guest' AND state IN ('scheduled', 'pending');
```

This was approved on 28 December 2026. Because it touches the share page's rules, group 10 starts after group 4 and once its rules are agreed with the work on the share page. PDFs and active content stay downloads.

## D8. PDFs: Files draws the pages

Group 1 first framed the PDF as a `blob:` for the browser's own viewer. That showed nothing in daily use outside Chromium ([#2317](https://github.com/cedricziel/stube/issues/2317)), and the page that hosts Files in Hub allows no frames at all. The cause outside Chromium is not proven. A likely one is that the framed document inherits the policy of the page.

**Decision:** Files draws the pages with [PDF.js](https://github.com/mozilla/pdf.js) (`pdfjs-dist` 6.5.438, Apache-2.0), in every browser and in Hub. It needs no app build. `frame-src` is `'none'` again for every document, and no other rule of the policy changes.

D3 keeps libraries that parse office documents out of the signed-in page. A PDF is different: the library reads it in a worker, which has no page and no session of its own, and the page gets drawing steps, text and rectangles.

| Risk | Answer |
| --- | --- |
| Scripts, forms, actions, attachments | The library's scripting part is not in the bundle, and XFA forms and page editing are removed when it is built. Files never asks for actions or attachments. A form shows what is filled in, as a picture. |
| Evaluated code | None. The build also removes the step that turns a function in a PDF into a WebAssembly program. The two fixed WebAssembly decoders, for scans in JBIG2 and JPEG 2000, run in the worker, as text recognition does. |
| Links | Only `http`, `https`, `mailto` and `tel`, by the rules for notes. Files shows where a link leads and asks first. Links inside the document do nothing. |
| Requests | Files reads the PDF through the content route. The document causes no request. |
| A file made to keep the reader busy | The worker ends after 20 seconds for opening or for one page, and when the preview closes. Pages are drawn in a second worker, because one shape of many pieces takes seconds and nothing can interrupt it: 190,000 pieces took 2.5 seconds here and more than 5 on a slower machine. Even a worker that is told to end finishes the shape first, so a page with more than 600,000 numbers in one shape is not drawn. For a filled shape or a clip the limit is 150,000, which is 50,000 straight pieces: at 100,000 pieces WebKit took 15.6 seconds to fill a shape and then left the paper empty without an error. Where a browser cannot draw in a worker, the limit is 100,000. A page of more than 1,000,000 drawing steps is not drawn either: nine million took the page of the browser to 1.5 to 3.3 GB. The tiles of patterns and the letters of Type 3 fonts hold steps of their own. All of them together may have 100,000 steps on a page, and at most 1,000,000 of these run while it is drawn; their shapes have the same limits. `pdf.limits.ts` counts them, and the build makes PDF.js ask it. At most 10,000 pieces of text for each page can be selected. |
| Memory | Up to 64 MB for a file, as before, and 5,000 pages. Only pages near the view are drawn, with 24 million pixels together, and pages out of view are freed. |

The build changes lines of PDF.js and stops when a new version reads differently, so an update cannot bring the removed parts back unseen. Advisories for `pdfjs-dist` count for this bundle.

The bundle limit was 8 MiB for all files of Files when this was built, and is 16 MiB since. Character maps for common Chinese, Japanese and Korean encodings are included. Rare ones and the UTF-8 and UTF-32 ones are not, and text that needs them stays empty. Fonts a PDF only names come from the device, except the two symbol fonts, which are included. ICC colour profiles are not applied.

Files up to the limit are read whole. Reading by ranges would show the first page of a large file sooner and can follow if people miss it.

## Data, events and portability

No new table, migration or event. Originals are never changed. Large pictures and list pictures are derived, are not exported and can be made again. Going back means starting the previous image; the extra rows are harmless to it.

## Contracts

| Contract | Change |
| --- | --- |
| `@stube/sdk` and `WEB_CONTRACT_VERSION` | 1.5.0 to the next free minor, 1.7.0 today, optional `objects.preview` |
| `stube-sdk` module contract | minor (1.34), `request_sized` for a thumbnail |

Take the next free number if another change lands first.

## Work next door

- #2445 and #2449 (large recordings on share links) are merged. Groups 1 and 6 build on their `Viewer.svelte` and leave streaming alone.
- Another thread may change how large files are saved from a share link, including the **Download** button. No group here changes that button or `web/shell/src/share`.
- `notes-daily-use` also changes `Viewer.svelte`. Whichever lands second rebases.

## Risks

- Apple says its list of supported types can change between system releases. The page falls back to **Download**.
- PDF.js draws PDFs in Chromium in the tests. Safari, an iPhone and Firefox are checked by hand with `pdf-check.ts` (task 1.6).
- A PDF can unpack to much more memory than its size before the time limit ends it. A phone may then reload the page.
- People may take the text of a document for the whole document. The page says "Text only. Download the file for its layout and pictures."
