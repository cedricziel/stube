# Proposal

## Why

A household keeps photos from phones, PDFs, letters, spreadsheets and recordings in Files. Many of them only say "This file can't be shown here. Download it to open it." A photo taken with an iPhone does not open in the web viewer, although the list already shows a small preview of it. Inside Hub, a PDF or a letter needs a download, a folder choice and another app. People need to look at a file where they found it before they rely on Files every day ([#1834](https://github.com/cedricziel/stube/issues/1834)).

## What Changes

Who benefits: every signed-in member who opens a file. The smallest usable outcome is group 1: an iPhone photo, a CSV or a JSON file opens in the browser and in Hub. The proof is a folder of synthetic household files, each opened on the web and in Hub.

- **Web and Hub:** iPhone photos (HEIC) open as a picture, first small, then sharp. Tables, code and other plain text open as text. A recording the browser cannot play says so and offers the download.
- **Web and Hub:** Files draws the pages of a PDF itself, the same in every browser and in Hub.
- **Hub on iPhone, iPad and Mac:** **Open** shows office documents and other types the device knows in the system's own viewer, from a private temporary copy.
- **Web:** the text of word-processor files, spreadsheets and presentations can be read. The layout is not reproduced.
- **Lists:** PDFs show their first page and videos a picture.
- **Guests:** nothing changes for a share link in groups 1 to 9. Group 10 adds HEIC pictures for guests, which is approved, after group 4.

### What a household has

"Text" means the source text. "Icon" and "small picture" describe lists. The Hub column is iPhone, iPad and Mac today, which run the same web viewer.

| Files | Web today | Hub today | Share link today | What it should do |
| --- | --- | --- | --- | --- |
| JPEG, PNG, GIF, WebP, AVIF | opens, small picture | opens | opens, up to 64 MB; icon | stay |
| HEIC and HEIF photos | download, small picture | download | download | open as a picture (1, 4); guests (10) |
| PDF | opens where the browser has a PDF viewer; icon | download: the page allows no frames | download | opens (1); first page in lists (8) |
| Word processor: DOCX, ODT | download | download | download | system viewer in Hub (2, 3); text on the web (5, 6) |
| Spreadsheet: XLSX, ODS | download | download | download | system viewer in Hub (2, 3); tables on the web (7) |
| Presentation: PPTX, ODP | download | download | download | system viewer in Hub (2, 3); text on the web (7) |
| Older DOC, XLS, PPT, and RTF | download | download | download | system viewer in Hub; download on the web |
| CSV and TSV | download | download | download | text (1), then a table (7) |
| Plain text | opens | opens | opens | stay |
| Markdown | text | text | text | formatted: `notes-daily-use` |
| Code, JSON, YAML, logs, settings files | mostly download | mostly download | mostly download | text (1) |
| Calendar (ICS) and contact (VCF) files | download | download | download | text (1); import belongs to Calendar and Contacts |
| MP4 and MOV video, MP3, M4A, WAV, FLAC | plays what the browser can decode; video has an icon | same | same, streamed where the page can | stay; picture in lists (9) |
| AVI, MKV, WMV and other formats a browser cannot decode | "could not be loaded" | same | same or download | say it cannot be played and offer the download (1) |
| Camera RAW and TIFF | download | download | download | system viewer in Hub if the device shows it (2, 3); download on the web |
| SVG and HTML | download | download | download | stay: they can carry scripts |
| Archives (ZIP, 7Z, RAR) | download | download | download | stay |
| E-books (EPUB, MOBI) | download | download | download | stay: a reading app keeps the place |

Files on a mounted disk could not be read when this was written; `files` task 24.3 opens them the same way.

## REST and MCP

| Method | Path | MCP |
| --- | --- | --- |
| GET | `/api/files/v1/files/{id}/thumbnail?size=large` | none: a picture for a screen, under the exemption the route already documents |
| GET | `/api/files/v1/files/{id}/text` | `files_read_text` |

They follow HTTP semantics (RFC 9110) and RFC 9457 problems. Office Open XML (ISO/IEC 29500), OpenDocument (ISO/IEC 26300) and CSV (RFC 4180) are the formats read.

Everything belongs to the Files module except the larger picture and the list pictures. Those extend the core's thumbnail service, which Files and Photos already share.

## Non-goals

- The exact layout of office documents in the browser, and editing them.
- Any outside service, and a converter program in the server image. See design D3.
- Finding documents by their words: `household-paperwork` group 5 plans it.
- Converting videos, opening archives, and reading e-books in Files.
- A system viewer in Hub on Android. It keeps **Download**.
- New file types for guests other than HEIC and HEIF (group 10).

## Capabilities

### New Capabilities

- `files-known-types`: how Files opens each kind of file, on the web and in Hub.

### Modified Capabilities

None archived. The groups that change an agreed rule amend its open change in the same pull request: `files` ("Open with"), `shared-thumbnails` (types, sizes, guests) and `mobile-apps` (what the host offers a page).

## Impact

Files web and server, the core thumbnail service and `stube-sdk` (module contract, additive), `@stube/sdk` and `stube_module` (web contract to the next free minor, 1.7.0 today, additive), Hub's iOS and macOS runners, a small reader program in the server image. No migration.
