# Design

## D1. One core service

The service lives in a core crate and owns a table, a job and a blob per preview. A helper crate would give each module its own copy of the table, the queue and the cleanup, which is what task 11.2 forbids.

`core.thumbnails` (forced row-level security, `household_id`): `id`, `source_hash`, `size`, `state` (`pending`, `ready`, `failed`), `thumb_hash`, `width`, `height`, `recipe`, `failure`, `retry_at`, `job_id`, `asked_at`, `created_at`, unique on `(household_id, source_hash, size)`. The preview blob is referenced by the owner `stube:core:thumbnail:<id>` with no account, so no person's storage pays for it. It counts in the household's stored bytes as Photos' previews do today. There is one size, 512 pixels on the longer side, which is Photos' `thumb`.

The service emits and consumes no events.

## D2. SDK surface

The `thumbnails` capability has two calls, both plain records, so it maps to a WIT interface as `request` and `offer` functions.

- `request(owner, hash, media type)` answers `ready` with the preview, `pending`, or `unavailable`. `owner` is an object of the calling module that references `hash`; anything else is `not found`, as with `Blobs::read`. The module checks the caller's `view` on the object first.
- `offer(source, preview receipt)` records a preview the module already made. `source` is the proof that the module read that content (a reference of its own or a content grant). An offer never replaces a preview that exists. The exact proof type is fixed when the service is built, and this section is amended then.

Additive: module contract 1.20.

## D3. Made only when looked at

The job `core.thumbnails.render` runs on its own queue `thumbnails`, one at a time unless the existing `[jobs.queues.thumbnails]` setting says otherwise. Only requests from a screen enter that queue, so a photo import on the `photos` queue never stands in front of them. Jobs are deduplicated by content hash.

Each request writes `asked_at`. When the job starts and nobody has asked for 15 seconds, it removes the row and does nothing. A screen that still shows the picture asks again after the `Retry-After` of 3 seconds, so rows that left the view drop out without a cancel route. At most 200 previews per household are pending; a request beyond that answers `pending` and queues nothing.

A `pending` row keeps its job's id. A request that finds the row `pending` while that job is neither waiting nor running queues it again, so a killed server or a cleaned job table leaves no row waiting for ever.

The web client keeps at most 12 pictures waiting for an answer, top of the view first, and moves on as they are answered, so a screen of new pictures costs a few requests a second. A `429` pauses all preview requests for its `Retry-After`.

## D4. Failure, limits and a full disk

There are two kinds of failure, both stored as `failed` with the `recipe`: the decoder version, the preview recipe and the pixel limit.

- **The picture.** The decoder ran to its own end and rejected the input, or the picture is over the pixel limit. It is remembered until a request arrives with a different recipe.
- **The server.** A timeout, a memory limit, a killed sandbox or launcher, or an I/O error, which a busy or small server causes too. The job tries three times, then `retry_at` is set 24 hours ahead. A request after that tries again. A failure that cannot be told apart counts as this kind.

A `ready` row whose blob cannot be read is removed and made again.

When the disk is below the existing reserve, no job is queued or run, nothing is remembered, and uploads are not affected.

## D5. Decoder

The existing sandbox crate and launcher run `vips thumbnail` with the same options as Photos: auto-orientation, sRGB, all metadata stripped, one decoder thread, output at most 1 MiB. The pixel limit is checked from the header before decoding.

The service adds no settings. The program that wires modules together reads Photos' decoder paths and limits (`vips_path`, `sandbox_runner_path`, `decode_timeout`, `decode_memory`, `allow_weak_sandbox`, `max_pixels`) and passes them to the service as plain values. When Photos is not built in or a value is missing, the built-in defaults apply, which equal Photos' defaults. The core reads no module section.

## D6. Cleanup

When the last reference to a source content other than a thumbnail's own is released, the core removes the row and its blob reference in the same transaction. Deleting one of two identical files keeps the preview. Old file versions keep their content, and so keep the preview, although no route serves it.

## D7. Access

The client names a file, never a hash. The Files route runs the content route's `view` check on every request, then asks the service with the file's current content. `v` only makes the URL change with the content; the route serves the current content.

Sharing one preview between identical files is safe inside a household: a caller sees it only through a file they can view, which has the same bytes.

## D8. Photos hands over

New imports: after `photos.derive` stores a picture's `thumb`, Photos offers it. Old ones: a household job reads assets in batches of 200 and offers each `thumb` whose blob is there; a missing one is skipped, not recorded. It only inserts, continues from its cursor after an interruption, and the server serves requests while it runs. Videos are left out. Photos' rows, blobs and routes do not change.

## D9. Portability

Previews are derived data. They are not exported and can be made again from the originals.

## D10. Migration and going back

One schema-only migration adds `core.thumbnails`; no existing row changes.

The server refuses a database with migrations it does not know, as for any release that adds one. Going back therefore means restoring the snapshot or backup taken before the update and starting the previous image (distribution design). Nothing of Photos' previews is lost either way: the migration and the handover add rows and references and never change or delete Photos' rows or files.

## Risks

- A screen of many HEIC pictures fills slowly, one at a time. An operator can raise the queue's concurrency.
- The thumbnail decoder can run beside Photos' two decoders. Each has the same memory limit, so the worst case grows by one limit (1 GiB by default; measured use is about 130 MB).
- Polling adds requests. At most 12 waiting pictures every 3 seconds stays far below the gateway's limits, which stay as they are.
