# Proposal

## Why

A family scans a bill or a contract to a PDF and later searches a word printed on it. Files finds nothing, because a scan holds only pictures: `files-search-pdf-text` records it as `no-text` and it stays findable by name only. The household agreed that its own server may read such scans, keep the recognized text and use it for search, for people who can open the file and nobody else (#1831, #1613).

## What Changes

- **A person finds a scan by a printed word.** Files recognizes the text of a managed PDF without a text layer and adds it to the file's search document, with the matching sentence in the result. The existing search in REST, MCP, web and Hub returns it.
- **Recognition runs on the household's server.** Tesseract from Debian, with German data that also reads English, runs inside the existing sandbox launcher. No new service, no download at run time, nothing sent elsewhere.
- **Gentle.** One page at a time on one processor core, below other jobs. Existing scans are read in the background without any setup.
- **A household can turn it off.** A household admin switches **Read scans** off in Files, and the recognized text is erased.
- **A person sees what happened.** Details says whether a scan was read, is waiting, could not be read or is not read because reading is off.
- **Encrypted files stay unreadable.** Only files the PDF reader already recorded as `no-text` are read. Encrypted bills and password-protected PDFs never are.

REST: no new route. `scan_text` is added to the items of `GET /api/files/v1/folders/{id}/children` and `POST /api/files/v1/nodes/stat`, and `read_scans` to the Files household settings (`GET /api/v1/settings/files`, `PATCH /api/v1/settings/files/household`). MCP: no new tool. `files_list` returns `scan_text`, and `core_search` finds the words. Entry points: Search and Details in Files on the web and in Hub, which shows the same Files window.

Standard: none covers recognized text for search. The setting uses JSON Merge Patch (RFC 7396) and errors use RFC 9457, as today.

## Capabilities

### New Capabilities

- `files-search-scans`: finding a scanned PDF by its printed words, its reading status, and the household switch.

## Impact

- **Who benefits:** a household member looking for a scanned letter, bill or contract by what it says.
- **Smallest outcome (groups 1 and 2):** a one-page synthetic scan with the printed word `Zaunpfosten` is found by that word by its owner and a sharee, and by nobody else.
- **Owner:** the `files` module, plus two stages in the sandbox launcher. No core or SDK change.
- **Cost:** about 61 MiB more in the server image (18 MB to download) and up to about 180 MB of memory while a page is read. See the design for the measurements.

## Known limits

- Photos of paper saved as JPEG or HEIC are not read, only PDFs.
- A PDF with any text layer counts as text, so a scan with a typed cover page is found by the cover page only.
- Handwriting, Fraktur and languages other than German and English are not supported.
- Recognition makes mistakes. A misread word is not found, and a sentence in a result can contain one.
- Only the first 30 pages are read.

## Non-goals

Correcting recognized text, showing or exporting it, writing a text layer into the file, extracting amounts or due dates, files on external mounts, semantic search, and any change to private bills.
