# Design

## D1. The page decides by name and type, and refuses the rest

A file's stored type comes from the client that uploaded it or from its name. Some are misleading: `.ts` is stored as a video type, and some computers send CSV as a spreadsheet type. So the viewer looks at the extension first for text formats and at the type otherwise. An unknown type is still never read.

Browsers report a format they cannot decode and a server they cannot reach with the same error. The viewer then asks the content route for one byte: an answer means the format is the problem, anything else offers a retry.

Text is put on the page as text, never as markup, up to the existing limit of 1 MiB. SVG and HTML stay downloads. A drawn SVG could not run a script, but its address could be opened as a page of its own, and few households keep SVG files.

Everything new in groups 1 to 9 applies to signed-in members only. The share page keeps its rules.

## D2. Hub: the system's viewer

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

A small program, `stube-document-text`, runs through the existing launcher like the PDF text tool. It opens the ZIP container, reads only the named document parts and writes JSON: headings, paragraphs and list items, or sheets with rows of cells. It resolves no link, loads no picture, runs no macro and refuses a document type declaration in the XML. It shows stored cell values and computes no formula.

Limits: files up to 50 MB, 10,000 entries, 64 MB unpacked, 256 MiB of address space, 10 seconds and 1 MiB of output. Longer documents are cut and say so.

The route checks `view` on every request, as the content route does, and then runs the reader. One document is read at a time on the server; another request waits its turn with `202` and `Retry-After`, as previews do. The result is not stored, so there is no table, no cleanup and nothing extra to protect. When the caller leaves, the program is stopped.

| Case | Answer |
| --- | --- |
| Not visible, or a share link | `404` `urn:stube:problem:not-found` |
| A type without a reader, a protected or broken file, a file over a limit, no reader installed | `404` `urn:stube:problem:files:no-text` |
| No room for scratch files | `507` `urn:stube:problem:insufficient-storage` |

Search needs the words of the same files. Group 5 here builds the reader, and [`household-paperwork`](../household-paperwork/design.md) group 5 (design D7) runs it in the job that reads PDFs. There is one reader.

## D5. Larger pictures

`core.thumbnails` is already unique by file, content and size, so a second size of 2048 pixels needs no migration. `stube-sdk` gains `request_sized`, which takes the size, beside `request`, which goes on answering the small preview. One more argument on `request` would break every caller, so the module contract grows by a minor version, 1.30, and the WIT interface by one function. A large picture may use up to 4 MiB; the other limits and the waiting line stay. The first page of a PDF is still drawn at 1024 pixels, because the viewer shows the PDF itself. Photos goes on offering the small size only.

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

Guests can open the content of a shared file, so a picture of it tells them nothing new. The reason to offer HEIC to them is that a relative without an Apple device cannot see such a photo after downloading it either. Group 10 lets a view link ask for the large picture of a file below the link. Requests without an account share a limit of 50 waiting pictures, so guests cannot fill the line.

This was approved on 28 December 2026. Because it touches the share page's rules, group 10 starts after group 4 and once its rules are agreed with the work on the share page. PDFs and active content stay downloads.

## Data, events and portability

No new table, migration or event. Originals are never changed. Large pictures and list pictures are derived, are not exported and can be made again. Going back means starting the previous image; the extra rows are harmless to it.

## Contracts

| Contract | Change |
| --- | --- |
| `@stube/sdk` and `WEB_CONTRACT_VERSION` | 1.5.0 to 1.6.0, optional `objects.preview` |
| `stube-sdk` module contract | minor (1.30), `request_sized` for a thumbnail |

Take the next free number if another change lands first.

## Work next door

- #2445 and #2449 (large recordings on share links) are merged. Groups 1 and 6 build on their `Viewer.svelte` and leave streaming alone.
- Another thread may change how large files are saved from a share link, including the **Download** button. No group here changes that button or `web/shell/src/share`.
- `notes-daily-use` also changes `Viewer.svelte`. Whichever lands second rebases.

## Risks

- Apple says its list of supported types can change between system releases. The page falls back to **Download**.
- On an iPhone, older reports say a framed PDF shows only its first page. This is not verified on current systems. Task 1.4 checks it and offers the download if it is still true.
- People may take the text of a document for the whole document. The page says "Text only. Download the file for its layout and pictures."
