# Proposal

## Why

The MVP brief makes photo ML a must-have: members find photos by describing them ("Oma am Strand", "dog in the snow") and browse photos by the people in them. Family photo libraries hold faces of children and relatives, so this must run entirely on the household's own server, stay off unless a household opts in for faces, and be cheap enough for a NAS with no GPU. Search-and-activity already stores vectors and fuses semantic with full-text ranking, but it explicitly leaves producing embeddings and the ML worker out of scope (its `QueryEmbedder` is only a hook). Photos is specified in parallel and owns assets, previews and the face UI surfaces; nothing yet computes embeddings, detects faces or groups them into people.

## First release

The first release finds photos by what they show and leaves out faces. A member types "Hund" and sees photos of dogs that nobody described. It is on by default where the operator runs the worker, reads an existing library slowly in the background, and an admin can switch it off, which deletes what was stored. Design D0 states its scope, limits and the origin of the model; tasks.md lists its steps.

## What Changes

- **New `stube-ml` worker** (Rust + ONNX Runtime, separate process and container, brief decision 9): a local HTTP API (`/v1/image-embeddings`, `/v1/text-embeddings`, `/v1/faces`, `/v1/info`, `/v1/models`, `/healthz`, `/readyz`, metrics) behind a bearer token; commands `serve`, `fetch-models`, `healthcheck`; a non-root container image without weights; dynamic batching; CPU only in the MVP; thread, batch, queue and memory limits sized for a NAS; idle unload. It stores nothing, logs no content and opens no outbound connection while serving.
- **Model catalog and install-time fetch**: a pinned catalog (`models.lock`) of open-weight models with licences compatible with distributing Stube under the AGPL: OpenCLIP `xlm-roberta-base-ViT-B-32` (MIT, multilingual, default) and SigLIP 2 base/16 (Apache-2.0, quality profile) for image and text embeddings; YuNet (MIT) for face detection; SFace (Apache-2.0, default) and AuraFace v1 (Apache-2.0, quality profile) for face embeddings. `stube-ml fetch-models` downloads them at install time, verifies SHA-256 and size, and the worker refuses files that do not match. InsightFace `buffalo_l` and other non-commercial or research-only weights are rejected.
- **Photos jobs that use the worker** (in the `photos` module crate, queue `ml`; Photos' in-crate `PhotoIntelligence` hook is the only coupling, and this change implements it, including `preview_ready()`): embed new and changed assets from their previews; track the model and version of every embedding and re-embed when the instance changes models; detect and embed faces; cluster faces incrementally into `photos/person`; household re-cluster runs; carry people over when the face model changes.
- **People**: this change owns persons, faces and embeddings (reconciliation F2): the `photos/person` object type (authorization type with guests unable to see persons, object resolver, events `created|updated|merged|deleted`, search source, MCP tools) with rename, hide, merge, split, face reassignment and per-person delete.
- **Semantic search**: a `QueryEmbedder` for the active model's space; asset documents carry the image embedding (never person names or IDs, so guests and link visitors cannot find photos by a person), and named persons are a `photos/person` search source, so the photos search hook and unified search (`GET /api/v1/search`, `core_search`) gain text-to-image search and, for members, people search.
- **Search degradation amendment** (reconciliation F18): unified search answers lexical-only with `semantic: false` when the query embedder fails, and vectors of retired spaces are removed.
- **Storage**: tables in `m_photos` (image embeddings as `real[]`, face embeddings as `real[]`, compared exactly without an index); for search in the core, HNSW chosen over IVFFlat and sized for ~200k photos per household.
- **Privacy**: faces opt-in per household (setting `face_recognition`, default off); turning it off stops processing and `DELETE /faces` (REST only) deletes all face data; per-person delete suppresses re-detection; embeddings are derived data, rebuildable, never exported, and purged with the module.

Placement: module. Everything server-side lives in the `photos` module crate and the new `stube-ml` binary with its pure helper crate `stube-ml-proto`. The SDK gains the method `Search::refresh` and the field `SearchPage::semantic` (design D1), and `stube-search` changes how it treats a missing worker and looks behind other people's photos (D20). Otherwise the change uses `SearchSource`, `QueryEmbedder`, `JobKind`, `RecurringJob`, `EventSubscriber`, `AuthzTypeDef`, `ObjectResolver`, `ToolSpec` and `RouteSpec` as the core changes define them.

REST endpoints added (all under `/api/photos/v1`):

- `POST /intelligence/reprocess`, `POST /intelligence/recluster`, `GET /intelligence/recluster/{id}`.
- `GET /persons`, `GET /persons/{id}`, `PATCH /persons/{id}`, `DELETE /persons/{id}`, `POST /persons/{id}/merge`, `POST /persons/{id}/split`, `POST /persons/{id}/assets/remove`, `GET /persons/{id}/faces`.
- `GET /assets/{id}/faces`, `PUT /faces/{id}/person`, `GET /faces/{id}/thumbnail`, `DELETE /faces`.
- Filled through the hook, not added: the `intelligence` section of Photos' `GET /api/photos/v1/status` (and `photos_status`).
- Changed: `GET /api/v1/search` and `core_search` gain the photos semantic space, `photos/person` hits and the `semantic` response member; `mode=semantic` answers 503 when the embedder fails.

MCP tools added: `photos_list_persons`, `photos_get_person`, `photos_list_person_faces`, `photos_list_asset_faces`, `photos_update_person`, `photos_merge_persons`, `photos_split_person`, `photos_take_off_person`, `photos_assign_face`, `photos_delete_person`. `DELETE /faces`, reprocess, re-cluster and face thumbnails are REST only (design D12).

Worker API (internal, not reachable through the gateway): `GET /healthz`, `GET /readyz`, `GET /v1/info`, `GET /v1/models`, `GET /metrics`, `POST /v1/image-embeddings`, `POST /v1/text-embeddings`, `POST /v1/faces`.

## Standards

- RFC 9457 problem details (Stube and worker errors), CloudEvents 1.0 (`dev.stube.photos.person.*`), IETF Idempotency-Key draft, RFC 7396 JSON Merge Patch (`PATCH /persons/{id}`), RFC 6750 bearer tokens (worker authentication), RFC 7578 `multipart/form-data` (image upload to the worker), OpenMetrics text format (worker `/metrics`).
- ONNX (opset ≥ 17) as the model exchange format, so the worker does not depend on a training framework.
- Metadata Working Group (MWG) Regions in XMP for face names: read from photos' XMP through `imported_regions` and written to sidecars and exports through `named_regions` (design D11, D14, D18).
- No standard exists for an ML inference API between two local processes; the worker API follows Stube's REST conventions and is versioned under `/v1`.

## Non-Goals

- Cloud inference or any external ML API; nothing leaves the server, ever.
- GPU inference (CUDA, OpenVINO and other execution providers) in the MVP; the worker runs on CPU only.
- Model training or fine-tuning on household data; thresholds are fixed per model, not learned per household.
- Video understanding beyond the poster preview photos provides; OCR; object tags or captions; duplicate detection; "similar photos" search (the embeddings allow it later).
- Linking a person to a Stube account, face-based sign-in or any biometric identification outside the household's library.
- Sharing people across households; persons are household-scoped.
- Import of face data from other tools' databases (Immich, digiKam, Lightroom catalogues); MWG regions in the photos' own XMP are imported and exported.
- Web and Flutter screens for people (photos and client-architecture own the surfaces; this change provides the API they call). For search by what a photo shows, this change adds only the switch and one line to screens that exist.
- A Python worker or PyTorch runtime; the reference Python scripts used to produce golden test vectors are development tools, not shipped.

## Capabilities

### New Capabilities

- `ml-worker`: the `stube-ml` process: local HTTP API, authentication, health, model catalog and install-time fetch with checksums, batching, resource limits, the container image, the reserved `ml-worker` problem namespace and the guarantee that no content leaves the process or the server.
- `photo-embeddings`: image and text embeddings for photos: embedding jobs, model version tracking and re-embedding, storage, the query embedder, and semantic and people search through the photos search hook and unified search.
- `face-recognition`: per-household opt-in, face detection and embedding, incremental clustering into `photos/person`, people management (rename, hide, merge, split, reassign, delete), re-cluster runs, and deletion of face data, over REST and MCP.

### Modified Capabilities

None (no main specs exist yet). The search-and-activity amendment is specified as requirements of `photo-embeddings` and implemented in group 25; what this change needs from photos and distribution is listed in design.md, "Cross-change needs".

## Dependencies

Builds on all eight core changes (core-foundation, api-gateway, identity, authorization, jobs-and-events, mcp-host, blob-storage, search-and-activity) and on the MVP change `photos`: its crate, `PhotoIntelligence` hook and `PhotosStore`, settings schema, status endpoint and search source must exist before groups 8 onward (cited with `Requires:` lines). Distribution builds and ships the image from group 24. Groups 1 to 7 (the worker) need only the repository's build tooling and can land first.

## Impact

- New crates `server/crates/stube-ml` (binary) and `server/crates/stube-ml-proto` (helper: catalog, wire types, fake worker for tests).
- `server/crates/stube-photos` gains intelligence jobs, tables (migrations in schema `m_photos`), routes, tools and the `photos/person` type.
- New dependencies: `ort` (ONNX Runtime bindings, MIT/Apache-2.0), `tokenizers` (Apache-2.0), `image` and `fast_image_resize` in the worker; `reqwest` with rustls in the worker's `fetch-models` subcommand and in photos' ML client (loopback only).
- PostgreSQL needs pgvector ≥ 0.8 (already required by search-and-activity).
- OpenAPI document grows; the Dart client is regenerated.
- Distribution ships a second container (`stube-ml`) and a model volume.
