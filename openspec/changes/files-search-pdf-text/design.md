# Design

## D1: Text per household and content hash, one table

`m_files.content_text(household_id uuid, blob_hash bytea(32), status text, extractor_version smallint, text text, extracted_at timestamptz, PRIMARY KEY (household_id, blob_hash))`, a schema-only migration with the same row-level security as every Files table (`household_id` under forced RLS; the `stube-db` invariant check fails a module table without it). `status` is one of `text`, `no-text`, `protected`, `too-big`, `failed`, `not-pdf`. Nothing is shared across households: no global cache, no lookup by hash alone, and a household that holds a file another household also holds extracts it itself, at the same cost, so nothing observable about the other household follows (not a result, not a timing, not a count).

- Content addressing inside a household: two copies of a PDF, a rename and a move share one row; an edit has a new hash and so a new row. Rollback: restore the pre-upgrade backup and the previous binary (the table is derived; dropping it loses nothing but time).
- The row is rebuilt by the job whenever it is missing or `extractor_version` is below the code's. Backups: it is an ordinary table of the database and travels with the normal database backup; a restore without it (an older backup) rebuilds it by itself at the same gentle pace.
- Sweep: the job deletes rows no live (`trashed_at IS NULL`) managed node holds the hash of, in batches; module purge drops the table (the purge test that wants a row in every Files table is extended).

## D2: Reading an untrusted file

1. Select: managed, live, `media_type = 'application/pdf'`, `size` between 1 byte and 100 MiB, hash without a current row (a partial index on media type keeps the idle check to one cheap query per household).
2. Stream the blob (read through `ctx.blobs()` in the job's scope, the way text files are read today) into a private scratch file; read the first bytes. **Not starting with `%PDF-`: status `not-pdf`, nothing logged, no failure.** This is what keeps an end-to-end encrypted or age-encrypted file (the private bill scans of `private-bill-scan` are ciphertext) that merely carries a `.pdf` name from ever reaching the extractor or being reported as failed.
3. Run `pdftotext -q -raw -nopgbrk -enc UTF-8 -l 200 <input> -` through the sandbox stage `pdf-text`: input read-only, output through stdout, 30 s CPU and wall time, 512 MiB memory, 1 MiB output. Landlock, seccomp, rlimits and the process-group kill are the launcher's; refusal to run unconfined is the launcher's (`sandbox-unavailable`: statuses stay unset and the job idles, name-only search continues).
4. Map the result: exit 0 with text: `text` (collapse whitespace, cut at 256 KiB on a character boundary); exit 0 and only whitespace: `no-text`; poppler's permission exit (3), or an open error (1) on a file that names `/Encrypt`: `protected`; over the limits or output cap: `too-big`; any other exit or signal: `failed`. Terminal statuses are not retried until `extractor_version` rises. Scratch or disk pressure (`ENOSPC`, a scratch quota) is not a status: the job stops the run and retries in 15 minutes.
5. Store the row, enqueue `files.index` for the live nodes with that hash (the existing job rebuilds their documents).

**No text in logs, events, traces or errors.** The job and the client log the stage, a status word and a count, never file names, text or poppler's standard error. The sandbox client today logs a sanitized tail of the helper's standard error; it gains a `quiet` request flag, set for `pdf-text`, that drops that diagnostic (a document's own bytes can reach poppler's messages). No CloudEvent carries text; the job's error codes are fixed words.

## D3: What the search shows, and to whom

The document of a PDF is built as today (`files/file`, permission `view`) with the stored text as body. The core authorizes `view` on the file when the query runs and builds the snippet only for the authorized page, in that request (a unit test of the Files path and the existing core tests for hidden results). So a revoked share hides the PDF and its sentence at the next search; a reindex is never needed for access. The stored text itself is never returned by any route.

## D4: Pace, disk and the reserve

`files.pdf-text` runs per household every minute (an idle run is two short queries over the household's PDFs and stored texts), takes at most 20 files or 30 s per run, and at most one sandbox process runs at a time on the server (a process-wide gate), with lower job priority than uploads and thumbnails. A new upload is found in about a minute; 5,000 PDFs take about four hours in the background (estimate; the corpus measurement goes in the PR). A raised `extractor_version` re-queues the rows at the same pace, with the old text kept until the new arrives (the row is replaced, not deleted first), so search never loses words during an upgrade.

The job writes only a scratch copy of one file (at most 100 MiB, deleted after each file) and rows of at most 256 KiB. Uploads keep the blob store's own reserve of the disk (about 1 GiB or 5 %), which only the blob store sees: the job does not touch it. When scratch refuses (quota or a full disk) the job stops its run and retries later, so a full disk stops the job and never an upload. Nothing here reserves disk the database needs: the largest write is one row.

## D5: Storage figure and counts

The household storage figure counts blob bytes (`stube-blobs` usage); extracted text is derived and rebuildable, so it is left out of that figure and the docs say so in one sentence. An instance-level counter `stube_files_pdf_text_total{status}` counts files by terminal status (no household label), so the number of scans (`no-text`) can be read; the `no-text` rows, with their hash and household, are exactly what a later scan reader selects.

## D6: Interfaces

No REST route, MCP tool, CloudEvent, SDK trait or `ModuleCtx` change: the job and the table are Files-internal, the `Module` trait is untouched (WIT mapping unchanged), the module contract version does not move. `stube-sandbox` (helper crate, #1944) gains the `quiet` flag; the launcher binary gains the stage name in its allowlist (additive). Data portability: PDFs stay plain files; the text is a rebuildable cache and not part of an export.

## Amendments found while building

- `-raw` joins the arguments: poppler's default reading order removes a line-end hyphen and joins the word (`Nebenkosten-` + `abrechnung`, but also `E-` + `Mail` as `EMail`). `-raw` keeps the hyphen; the module joins a hyphen before a lower-case letter itself and keeps both forms findable (`Nebenkosten-abrechnung Nebenkostenabrechnung`), while the text stays within 256 KiB.
- Poppler does not tell a wrong password from a damaged file (both exit 1). A file is `protected` on exit 3, or on exit 1 when its bytes name `/Encrypt`; any other failure is `failed`.
- `stube-sandbox` also reports a decoder's own non-signal exit as `Failure::Exited(code)` (Photos still maps it to `decode-failed`), besides `Request::quiet`.
- The job runs every minute (two short queries when idle) in its own queue `files-pdf` at priority -1. The process-wide gate is taken with `try_acquire`, never waited on, and is separate from photo and video decoding, so neither holds up the other.
- The search revision of a PDF document is `version * 16 + extractor version` (removals use `version * 16 + 15`): the core replaces a document only for a higher revision, and the node version cannot move for a background arrival because clients use it as `If-Match`. `DOCUMENT_VERSION` stays 2. Superseded by `files-search-scans` D4: a node version now spans 1,024 revisions.
- A result that cannot be stored ends in a terminal `failed` row, so one bad file never makes every run start with the same file. A blob that cannot be read from storage is not final: the file gets the status `later` and `retry_after` an hour on (an older row keeps its words and only gets the time), and the backlog query serves files never tried first. The same goes for a content that makes the launcher or scratch refuse three runs in a row; before the third, the run pauses 15 minutes as before.
- Going back to a binary without this change leaves Files documents at lower revisions than this one wrote; the rollback note of the migration says how to repair them (checked: the core's reindex never lowers a revision, test `a_refresh_never_lowers_a_revision`). The migration's rollback line ("stop the new binary and drop `content_text` and `nodes_pdf_pending`; the previous binary ignores both") is wrong on one point, found by running the previous image on the upgraded database: the previous binary does not ignore the migration, it refuses to start (`the database has migration m_files version 13, which this binary does not know`) because the ledger `core.schema_migrations` still lists it, and dropping the tables does not change that. The way back is the backup made before the upgrade, restored with the previous image (`docs/operations/backup.md`, "Going back to an older version"); the comment cannot be corrected in place because a migration file's checksum is part of the ledger.
- The Files manifest declares the `scratch` capability, and `[files]` gains `sandbox_runner_path`, `pdftotext_path` and `allow_weak_sandbox`.

## Open items

- Where a manager reads the scan count (a counter only, for now).
- Office documents (zip and XML) and the kind-of-file filter are separate changes. Reading scans (OCR) is the change `files-search-scans`.
