# Proposal

## Why

A family searches `Nebenkostenabrechnung`, a policy number or the name on a letter and finds nothing, although the word is printed in a PDF they own: Files finds a PDF by its name only. Plain text and JSON files are already found by their words (the first 256 KiB). Households keep their bills, contracts, manuals and school letters as PDFs, so the words inside them are what a person remembers.

## What Changes

Two PRs, commit scope `files`. The move of the sandbox client into the helper crate `stube-sandbox` (PR 1, no behaviour change) is already proposed as #1944 and needs no requirement.

- **A person can find a PDF by its text.** The text layer of a managed PDF becomes words of its `files/file` search document. A result shows the file name and the matching sentence (the snippet the core already builds from the body). Same launcher, Files search and MCP `core_search` as today.
- **Which files:** `application/pdf`, managed origin, 1 byte to 100 MiB, whose content starts with `%PDF-`. Text up to 256 KiB is indexed (the first part of a longer document). A scan (no text layer), a password-protected, a damaged or an over-limit PDF keeps its name words and is not retried.
- **How the text is read:** only by `pdftotext` (Debian `poppler-utils`, added to `deploy/image/runtime-packages.txt`) inside the existing sandbox launcher: Landlock, seccomp, memory, CPU, time and output limits, killed process group. A new stage `pdf-text` in `stube-photos-sandbox`; no PDF parser in the server process; no outside service; no setup step.
- **Where the text lives:** a new table `m_files.content_text` keyed by `(household_id, blob_hash)` under the same forced row-level security as every Files table: status, extractor version and text. The search document reads it; a reindex never runs poppler.
- **How it runs:** one recurring per-household job `files.pdf-text` (20 files or 30 s per run, one extraction at a time on the server, below uploads and thumbnails). It serves new uploads, edits, the existing backlog and a raised extractor version, all at that pace, and resumes after a restart.
- **Docs and counts:** the guide says what is found and what is not (scans, protected PDFs, very long documents); an instance-level counter by status says how many documents are scans, and the `no-text` rows are exactly what a later scan reader will pick up.
- REST endpoints and MCP tools: none added. Standard: none applies (PDF text extraction has no protocol); the PDF format is ISO 32000.

## Capabilities

### New Capabilities

- `files-search-pdf-text`: PDF words in Files search.

## Impact

- **Who benefits:** a household member looking for a bill, contract or letter by what it says.
- **Smallest outcome:** a PDF with the unique word `Zaunpfosten` inside is found by it, with its sentence, by its owner and by someone it is shared with, and by nobody else.
- **Owner:** the `files` module and one helper crate (`stube-sandbox`); a stage in the sandbox launcher; one Debian package; no core change.
- **Cost:** about 40 min of CPU for 5,000 typical PDFs (estimate, measured in PR 2), 150 to 250 MB of database for them (estimate, measured in PR 2); the 256 KiB cap bounds the worst case.

## Known limits

Scanned documents are not read (no OCR): they are found by name. A PDF longer than about 100 pages is found by its first part. After an edit the old words go at once and the new ones arrive within about a minute. On a host without Landlock the sandbox refuses and PDFs stay name-only, as photo thumbnails would.

## Non-goals

- OCR, Office documents, e-mail and archives; external-mount files; a screen listing documents without text (the count is only a counter today); semantic search over document text; storing the text outside the database.
