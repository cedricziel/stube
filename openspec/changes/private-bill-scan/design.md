# Design

## Context

Files maps /dav/files/home/ to the authenticated account. Its text index may include managed text files. WebDAV app passwords work without adding a login flow or changing REST permissions.

## Goals / Non-Goals

Support one clear English image on a trusted Linux laptop. Keep search terms out of URLs. Exclude multi-page capture, persistent local caches and large collections.

## Decisions

Read one bounded snapshot and feed those bytes to installed Tesseract on stdin. Show a terminal-safe preview, prompt for correction and explicit confirmation. Use Python's standard HTTPS client with certificate verification, no redirects and a prompted app password. Never log credentials, image bytes or transcripts.

Create a random Bill-<hex> folder with MKCOL. Never reuse an existing folder that might be shared. PUT original.jpg or original.png then bill.txt with If-None-Match: *. Files owns its usual m_files rows, blobs, authorization and file events. The client owns no tables, emits and consumes no CloudEvents and changes no SDK. Download both files with ordinary Files controls.

Use Depth 1 PROPFIND on Home and accept only exact bill folder names. Construct requests locally, never follow server hrefs. Fetch bounded transcripts and compare whitespace-normalized text locally. No new search service or shared search UI.

## Risks / Trade-offs

Two writes are not atomic. Report the folder on failure so the member can inspect and remove partial data. Retrying creates a separate copy. A share granted later can expose both files. Ordinary Files indexing, Photos ingestion, export and departed-member rules still apply. Search costs one read per bill and targets small collections only.

## Migration Plan

No migration. Remove the client to roll back. Originals and UTF-8 text remain portable in Files.
