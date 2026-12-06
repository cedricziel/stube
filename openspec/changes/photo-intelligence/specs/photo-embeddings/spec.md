# Spec Delta

## Purpose

Makes every photo findable by describing it in words, in the household's own language, through the photos search and unified search, with embeddings computed on the server and treated as rebuildable derived data.

## ADDED Requirements

### Requirement: New and changed photos are embedded

When Photos calls the intelligence hook's `preview_ready()` for an asset (new, or with a new revision) with `wants.embedding` set, photo-intelligence SHALL compute its image embedding with the active image-text model (`[modules.photos] clip_model`, default `clip-xlmr-b32`) in a background job on the `ml` queue, and store it with the model key and asset revision. Managed and external-mount assets SHALL be treated alike.

#### Scenario: Uploaded photo becomes searchable

- **WHEN** Alice's phone backs up `IMG_0042.jpg` showing a dog on a beach and photos creates its preview
- **THEN** within 2 minutes on reference hardware with an idle queue, the asset has an embedding for `clip-xlmr-b32@1` and a semantic search for `dog on the beach` by Alice returns it

#### Scenario: Asset edited

- **WHEN** an asset's revision changes because it was rotated
- **THEN** the asset is embedded again from the new preview and the stored revision is the new one

#### Scenario: Existing library backfilled

- **WHEN** the worker is first connected to an instance whose household already has 10,000 photos
- **THEN** every asset with a ready preview is embedded without any user action, and the `intelligence` section of `GET /api/photos/v1/status` reports `semantic.pending` decreasing to 0

#### Scenario: Worker unavailable

- **WHEN** the worker is unreachable while assets wait to be embedded
- **THEN** the jobs retry with backoff and error code `ml-unavailable`, no asset is marked failed, and embedding resumes when the worker returns

#### Scenario: Unreadable image

- **WHEN** the worker answers `image-invalid` for an asset five times
- **THEN** the asset is marked failed for the active model, it is counted in `semantic.failed`, and it is not retried until an administrator requests a reprocess or the asset changes

#### Scenario: Household turned semantic search off

- **WHEN** the household setting `semantic_search` is `false` and a photo's preview becomes ready
- **THEN** `preview_ready()` queues no embedding for it

#### Scenario: Module disabled

- **WHEN** the photos module is disabled for a household
- **THEN** no embedding job runs for that household, and stored embeddings are kept until the module is turned on again or its data is purged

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

#### Scenario: Same result over REST and MCP

- **WHEN** Alice searches `birthday cake` with `type=photos/asset` through `GET /api/v1/search` and through `core_search` with the same arguments
- **THEN** both return the same items in the same order

#### Scenario: Query embedding fails

- **WHEN** the worker is unreachable during a `hybrid` search
- **THEN** the query embedder returns an error within 2 seconds, and the search answers 200 with lexical results and `semantic: false` (requirement "Unified search degrades when the query embedder fails")

#### Scenario: Query text not retained

- **WHEN** a member searches `Arztbrief Anna`
- **THEN** the query text is not written to any photos table, job payload or log line by the photos module or the worker

### Requirement: People are found through the person search source

Asset search documents SHALL carry no person names and no person IDs: `document_extras` returns only the embedding. Named, not hidden persons SHALL be indexed as `photos/person` documents (title = name) whose hits pass person `view` and the visible-face rule. Renames, merges, splits, hiding and deletion SHALL resubmit the affected person documents in the same transaction.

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

Photo-intelligence SHALL fill the `intelligence` section of Photos' `GET /api/photos/v1/status` (and its MCP counterpart `photos_status`) through the intelligence hook: semantic availability and model key, face recognition state and model key, and the worker state (`ready`, `degraded`, `unreachable`). Only principals with `manage` on `core/household` SHALL also see processed, pending and failed counts and the active re-cluster run. Photo-intelligence SHALL add no status endpoint of its own.

#### Scenario: Member view

- **WHEN** Bob, a member, reads `GET /api/photos/v1/status`
- **THEN** its `intelligence` section has `semantic.enabled`, `semantic.model`, `faces.enabled`, `worker.state` and no `processed`, `pending` or `failed` members

#### Scenario: Admin view

- **WHEN** Alice, a household admin, reads the status during a backfill
- **THEN** the `intelligence` section includes `semantic.processed`, `semantic.pending` and `semantic.failed`, and for faces the same plus `persons`

#### Scenario: Same result over REST and MCP

- **WHEN** Alice reads the status through REST and through `photos_status`
- **THEN** both carry the same `intelligence` section

#### Scenario: Missing scope

- **WHEN** a token without `photos:read` reads the status
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no intelligence data is computed

#### Scenario: Worker down

- **WHEN** the worker does not answer within 2 seconds while the status is read
- **THEN** the status is 200 with `worker.state` `unreachable`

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

### Requirement: Vectors of retired spaces are removed

When an embedding space is no longer declared by any search source or query embedder at startup, search SHALL delete that space's vectors from every household in background batches and drop the space's index once empty. This amends search-and-activity's storage.

#### Scenario: Model switch cleans up

- **WHEN** the instance switches from `clip-xlmr-b32` to `siglip2-b16` and restarts
- **THEN** the vectors of space `photos-clip-xlmr-b32-v1` are deleted in batches and its HNSW index is dropped, while `photos-siglip2-b16-v1` is served
