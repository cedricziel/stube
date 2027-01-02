# Design

## D1. One core service

The service lives in a core crate and owns a table, a job and a blob per preview. A helper crate would give each module its own copy of the table, the queue and the cleanup, which is what task 11.2 forbids.

`core.thumbnails` (forced row-level security, `household_id`): `id`, `source_owner` (the Files file), `source_hash`, `size`, `requested_by` (account), `state` (`pending`, `ready`, `failed`), `thumb_hash`, `width`, `height`, `recipe`, `failure`, `retry_at`, `job_id`, `asked_at`, `created_at`, unique on `(household_id, source_owner, source_hash, size)`. The preview blob is referenced by the owner `stube:core:thumbnail:<id>` with no account, so no person's storage pays for it. It counts in the household's stored bytes as Photos' previews do today. The small size has 512 pixels on the longer side, which is Photos' `thumb`; the large one has 2048 (files-open-known-types D5).

A preview belongs to a file, not to bytes. With one row per content, a member could upload a picture and see from an instant `ready` that somebody already has it in a private home. Keying by space or owner is not enough, because a member who may edit one shared folder in another person's home could test the rest of that home. So the state, the failure and the timing of a preview depend only on its file and on what people who can see that file did. Two identical files are decoded separately. Their previews are the same bytes, which the blob store keeps once; nothing may skip decoding because that blob or another file's row exists.

The service emits and consumes no events.

## D2. SDK surface

The `thumbnails` capability has three calls, all plain records, so it maps to a WIT interface as `request`, `request-sized` and `offer` functions.

- `request(owner, hash, media type)` answers `ready` with the preview, `pending`, or `unavailable`. `owner` is an object of the calling module that references `hash`; anything else is `not found`, as with `Blobs::read`. The module checks the caller's `view` on the object first.
- `offer(grant, preview bytes)` records a preview the module already made for one file of another module. The grant is what the host hands out with a content read: it names the household, the reading module, the file and the content, and only the host can make one. An offer reaches only that file, never replaces a preview that exists, and never fails the job that makes it.

Additive: module contract 1.20 (`request`), 1.21 (`offer`) and 1.34 (`request-sized`, which takes the size; `request` answers the small preview).

## D3. Made only when looked at

The job `core.thumbnails.render` runs on its own queue `thumbnails`, one at a time unless the existing `[jobs.queues.thumbnails]` setting says otherwise. Only requests from a screen enter that queue, so a photo import on the `photos` queue never stands in front of them. Each file and content has one row, and a row names at most one job.

Each request writes `asked_at`. When the job starts and nobody has asked for 15 seconds, it removes the row and does nothing. A screen that still shows the picture asks again after the `Retry-After` of 3 seconds, so rows that left the view drop out without a cancel route. At most 200 previews per account and 1000 on the whole server are pending; a request beyond either answers `pending` and queues nothing. The cap is per account so that reaching it says nothing about what others are doing.

A screen on which a picture is still visible asks every few seconds, so a row unasked for 5 seconds probably left the view. When the job of such a row starts and a fresher row of the same kind waits, the job makes the fresher one, and the two rows swap jobs (a job finds its row by `job_id`, so render jobs carry no dedup key), so the older one takes its place in line. Nothing is dropped for this, so a slow screen loses nothing. When a cap refuses a request without an account, the stalest such row of the household, unasked for 5 seconds, is removed and its job now makes the new picture instead. Members and visitors without an account count the caps in turn through one lock, which visitors reach one at a time, so a member waits behind at most one of them.

A `pending` row keeps its job's id. A request that finds the row `pending` while that job is neither waiting nor running queues it again, so a killed server or a cleaned job table leaves no row waiting for ever.

The web client keeps at most 12 pictures waiting for an answer, top of the view first, and moves on as they are answered, so a screen of new pictures costs a few requests a second. A `429` pauses all preview requests for its `Retry-After`.

## D4. Failure, limits and a full disk

There are three kinds of failure, all stored as `failed` with the `recipe`: the preview recipe, the pixel limit and the scratch quota.

- **Over a limit.** The picture is over the pixel limit, its size cannot be read, or it does not fit the scratch quota. It is remembered until the recipe changes; rows with an outdated recipe are removed at startup.
- **The server.** A timeout, a memory limit, a killed sandbox or launcher, or a fault of the scratch space, which a busy or small server causes too. The job tries three times, then `retry_at` is set 24 hours ahead. A request after that tries again. A failure that cannot be told apart counts as this kind, which includes a broken file: the sandbox does not say why the decoder failed.
- **A lost file.** The storage is there and the file's content is missing or damaged. It is remembered for 24 hours at the first try, since another try cannot help. So the screen shows the icon, and the row does not keep one of the 12 places.

A file that cannot be read right now, a preview that cannot be stored, or a database that fails is no failure of the picture: after the last try the row is removed, so the next look asks again. This covers storage that is away.

A `ready` row whose blob cannot be read is removed and made again. While storage is away the row stays and the answer is `pending`.

When the disk is below the existing reserve, no job is queued or run, nothing is remembered, and uploads are not affected.

## D5. Decoder

The existing sandbox crate and launcher run `vips thumbnail` with the same options as Photos: auto-orientation, sRGB, all metadata stripped, one decoder thread, output at most 1 MiB. The pixel limit is checked from the header before decoding.

A PDF goes through the sandbox twice (files-open-known-types D6). `pdftoppm` draws its first page, at most 1024 pixels on the longer side, as a PNG of at most 4 MiB, with 20 seconds and 512 MiB. The service copies that picture out of the directory the program could write to, without following a link, checks that it is a PNG of at most that size, and gives only the copy to `vips`, which never sees the PDF. A file is taken for a PDF by its first 1024 bytes, not by its name.

A video goes the same way: `ffmpeg` draws one frame, at one second or, when the video is shorter, at its start, with the same size and byte limits, at most 60 seconds per try and `decode_memory`. It is told the container by the file's first bytes (MP4 and QuickTime, or Matroska and WebM), so that it never reads a playlist, which could name other files. Of a video over 48 MiB the service reads only the first 32 MiB and the last 16 MiB and leaves a hole of the same length between them. The frame is at the beginning, and many recordings keep the list of where everything is at the end. A sound file has no frame; its cover is not used. When the frame or that list lies in the hole, the icon stays.

The service adds no settings. The program that wires modules together reads Photos' decoder paths and limits (`vips_path`, `sandbox_runner_path`, `decode_timeout`, `decode_memory`, `allow_weak_sandbox`, `max_pixels`, `ffmpeg_path`) and Files' path of `pdftoppm` (`pdftoppm_path`), and passes them to the service as plain values. When Photos is not built in or a value is missing, the built-in defaults apply, which equal Photos' defaults. The core reads no module section.

## D6. Cleanup

When a file stops referencing a content, the core removes that file's row for it and the row's blob reference in the same transaction. This covers a permanent delete, new content and a module purge. Old file versions are referenced by their own history object, so they keep no preview. Another file with the same content keeps its own.

## D7. Access

The client names a file, never a hash. The Files route runs the content route's `view` check on every request, then asks the service for that file and its current content. `v` only makes the URL change with the content; the route serves the current content.

A share link gets no preview, except the large picture of a HEIC or HEIF photo below a view link (files-open-known-types D7). The `view` check is the same. The service decides by the file's first bytes what is such a photo, and everything else answers `404`.

One queue serves everybody, one preview at a time, so a member can notice that the server is busy. That says nothing about which pictures others have.

## D8. Photos hands over

Photos offers its `thumb` for the exact Files file the asset came from, with its grant for that file as proof. Where several files stand behind one asset, it offers only for those it holds a grant for.

New imports: after `photos.derive` stores a picture's `thumb`, Photos offers it. Old ones: a backfill lane goes once over each household's file snapshots and queues one low-priority `photos.hand-over` job per ready picture, which offers the `thumb` if its blob is there; a missing one is skipped, not recorded. It only inserts, the lane and the queue resume after an interruption, and the server serves requests while they run. No cursor or progress table is added, as with Photos' other recoveries. Videos are left out. Photos' rows, blobs and routes do not change.

## D9. Portability

Previews are derived data. They are not exported and can be made again from the originals.

## D10. Migration and going back

One schema-only migration adds `core.thumbnails`; no existing row changes.

The server refuses a database with migrations it does not know, as for any release that adds one. Going back therefore means restoring the snapshot or backup taken before the update and starting the previous image (distribution design). Nothing of Photos' previews is lost either way: the migration and the handover add rows and references and never change or delete Photos' rows or files.

## Risks

- A screen of many HEIC pictures fills slowly, one at a time. An operator can raise the queue's concurrency.
- The thumbnail decoder can run beside Photos' two decoders. Each has the same memory limit, so the worst case grows by one limit (1 GiB by default; measured use is about 130 MB).
- Polling adds requests. At most 12 waiting pictures every 3 seconds stays far below the gateway's limits, which stay as they are.
