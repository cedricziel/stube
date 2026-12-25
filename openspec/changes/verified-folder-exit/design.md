# Design

## Context

Files returns each managed file's BLAKE3 and pages visible children. Phone backup stores originals in Home/Photos under device folders. A share-link ZIP does not check the saved bytes.

## Goals / Non-Goals

Copy the current visible tree, including unchanged files. No trial start marker, snapshot guarantee, background resume or cloud destination.

## Decisions

Use a user gesture in Files to pick a private, unsynced local parent with write access. Create a fresh randomly named directory per run. Preserve relative names where supported, never deliberately reuse an occupied file or folder, and report local conflicts. Stream one file at a time, reopen it and use the upload hash worker. Missing checksums, denied reads, failed writes and mismatches never count as verified. Keep partial output for inspection and identify affected paths in the dialog. Report a failed subtree once without inferring hidden children. Cancel work on close.

## Risks / Trade-offs

A local writer could race a name check. Use a fresh directory and advise against concurrent edits. The picker needs a supporting desktop browser and secure context. A folder may change during traversal. Check the listing state and warn about changes. No claim about inaccessible items or pending uploads.

## Migration Plan

No schema, tables, events, SDK changes or migrations. Revert the web action to roll back. Ordinary local files remain readable.
