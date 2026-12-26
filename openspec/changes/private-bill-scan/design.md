# Design

## Context

Files maps /dav/files/home/ to the authenticated account. Its root can be shared. New children inherit access. WebDAV app passwords work without adding a login flow or changing REST permissions.

## Goals / Non-Goals

Support one clear English image on a trusted Linux laptop. Keep search terms out of URLs. Exclude multi-page capture, persistent local caches and large collections.

## Decisions

Read one bounded snapshot and feed those bytes to installed Tesseract on stdin. Show a terminal-safe preview, prompt for correction and explicit confirmation. Use Python's standard HTTPS client with certificate verification, no redirects and a prompted app password. Never log credentials, image bytes or transcripts.

Create a random Bill-<hex> folder with MKCOL. Never reuse an existing folder that might be shared. Encrypt each file with age before any write. PUT original.jpg.age or original.png.age then bill.txt.age with If-None-Match: *. Files owns its usual m_files rows, blobs, authorization and file events. The client owns no tables, emits and consumes no CloudEvents and changes no SDK. Download with Files and decrypt with the member’s age identity.

Use Depth 1 PROPFIND on Home and accept only exact bill folder names. Construct requests locally, never follow server hrefs. Fetch bounded encrypted transcripts, reject short reads, decrypt locally and compare whitespace-normalized text locally. No new search service or shared search UI.

## Risks / Trade-offs

Two writes are not atomic. Report the folder on failure so the member can inspect and remove partial data. Retrying creates a separate copy. Home viewers can see folder names, formats, sizes and timing. Their access to ciphertext does not include the local key. Losing that key makes recovery impossible. Back it up separately. Search costs one read per bill and targets small collections only.

## Migration Plan

No migration. Remove the client to roll back. Standard age files remain readable with the key outside Stube.

## Files window

A member explicitly selects a dedicated age identity and starts a local search in a trusted Files window. Anyone controlling that installation's scripts could access the chosen key. Warn before selection. Use the existing Files API with the signed-in session and Home root. Read only bounded encrypted transcripts during search. Recheck access by fetching the encrypted original on export. Discard results on failure, close or session end. No persistent key cache or SDK change.

## Import from a device scanner

Use the system photo picker and a user-edited transcript from offline recognition. The page never reads the clipboard itself. Make receipt of a scan separate from confirmation of the reviewed text. Require a dedicated key file, encrypt both parts before writing, check the private Home capability and send private_home_only on each creation. Use fresh idempotency keys and fail on conflict. Stop on any failure and report a potential partial folder. A new confirmation uses a fresh folder. No SDK, table or event changes.

## On-device recognition

Package English Tesseract and its language data in a same-origin Files worker. Start only after explicit consent, pass only the selected image, and terminate on completion, cancellation or timeout. Never send text, image, age identity or session material to a recognition service. Keep manual correction and import available if local recognition fails. No schema, events or contract changes.

## Explicit local downloads

A browser member opts into generating a key after a warning about the download destination. Require them to reselect that file before use. Hub uses its own ID-only save dialog for the encrypted original. Never upload decrypted bytes to enable native save or send a key to the bridge. Record denial or cancellation without reporting a successful download.

## Decrypted copy in Hub

Use the system Web Share file sheet for capable Hub mounts, including Apple’s Save to Files destination. Check file support before offering the action and again with the actual image. Read and decrypt in response to the tap and discard on failure, including expired user activation. Never cache decrypted images for retry. A resolved sheet cannot prove a file was saved. Keep encrypted save independent and unchanged.
