# Design

## Context

Files already archives the readable part of a folder and uploads a file with
`on_conflict: rename`. The server returns a NodeItem. The queue discards it.

## Goals / Non-Goals

Support one small shared managed folder containing directions.md and map.png.
Use a phone browser with ZIP extraction and a local editor. No special file
type, desktop dependency, link crawling, background transfer or change cursor.

## Decisions

1. Share the existing link-view archive button with folder Details in Files.
   Leave hosts with native save dialogs and browsers with a directory picker to their own export flows (#1603). Use the authenticated folder UUID archive route and the existing browser
   download helper. Leave byte selection and authorization to Files.
2. Keep the original upload name during progress and errors. Completed rows disappear when the queue drains. After successful
   creation report a changed name from the response, including the extension.
   The existing queue retains its idempotency key across ambiguous retries.
   A deliberate new upload creates a sibling even when nobody edited online.
   People compare the two files themselves.
3. Prove the round trip through Files routes with synthetic content. No schema,
   tables, migrations, CloudEvents or module contracts change. The ZIP contains
   ordinary files. The extracted copy survives sign-out and access revocation.

## Risks / Trade-offs

The browser buffers the archive. Recommend a small dedicated folder and verify
the extracted contents before departure. A ZIP can include unrelated visible
files, including dotfiles. Avoid shared devices. Revocation stops new transfers
but cannot recall an export. Leave the local edit in place until the copy is
confirmed. Local Markdown viewers can fetch remote links, so use a plain text
editor and only local relative references.
