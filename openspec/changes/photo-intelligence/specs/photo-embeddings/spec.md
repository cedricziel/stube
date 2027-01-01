# Spec Delta

## Purpose

Makes every photo findable by describing it in words, in the household's own language, through the photos search and unified search, with embeddings computed on the server and treated as rebuildable derived data.

## ADDED Requirements

### Requirement: New and changed photos are embedded

When Photos calls the intelligence hook's `preview_ready()` for an asset (new, or with a new revision) with `wants.embedding` set, photo-intelligence SHALL compute its image embedding with the active image-text model (`[modules.photos] clip_model`, default `clip-xlmr-b32`) in a background job on the `ml` queue, and store it with the model key and asset revision. Managed and external-mount assets SHALL be treated alike. Videos and the paired clip of a Live Photo are not embedded.

#### Scenario: Uploaded photo becomes searchable

- **WHEN** Alice's phone backs up `IMG_0042.jpg` showing a dog on a beach and photos creates its preview
- **THEN** within 2 minutes on reference hardware with an idle queue, the asset has an embedding for `clip-xlmr-b32@1` and a semantic search for `dog on the beach` by Alice returns it

#### Scenario: Asset edited

- **WHEN** an asset's revision changes because it was rotated
- **THEN** the asset is embedded again from the new preview and the stored revision is the new one

#### Scenario: Existing library backfilled

- **WHEN** the worker is first connected to an instance whose household already has 10,000 photos
- **THEN** every photo with a ready preview is embedded without any user action

#### Scenario: Worker unavailable

- **WHEN** the worker is unreachable while assets wait to be embedded
- **THEN** the jobs retry with backoff and error code `ml-unavailable`, no asset is marked failed, and embedding resumes when the worker returns

#### Scenario: Unreadable image

- **WHEN** the worker answers `image-invalid` for an asset five times
- **THEN** the asset is marked failed for the active model, it is counted in `semantic.failed`, and it is not retried until an administrator requests a reprocess or the asset changes

#### Scenario: One photo breaks the worker

- **WHEN** the worker answers 500 or ends each time it is asked about one photo, and reads the others
- **THEN** the other photos of its batch are embedded, and that photo is marked failed after five attempts

#### Scenario: Household turned semantic search off

- **WHEN** the household setting `semantic_search` is `false` and a photo's preview becomes ready
- **THEN** no embedding is computed for it

#### Scenario: Module disabled

- **WHEN** the photos module is disabled for a household
- **THEN** no embedding job runs for that household, and stored embeddings are kept until the module is turned on again or its data is purged

### Requirement: On by default where a worker is configured

The household setting `semantic_search` SHALL default to `true`, also for households that exist when the server is updated. Photos SHALL read photos only when `[modules.photos] ml_url` is set. A server without it SHALL start, search by words and read no photo.

#### Scenario: Existing household after an update

- **WHEN** a server with a household of 300 photos is updated, a worker is configured and nobody changes a setting
- **THEN** the 300 photos are read in the background and can be found by what they show

#### Scenario: No worker configured

- **WHEN** the updated server has neither `ml_url` nor `ml_token`
- **THEN** it becomes ready, `GET /api/v1/search` answers with word results, no photo is read, and the Photos status reports that no photos are being read

#### Scenario: Worker without a token

- **WHEN** `ml_url` is set and `ml_token` is missing or shorter than 32 bytes
- **THEN** startup fails naming `modules.photos.ml_token`, without printing a value

### Requirement: The first reading stays in the background

Photos SHALL read an existing library in batches of at most 4 photos and 64 MiB of previews, one batch at a time per server, with new and changed photos first and the library's newest photos next. After a batch of library photos it SHALL rest at least as long as the batch took. Reading SHALL continue where it stopped after a restart, an update or a stopped worker.

#### Scenario: Server restarted during the first reading

- **WHEN** the server stops after 5,000 of 20,000 photos and starts again
- **THEN** reading goes on with the remaining photos, and at most the photos of the interrupted batch are read twice

### Requirement: Reading photos gives way to uploads and previews

Photos SHALL NOT start a batch while previews of the household's photos are being made. A photo whose preview has made no progress for 10 minutes, and any photo in a mounted folder, SHALL NOT hold it back. Reading SHALL use a queue of its own, and no database transaction SHALL be open while the worker computes.

#### Scenario: A phone backup during the first reading

- **WHEN** a member uploads 200 photos while the library is being read
- **THEN** no new batch starts until the previews of those photos are made, and then those 200 photos are read before the rest of the library

#### Scenario: A preview that never finishes

- **WHEN** one photo has waited for its preview for 11 minutes because its disk is not connected, and no other preview was made in the last 2 minutes
- **THEN** the reading goes on

#### Scenario: A large mounted folder

- **WHEN** previews of 50,000 photos in a mounted folder are being made and a member uploads a photo
- **THEN** the uploaded photo is read as soon as it has its preview

#### Scenario: Other jobs while the worker hangs

- **WHEN** the worker accepts a batch and does not answer
- **THEN** uploads, metadata, previews and notifications go on without waiting for it

### Requirement: Switching the search off removes what was stored

When a person with `manage` on `core/household` sets `semantic_search` to `false`, Photos SHALL within 2 minutes stop reading the household's photos and SHALL then delete the household's image vectors from Photos and from the search index, together with the reading state. Results of a batch that was running SHALL be discarded. This SHALL also work when no worker is configured any more. Searching by words SHALL be unaffected. Setting it to `true` again SHALL start a new first reading.

#### Scenario: Admin switches it off

- **WHEN** Alice, a household admin, sets `semantic_search` to `false` in a household with 1,000 photos that were read
- **THEN** afterwards the household has no row in Photos' vector and reading tables and no vector in the search index, a search for `Hund` finds only photos with that word, and the photos themselves are unchanged

#### Scenario: Batch running at that moment

- **WHEN** the worker answers for a batch after the search was switched off
- **THEN** none of its vectors is stored

#### Scenario: Member denied

- **WHEN** Bob, a member without `manage`, sets `semantic_search` to `false`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and nothing is deleted

#### Scenario: Another household

- **WHEN** Alice switches it off in her household while another household of the server uses it
- **THEN** the other household keeps its vectors and results

#### Scenario: Worker removed first

- **WHEN** the operator removes the worker from the configuration and Alice then switches the search off
- **THEN** the stored vectors are deleted as well

### Requirement: People learn that photos are still being read

While a household's first reading is not complete, the Photos app and the web launcher SHALL show with the results of a photo search that photos are still being read and some may be missing. They SHALL learn this from `GET /api/photos/v1/status` and its MCP counterpart `photos_status`. The first reading is complete when every photo that was in the library when it began has been read or cannot be read. The answer SHALL carry no number, and photos added later SHALL NOT bring the notice back.

#### Scenario: During the first reading

- **WHEN** Bob searches for `Hund` in the Photos app while the library is being read
- **THEN** he sees the results so far and "Your photos are still being read. Some may be missing here."

#### Scenario: Someone else uploads later

- **WHEN** the first reading is complete and Alice uploads 500 photos to her private library
- **THEN** Bob sees no notice

#### Scenario: Unreadable photo

- **WHEN** every photo was read except one that the worker refused five times
- **THEN** the first reading is complete and nobody sees the notice

#### Scenario: No worker, or switched off

- **WHEN** no worker is configured or `semantic_search` is `false`
- **THEN** nobody sees the notice

#### Scenario: Not a member

- **WHEN** a person who is not a member of the household asks for its Photos status
- **THEN** the request is refused as every other request to that household's photos, and says nothing about the reading

### Requirement: Admins learn that no worker reads the photos

While `semantic_search` is `true` and no worker is configured, or the configured worker has not answered for 10 minutes, System → Search SHALL show a person with `manage` on `core/household` one line that says so, with a link to the guide's step. For these persons only, the Photos status SHALL carry the worker's state over REST and MCP.

#### Scenario: No worker configured

- **WHEN** Alice, a household admin, opens System → Search on a server without a worker
- **THEN** she reads that photos cannot be found by what they show because the photo worker is not set up, with a link to the guide's step, and `GET /api/photos/v1/status` and `photos_status` report `worker.state` `not-configured` to her

#### Scenario: Worker gone for a while

- **WHEN** the configured worker has not answered for 11 minutes
- **THEN** Alice sees the line for a worker that does not answer, and the status reports `unreachable` to her

#### Scenario: Short interruption

- **WHEN** the worker restarts and answers again within a minute
- **THEN** no line appears

#### Scenario: Member sees nothing of it

- **WHEN** Bob, a member without `manage`, uses search or reads the Photos status over REST or MCP on a server without a worker
- **THEN** he sees no notice, and the answers carry no `worker` member

#### Scenario: Switched off on purpose

- **WHEN** `semantic_search` is `false` and no worker is configured
- **THEN** Alice sees no such line

### Requirement: Model version tracking and re-embedding

Every stored image embedding SHALL record its model key. When the instance switches `clip_model` (or the catalog bumps the model's version), the photos module SHALL re-embed every asset of every household with the new model in the background, replace the asset's embedding in its search document when the new one is written, and delete embeddings of other models. Semantic search SHALL query only the active model's space.

#### Scenario: Switching to the quality model

- **WHEN** the instance changes `clip_model` from `clip-xlmr-b32` to `siglip2-b16` and restarts
- **THEN** discovery lists the space `photos-siglip2-b16-v1` with dimension 768 under `search.semantic_spaces`, assets are re-embedded with `siglip2-b16@1`, and `semantic.pending` counts the assets that still carry only the old model

#### Scenario: Mixed state during re-embedding

- **WHEN** half the assets have been re-embedded
- **THEN** semantic search returns only re-embedded assets in its semantic list, lexical matching still covers every asset, and nothing errors

#### Scenario: Worker serves another model version

- **WHEN** the server expects `clip-xlmr-b32@1` but `/v1/models` reports `clip-xlmr-b32@2`
- **THEN** no embedding is stored, jobs retry with error code `ml-model-mismatch`, and the status `intelligence` section reports `worker.state` `degraded` with the expected and actual keys

#### Scenario: Semantic search off

- **WHEN** `clip_model = "none"`
- **THEN** no image embedding job runs, no query embedder is registered for photos, and search falls back to lexical ranking

### Requirement: Text-to-image search through the photos search hook and unified search

The photos module SHALL register a query embedder for the active model's space (`photos-<model id>-v<version>`) that embeds query text with the worker, and every photos asset search document SHALL carry the asset's embedding in that space. Unified search (`GET /api/v1/search`, MCP `core_search`) and the photos search hook SHALL therefore rank photos by cosine similarity to the query text, fused with full-text ranking in `hybrid` mode, and return only photos the caller may view.

#### Scenario: Description finds a photo without matching text

- **WHEN** Alice searches `Hund im Schnee` and her household has a photo of a dog in snow whose file name and metadata contain neither word
- **THEN** that photo is among the first 10 results in `hybrid` mode

#### Scenario: Results respect authorization

- **WHEN** Bob searches `beach` and the best-matching photo is in Alice's private library that Bob cannot view
- **THEN** Bob's results do not contain it, and no snippet, facet count or rank reveals it

#### Scenario: Nobody else finds a private photo

- **WHEN** Alice's private photo of a dog was read, and `Hund` is searched by Bob (a member without access), by a guest, by a member whose share of the photo has ended, and by a member of another household
- **THEN** none of them gets the photo or a sign that it exists, through `GET /api/v1/search`, `core_search`, the web launcher or the Photos app, while Alice finds it in all four

#### Scenario: Household the caller is not in

- **WHEN** a signed-in person searches with the ID of a household they are not a member of
- **THEN** the request is refused before the search text is sent to the worker

#### Scenario: Same result over REST and MCP

- **WHEN** Alice searches `birthday cake` with `type=photos/asset` through `GET /api/v1/search` and through `core_search` with the same arguments
- **THEN** both return the same items in the same order

#### Scenario: Query embedding fails

- **WHEN** the worker is unreachable during a `hybrid` search
- **THEN** the query embedder returns an error within 2 seconds, further searches in the next 30 seconds do not ask the worker at all, and the search answers 200 with lexical results and `semantic: false` (requirement "Unified search degrades when the query embedder fails")

#### Scenario: Worker busy with photos

- **WHEN** the worker does not answer a search text in time
- **THEN** the search answers with lexical results and `semantic: false`, further searches in the next 5 seconds do not ask the worker, and the first one after that asks it again

#### Scenario: Query text not retained

- **WHEN** a member searches `Arztbrief Anna`
- **THEN** the query text is not written to any photos table, job payload or log line by the photos module or the worker, and it leaves the server neither from Stube nor from the worker

### Requirement: People are found through the person search source

Asset search documents SHALL carry no person names and no person IDs: photo-intelligence adds only the embedding to them. Named, not hidden persons SHALL be indexed as `photos/person` documents (title = name) whose hits pass person `view` and the visible-face rule, and show only while face recognition is on. Renames, merges, splits, hiding and deletion SHALL resubmit the affected person documents in the same transaction.

#### Scenario: Member finds a person by name

- **WHEN** person "Oma" is named and Alice, a member, searches `Oma`
- **THEN** the results contain the `photos/person` hit "Oma", and opening it lists her photos through the person filter

#### Scenario: Guest cannot find photos by a person's name

- **WHEN** a guest who may view photos of "Oma" searches `Oma`
- **THEN** the results contain no person hit and no photo matched by that name, and no item carries a person ID

#### Scenario: Rename propagates

- **WHEN** person "Oma" is renamed to "Oma Gisela"
- **THEN** within one index drain, a member's search for `Gisela` returns that person

#### Scenario: Hidden person

- **WHEN** a person is hidden
- **THEN** their person document is removed from the index

#### Scenario: Name of somebody the member does not see

- **WHEN** Bob, a member who may see no photo of "Oma", searches `Oma`
- **THEN** the results contain no person hit, and the other hits are the same as if nobody had that name

#### Scenario: Face recognition off

- **WHEN** face recognition is off and Alice searches `Oma`
- **THEN** the results contain no person hit

#### Scenario: Face data deleted

- **WHEN** a household admin deletes all face data with `DELETE /api/photos/v1/faces`
- **THEN** after the purge completes no `photos/person` document of the household remains

#### Scenario: Same result over REST and MCP

- **WHEN** Alice searches `Oma` with `type=photos/person` through `GET /api/v1/search` and through `core_search`
- **THEN** both return the same person hit

### Requirement: Embeddings are derived data

Image embeddings SHALL be rebuildable from the photos and the models alone. They SHALL NOT be included in household or account exports, SHALL NOT be returned by any REST endpoint or MCP tool, and SHALL be deleted with the asset, with the photos module's data purge and with the household.

#### Scenario: Asset deleted

- **WHEN** an asset is deleted
- **THEN** its stored embeddings are deleted in the same delivery, and its search document and vectors are removed by search

#### Scenario: Export excludes embeddings

- **WHEN** a household owner exports the household
- **THEN** the archive's `photos/` folder contains no embedding, vector or model file

#### Scenario: Module purge

- **WHEN** the household owner purges the photos module's data
- **THEN** every embedding, face, person and processing-state row of the household in `m_photos` is deleted

### Requirement: Intelligence section of the Photos status

Photo-intelligence SHALL fill the `intelligence` section of Photos' `GET /api/photos/v1/status` (and its MCP counterpart `photos_status`) through the intelligence hook: semantic availability and model key, and face recognition state and model key. Only principals with `manage` on `core/household` SHALL also see the worker state, processed, pending and failed counts and the active re-cluster run. Photo-intelligence SHALL add no status endpoint of its own.

#### Scenario: Member view

- **WHEN** Bob, a member, reads `GET /api/photos/v1/status`
- **THEN** its `intelligence` section has `semantic.enabled`, `semantic.model`, `semantic.reading`, `faces.enabled` and no `worker`, `processed`, `pending` or `failed` members

#### Scenario: Admin view

- **WHEN** Alice, a household admin, reads the status during a backfill
- **THEN** the `intelligence` section includes `semantic.processed`, `semantic.pending` and `semantic.failed`, and for faces the same plus `persons`

#### Scenario: Whether face data is stored

- **WHEN** Alice reads the status while face recognition is off
- **THEN** `faces.data` is `stored` while any face or person is left, `deleting` while all face data is being deleted, and otherwise `none`; Bob gets `faces.enabled` without `data`

#### Scenario: Same result over REST and MCP

- **WHEN** Alice reads the status through REST and through `photos_status`
- **THEN** both carry the same `intelligence` section

#### Scenario: Missing scope

- **WHEN** a token without `photos:read` reads the status
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no intelligence data is computed

#### Scenario: Worker down

- **WHEN** the worker does not answer within 2 seconds while the status is read
- **THEN** the status is 200 for everybody, and an admin's carries `worker.state` `unreachable` once the worker has not answered for 10 minutes

### Requirement: Reprocessing on request

`POST /api/photos/v1/intelligence/reprocess` with `{"target": "semantic" | "faces" | "all", "scope": "failed" | "all"}` SHALL require `manage` on `core/household`, `photos:write` and `core:admin`, SHALL queue reprocessing of the household's matching assets and answer 202 with the job. It SHALL support `Idempotency-Key`. `scope=failed` clears failure marks so failed assets are tried again; `scope=all` marks every asset for reprocessing with the active models.

#### Scenario: Retry failed assets

- **WHEN** Alice posts `{"target":"semantic","scope":"failed"}`
- **THEN** the response is 202 with `job`, and every asset counted in `semantic.failed` is attempted again

#### Scenario: Member denied

- **WHEN** Bob, a member without `manage`, posts a reprocess request
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and nothing is queued

#### Scenario: Retried request

- **WHEN** Alice repeats the request with the same `Idempotency-Key` and body
- **THEN** the response replays the first 202 with the same job and `Idempotency-Replayed: true`, and no second job is queued

#### Scenario: Faces off

- **WHEN** Alice posts `{"target":"faces"}` while face recognition is off
- **THEN** the response is 409 with problem type `urn:stube:problem:photos:faces-disabled`

#### Scenario: Invalid target

- **WHEN** the body is `{"target":"ocr"}`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and pointer `/target`

### Requirement: Unified search degrades when the query embedder fails

When a query embedder returns an error or takes longer than 2 seconds, search in `hybrid` mode (the default) SHALL answer 200 with lexical-only ranking and the response member `semantic: false`; in `semantic` mode it SHALL answer 503 with problem type `urn:stube:problem:search:semantic-unavailable` and `Retry-After`. A successful hybrid response SHALL carry `semantic: true`. This amends search-and-activity's search API.

#### Scenario: Worker down during hybrid search

- **WHEN** the ML worker is stopped and Alice searches `Strand` through `GET /api/v1/search`
- **THEN** the response is 200 with lexical results from Files, Photos and Music and `semantic: false`

#### Scenario: Semantic mode while down

- **WHEN** the worker is stopped and a client requests `mode=semantic`
- **THEN** the response is 503 with problem type `urn:stube:problem:search:semantic-unavailable` and `Retry-After`

#### Scenario: Same result over REST and MCP

- **WHEN** the worker is stopped and Alice runs the same query through `GET /api/v1/search` and `core_search`
- **THEN** both return the same lexical items and `semantic: false`

#### Scenario: Authorization unchanged

- **WHEN** the worker is stopped and Bob searches for a term that matches Alice's private photo
- **THEN** Bob's lexical results do not contain it

### Requirement: A slow worker holds up no other request

An omitted search mode SHALL behave as `hybrid` where a query embedder exists. The search text SHALL be embedded before the search opens its database transaction, and only when a searched type has vectors. `semantic` SHALL be `true` exactly when vectors took part in the search.

#### Scenario: Files search without a mode while the worker is down

- **WHEN** the worker is stopped and a member searches for a file name without naming a mode
- **THEN** the response is 200 with the file within 3 seconds

#### Scenario: Search in Files only

- **WHEN** the worker hangs and a member searches with `type=files/file`
- **THEN** the worker is not asked, and the answer carries `semantic: false`

#### Scenario: Many searches while the worker hangs

- **WHEN** more searches than the connection pool has connections wait for a worker that does not answer
- **THEN** other requests still get a database connection

### Requirement: A person's own matches are found behind other people's

When the caller may open more objects than `[search] prefilter_limit`, the semantic list SHALL hold the nearest `[search] scan_window` objects the caller may view among the nearest `[search] semantic_scan_max` candidates within the space's maximum distance. All those candidates SHALL be checked. This amends search-and-activity's requirement "Ranking is computed over visible documents only" for the semantic list; the word list keeps its window.

#### Scenario: Own match behind 600 private photos, large library

- **WHEN** Bob may open more objects than `prefilter_limit`, 600 private photos of Alice are closer to `Hund` than Bob's own photo of a dog, and Bob searches `Hund`
- **THEN** Bob's photo is in his results

#### Scenario: Own match behind 600 private photos, small library

- **WHEN** the same happens while Bob may open fewer objects than `prefilter_limit`
- **THEN** Bob's photo is in his results

### Requirement: Looking further reveals nothing

Results, facet counts and continuation of a semantic search SHALL be the same whether or not the household holds closer objects the caller may not view, as long as `semantic_scan_max` is not reached. The answer SHALL NOT say that it was reached. It SHALL NOT be sent before `[search] semantic_floor_ms`, which by default SHALL be longer than the longest search measured with the default bound and 100,000 photos.

#### Scenario: Hidden photos change nothing

- **WHEN** Bob runs the same search with and without Alice's 600 private photos in the household
- **THEN** both answers have the same items in the same order, the same facet counts and the same continuation, over REST and MCP

#### Scenario: Bound reached

- **WHEN** more private photos than `semantic_scan_max` are closer than Bob's only match
- **THEN** his match may be missing, and the answer looks like one without a match

### Requirement: Vectors of retired spaces are removed

When an embedding space is no longer declared by any search source or query embedder at startup, search SHALL delete that space's vectors from every household in background batches and drop the space's index once empty. This amends search-and-activity's storage.

#### Scenario: Model switch cleans up

- **WHEN** the instance switches from `clip-xlmr-b32` to `siglip2-b16` and restarts
- **THEN** the vectors of space `photos-clip-xlmr-b32-v1` are deleted in batches and its HNSW index is dropped, while `photos-siglip2-b16-v1` is served
