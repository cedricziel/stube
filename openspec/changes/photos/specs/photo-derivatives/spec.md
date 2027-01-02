# Spec Delta

## Purpose

Produces the thumbnails, previews, poster frames, and placeholders every Photos client shows, safely from untrusted media, as derived blobs owned and purged by Photos.

## ADDED Requirements

### Requirement: Every asset gets a thumbnail, a preview and a placeholder

For each asset Photos SHALL generate a `thumb` (within 512 × 512, WebP), a `preview` (within 1920 × 1920, JPEG, sRGB) and a ThumbHash, never upscaled, auto-oriented and without metadata; for videos from a poster frame at the earlier of 1 s and 10 % of the duration. `extra_formats` SHALL add AVIF, WebP or JPEG variants. Derivatives SHALL be blobs referenced from the asset, and regeneration SHALL release the previous ones.

#### Scenario: HEIC photo

- **WHEN** a 4032 × 3024 HEIC with EXIF orientation 6 is indexed
- **THEN** the asset has a `thumb` of 384 × 512 WebP and a `preview` of 1440 × 1920 JPEG, neither containing EXIF or GPS data, and a ThumbHash

#### Scenario: Small image is not upscaled

- **WHEN** a 300 × 200 PNG is indexed
- **THEN** its `thumb` and `preview` are 300 × 200

#### Scenario: Photos handled by a separate worker

- **WHEN** the queue `photos` has `run_in = "worker"`, `stube worker --queues photos` runs and a photo is added
- **THEN** the worker reads the photo's details and makes its pictures, as the server would

#### Scenario: Video poster

- **WHEN** a 30-second MP4 is indexed
- **THEN** its `thumb` and `preview` show the frame at 1 second

#### Scenario: AVIF variants configured

- **WHEN** `[modules.photos.derivatives] extra_formats = ["avif"]` is set and an image is indexed
- **THEN** the asset has `thumb` and `preview` in both their primary format and AVIF

#### Scenario: RAW file

- **WHEN** a Nikon NEF with an embedded full-size JPEG preview is indexed
- **THEN** the derivatives are produced from the embedded preview

#### Scenario: Regeneration releases old blobs

- **WHEN** an asset is reprocessed
- **THEN** its previous derivative blobs are released in the transaction that references the new ones

### Requirement: A transparent picture can be seen in every size

When a photo has transparent parts, Photos SHALL put one opaque ground under them in the thumbnail, the preview, every extra format and the placeholder: white when what is drawn is mostly dark, black when it is mostly light. The choice SHALL be made once per photo, so all its pictures agree. The original SHALL stay as it is, and an opaque photo SHALL get no ground. A transparent part too small for the placeholder to show MAY stay transparent in formats that can hold it.

#### Scenario: Dark lines

- **WHEN** a PNG with black lines and no background is indexed
- **THEN** its `thumb` and `preview` show the lines on white, and its placeholder has no transparency

#### Scenario: Light logo

- **WHEN** a PNG with a white logo and no background is indexed
- **THEN** its `thumb` and `preview` show the logo on black

#### Scenario: Opaque photo with an alpha channel

- **WHEN** a PNG that has an alpha channel but no transparent part is indexed
- **THEN** its pictures look as they would without the alpha channel

### Requirement: Photos from before get a ground once

After an update Photos SHALL make the pictures again, once, of each finished photo whose placeholder is transparent, behind new uploads. The photo SHALL stay finished and keep its old pictures until the new ones replace them, and SHALL never count as waiting or failed for it. If making them fails, the old pictures SHALL stay. Other photos SHALL NOT be touched.

#### Scenario: Plan from before the update

- **WHEN** a finished photo has a transparent placeholder and the server is updated
- **THEN** it stays in the timeline with its old pictures, and later shows new ones with a ground at a new address

#### Scenario: Pictures that cannot be made again

- **WHEN** the original of such a photo cannot be decoded any more
- **THEN** the photo keeps its old pictures and its state, and is not tried again

#### Scenario: No transparent photos

- **WHEN** the server is updated and every placeholder is opaque
- **THEN** no photo is read and no work is queued

### Requirement: Derivatives are served with negotiation and immutable caching

`GET /api/photos/v1/assets/{id}/thumbnail/{variant}` SHALL serve, to principals with `view`, the stored format best matching `Accept`, with `Vary: Accept` and the blob hash as `ETag`; with `v` equal to the hash prefix it SHALL be cacheable as `private, max-age=31536000, immutable`, else `private, no-cache`. A missing derivative SHALL answer 404 `urn:stube:problem:photos:derivative-unavailable` with `state` `pending` or `failed`.

#### Scenario: Browser prefers AVIF

- **WHEN** a client sends `Accept: image/avif,image/webp;q=0.9` and AVIF variants exist
- **THEN** the response is AVIF with `Vary: Accept`

#### Scenario: No acceptable stored format

- **WHEN** a client sends `Accept: image/avif` and only WebP exists for `thumb`
- **THEN** the response is the WebP thumbnail (no on-the-fly transcoding)

#### Scenario: Conditional request

- **WHEN** a client repeats the request with `If-None-Match` equal to the `ETag`
- **THEN** the response is 304

#### Scenario: Still processing

- **WHEN** a client requests the `preview` of an asset in `state` `pending`
- **THEN** the response is 404 with problem type `urn:stube:problem:photos:derivative-unavailable` and `state` `pending`

#### Scenario: Denied

- **WHEN** a principal without `view` requests a thumbnail
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Share-link principal

- **WHEN** a share-link principal requests the thumbnail of an asset in the shared album
- **THEN** the response is 200 with `Cache-Control` starting with `private`

#### Scenario: Unknown variant

- **WHEN** a client requests variant `huge`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: The MCP asset resource carries the preview

The `photos/asset` MCP resource SHALL return the asset's `preview` JPEG bytes to principals with `view`, so agents can look at a photo; tools return derivative URLs only as part of asset representations.

#### Scenario: Agent reads an asset resource

- **WHEN** an agent with `photos:read` reads the resource for an asset its account can view
- **THEN** the contents are `image/jpeg` bytes equal to the REST `preview` response

#### Scenario: Agent denied

- **WHEN** the agent's account cannot view the asset
- **THEN** the read fails with problem type `urn:stube:problem:not-found`

### Requirement: Decoding untrusted media is sandboxed and bounded

Pixel decoding SHALL run in child processes that on every spawn get a scrubbed environment, Landlock confinement to their one input and output, seccomp without network sockets, `decode_memory` and `decode_timeout`, after a `max_pixels` header check; without Landlock it SHALL fail closed unless `allow_weak_sandbox` is set. Failures SHALL mark the asset `failed` with an error code and never stop other assets.

#### Scenario: Decompression bomb

- **WHEN** a PNG declares 100 000 × 100 000 pixels
- **THEN** no decoder is started, the asset is `failed` with `too-large`, and the asset still appears in the timeline with its file date

#### Scenario: Hanging decoder

- **WHEN** a crafted video makes ffmpeg run past `decode_timeout`
- **THEN** the process group is killed, the job retries up to its attempt limit and the asset ends `failed` with `timeout`

#### Scenario: Missing decoder support

- **WHEN** the image's libvips build lacks HEIF support and a HEIC file is indexed
- **THEN** the asset is `failed` with `unsupported-format`, and reprocessing after the library is installed makes it `ready`

#### Scenario: Missing tool fails startup

- **WHEN** `ffmpeg_path` points at a file that does not exist
- **THEN** the server refuses to start and the error names `modules.photos.ffmpeg_path`

#### Scenario: Missing tool stops a separate worker

- **WHEN** a worker is started for a queue with a Photos job and `vips` is not installed where it runs
- **THEN** the worker refuses to start and the error names `modules.photos.vips_path`, and no photo is marked `failed`

#### Scenario: Compromised decoder cannot read server secrets

- **WHEN** a crafted image makes the decoder child try to read `master.key`, another file next to its scratch input, a blob under the blob store and `/proc/<server pid>/environ`
- **THEN** every open fails, the child's environment contains no `STUBE_*` variable or database URL, and the asset ends `failed` without affecting other assets

#### Scenario: No Landlock

- **WHEN** the kernel lacks Landlock and `allow_weak_sandbox` is not set
- **THEN** no decoder is started, assets end `failed` with `sandbox-unavailable`, and `GET /api/photos/v1/status` reports the sandbox as unavailable

### Requirement: Derived data is purged with its owner

Derivatives and Stube sidecars SHALL be released when their asset is deleted, and SHALL be released through blob-storage's module purge when the household purges Photos data. They SHALL be charged to the household, not to an account.

#### Scenario: Module purge

- **WHEN** a household owner purges Photos data after disabling the module
- **THEN** every blob reference owned by a Photos object is released and the household's usage drops by their size after garbage collection

#### Scenario: Account quota unaffected

- **WHEN** an account at its quota uploads an image
- **THEN** the image's derivatives are created and charged to the household, not the account
