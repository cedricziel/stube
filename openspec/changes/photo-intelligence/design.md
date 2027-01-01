# Design

## Context

Requirements are in `specs/ml-worker`, `specs/photo-embeddings` and `specs/face-recognition`; motivation in proposal.md. The MVP brief is binding, in particular decision 1 (`photos/person`, global IDs, event names), decision 2 (photos indexes Files, derived data belongs to the deriving module) and decision 9 (separate `stube-ml` process over local HTTP, models downloaded at install with pinned checksums, nothing leaves the server, faces opt-in and deletable, embeddings derived, not exported, purged with the module). The MVP reconciliation (`docs/mvp-reconciliation.md` on `docs/mvp-brief`) is binding too: F2 (this change owns persons, faces and embeddings; Photos' `PhotoIntelligence` hook is the only coupling), F4 (worker image, command and endpoint names, CPU only), F18 (this change amends search degradation) and F26 (the `ml-worker` namespace).

This change uses and does not redefine:

- core-foundation: `Module`, `Manifest`, `Contributions`, `ModuleCtx`, `TxScope`, `HouseholdTx`, the RLS helpers, forward-only schema-only migrations (D5, D6), `Problem` (D8), configuration and module secrets (D9), household modules (D14), `ObjectResolver` (D15), settings (D16), exporters and purge (D17, D14).
- api-gateway: `RouteSpec`/`RouteMeta`, scopes, `Idempotency-Key` (`Replay`), sealed cursors, `If-Match`.
- authorization: `AuthzTypeDef`, `Authz::check`/`check_batch`/`list_objects`.
- jobs-and-events: `JobKind`, `RecurringJob`, `EventType`, `EventSubscriber`, `JobCtx`, queues and `stube worker --queues ml`.
- mcp-host: `ToolSpec`, `ToolAnnotations`, `Exposure`, confirmation of destructive tools, idempotency over MCP, parity cases.
- search-and-activity: `SearchSource`, `IndexDocument.embeddings`, `EmbeddingSpace`, `QueryEmbedder`, `core.search_embeddings` with one HNSW index per space, hybrid fusion.

The photos module itself (crate, assets, previews, the `PhotoIntelligence` hook and `PhotosStore`, search source and document builder, settings schema, `GET /status`, exporter, people UI, the `person=` filter) is specified by the `photos` change. This change reaches Photos data only through that hook (D18).

## Goals / Non-Goals

**Goals:**

- Text-to-image search in German, English and other household languages, from the first photo, on a NAS without GPU.
- Faces grouped into people that stay stable across new photos, model upgrades and re-clustering, with every human correction respected.
- No image, query or embedding leaves the server; the server process never loads a model; the worker holds no state and no credentials besides its token.
- Deleting is easy and complete: per person, all faces of a household, or the whole module.
- Deterministic tests without downloading large models in `make check`.

**Non-Goals:**

- Learning thresholds per household, captions, OCR, object tags, video understanding (proposal "Non-Goals").
- A core `ml` capability for other modules (see "Open Questions").

## Decisions

### D0. First release: find photos by what they show, on by default

The user decided to build the search part first, without faces. This section says what that release contains; where a later section says more, the rest waits. Groups that are not in the table below stay open for faces (#2666) and for changing the model.

**What a person gets.** They type "Hund" in the search of the Photos app or on the web start page and see photos of dogs, although no name, place or description says so. No new screen, no names of people, no labels on photos.

**Where it runs.** Everything runs on the household's own server. The worker sits on a network without a route out; no picture, vector or search text leaves the server. Only `stube-ml fetch-models` downloads anything, once, and it sends nothing about the household.

**The model.**

| | |
| --- | --- |
| Model | `clip-xlmr-b32@1`: OpenCLIP XLM-RoBERTa base with ViT-B/32, German and English among its languages |
| Origin | LAION's published checkpoint at a pinned revision, exported by `tools/ml-export` (D6) and published as an asset of Stube's own GitHub release `models-2027.2` |
| Licence | MIT; the licence and a notice with the source revision are installed beside the model |
| Download | 640 MB: `visual.onnx` 351,781,430 bytes, `textual.onnx` 279,104,527, `tokenizer.json` 9,096,718, licence and notice. The `default` profile also brings the two face models (39 MB), which nothing asks for until faces are built |
| Verification | size and SHA-256 of every file are pinned in `models.lock`, which is compiled into the worker. They are checked while downloading and again at every start; a file that differs is not used (D6) |

**On by default, and what that means.** The household setting `semantic_search` is `true`, for new households and for those that exist when the server is updated. It has an effect where a worker is configured. Starting the worker is the operator's step, because it needs memory and a download that an update must not take by itself: the Compose profile `ml`, and the worker's address and token file for the server. The server gets these two only when `.env` sets them, because a server from before this release refuses a setting it does not know, and a new Compose file must still start an older image. A server without a worker starts and searches as before: it reads no photo, waits for nothing and shows members no notice.

**Limits on a small home server.**

| | limit | what enforces it |
| --- | --- | --- |
| Memory of the worker | 1.5 GB | container limit in Compose, changeable in `.env`; the worker refuses models beyond `max_memory` 1 GiB. Expected: about 0.8 GB while reading, 0.3 GB otherwise (Python measurement; task 24.4 measures the worker) |
| CPU of the worker | 2 cores, and only what others leave | container limit `cpus: 2`, changeable in `.env`, and 2 threads, with `cpu_shares: 256`, a quarter of the normal weight, so the server and the database come first |
| Memory in the server | one batch: at most 4 previews and 64 MiB | the job reads no more before it calls the worker |
| Searching while photos are read | a search text waits for one batch at most | 4 photos per call, although the worker takes 16 |
| Work at a time | one batch per server | queue `ml`, concurrency 1, priority -1 |
| Existing library | at most half the time | after each batch of library photos the job rests as long as the batch took, so the average is about one core |

A server with less than 4 GB of memory should not run the worker; the guide says so.

**The first reading of an existing library.** Order of work: photos that are new or changed, then the library, newest photo first. Nothing is held in memory between batches: each photo has a row, so a restart, an update or a stopped worker costs at most one batch, and reading goes on where it stopped. An operator can stop the `ml` container at any time.

**It never delays anything else.** Uploads, metadata and previews use their own queues, and no transaction stays open while the model works. Before each batch the job looks for previews that are being made in the household, and waits while there are any (D9). A photo whose preview hangs, for example on a disk that is not connected, holds it back for at most 10 minutes. The job cannot see other households, so between households the CPU weight decides. When faces are built, a due face is read before a photo of the library.

**Switching it off.** A person with `manage` on the household changes `semantic_search` over `PATCH /api/v1/settings/photos/household` or in System → Search. Then no further photo is read, and the vectors in Photos and in the search index, the reading state and the "first reading done" mark are deleted (D14). This works without a worker too. Switching it on again starts a new first reading.

**"Still reading".** A person who finds no dog in the first hour would think the search is broken. Until the household's first reading is complete, the results say: "Your photos are still being read. Some may be missing here." There is no count. The mark is one row per household; photos added later do not bring the line back, because that would tell one person that another is uploading, and photos that cannot be read count as done.

**An admin learns why nothing is found.** While the setting is on, a person with `manage` on the household sees one line in System → Search with a link to the guide's step when no worker is configured, or when the worker has not answered for 10 minutes. The Photos status carries the same state (`worker.state`: `not-configured`, `ready`, `degraded`, `unreachable`) for them alone, over REST and MCP. Members get neither the line nor the member: they cannot do anything about it. `photos.ml-kick` looks at the worker every minute while the search is on and keeps since when it has not answered (`ml_household_state.worker_silent_since`, migration 0023), so the 10 minutes also count over a restart of the server and when the jobs run in another process. Until they are over the state is `degraded`.

**Who finds what.** Vectors go through the same search as words: the query stays inside the household by RLS, and the source's permission on `photos/asset` (`library`) is checked on each photo before anything is returned. A photo shared only through an album is therefore not found by the person it was shared with, as today. Denied cases are proven over REST and MCP with the real engine, and in the web launcher and the Photos app with the two accounts of a real server: another household, a guest, another member's private photo, an ended share.

**Not in this release:** faces and people (13 to 20 in part), changing the model (11, 12.3, 25.3), the `quality` model (its photo part was exported for one picture at a time while the server sends up to 4), videos (only photos are read; the paired clip of a Live Photo is not a photo of its own), a search field in Photos on the web.

| step | tasks | what it leaves behind |
| --- | --- | --- |
| 1 | 25.1, 25.2 | search answers with words when the worker is missing or slow |
| 2 | 24.1 to 24.3, then 8.2 and 24.4 to 24.6 | worker image; then the Photos settings, token, limits, server settings in Compose, the guide's step for starting it. The settings come first because the server refuses to start with a setting it does not know |
| 3 | 8.1a, 9.1, 9.3 | tables, connection, check of the model version |
| 4 | 10.0, 10.1, 10.3, 10.4, 12.1a, 19.3a | new photos are read, and their vectors are in the search index; deleted with the photo |
| 5 | 10.2, 10.5, 19.5 | the library is read within the limits; the switch and its deletion |
| 6 | 25.5 | own matches behind many private ones are found |
| 7 | 9.2, 12.1b, 12.4 | searches use the vectors |
| 8 | 20.1a, 20.5 | "still reading" over REST and MCP, the switch and the line on the web |
| 9 | 20.6, 22.3a, 23.1a | the Photos app asks for it; test from upload to result; guide |

### D1. Placement and crates

| crate | kind | owns |
| --- | --- | --- |
| `stube-ml-proto` (new) | `helper` | model catalog types and the embedded `models.lock`, wire types of the worker API (serde), the async client used by photos (`MlClient`, `reqwest` + rustls, loopback or configured URL only), and `FakeWorker` (feature `testing`): a deterministic in-process worker for module tests |
| `stube-ml` (new) | `bin` | `stube-ml serve`, `stube-ml fetch-models`, `stube-ml healthcheck`, `stube-ml bench`; ONNX Runtime sessions, preprocessing, tokenizers, batching; depends on `stube-ml-proto` and no other workspace crate |
| `stube-photos` (from the photos change) | `module` | everything server-side in this change, in `stube_photos::intelligence`: the `PhotoIntelligence` implementation, tables, jobs, routes, tools, the `photos/person` type, the query embedder; depends on `stube-sdk` and `stube-ml-proto` only |

Why not a separate `ml` module: decision 1 fixes the module ids and object types, `photos/person` belongs to `photos`, and modules never call each other. Face rows reference assets and person documents feed photos' search documents in the same transaction, which works only inside one module. Why not a core service: only photos needs ML in the MVP; the config rule says a core addition must name two modules that need it.

Why the photos module calls the worker with its own HTTP client and not through the reserved `http_outbound` capability: `http_outbound` is household-controlled egress with SSRF protection that refuses loopback and private addresses. The worker URL is instance configuration set by the operator, never user input, and the worker is on loopback or the private container network, which is exactly what an SSRF guard must refuse. `MlClient` connects only to `ml_url`, follows no redirects and sends nothing but previews and query texts. A dependency on a third-party crate is allowed for modules; the architecture check governs internal edges only. `stube-ml` declares `kind = "bin"` but must not depend on any core crate; task 1.1 adds an architecture-check rule for that (bins named `stube-ml*` may depend on `helper` crates only).

There is no Cargo feature: the implementation is always compiled in, and whether a worker is configured decides whether it reads photos. A feature would add a second build to test and could not remove stored results when somebody switches the search off.

SDK surface: two additions. The larger one is `Search::refresh(tx, doc)`, the next minor of the module contract when it lands. It queues a document like `index` and also replaces one of the same revision, which the core already does for its own index runs. Without it, a vector that arrives after the photo would have to raise the photo's revision, and every phone would load its whole library again: 20,000 changed photos for a change nobody can see. Two modules need it: Photos for vectors, and Files, whose text read from a scan arrives after the file and which today keeps a counter of its own for the document's revision. The method has a default that reports it as unsupported, so existing implementations of the trait still compile; its WIT mapping is one more function with the signature of `index`. `SearchPage` gains the field `semantic` (D20), a minor bump of its own when task 25.1 lands. No other `Module`, `ModuleCtx`, contribution type, web module contract or Dart SDK package changes. The contributions used are already WIT-expressible: `QueryEmbedder` and `SearchSource` in search-and-activity D1, `JobKind`/`EventSubscriber` in jobs-and-events D2, `AuthzTypeDef` in authorization D2, `ToolSpec` in mcp-host. The worker is outside the module boundary entirely; a future WASM photos module would reach it through the same HTTP API via `wasi:http/outgoing-handler` with a host allow-list (noted for the WASM host change, not needed now).

### D2. Worker runtime: Rust and ONNX Runtime

Chosen: Rust with ONNX Runtime through the `ort` crate (MIT/Apache-2.0; prebuilt runtime binaries; only the CPU execution provider is used in the MVP, GPU providers are out of scope per reconciliation F4) [S12], tokenisation with Hugging Face `tokenizers` (Apache-2.0) from each model's `tokenizer.json` [S13], decoding with `image` and resizing with `fast_image_resize`.

| criterion | Rust + ONNX Runtime | Python (PyTorch or onnxruntime) |
| --- | --- | --- |
| Toolchain | same as the server: `make check`, clippy, cargo-deny, one CI | second toolchain, pip lock, separate lint and test setup |
| Image size and memory | ~40 MB binary + ~25 MB runtime; no interpreter | PyTorch CPU ≥ 700 MB; onnxruntime-only ~200 MB with Python |
| Supply chain | `cargo-deny` already gates crates | separate audit of wheels |
| Model coverage | any model exported to ONNX; we export once (D6) | widest, run models as published |
| Preprocessing parity | must match reference transforms; tested against golden vectors (D17) | reference libraries directly |

The deciding factors are one toolchain and the NAS footprint. The risk, preprocessing or tokenisation drifting from the reference implementation, is closed by golden vectors produced once with the reference Python libraries (a dev-only script, not shipped) and checked into fixtures; CI fails when any golden embedding differs by more than the tolerance of D17.

### D3. Worker API

Base URL `ml_url` (default `http://127.0.0.1:8091`). JSON bodies, `multipart/form-data` for images, errors as RFC 9457 problems with types `urn:stube:problem:ml-worker:<slug>` (a namespace reserved for the worker; see cross-change needs). Bearer token on every route except `/healthz`, `/readyz` and `/metrics`. The route and command names follow distribution's container contract (reconciliation F4).

| route | request | response |
| --- | --- | --- |
| `GET /healthz` | – | 200 `{"status":"live"}` |
| `GET /readyz` | – | 200 once every configured model is verified and loaded once; else 503 `models-missing` / `models-loading` / `checksum-mismatch` with `models` |
| `GET /v1/info` | – | `{"api_version":1,"version","models":[{"key","files":[{"name","sha256"}]}]}` |
| `GET /v1/models` | – | `{"models":[{"key","task","dimension","licence","device","state","files":[{"name","sha256"}]}]}` |
| `POST /v1/image-embeddings` | `model`, `image`×1..`max_batch` | `{"model","results":[{"embedding":[…]} \| {"error":"image-invalid" \| "image-too-large" \| "image-unsupported"}]}` |
| `POST /v1/text-embeddings` | `{"model","texts":[…≤32]}` | `{"model","embeddings":[[…]]}` |
| `POST /v1/faces` | `model`, `image`×1..`max_batch` | `{"model","results":[{"width","height","faces":[{"box":[x,y,w,h],"landmarks":[[x,y]×5],"score","quality","embedding":[…]}]} \| {"error":…}]}` |
| `GET /metrics` | – | OpenMetrics text |

Limits: 32 MiB per image part, 50 megapixels declared size (checked from the header before decoding), 600 MiB per request; texts ≤ 1,000 characters. Images are decoded with EXIF orientation applied (previews from photos are already upright; originals never reach the worker). Embeddings are `f32`, L2-normalised; the server stores image embeddings as `real[]` (D7). `quality` is a blur-and-pose score: variance of the Laplacian of the aligned 112 × 112 crop, divided by the worker's fixed `blur_reference` of 1200 and clamped to [0, 1], then multiplied by a frontal-pose factor from landmark symmetry. This is a worker calibration constant, not a catalog field; model-specific calibration can be introduced with a catalog schema change if needed.

Worker problem types: `unauthenticated` 401, `validation` 400, `model-unavailable` 404, `batch-too-large` 413, `payload-too-large` 413, `overloaded` 503 (+`Retry-After`), `memory-limit` 503, `models-missing` 503, `models-loading` 503, `checksum-mismatch` 503, `internal` 500. The photos client maps them to job outcomes (D9) and never forwards worker problems to Stube clients.

Security: the token is ≥ 32 bytes from a file with no group or other permissions (for example `0400` or `0600`), compared with `subtle::ConstantTimeEq`. The worker binds to loopback by default; in containers it binds the private network of the app (distribution). TLS is not used on loopback or a private container network; a remote worker over an untrusted network is unsupported (documented). Request bodies live only in memory and are dropped after the batch; logging is restricted by a `tracing` filter test that asserts no field of the request types is recorded.

### D4. Batching and NAS resource limits

Per model, one `BatchQueue`: requests enqueue their images and await a oneshot. The runner takes up to `max_batch` images, waiting at most `batch_wait` after the first, preprocesses them one after the other, runs one ONNX session call and splits the results. Text and image towers have separate queues so queries never wait behind a 16-image batch; the text queue has `max_batch` 32 and `batch_wait` 5 ms.

| setting (env `STUBE_ML_*` or `stube-ml.toml`) | default | note |
| --- | --- | --- |
| `listen` | `127.0.0.1:8091` | `0.0.0.0:8091` in the container image |
| `token_file` | required | ≥ 32 bytes, no group or other permissions (e.g. `0400` or `0600`); `/run/ml/token` in the container |
| `model_dir` | `/models` | read-only at serve time |
| `models` | `default` | profile (`default`, `quality`) or explicit keys |
| `device` | `cpu` | only `cpu` in the MVP; any other value refuses startup (F4) |
| `threads` | `min(4, max(1, cores/2))` | intra-op threads per session (text, picture and both face sessions); leaves half a NAS CPU for Postgres and file serving |
| `max_batch` | 16 | images per inference call |
| `batch_wait` | 20 ms | |
| `max_queue` | 64 | images per model before 503 |
| `max_memory` | 2 GiB | sum of catalog estimates of loaded models |
| `idle_unload` | 15 min | image towers and face models |
| `keep_text_warm` | true | text tower of the active image-text model stays loaded |

ONNX Runtime sessions use `GraphOptimizationLevel::Level3`, the CPU memory arena with `arena_extend_strategy = kSameAsRequested` (so idle memory is not held at the batch peak), and inter-op threads 1. The process runs with `nice 10` in the distributed container (distribution) so interactive serving wins on contention. The Compose limits are in D0: 2 CPU cores, 1.5 GB of memory, `max_memory` 1 GiB, 2 threads. They hold for the `default` profile; the `quality` profile needs more.

Server side, the `ml` queue runs with `concurrency = 1` by default (`[jobs.queues.ml]`), so one household's batch is in flight at a time per Stube process and the worker's queue absorbs query traffic. Jobs on the `ml` queue may run in `stube worker --queues ml`.

### D5. Models and licences

Researched 2026-12-05; sources in "Sources". Every model is an open-weight model under a licence that allows redistribution and commercial use and is compatible with distributing Stube under AGPL-3.0 (MIT and Apache-2.0 are GPLv3-compatible per the FSF [S11]). Weights are not linked into Stube; they are downloaded at install and kept with their licence files.

| key | task | model | licence | dim | input | role |
| --- | --- | --- | --- | --- | --- | --- |
| `clip-xlmr-b32@1` | image-text | OpenCLIP `xlm-roberta-base-ViT-B-32`, `laion5b_s13b_b90k` [S1] | MIT | 512 | 224 | default: multilingual text tower (XLM-RoBERTa), fast ViT-B/32 image tower |
| `siglip2-b16@1` | image-text | Google `siglip2-base-patch16-224` [S2][S3] | Apache-2.0 | 768 | 224 | quality profile: better retrieval, multilingual, ~5× the image FLOPs of B/32 |
| `faces-yunet-sface@1` | face | YuNet `face_detection_yunet_2023mar` [S5] + SFace `face_recognition_sface_2021dec` [S6] | MIT + Apache-2.0 | 128 | 640 longest edge | default: detector < 1 MB, recogniser ~37 MB |
| `faces-yunet-auraface@1` | face | YuNet + AuraFace v1 (`glintr100.onnx`, ResNet-100 ArcFace-style, trained on commercially usable data) [S7][S8] | MIT + Apache-2.0 | 512 | 640 | quality profile; ~4× the CPU cost of SFace |
| `test-tiny-clip@1`, `test-tiny-face@1` | both | generated in-repo (seeded random weights, D17) | MIT (ours) | 16 | 32 | tests only; refused by `serve` unless `--allow-test-models` |

Rejected:

- InsightFace `buffalo_l`/`antelopev2` and SCRFD weights (used by Immich): the InsightFace project states its pretrained models are for non-commercial research only [S9][S10]. Not distributable with an AGPL product whose users may use it commercially. AuraFace's repository bundles an InsightFace SCRFD detector; we take only `glintr100.onnx` and use YuNet for detection.
- OpenAI CLIP ViT-B/32 (MIT) [S4]: fine licence, English-only text tower; households here search in German. Kept as a candidate if XLM-R quality disappoints, not in the catalog.
- Models under CC BY-NC or custom research licences (for example some multilingual CLIP successors): excluded by the licence gate.

Default profile rationale: B/32 costs ~4.4 GFLOPs per image versus ~23 for B/16 at 224, which decides whether a 200k-photo backfill takes hours or a day on a NAS (D16). XLM-R gives the multilingual text side at the same cost. SigLIP 2 is the quality option for instances with a GPU or patience.

Thresholds per face model live in the catalog and are calibrated in task 7.3 on the fixture set: `min_score` (detection), `min_size_px` (shorter box side on a 1920 px preview; default 36), `min_quality` (seeding), `assign_distance`, `cluster_distance`. Initial values: SFace `assign_distance = 0.55`, `cluster_distance = 0.50` (OpenCV's published same-identity cosine similarity threshold for SFace is 0.363, distance 0.637 [S6]; clustering is stricter than verification on purpose); AuraFace calibrated in the same task. `min_faces = 3`.

### D6. Model artefacts, fetch and checksums

ONNX exports for the image-text models are not published upstream in a stable form, so the project exports them once with a pinned, reproducible script (`tools/ml-export/`, dev-only: pinned `open_clip`, `transformers`, `onnx` versions, opset 18, fixed seeds, text towers dynamically quantised to INT8, image towers FP32) and publishes the files as assets of a GitHub release `models-YYYY.N` of the Stube repository, together with the upstream licence and a `NOTICE` naming the source revision. Opset 18 supports the antialiased Resize operation used by SigLIP2 exports. The pinned checkpoint traces its positional interpolation to an ONNX Resize node; the export validates image and quantized text embeddings against the Transformers 5.10.1 reference through ONNX Runtime CPU. The wrapper selects pooled image and text embeddings and keeps the worker's normalized 224×224 image input and catalog preprocessing settings. YuNet and SFace are fetched from the OpenCV Zoo repository at a pinned commit, AuraFace from its Hugging Face repository at a pinned revision. Every URL in `models.lock` contains an immutable revision.

Each `image-text` catalog row also records `context_length`, `resize`, `crop`, `mean` and `std`; inference must not infer these from a model key. CLIP uses context length 128 (the exported ONNX input length), shortest-edge resize with the longer edge rounded down, center crop, and the OpenCLIP RGB mean/std. SigLIP 2 uses context length 64, exact 224×224 resize, no crop, and mean/std `[0.5, 0.5, 0.5]`.

A text is always filled to the context length with the padding token named by the model's own `tokenizer.json`: its padding section, or its `<pad>` token. A model whose tokenizer names none is refused at load. Two optional fields, both false when absent, record how a text tower was trained: `lowercase` (the model saw lowercase text only) and `attend_padding` (it was trained without an attention mask, so it reads its padding tokens). SigLIP 2 sets both: its documentation names lowercase text and fixed padding, and with the padding masked its published text tower ranks a beach first for `ein Hund`. CLIP sets neither. Each text runs through the tower alone, because the INT8 towers take one scale per run and a neighbour in the batch would change the vector.

The tiny CLIP fixture uses context length 16, exact resize, no crop, and `[0.5, 0.5, 0.5]` for both mean and std. Image decoding applies EXIF orientation before resize and validates encoded bytes and header dimensions before allocating pixels.

```toml
# models.lock (embedded in stube-ml-proto; excerpt; hashes recorded by task 3.1)
[[model]]
key = "clip-xlmr-b32@1"
task = "image-text"
dimension = 512
input = 224
context_length = 128
resize = "shortest-edge"
crop = "center"
mean = [0.48145466, 0.4578275, 0.40821073]
std = [0.26862954, 0.26130258, 0.27577711]
licence = "MIT"
source = "https://huggingface.co/laion/CLIP-ViT-B-32-xlm-roberta-base-laion5B-s13B-b90k"
memory_estimate_mib = 900
profiles = ["default"]
files = [
  { name = "visual.onnx",    url = "https://github.com/…/releases/download/models-2027.1/clip-xlmr-b32-visual.onnx",  size = 0, sha256 = "" },
  { name = "textual.onnx",   url = "…", size = 0, sha256 = "" },
  { name = "tokenizer.json", url = "…", size = 0, sha256 = "" },
  { name = "LICENSE",        url = "…", size = 0, sha256 = "" },
]
```

`stube-ml fetch-models [--models <profile|keys>] [--model-dir]` (distribution runs it as the one-shot `ml-models` service) downloads with rustls, verifies size and SHA-256 while streaming into `<name>.partial`, `fsync`s, renames, and writes `installed.json` with the keys. It is idempotent (verified files are skipped) and resumable (HTTP range). A catalog unit test refuses entries with an empty hash, a URL without an immutable revision, or a licence outside the allow list. `serve` hashes every file at startup (BLAKE3 would be faster, but SHA-256 matches what upstream publishes; ~1 GB hashes in ~3 s on the reference CPU) and refuses mismatches per model, so one bad model does not take down the others.

### D7. Schema (`m_photos`, owned by this change)

These are ordinary migrations of `m_photos` in Photos' own list, with the next free numbers when they land (photos SA-11); 0003 and 0004 below stand for those numbers.

The first release creates three of these tables in one migration (0021): `ml_household_state`, `ml_asset_state` and `ml_asset_embeddings`, without the columns for faces, which come with the faces' own migration. They differ from the SQL below in these columns:

- `ml_household_state`: `semantic_on boolean NOT NULL DEFAULT false` (what the job last acted on), `library_after uuid` instead of `backfill_after`, and `library_read_at timestamptz`, the mark that the first reading is complete.
- `ml_asset_state`: `from_library boolean NOT NULL DEFAULT false`, which orders the work and marks the photos the first reading waits for. `clip_needed` becomes false when a photo failed for good, with its error kept.

`ml_asset_embeddings` needs no pgvector: it is only read again for a reindex and has no vector index, so `real[]` keeps the exact values. pgvector may lie in `core` (search-and-activity migration 0001), and a module's migrations and transactions look only in `m_photos, public`. The faces do the same (D8).

The faces come in migration 0022: `ml_persons`, `ml_faces`, `ml_face_rejections` and `ml_face_suppressions`, and the columns for faces in the first two tables. The migration differs from the SQL below in these points:

- `ml_faces.embedding` is `real[]`, without a vector index (D8).
- `ml_persons` has no `face_count`. Deleting a photo deletes its faces by foreign key, which would leave a stored count wrong, and a count of all faces tells of photos the reader may not see. Faces are counted when needed, through `ml_faces_person`.
- The foreign key from a face to its person has no `ON DELETE` action. `SET NULL` would break the check that only a pending face has no person, so whoever deletes a person first deletes or releases the faces.
- `ml_recluster_runs`, `ml_recluster_memory` and `ml_imported_regions` come with the tasks that use them (18.1, 18.2, 13.3).

Migration 0026 gives finding faces its own state, `ml_face_household_state` and `ml_face_asset_state`, with the columns of the search's two tables, and drops the columns for faces that 0022 added to those. Nothing had written them. The search deletes its rows when it is switched off (D14), a photo can fail for one of the two and not for the other, and each has its own switch and its own first pass through the library. In shared rows every one of these steps would have to spare the other's half. For the same code to work through both pairs, the columns have the same names: `clip_needed`, `clip_failures` and `semantic_on` became `needed`, `failures` and `is_on`. The model that found a face stands on the face (`model_key`).

Migration 0027 adds `ml_faces.settled` and an index over the faces that are not (D13), migration 0028 the same for `seed_tried`.

`ml_asset_refresh` is in none of these migrations and comes with task 12.2: in the first release the vector and the search document are written in one transaction (D10).

Rollback of 0021: its tables hold derived data only, so restoring the backup from before the update loses nothing that is not read again. After 0022, a restore also loses the names, manual assignments, rejections and suppressions made since the backup. All tables follow core-foundation D5: `household_id uuid NOT NULL`, `core.enable_tenant_isolation`, primary keys leading with `household_id`.

```sql
-- 0003  ml_tables.sql
CREATE TABLE ml_household_state (            -- reconcile bookkeeping (D14)
  household_id    uuid PRIMARY KEY,
  clip_model      text,                       -- active key last reconciled, NULL = none
  face_model      text,
  faces_enabled   boolean NOT NULL DEFAULT false,
  faces_changed_at timestamptz,
  backfill_after  uuid,                       -- keyset cursor over photos' assets while creating state rows
  updated_at      timestamptz NOT NULL DEFAULT now());

CREATE TABLE ml_asset_state (                -- one row per image asset; the work queue
  household_id    uuid NOT NULL,
  asset_id        uuid NOT NULL,
  asset_revision  bigint NOT NULL,
  clip_needed     boolean NOT NULL DEFAULT true,
  faces_needed    boolean NOT NULL DEFAULT false,
  clip_failures   smallint NOT NULL DEFAULT 0,
  face_failures   smallint NOT NULL DEFAULT 0,
  last_error      text CHECK (last_error ~ '^[a-z][a-z0-9-]{0,63}$'),
  next_attempt_at timestamptz NOT NULL DEFAULT now(),
  claimed_until   timestamptz,
  claim_token     uuid,
  PRIMARY KEY (household_id, asset_id));
CREATE INDEX ml_asset_state_todo ON ml_asset_state (household_id, next_attempt_at, asset_id)
  WHERE clip_needed OR faces_needed;

CREATE TABLE ml_asset_embeddings (
  household_id   uuid NOT NULL,
  asset_id       uuid NOT NULL,
  model_key      text NOT NULL,
  asset_revision bigint NOT NULL,
  embedding      real[] NOT NULL,             -- dimension checked in Rust against the catalog
  created_at     timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, asset_id, model_key));

CREATE TABLE ml_persons (
  household_id uuid NOT NULL,
  id           uuid NOT NULL,                 -- UUIDv7; global ID stube:photos:person:<id>
  name         text CHECK (name IS NULL OR length(btrim(name)) BETWEEN 1 AND 100),
  hidden       boolean NOT NULL DEFAULT false,
  revision     bigint NOT NULL DEFAULT 1,
  created_at   timestamptz NOT NULL DEFAULT now(),
  updated_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id));

CREATE TABLE ml_faces (
  household_id   uuid NOT NULL,
  id             uuid NOT NULL,
  asset_id       uuid NOT NULL,
  asset_revision bigint NOT NULL,
  model_key      text NOT NULL,
  box            real[] NOT NULL CHECK (array_length(box, 1) = 4),        -- x, y, w, h in [0,1]
  landmarks      real[] NOT NULL CHECK (array_length(landmarks, 1) = 10),
  score          real NOT NULL,
  quality        real NOT NULL,
  embedding      real[] NOT NULL,             -- dimension checked in Rust against the catalog
  person_id      uuid,
  assignment     text NOT NULL CHECK (assignment IN ('pending','auto','manual')),
  created_at     timestamptz NOT NULL DEFAULT now(),
  updated_at     timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id),
  FOREIGN KEY (household_id, person_id) REFERENCES ml_persons,
  CHECK ((person_id IS NULL) = (assignment = 'pending')));
CREATE INDEX ml_faces_asset   ON ml_faces (household_id, asset_id);
CREATE INDEX ml_faces_person  ON ml_faces (household_id, person_id, quality DESC, id) WHERE person_id IS NOT NULL;
CREATE INDEX ml_faces_pending ON ml_faces (household_id, model_key, id) WHERE assignment = 'pending';

CREATE TABLE ml_face_rejections (            -- "this face is not that person"
  household_id uuid NOT NULL, face_id uuid NOT NULL, person_id uuid NOT NULL,
  PRIMARY KEY (household_id, face_id, person_id),
  FOREIGN KEY (household_id, face_id) REFERENCES ml_faces ON DELETE CASCADE,
  FOREIGN KEY (household_id, person_id) REFERENCES ml_persons ON DELETE CASCADE);

CREATE TABLE ml_face_suppressions (          -- boxes of deleted persons' faces; no embedding
  household_id uuid NOT NULL, asset_id uuid NOT NULL, id uuid NOT NULL,
  box real[] NOT NULL CHECK (array_length(box, 1) = 4),
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, asset_id, id));

CREATE TABLE ml_recluster_runs (
  household_id uuid NOT NULL, id uuid NOT NULL,
  state text NOT NULL CHECK (state IN ('queued','running','completed','failed')),
  requested_by uuid NOT NULL, error_code text,
  created_at timestamptz NOT NULL DEFAULT now(), finished_at timestamptz,
  PRIMARY KEY (household_id, id));
CREATE UNIQUE INDEX ml_recluster_active ON ml_recluster_runs (household_id) WHERE state IN ('queued','running');

CREATE TABLE ml_asset_refresh (              -- assets whose search document or sidecar Photos must refresh
  household_id uuid NOT NULL, asset_id uuid NOT NULL,
  document boolean NOT NULL DEFAULT false, sidecar boolean NOT NULL DEFAULT false,
  queued_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, asset_id));

CREATE TABLE ml_imported_regions (           -- named MWG regions from XMP (imported_regions)
  household_id uuid NOT NULL, asset_id uuid NOT NULL, id uuid NOT NULL,
  box real[] NOT NULL CHECK (array_length(box, 1) = 4),
  name text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 100),
  PRIMARY KEY (household_id, asset_id, id));

SELECT core.enable_tenant_isolation(t) FROM unnest(ARRAY[
  'ml_household_state','ml_asset_state','ml_face_household_state','ml_face_asset_state','ml_asset_embeddings','ml_persons','ml_faces',
  'ml_face_rejections','ml_face_suppressions','ml_recluster_runs','ml_asset_refresh','ml_imported_regions']::regclass[]) AS t;

-- 0004  ml_recluster_memory.sql
CREATE TABLE ml_recluster_memory (           -- former person of each auto face during a re-cluster run
  household_id uuid NOT NULL, run_id uuid NOT NULL, face_id uuid NOT NULL, person_id uuid NOT NULL,
  PRIMARY KEY (household_id, run_id, face_id));
SELECT core.enable_tenant_isolation('ml_recluster_memory');
```

`ml_asset_state` and `ml_asset_embeddings` have `FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE`, like the other tables of Photos that belong to an asset, and so have the face tables that carry an `asset_id`. A vector says what a photo shows, so it goes with the photo in every way a photo is deleted, and a batch that writes after its photo was deleted cannot leave one behind. No orphan sweep is needed.

Migration and rollback: forward-only, schema-only (core-foundation D6). Rollback is restoring the pre-upgrade backup and the previous binary. Everything in these tables except names, manual assignments, rejections and suppressions is derived and rebuilt by the jobs after a restore to an older state.

### D8. pgvector index choice and sizing

Two vector stores: image embeddings for search live in `core.search_embeddings` (search-and-activity D2: one partial HNSW index per space, exact scan per household up to `exact_scan_max` = 50,000 vectors, HNSW with iterative scans above). `m_photos.ml_asset_embeddings` is the module's source of truth for reindex (`DocumentSource` must supply embeddings without re-running models) and has no ANN index. Face embeddings live only in `ml_faces`, as `real[]` without a vector index.

HNSW over IVFFlat [S14]:

- IVFFlat clusters are trained from the rows present at `CREATE INDEX`; created by a migration on an empty table, its lists are meaningless, and the distribution drifts as households add photos, needing periodic `REINDEX` with a sample. HNSW inserts incrementally and needs no training.
- HNSW has the better speed-recall trade-off; its costs are build time and memory. Builds only happen on restore or `REINDEX`, and pgvector ≥ 0.7 builds in parallel.
- Multi-tenant filtering: rows of all households share an index and RLS filters by household after the graph search. pgvector 0.8 iterative index scans (`hnsw.iterative_scan = relaxed_order`, `hnsw.max_scan_tuples`) keep scanning until enough rows pass the filter, which IVFFlat supports less well (probes must be raised blindly).

Face neighbours (D13) are compared exactly, in the server. For each batch of 500 pending faces the job reads the household's faces of the same model in pages and keeps the nearest ones, so memory stays at one page whatever the size of the library. A household with 200,000 photos has about 300,000 faces; with SFace (128 numbers) that is about 150 MB of numbers (twice that on the connection) and up to 19 billion multiplications for one batch: an estimate of seconds, for one new face as for 500, in a background job. Task 21.1 measures it. An index would save those seconds, but needs pgvector where a module can reach it, and a server that has it in `core` would not start. If the measurement misses the targets of D16, a run keeps the numbers of the household's faces in memory instead of reading them for each batch.

Sizing for one household with ~200k photos (estimates for planning, measured in task 21.2):

| store | rows | per row | heap | HNSW |
| --- | --- | --- | --- | --- |
| `search_embeddings`, default space (vector 512) | 200k | 2 KiB | ~420 MB | ~480 MB (vectors copied into the graph + ~2·m neighbour ids on layer 0) |
| `search_embeddings`, SigLIP 2 space (vector 768) | 200k | 3 KiB | ~620 MB | ~700 MB |
| `ml_asset_embeddings` (`real[]` 512 / 768) | 200k | 2 / 3 KiB | ~420 / 620 MB | none |
| `ml_faces`, SFace (128) at ~1.5 faces per photo | 300k | ~0.7 KiB incl. box and landmarks | ~210 MB | none |
| `ml_faces`, AuraFace (512) | 300k | ~2.2 KiB | ~660 MB | none |

Default profile total for such a household: ~1.5 GB on disk. Search latency needs the active space's HNSW index mostly in memory; distribution should size `shared_buffers` ≥ 1 GB and `maintenance_work_mem` ≥ 512 MB (an HNSW build is much faster when the graph fits in `maintenance_work_mem`, which pgvector warns about beyond ~100k tuples at the default [S14]). Storing search vectors as `halfvec` would halve the first two rows; that is a search-and-activity decision (cross-change needs).

### D9. Embedding pipeline and model versions

```
photos.derive ──► PhotoIntelligence::preview_ready(tx, asset, wants) ──► upsert ml_asset_state (due now)
photos.ml-kick (every minute) ──► act on the setting; add the next library photos (1,000 per tx);
                                  enqueue photos.ml-process (dedup "process") when the household has due rows
photos.ml-process loop:  previews being made? → stop, the next kick asks again
                         claim ≤16 rows (tx 1) → PhotosStore::preview → worker call → write results (tx 2)
                         → rest if the rows came from the library → repeat
```

The steps below name the search's job and tables. Finding faces runs through the same steps and the same code (`reading::work`) with its own setting, model, tables (D7) and job, `photos.faces-detect`. `photos.ml-kick` looks after both. The two jobs share the queue `ml`, which runs one job at a time, so they take turns; the job for faces ends after 1 minute instead of 4, so that a new photo is found by the search within minutes also while the faces of a large library are looked for. A worker that is not set up with one of the models still serves the other. One whose file of either model is missing or wrong is not ready (D3), so then both wait.

1. **State rows.** `preview_ready()` runs inside Photos' derive transaction after the preview is stored. It upserts `ml_asset_state` for a photo, not for a video, with the asset's revision; when the revision differs from the stored one it sets `needed`, resets failures, takes the row from a running batch and sets `next_attempt_at = now()`. While the household does not want it, it still writes the row when the household has one in `ml_household_state` (or for faces `ml_face_household_state`), because the setting may be on again before `photos.ml-kick` has seen that it was off; nothing is read for that row meanwhile. Without one it writes nothing; the library's reading adds the photo when the search is switched on. Photos' trait passes no `Jobs` handle, so `preview_ready()` only writes the row; the recurring `photos.ml-kick` (`* * * * *`, per household) enqueues `photos.ml-process` (`dedup_key = "process"`) when a due row exists and no process job is pending, which keeps the ≤ 2-minute latency. No asset event data is read. Existing photos are covered (task 10.2) by the same `photos.ml-kick`, which on a server with a worker inserts the missing rows of ready photos with `from_library`, newest first and in one statement, also for photos in the trash. It adds the next 1,000 only when fewer than 1,000 library rows are due. After the last page it starts at the newest photo again, so that a photo that became ready behind the cursor while the search was off is found too. When such a pass adds nothing and no library row is due any more, it sets `library_read_at`. A photo that failed and waits for its next attempt is not due, so it does not keep the first reading open. A separate reconcile job is not needed until model changes are.
2. **Give way.** Before each claim, in its transaction, the job asks whether the setting and the household's row still say on, and whether previews are being made in the household: a photo or video is waiting for its preview (`state = 'pending'`, not in the trash) and either it changed in the last 10 minutes or some photo became ready in the last 2 minutes. If so, the job ends without a claim and the next kick starts it again. The second half keeps a long backup first even when its photos have waited for an hour; the first half keeps a photo that can never be read from stopping the reading for ever. Photos in mounted folders count in neither half: previews of a large folder take days, one at a time and behind uploads, and in all that time new uploads would not be found.
3. **Claim (tx 1).** `SELECT … FROM ml_asset_state WHERE needed AND next_attempt_at <= now() AND (claimed_until IS NULL OR claimed_until < now()) ORDER BY next_attempt_at, asset_id LIMIT 4 FOR UPDATE SKIP LOCKED`, with rows that are not `from_library` first, and of these only as many as have 64 MiB of previews together by `derivatives.bytes`, but at least one; remember each photo's revision; set `claimed_until = now() + 5 min`, `claim_token = <new>`. Commit.
4. **Inference (no transaction).** Read each preview through `PhotosStore::preview(scope, asset)` (the job scope comes from `JobCtx::scope()`); a photo that is not ready or is in the trash has none; its row becomes `preview-missing`, not due. Its restore calls no `preview_ready()`, so `photos.ml-kick` makes such a row due again when its photo is ready and out of the trash. A preview that a ready photo should have and storage cannot read or has lost counts as a failure of the photo (`preview-unreadable`). Before the first batch of a job, `GET /v1/info` checks that the worker serves the configured keys with the catalog's SHA-256 values, and `GET /readyz` that it has loaded them, because the worker names its models before it has them; a mismatch returns `Retry { code: "ml-model-mismatch", after: 10 min }` and sets the status to `degraded`. Then one `image-embeddings` call for the batch, or for faces one `faces` call. An answer of another model, with another number of results, with a vector of another dimension or with a face whose box or landmarks lie outside the picture is not stored and counts as an unavailable worker.
5. **Write (tx 2).** Lock the batch's assets `FOR SHARE SKIP LOCKED`, before their rows, as a deletion and `photos.derive` do. So no photo is deleted or edited between the check and the commit, an edit that waits for the lock sees the vector and submits it too, and the batch never waits for one photo while it holds others. For each row whose `claim_token` still matches and whose asset is locked at the claimed revision (else: leave it needed; it is read again): upsert the embedding for the active key and delete other keys' rows for the asset; or for faces, write them (D11); clear `needed`; submit the photo's search document with the vector through `Search::refresh` (D1), which faces do not need. Before the transaction the job reads the setting again, and in it the household's row with `FOR SHARE`; when either says off, it drops what it read, so a batch that was running at that moment leaves nothing behind. Rows with per-image errors increment the failure counter and set `next_attempt_at` with exponential backoff (1 min · 4ⁿ); at 5 failures `needed` becomes false, the error stays, and the asset counts as failed. Photos that got no result, and all of them when the call failed, are given back at once.
6. **Loop and yield.** After a batch with library photos the handler rests as long as the batch took; when that rest would go beyond the 4 minutes, the next job starts after it instead. It repeats steps 2 to 5 until no row is due, `cancelled()` fires, or 4 minutes have passed; then it re-enqueues itself if rows remain (dedup), and completes. Fair queuing between households comes from the job system.

**One photo that breaks the worker.** A photo that makes the worker answer with an error or end would otherwise come back in every batch and stop the reading for good. So when a call fails without a reason that lies in the worker's state (`overloaded`, `model-unavailable`), the job asks for that batch's photos one at a time. A photo whose own call fails too counts a failure (`worker-failed`), but only after the worker works again: it is ready and makes a vector of a PNG of one pixel that the server carries. The job waits up to 2 minutes for that, which is enough for a worker that starts again. Without it no photo is blamed, what was read until then is stored, the rest is given back and the job ends with `ml-unavailable`. The pixel keeps a worker that is ready but fails at every picture from using up the five attempts of the whole library.

Outcomes: worker unreachable or 5xx, also for the pixel → `Retry { code: "ml-unavailable" }` with the job system's backoff, no failure counted; 503 `overloaded` → `Retry` after `Retry-After`; `model-unavailable` → `Retry { code: "ml-model-unavailable", after: 10 min }`.

**Model versions** (group 11, not in the first release: there every vector stores its model key and only the active key is searched). The active keys come from `[modules.photos] clip_model` and `face_model`, resolved against the catalog at startup (unknown key → startup fails with the config path). The reconcile job compares them with the household's rows, which get a column for the key then; on a change it sets `needed` for every state row of that work of the household in batches of 5,000 per transaction and records the new key. Assets keep the old embedding until replaced in step 5. Semantic search uses only the active space, so assets not yet re-embedded drop out of the semantic list (not out of lexical results) until processed. A catalog version bump (`@1` → `@2`) is a model change like any other.

### D10. Search wiring

- **Space.** `photos-<model id>-v<version>`, for example `photos-clip-xlmr-b32-v1` (512) or `photos-siglip2-b16-v1` (768); matches search's space name pattern. `max_distance` from the catalog (`models.lock`), so unrelated photos are cut off. Starting value for `clip-xlmr-b32@1`: cosine distance 0.80, to be confirmed in task 7.3 on other photos. It was chosen on 158 public-domain and CC0 photos (#2657): all 50 German and English searches kept a result, 93 % of the photos shown were right, and 22 searches for unrelated words or things in no photo returned nothing. Its price is that only 67 % of all right photos were shown. The earlier 0.9 let everything through. The limit belongs to the model; another one needs its own.
- **Query embedder.** A `QueryEmbedder` contribution for the active space, made only when the configuration names a worker and a model. The server checks a module's configuration before it collects contributions, so Photos hands it on there (`PhotoIntelligence::configure`); a server without a worker offers no space in discovery and searches words, as today. `embed_query` calls `POST /v1/text-embeddings` with the first 1,000 characters (the worker takes no more) and gives up after 1.9 seconds, just before the search itself does after 2, so that the failure is still noted. Every failure is the same `SearchError::Storage("ml-unavailable")`: the core logs that error, and what the worker or the JSON parser says can repeat the search text. After a failure it answers with that error at once, so a worker that hangs costs one search two seconds and not every search: for 5 seconds when the worker did not answer in time, because it may only be busy with photos, and for 30 seconds after any other failure. A request that the worker refuses because of its text does not start this pause, so nobody can switch the search by content off for others. Query text is never logged or stored; the embedder keeps no cache (a per-process LRU of query vectors was rejected: it would hold household query texts in memory longer than needed for little gain).
- **Asset documents.** Photos' search source declares the space of every model that `clip_model` may name. Contributions are made before the configuration is read, and a space without vectors only costs an empty index. Photos' document builder reads the vectors of its photos from `ml_asset_embeddings` in one query for each page (at most 200) or change: those of the model `clip_model` names, while `ml_household_state.is_on` is true. It does so for every submission, whatever caused it, because a document submitted without its vector would delete the vector from the index. A server whose worker was removed keeps its vectors and goes on indexing words. Table and builder are in the same crate, so no member of the hook is needed for this. Asset documents carry no people, so a guest or link visitor who may view an asset cannot find it by a person's name or read person IDs (verification decision). People are found through the person search source below and filtered through `person_assets`.
- **Search document and vector together.** D9 step 5 writes the vector and submits the document in one transaction, so there is no refresh table or job in the first release. `DOCUMENT_VERSION` stays: photos are resubmitted as they are read, and a rebuild for all of them would do that work twice.
- **Refresh (faces).** When a name, assignment, merge, split or deletion changes an asset's named regions, the asset goes into `ml_asset_refresh` (`document` and/or `sidecar`) in the same transaction; `photos.asset-refresh` (dedup `"refresh"`) drains 200 assets per transaction through `PhotosStore::resubmit_documents` and `PhotosStore::sidecars_changed`.
- **Person documents.** A `SearchSource` for `photos/person` (permission `view`) indexes named, not hidden persons (title = name, empty body, no embeddings). Its `DocumentSource` pages `ml_persons`. The source brings its own `SearchSummaries`, which apply the visible-face rule (D12) and need face recognition to be on, so a person whose photos a member cannot see does not appear as a hit, nor counts when the core decides whether to add similar titles (`search-fuzzy-titles`): otherwise the other hits would tell that the name exists. Above `max_library_set` photos nobody is found and the rest of the search answers. There is no `ObjectResolver` for people: it would also let shares, links and the activity name them, and nothing needs that.
- **Person document changes.** Rename, hide, merge, split, delete and the opt-out purge submit or remove the affected person documents in their own transaction.

### D11. Face pipeline

- **Detection write.** In D9 step 5, for the photos of `photos.faces-detect` (the worker has left out faces below `min_score` or `min_size_px`, D3): when the revision changed, find the turn of the photo and turn the old faces and suppressions with it (below); discard detections overlapping a suppression of the asset (IoU ≥ 0.5); then match new detections against the asset's existing faces (any model) by IoU ≥ 0.5, the largest overlap first (not an optimal assignment, see the limits below); a matched new face takes over the row of the old one, with its ID, `person_id`, `assignment` and rejections; an unmatched new face that overlaps an imported region of the asset (IoU ≥ 0.5, `ml_imported_regions`) is assigned `manual` to the household's person with that name, created (with `created`) if none exists; other unmatched new faces are `pending`; old faces without a match are deleted. Boxes are parts of the upright picture, so a turned photo moves them: the old faces and suppressions are compared with the detections in all four quarter turns, and one turn applies to the whole photo: the one with the largest sum of likeness over its matches. A match counts its cosine similarity, or 0.2 where there is nothing to compare (a suppression, or a face of another model), so that a place decides only where no face is recognised. The number of matches alone would swap two people who stand side by side when a photo is turned upside down. No turn applies unless one is better than all others by more than 0.01. Without a face from the same revision the turn is always looked for, because a suppression does not say which revision it is from. The suppressions are stored as turned, for the next change. Every face stored is not settled, so the next `photos.ml-kick` starts `photos.faces-cluster` (D13).
- **Opt-out race.** D9 step 5 reads the setting before the write and `ml_face_household_state.is_on` with `FOR SHARE` in it. When `photos.ml-kick` sets that to `false`, it also takes the photos from a batch that still runs, so its faces are discarded even when faces are switched on again before it ends. `DELETE /faces` refuses while the setting is on. A claim holds the row with `FOR SHARE`, so the kick sees it. So a batch either commits before the switch or stores nothing. One case remains: a household that switches faces off and on again within the minute before the kick looks may get the answer to a question asked before. Faces were allowed both when it was asked and when it is stored.
- **Limits of the carry-over.** When two old faces compete for one new face, the larger overlap wins, and the other old face is deleted with its person and rejections even where another pairing would keep both. The detector leaves no two boxes that overlap by more than 0.3, so this takes overlapping faces whose boxes also move or change size by about a third or more; the face is then grouped again like a new one. A photo that is turned and read with another face model at once has only places to go by, so a turn that fits no better than another one goes unnoticed; two people side by side may be swapped then. When a turn goes unnoticed because the removed face was not found again, the face can come back later as nobody's; a suppression says which revision it is from, so that task 17.6 can find the turn later. A picture that was replaced by a different one keeps the person of a face in the same place, or in the place that a turn would bring it to.
- **Lock order.** The write locks the photos in the order of their IDs (`FOR SHARE SKIP LOCKED`: a deletion holds its photo `FOR NO KEY UPDATE`, and waiting for it while holding others could end in a deadlock), and then the faces of each in the order of theirs. Whatever changes faces (merge, split, delete, clustering) does the same: first the photos, also because a new suppression refers to its photo and a photo's deletion goes on to its faces, then the faces in the order `(asset_id, id)`, and then the persons in the order of their IDs. So an endpoint that changes faces of a person does not lock the person first to check its revision. A merge, a split and giving a face to somebody start with the faces, because they change nothing that refers to a photo; a merge must also not leave out faces in a photo that somebody else holds; whoever deletes a photo locks its faces before asking whose they are, so that a merge does not leave an empty person behind. When a face joined a source meanwhile, or was said not to be one, the merge starts again, because locking that face after the persons could end in a deadlock. After five times it answers 409 `conflict`, and nothing has changed. Taking photos off a person does the same when the person got a face in one of them meanwhile. Deleting a person locks the photos of the faces first, `FOR SHARE`, because each suppression refers to its photo, and starts again when a face joined in another photo. It takes the boxes for the suppressions from the rows it deletes, because a turn may have moved them.
- **Emptied persons.** An unnamed person whose last face is gone from a changed photo is deleted like after the deletion of a photo (D14). The write does so after it has stored all its photos.
- **Model change.** Same carry-over by IoU, which is why persons survive a face model switch. Clustering compares only faces of the same `model_key`; a person may temporarily hold faces of both models, and assignment to such a person uses its faces of the new model only.
- **Thumbnails.** `GET /faces/{id}/thumbnail` reads the asset preview through `PhotosStore::preview`, crops the box expanded by 30 % to a square, resizes to 160 or 320 px and encodes JPEG (quality 80): the `image` crate writes WebP without loss only, which is far larger. The square stays inside the photo. Nothing is stored, on the server or in its memory; clients keep the picture and ask with its `ETag` each time, which decodes nothing and ends as soon as they lose access to the photo. Two previews are decoded at a time, also when callers hang up. A photo that the caller has hidden gives none. Neither does a changed photo until its faces are found again: the old place may show somebody else, who would then get the wrong name.

### D12. Persons: authorization, endpoints and tools

```rust
c.add(AuthzTypeDef::new("person")
    .permission("view",   [Term::Household("edit")])     // owner, admin, member; not guest
    .permission("edit",   [Term::Household("edit")])
    .permission("delete", [Term::Household("manage")])
    .visibility("view"));                                  // not shareable: no share roles
```

Persons are household objects with no tuples. On top of `view`, every read applies the **visible-face rule**: a person is shown only if one of its faces is on an asset the caller may `view` on `photos/asset`. The visible photos come from `list_objects(p, "view", "photos/asset")`, up to `max_library_set` (200,000) as for the timeline, and 503 `library-too-large` above it; `PhotosStore::seen` gives them. Like every list of photos, it counts identical copies as one (the caller's own before one shared with them, because they can change only their own), leaves out the trash and the clip of a Live Photo, and leaves out what the caller has hidden (photos D8). Photos remembers this for the same caller while nothing changes (30 seconds). There is no second mode for large libraries: checking single faces instead would need another order and could miss people. `person_assets(tx, p, person, wants)` uses the same rule: `not-found` unless faces are wanted, `p` has person `view` and sees the person in a photo, else the IDs of these photos, so Photos' `person=` filter needs no access to `ml_faces`. Persons are ordered by the number of photos in which the caller sees them (identical copies are one), descending, then ID, so the order is no oracle for faces in hidden photos. A cover or face can be in a copy that the timeline does not list, because the face may have been found in that one only; the caller may view it all the same. The faces of a person are listed one by one, those in each identical copy too, because each can be corrected. No count is returned, and the sealed cursor carries the ordering key.

A search hit for a person has the title = name, icon `user` and deep link `/photos/person/{id}` (D14). `ClientSurface` route `/photos/person/{id}` and the people UI are Photos'. Status: there is no intelligence endpoint; the `intelligence` section of Photos' `GET /api/photos/v1/status` (and `photos_status`) is filled by `PhotoIntelligence::status` (D18), with counts only for principals holding household `manage`.

| route | `RouteMeta` | authorization | MCP tool |
| --- | --- | --- | --- |
| `POST /api/photos/v1/intelligence/reprocess` | write, `extra_scopes: [core:admin]`, `Replay` | household `manage` | none (REST only) |
| `POST /api/photos/v1/intelligence/recluster` | write, `extra_scopes: [core:admin]`, `Replay` | household `manage` | none (REST only) |
| `GET /api/photos/v1/intelligence/recluster/{id}` | read, `extra_scopes: [core:admin]` | household `manage`; other household → 404 | none |
| `GET /api/photos/v1/persons` (`cursor`, `limit` ≤ 200, `include_hidden`, `q` name prefix) | read | person `view` (guests 403, link principals 404) + visible-face rule | `photos_list_persons` (read-only) |
| `GET /api/photos/v1/persons/{id}` | read | same; 404 otherwise | `photos_get_person` (read-only) |
| `PATCH /api/photos/v1/persons/{id}` | write, `ReplayAuthorized` (who sees the person can change, so a retry is checked again), `If-Match` | person `edit` + visible | `photos_update_person` (idempotent) |
| `DELETE /api/photos/v1/persons/{id}` | write, `Replay` | person `delete` + visible | `photos_delete_person` (destructive, `DeletesData`) |
| `POST /api/photos/v1/persons/{id}/merge` | write, `ReplayAuthorized` | `edit` on target and sources, all visible | `photos_merge_persons` (destructive, `DeletesData`) |
| `DELETE /api/photos/v1/faces` | write, `extra_scopes: [core:admin]`, `Replay` | household `manage`; 409 `faces-enabled` while the setting is on | none (REST only) |
| `POST /api/photos/v1/persons/{id}/split` | write, `ReplayAuthorized` | person `edit`, `view` on each face's asset | `photos_split_person` |
| `POST /api/photos/v1/persons/{id}/assets/remove` | write, `ReplayAuthorized` | person `edit` + visible; photos that the caller does not see are left out, as those that do not exist | `photos_take_off_person` (idempotent) |
| `GET /api/photos/v1/persons/{id}/faces` (`cursor`, `limit` ≤ 200) | read | person visible; faces on viewable assets only | `photos_list_person_faces` (read-only) |
| `GET /api/photos/v1/assets/{id}/faces` | read | `view` on the asset and on `photos/person` (guests 403, link principals 404); persons shown only when face recognition is on | `photos_list_asset_faces` (read-only) |
| `PUT /api/photos/v1/faces/{id}/person` | write, `ReplayAuthorized` | `view` on the asset; `edit` and the visible-face rule on the old and the new person, else 404; `{"person": null, "name"}` makes somebody new of the face | `photos_assign_face` (idempotent) |
| `GET /api/photos/v1/faces/{id}/thumbnail` (`size` 160 \| 320) | read | `view` on the asset and on `photos/person` (guests 403, link principals 404) | none (binary; clients load it by URL) |

Scopes: reads need `photos:read`, writes `photos:write` (gateway `RequireScope`). Every tool sets `rest_counterpart` and has a `ParityCase`. Tool outputs carrying names are `OutputTrust::UserControlled`. Cursors are the gateway's sealed cursors (keyset `(visible photos, id)` for persons, `(quality, id)` for faces).

REST only, with reasons: `DELETE /faces` deletes a household's biometric data in one call and, like core module purge, is not offered to agents (reconciliation F2); `reprocess` and `recluster` start hours of CPU work for the whole household, are household administration done in Settings, and an agent loop calling them would make the NAS unusable; `thumbnail` returns image bytes, which MCP clients get through the photos asset resources instead.

Behaviour while face recognition is off: reads return empty lists and 404 for single persons; `GET /assets/{id}/faces` returns `[]`; mutations and `reprocess {target: faces}` / `recluster` answer 409 `faces-disabled`.

Merge details: the target takes the first named source's name only if it has none; moved faces keep `auto`/`manual`; rejections pointing at sources are re-pointed to the target unless they would reject a face now in the target (then dropped). Split: faces must all belong to the path person (`validation` with pointer otherwise); they become `manual` in a new person. The person they were taken from keeps the revision and is `updated`, or is deleted when it has no name and no face left. Giving a face to a person by hand drops an earlier rejection of that person. Taking photos off a person does what assign `null` does for all the person's faces in them and in every copy of them that the caller sees, because a list shows copies as one photo; a copy that only others see keeps its face. Assign `null`: face → pending, not settled and not tried, rejection inserted; the next `photos.ml-kick` starts `photos.faces-cluster`. `PATCH` uses JSON Merge Patch; unknown members → `validation`.

### D13. Clustering and re-clustering

Incremental job `photos.faces-cluster` (queue `ml`, dedup `"cluster"`, one household at a time), per model, deterministic (all orderings by face ID):

1. **Assign.** Each face says whether it is `settled` (migration 0027). It is not when it is new, when a changed photo or a new model gave it another vector, and when it got a person since it was last looked at. The job takes the next 500 faces that are not settled. For one that is pending it finds the k = 10 nearest assigned faces of the same model (D8). The faces of persons in its rejections are left out, so that a rejected person does not hide the next one. Let P be the person with the most of these within `assign_distance`, and of several the one with the nearest. Assign the face to P (`auto`) if P has ≥ 2 such neighbours, or P has fewer than 3 faces of this model and one such neighbour; faces that joined P just before in the same 500 count. One that has a person makes the settled pending faces within `assign_distance` of it unsettled again, so that they are compared once more; that happens 500 at a time, before the face itself is settled. So strangers who stay pending do not cost a pass for each upload. Hidden persons participate (so their faces do not form new persons). A face that changed while the job computed is left as it is and looked at again. Whatever gives a face a person, takes one away or adds a rejection sets `settled = false` and `updated_at`; taking one away also sets `seed_tried = false`.
2. **Seed.** Among faces still pending with `quality ≥ min_quality`, run DBSCAN with ε = `cluster_distance` and `min_pts = min_faces`, using the same neighbour query restricted to pending faces. Each cluster becomes a new unnamed person (`dev.stube.photos.person.created`); border points of a cluster join it; noise stays pending. The step runs when every face is settled. It starts from the next 500 pending faces that were not tried yet (`seed_tried`, migration 0028), because only a new face, or one near it, can have become a core. It looks at everything near those, and from there on at what is near a core, until nothing is left, or about 2,000 faces were looked at or 5 million near pairs found. When a limit cuts it short, two of the clusters can be one person. Then only the first is followed to its end, without keeping the pairs, and stored, no face is marked as tried, and the step runs again for the others. So a very large backlog takes a few passes for each person. Faces are marked as tried in the transaction that stores the persons, so a run that ends early is made up for. A cluster with a face that changed meanwhile, or whose photo is locked, is left for a later run.
3. **Counts and covers.** Both are computed at read time (D12).

Step 1 commits per batch of 500 faces and step 2 per search, so a long run makes progress and can be cancelled. Cost: step 1 takes one pass over the household's faces per batch (D8), step 2 one pass over its pending faces for each 500 it looks at. Step 2 also keeps the pending faces near those in memory.

Re-cluster run (`photos.faces-recluster`, queue `ml`): sets the run `running`; in batches, sets every `auto` face to `pending` and records its former person in `ml_recluster_memory` (cleared when the run ends); dissolves unnamed persons without manual faces (no events yet), but keeps their rows and rejections until the run ends; runs steps 1 and 2; then for each new person, if more than half of its faces formerly belonged to one dissolved person, the new person takes that person's ID (so links and facets stay valid), without the faces that were rejected for that ID. Events: `deleted` for dissolved IDs not reused, `created` for genuinely new ones, `updated` for kept ones whose faces changed. Search refresh for all affected assets. The run ends `completed`, or `failed` with an error code after max attempts.

### D14. Privacy, opt-in and opt-out, deletion and portability

- **Switching the search off.** `photos.ml-kick` runs every minute in every household, also on a server without a worker, and compares `semantic_search` with `ml_household_state.is_on`. Off: it sets `is_on = false`, which stops reading and makes a running batch drop its results, and enqueues `photos.ml-forget` while any row of the reading is left. That job deletes 200 vectors at a time and submits their search documents without a vector in the same transaction, then the state rows, 5,000 at a time, then the household's row. It deletes whole rows, because only the search uses them; faces have their own (D7) and lose nothing. It starts 30 seconds after it is enqueued, so that a document that was being built with its vector at that moment is queued before the one that replaces it. Newly on: when the household has no row, the kick inserts one with `is_on = true`, and the first reading starts from the beginning. A row that says off is never switched on again; only the deletion removes it. So if somebody switches the search on while the deletion waits or runs, the deletion ends first. No vector is left in Photos after 10 minutes for 20,000 photos. Measured with 20,000 synthetic photos and a debug build: 29 seconds for Photos and the search index together, after a wait of at most a minute for the kick and the 30 seconds before the job starts.
- **Opt-in setting.** Household setting `face_recognition` (boolean, default `false`) in photos' `SettingsSchema` (cross-change needs). Core settings emit no event, so `photos.ml-kick` compares it every minute with `ml_face_household_state.is_on`. Newly on: it adds the ready photos of the library, 1,000 at a time and newest first, as for the search (D9 step 1), and starts `photos.faces-detect`. Newly off: it sets `is_on = false`; before each question to the face model and before it stores an answer the job also reads the setting itself, so at most the pictures of the question that is under way reach the model after the switch. Turning off keeps the faces found so far and the state of each photo; deleting them is the explicit opt-out below. A photo that comes or changes while it is off is noted as waiting (D9 step 1). When faces are switched on again, the library is gone through once more too.
- **Opt-out: `DELETE /api/photos/v1/faces`** (REST only, household `manage`, 409 `faces-enabled` while the setting is on) sets `ml_face_household_state.purging` (migration 0030), switches `is_on` off, so that a batch that still runs stores nothing, and enqueues `photos.faces-purge` (dedup `"faces-purge"`), all in one transaction. The job deletes 1,000 rows per transaction: first the faces (cascading rejections), locked in the order of D11, then the persons (with `dev.stube.photos.person.deleted` each), then the reading state of the photos, and with the last of them the household's row. Without the reading state, all photos are looked at again after a later opt-in. While `purging` is set, `photos.ml-kick` asks for the job each minute, so a cancelled or failed deletion goes on, and it starts no detection and no grouping, also when the household switches faces on again meanwhile; that begins after the deletion has ended. The person documents, imported regions and sidecars follow with 12.2, 12.3 and 13.3, which add their tables and must extend the job. Suppressions are kept: they hold four numbers per face, an asset ID and its revision, no biometric data, and they keep a deleted person from returning after a later opt-in. Stored answers of earlier requests can still hold a name until they expire, as after the deletion of one person below; nobody gets them, because a retry is checked again.
- **Per-person delete** deletes faces and the person in one transaction (persons have ≤ a few thousand faces) and writes one suppression per face, with the revision of the photo it is from. Stored answers of earlier requests can still hold the name until they expire; nobody gets them, because a retry is checked again. It includes faces in photos that the admin does not see, but the admin must see one of them, as for every change of a person; somebody who has only a name left, and whom so nobody sees, goes with all face data.
- **Asset deletion.** Photos calls `asset_deleted(tx, asset)` in the transaction that deletes the asset. The foreign keys of D7 delete the asset's embeddings, state, faces and imported regions with it, and the removal of its search document, which holds a copy of the vector, is queued in the same transaction at the highest revision, so that no later submission brings it back. Photos asks `people_in(tx, asset)` before the deletion and calls `people_left(tx, people)` as its last step, which deletes unnamed persons left with no faces (with events) and keeps named ones (a name is user data). Suppressions of the asset are deleted too.
- **Module purge and household deletion.** All `ml_*` tables are `m_photos` tables; photos' purge (default purge or its `PurgeHook`) deletes them, and household deletion removes them with the rest of `m_photos`. Search removes its own rows on `module.purged`.
- **Derived data and export.** Embeddings, faces, boxes and suppressions are never returned by an endpoint as vectors and never exported. Person names and the face regions of named persons are user-entered data; Photos' sidecar writer and exporter read them through `named_regions(tx, asset)` and write them as MWG Regions (`mwg-rs:Regions`, type `Face`, `mwg-rs:Name`) so they survive leaving Stube in a format digiKam, Lightroom and others read. The opposite direction: named regions Photos parses from XMP during extraction arrive through `imported_regions(tx, asset, regions)`, which replaces the asset's rows in `ml_imported_regions`; they are matched to detected faces in D11 and deleted by `DELETE /faces`. No embedding, model or vector file lands on disk outside the database and the worker's model directory.
- **Worker.** Stateless: holds images only for one batch, writes nothing, logs no content (ml-worker spec). Models never leave the model directory.

### D15. Events, jobs and subscribers

Emits, for server-side subscribers only (`client_visible: false`, because the client stream authorizes on person `view` and cannot apply the visible-face rule): `dev.stube.photos.person.created`, `.updated`, `.merged`, `.deleted`; subject `stube:photos:person:<id>`; data `{revision, hidden}` for created and updated, `{into}` for merged (published for each merge source instead of `deleted`), `{}` for deleted; never the name. A person who only got faces is `updated` with the same revision, because the revision guards the name and `hidden` (`If-Match`), and new photos should not make a rename fail. Consumes: none; new, changed and deleted assets arrive through the hook (`preview_ready()`, `asset_deleted()`).

| job kind / subscriber | queue | lease / attempts | dedup | trigger |
| --- | --- | --- | --- | --- |
| `photos.ml-process` | `ml`, priority -1 | 5 min / 20 | `process` | `photos.ml-kick`, reprocess |
| `photos.faces-detect` | `ml`, priority -1 | 5 min / 20 | `process` | `photos.ml-kick` |
| `photos.ml-forget` | `default`, priority -1 | 5 min / 20 | `forget` | `photos.ml-kick` when `semantic_search` was switched off |
| `photos.faces-cluster` | `ml`, priority -1 | 5 min / 10 | `cluster` | `photos.ml-kick`, while faces are not settled, or pending and not tried |
| `photos.faces-recluster` | `ml` | 10 min / 5 | `recluster` | `POST …/recluster` |
| `photos.faces-purge` | `default` | 5 min / 20 | `faces-purge` | `DELETE /faces` |
| `photos.asset-refresh` | `default` | 2 min / 20 | `refresh` | any transaction inserting into `ml_asset_refresh` |
| `photos.ml-reconcile` (recurring `*/5 * * * *`, per household), with model changes (group 11) | `default` | 2 min / 3 | – | schedule |
| `photos.ml-kick` (recurring `* * * * *`, per household) | `default` | 1 min / 1 | – | schedule: act on `semantic_search` and `face_recognition`, add library photos, enqueue `photos.ml-process`, `photos.faces-detect` and `photos.faces-cluster` when there is work for them |

Error codes used in job outcomes and `last_error`: `ml-unavailable`, `ml-overloaded`, `ml-model-mismatch`, `ml-model-unavailable`, `image-invalid`, `image-too-large`, `image-unsupported`, `preview-missing`, `preview-unreadable`, `worker-failed`.

### D16. Performance targets

Reference hardware: 4-core x86-64 low-power CPU (Intel N100 class, AVX2), 16 GB RAM, SSD, no GPU; worker `threads = 4`; PostgreSQL 17 with pgvector 0.8 on the same machine; previews 1920 px JPEG.

| path | target (default profile) |
| --- | --- |
| image embeddings, sustained incl. preview read and decode | ≥ 8 photos/s → 200k photos in ≤ 7 h |
| face detection + embedding, sustained | ≥ 10 photos/s → 200k in ≤ 6 h |
| first-run backfill, both, 200k photos | ≤ 14 h, interactive requests unaffected beyond +20 % p95 |
| new photo searchable after preview exists, idle queue | ≤ 2 min |
| text query embedding (worker, warm) | p95 ≤ 100 ms |
| hybrid photo search, household with 200k photos (shared with search-and-activity) | p95 ≤ 400 ms |
| incremental clustering, 300k faces in household | ≤ 10 s per run of up to 500 new faces |
| re-cluster, 300k faces | ≤ 2 h |
| person list page (50) at 200k photos | p95 ≤ 150 ms |
| worker resident memory, default profile, all loaded | ≤ 1.5 GiB |

The quality profile is expected at roughly 2 to 3 photos/s for SigLIP 2 on the same CPU (about a day for 200k); it suits instances that accept a slower first backfill. Targets are checked by `stube-ml bench` and the photos perf test (task group 21) on reference hardware before release; CI runs the same tests scaled down (20k assets, tiny models) as regression gates with budgets derived from its own baseline.

### D17. Testing

- **Tiny models.** `tools/ml-export/tiny.py` (dev-only) generates `test-tiny-clip` (dimension 16, with a deterministic RGB/text color mapping so retrieval tests prove the shared image-text space) and `test-tiny-face` (a fixed-kernel detector that finds the fixture's drawn face markers plus a seeded linear embedder), each < 200 KB, committed under `server/crates/stube-ml/tests/models/` with their SHA-256 in a test catalog. YuNet (MIT, < 1 MB) is committed too for real-detector tests. `make check` runs worker tests against these only.
- **Golden vectors.** `tests/golden.rs` runs the published `clip-xlmr-b32@1` in the worker over 12 photos (public domain or CC0, no recognizable person, sources in `fixtures/README.md`) and 6 searches, 4 German and 2 English. It compares every vector with `golden-vectors.json`, which `tools/ml-export/reference.py` writes with the upstream library, checkpoint and tokenizer. The script uses neither the exported files nor the worker's text preparation: an earlier reference copied the worker's padding and hid that it was wrong. Tolerance: cosine distance ≤ 0.01, for texts because of the INT8 towers and for photos because resize libraries round differently: one brightness level more or less in the 224-pixel picture moves the vector by up to 0.005, and random noise of one level by up to 0.04. The size and position of that picture are exact and have their own unit test. Each search must put a right photo first, except the known misses the test lists; a search that gets better fails too, until the list is changed. The CI job `ml-models` runs it for changes under `server/crates/stube-ml*` or to `Cargo.lock`, and weekly. It downloads the model files each time and checks their size and SHA-256; it stores nothing, because the repository's cache is shared with every other job. The quality profile and the face models have no golden vectors yet; face photos need people who agreed to it or generated faces.
- **FakeWorker.** `stube-ml-proto` feature `testing` provides an axum server implementing the worker API deterministically: image embeddings are derived from a tag that follows the picture (`stube-test:concept`) mapped to fixed unit vectors, and the text that names the concept gets the same vector; with the face groups, faces from tags `stube-test:faces="id@x,y,w,h;…"` mapped to per-identity unit vectors plus seeded noise. Photos tests (clustering, merge/split, model change carry-over, opt-out) use it, so they are fast and exact.
- **Clustering fixtures.** Seeded synthetic embedding sets (3, 10 and 200 identities with intra-identity noise, plus outliers) test assign and seed rules, rejection, determinism and re-cluster ID reuse without images.
- **Authorization, parity, idempotency.** Every route has a denied test, each tool a parity case through mcp-host's harness, each mutation an `Idempotency-Key` retry test.

### D18. Integration through the `PhotoIntelligence` hook

Photos defines the trait in `stube_photos::intelligence` (photos D13) and registers this change's implementation with `Photos::with_intelligence(..)` in the server. The hook is crate-internal, so it is not module contract surface and needs no WIT mapping. The trait has the members that a finished task calls; the task that first needs another one adds it (photos D13 names it):

| member (IDs are module-local UUIDs) | called by | this change does |
| --- | --- | --- |
| `contribute(&self, c)` | Photos' `contribute` | job kinds and recurring jobs (D15), the `photos/person` `AuthzTypeDef`, `EventType`s and `SearchSource`, the `QueryEmbedder`, routes and tools (D12) |
| `preview_ready(tx, asset: AssetRef, wants: Wants)` | `photos.derive`, final transaction | upsert the photo's state row of each work the household wants as due (D9); `photos.ml-kick` enqueues the work |
| `asset_deleted(tx, asset: Id<Asset>)` | the transaction that deletes the asset | remove the search document; the foreign keys delete the rest (D14) |
| `people_in(tx, asset)`, `people_left(tx, people)` | the same transaction, before the asset is deleted and as its last step | delete unnamed persons left empty, with events; last because persons are locked after photos and faces (D11) |
| `call_tool(call, action, args) -> Option<Result<Value, Problem>>` | Photos' `call_tool`, for an action it does not serve itself | the tools for people and faces, with the functions that the routes use (D12); `None` for an action that is no tool of these |
| `imported_regions(tx, asset, regions: Vec<NamedRegion>)` | `photos.extract` | replace the asset's `ml_imported_regions` rows (D11, D14) |
| `named_regions(tx, asset) -> Vec<NamedRegion>` | Photos' sidecar writer and exporter | boxes and names of the asset's faces assigned to named persons |
| `person_assets(tx, p, person, wants) -> PersonPhotos` | Photos' `person=` filter | the photos in which the caller sees the person, `not-found` otherwise (D12) |
| `status(scope, manages) -> PhotosIntelligence` | Photos' `GET /api/photos/v1/status` and `photos_status`, which check `manage` on the household | the `intelligence` section, with the worker only when `manages`. It opens its own short transaction, so that none is open while it asks the worker (30 s cache, 2 s timeout) |

It uses `PhotosStore` for everything else: `preview` (D9, D11 thumbnails), `resubmit_documents` and `sidecars_changed` (`photos.asset-refresh`), `seen` (visible-face rule) and `settings` (`Wants` in reconcile). It reads no asset event data and subscribes to no Photos event (reconciliation F2 and verification decision).

### D19. Container image

`server/crates/stube-ml/Dockerfile`, built from the repository root and published as `ghcr.io/cedricziel/stube-ml` with the tags `edge` and `sha-<commit>`, like the server image. After CI passes on main, the image is built only when something that goes into it changed since the commit that the last successful run of `edge.yml` published; otherwise that commit's image, read once by digest, gets the new tags. The run names its commit in its title, because the `head_sha` GitHub gives such a run is the newest commit on main when it started. The image's own label is not asked: the code the image was built from wrote it, so a revert could look unchanged. Without such a run, or when its commit is unknown, no ancestor or has no image, the image is built:

- Stages: `build` (Rust image at the `rust-toolchain.toml` version, by digest; `cargo build --release --locked -p stube-ml`; ONNX Runtime 1.31.0 for the CPU, which `ort-sys` downloads, checks against the SHA-256 in its own source and links into the binary) and `runtime` (`debian:trixie-slim` by digest, `ca-certificates` for `fetch-models`, the binary, `/licenses/*` with the licence and notices of ONNX Runtime; a model's licence is installed beside the model).
- `useradd -u 10001`, `USER 10001:10001`; `/models` exists, is owned by that user and is empty; no `.onnx` file anywhere in the image; works with a read-only root filesystem (`fetch-models` writes only under `/models`, `serve` writes nothing).
- `ENTRYPOINT ["stube-ml"]`, `CMD ["serve"]`; listen `0.0.0.0:8091`; `STOPSIGNAL SIGINT`, because process 1 ignores SIGTERM and would be killed after 10 seconds; `HEALTHCHECK` runs `stube-ml healthcheck` (no shell, probes `/readyz`, exit 0 or 1 within 3 s).
- CPU only (F4); no CUDA variant in the MVP.
- Tests in `deploy/tests/ml_image_test.sh`, run in CI on changes under `server/crates/stube-ml*`: non-root with read-only root, no model files, `fetch-models` downloads the published default model with no other writable place, and `serve` reaches readiness from it without egress. The tiny test models cannot serve here: their catalog entries are placeholders, and the published model proves the runtime too.

### D20. Search degradation amendment

This change amends search-and-activity's query path in `stube-search` (reconciliation F18), as its own task group:

- **Embedder failure.** The semantic list gets a 2-second budget. If `embed_query` errors or times out, `hybrid` mode returns the lexical list alone with `semantic: false` (REST and `core_search`); `semantic` mode returns 503 `urn:stube:problem:search:semantic-unavailable` with `Retry-After: 30`. The existing 400 for a space without an embedder stays. Responses carry `semantic: true` when the semantic list was used. Metric `stube_search_semantic_degraded_total`.
- **No database connection while the worker thinks.** The search text becomes a vector before the search opens its transaction, so slow words cannot use up the connection pool.
- **Own matches behind other people's.** Up to `prefilter_limit` (20,000) objects the database looks only among what the caller may open, and nothing is lost. Above it, search takes the nearest `scan_window` (500) and removes what the caller may not open: with 500 closer private photos of somebody else, a person's own match is never found. For the semantic list only, the search therefore takes the nearest `semantic_scan_max` (3,000) candidates within the space's `max_distance`, checks all of them, and keeps the nearest `scan_window` (500) the caller may open. As before, how many are checked does not depend on how many pass. A match behind more than 3,000 closer ones is still not found, and the answer does not say so. The word list keeps its window.
- **The wait covers the whole search.** How many candidates there are depends also on photos the caller must not know about, so an answer that compared vectors is not sent before `semantic_floor_ms` (1,000 ms). Searches by words and browsing keep `post_filter_floor_ms` (250 ms). Every answer already says whether vectors were compared, so the two waits tell nothing new. Measured with synthetic photos, 5,000 of them private and closer than any other, over the API with real permissions (release build, 8 cores, bound 3,000; the time that the floor covers, 15 searches with changed permissions and 15 without per row):

  | photos the caller may open | closer private photos | median by kind of search | longest |
  | --- | --- | --- | --- |
  | 21,000 | 5,000 | 78 to 178 ms | 239 ms |
  | 21,000 | none | 92 to 179 ms | 186 ms |
  | 100,000 | 5,000 | 39 to 382 ms | 409 ms |
  | 100,000 | none | 54 to 392 ms | 405 ms |

  The kinds are by meaning alone, by meaning and a word nobody has, and by meaning and a word in every title. While fewer private photos than the bound are closer, results, counts and continuation are the same with and without them. A bound of 5,000 took up to 1 s for permission checks alone on a busy machine. On a server so slow or busy that a search takes longer than the floor, the time can still differ; the floor can be raised to 5,000 ms. The time after the floor depends only on what the caller may open.
- **Retired spaces** (25.3, with model changes). At startup, the server enqueues the instance job `core.search-space-purge` for each space present in `core.search_embeddings` but not declared; it deletes the space's rows in batches of 1,000 per transaction and then drops `search_embeddings_hnsw_<name>`. Discovery lists only declared spaces.

### Configuration

`[modules.photos]` keys added by this change (validated in photos' `validate_config`; `ml_token` in `Manifest.secret_keys`, so `ml_token_FILE` works):

| key | default | rule |
| --- | --- | --- |
| `ml_url` | none | `http` or `https` URL without userinfo, query or fragment. Without it no worker is configured: the server starts, reads no photo and searches words. An empty value counts as none |
| `ml_token` | none | required when `ml_url` is set; ≥ 32 bytes |
| `ml_timeout` | `60s` | per worker call (1 s to 10 min) |
| `clip_model` | `clip-xlmr-b32` | `clip-xlmr-b32` or `none` until group 11; then any catalog id of task `image-text` |
| `face_model` | `faces-yunet-sface` | `faces-yunet-sface` or `none` (then the household setting has no effect) until group 11; then any catalog id of task `face` |
| `min_faces` | 3 | 2 to 20 |

### Problem types

| type | status | when |
| --- | --- | --- |
| `urn:stube:problem:photos:faces-disabled` | 409 | face mutation, `reprocess {faces}` or `recluster` while the household has not opted in |
| `urn:stube:problem:photos:recluster-in-progress` | 409 | a run is queued or running |
| `urn:stube:problem:photos:faces-enabled` | 409 | `DELETE /faces` while `face_recognition` is on |
| `urn:stube:problem:ml-worker:*` | see D3 | worker API only; never returned by Stube |

Core types used: `validation` 400, `unauthenticated` 401, `forbidden` 403, `household-required` 403, `not-found` 404, `conflict` 409 (idempotency in flight), `precondition-failed` 412, `idempotency-key-reused` 422.

### Owned schema, events and portability (config rules)

- Schema `m_photos` (shared with photos), tables `ml_household_state`, `ml_asset_state`, `ml_face_household_state`, `ml_face_asset_state`, `ml_asset_embeddings`, `ml_persons`, `ml_faces`, `ml_face_rejections`, `ml_face_suppressions`, `ml_recluster_runs`, `ml_recluster_memory`, `ml_asset_refresh`, `ml_imported_regions`.
- CloudEvents emitted: `dev.stube.photos.person.created|updated|merged|deleted`. Consumed: none.
- Portability: names and named face regions leave through photos' XMP sidecars (MWG Regions); embeddings and faces are derived and not exported. On disk outside PostgreSQL: the worker's model directory (ONNX files, `tokenizer.json`, licence and notice files, `installed.json`), owned by distribution's model volume.

## Cross-change needs

From **photos** (cited by `Requires:` lines in tasks.md; ownership per reconciliation F2):

1. Crate `stube-photos` with capabilities `db, blobs, search, jobs, events, mcp, authz`; this change adds its migrations to Photos' list, supplies contributions through `PhotoIntelligence::contribute`, config keys, and `ml_token` in `Manifest.secret_keys`.
2. The `PhotoIntelligence` trait exactly as photos D13 defines it (`contribute`, `preview_ready`, `asset_deleted`, `imported_regions`, `named_regions`, `person_assets`, `status`); D18 lists what this change does in each. Photos calls `preview_ready` after each new preview, including on a new revision, and `asset_deleted` in the deleting transaction.
3. `PhotosStore` with `preview`, `resubmit_documents`, `sidecars_changed`, `seen` and `settings`. Previews upright, long edge 1920 px or the photo's own size when smaller, JPEG; videos get a poster preview.
4. Asset search documents built from `DocExtras` without person names or IDs (verification decision); the photos search facade passes `mode` through.
5. Photos defines no `photos/person` type, resolver, events, tables, people or face endpoints, `DELETE /faces` or person MCP tools; it keeps the people UI, the route `/photos/person/{id}`, the `person=` filter on `GET /assets` through `PhotoIntelligence::person_assets`, and the MWG sidecars and export through `named_regions`.
6. `SettingsSchema` household keys `face_recognition` (default `false`) and, with photos 14.3, `semantic_search` (default `true`).
7. Purge covers the `ml_*` tables (Photos' default purge, no `PurgeHook`).

From **search-and-activity**: nothing left open. The embedder-failure degradation and the retired-space cleanup are implemented by this change's group "Search degradation amendment" (D20, reconciliation F18). Optional, not required: storing vectors as `halfvec` (D8).

From **distribution** (reconciliation F4): generating `ml_token` into `/keys/ml/token` (mode `0400`) and mounting it into `stube` (`STUBE_MODULES__PHOTOS__ML_TOKEN_FILE=/keys/ml/token`) and into `ml` at `/run/ml/token` (`STUBE_ML_TOKEN_FILE`); `STUBE_MODULES__PHOTOS__ML_URL=http://ml:8091`; the one-shot `ml-models` service running `stube-ml fetch-models --models <profile>`; the TrueNAS question "Photo intelligence: off / default / quality" mapped to `clip_model`/`face_model` and the profile; no egress for `ml` at serve; default limits `cpus: 2`, `memory: 1.5 GiB` for the `default` profile (D0); the first release implements this wiring for Compose in group 24, with the worker off until the operator adds the profile `ml`; PostgreSQL `shared_buffers` ≥ 1 GB and `maintenance_work_mem` ≥ 512 MB (D8). The image itself is built from this change's group "Container image" (D19).

From **core-foundation**: the reservation of module id `ml-worker` (and so the namespace `urn:stube:problem:ml-worker:`) is implemented by this change in task 2.6 (reconciliation F26).

## Risks / Trade-offs

- [The first reading is slower on a small processor than anybody has measured; 43 ms per photo comes from a fast desktop machine] → it runs at low weight for as long as it needs, the results say that photos are still being read, and task 24.4 measures the worker inside its limits.
- [Vector search always finds something near, so "Rechnung" could fill up with photos] → the 0.80 limit (D10), measured on 158 freely licensed photos; its price is that about a third of the right photos are not shown.
- [Clustering quality with SFace, a small 128-dim model, may merge look-alike relatives or split one child across ages] → conservative thresholds, merge and split are cheap, rejections stick; AuraFace as the quality option; thresholds calibrated on fixtures (task 7.3).
- [LAION-5B, the training set of the default CLIP model, was withdrawn in 2023 after reports of abusive content and re-released as Re-LAION-5B in 2024 [S15]] → the weights' MIT licence is unaffected, but the provenance concern is real; SigLIP 2 (trained on Google's WebLI) is in the catalog and becomes the default if the project decides provenance outweighs CPU cost (Open Questions).
- [Preprocessing or tokeniser drift from the reference implementation silently degrades search] → golden vectors in CI (D17).
- [Self-hosted model artefacts on GitHub releases could disappear or be replaced] → immutable release assets, SHA-256 pinned in the binary, offline seeding supported; upstream sources and export script published for reproduction.
- [A NAS with 4 GB RAM cannot hold Postgres, Stube and the worker] → `clip_model`/`face_model = "none"` and a worker that is simply not installed; the default profile is limited to 1.5 GB; distribution's app question defaults to "off" below 8 GB RAM.
- [Shared HNSW across households with post-filtering may lose recall for tiny households] → exact scan up to 50k vectors per household, iterative scans above; faces have no index and are compared exactly.
- [Visible-face rule needs all photos the caller may view for each person listing] → the same limit as the timeline and about twice the cost of opening it, for the library and all other photos the caller may view. What is worked out from both is remembered for 30 seconds while nothing changes.
- [Face data of people who never consented (guests in photos)] → opt-in per household, per-person delete with suppression, complete opt-out purge; documented in the admin help text.
- [A malicious or buggy household member could rename persons offensively] → names are `edit` for members by design (family use); activity is not recorded for renames in the MVP (Open Questions).
- [The worker's HTTP API without TLS] → loopback or private container network only; documented as unsupported across hosts.

## Migration Plan

1. Land the worker (groups 1 to 7) at any time; it is unused until photos is configured with `ml_url`.
2. One migration of `m_photos` (0021) creates the three tables of the first release, and another (0022) the tables and columns for faces (forward-only, schema-only).
3. On first start with a worker, `photos.ml-kick` adds the library's photos and they are read within the limits of D0; no manual step. Face recognition stays off until a household opts in.
4. Model switch: change `clip_model`/`face_model`, run `stube-ml fetch-models` for the new profile, restart both; re-processing runs in the background.
5. Rollback: restore the pre-upgrade backup and start the previous binaries (core-foundation D6). The previous binary refuses a database whose `m_photos` migrations it does not know, so a rollback always goes through the backup, as for every change. Stopping the worker or setting both models to `none` disables the feature without a rollback.

## Open Questions

- Default image-text model: XLM-R B/32 (fast, MIT, LAION-trained) versus SigLIP 2 B/16 (better, Apache-2.0, ~5× slower on CPU). This design picks XLM-R for NAS hardware; revisit after the task 21 benchmark.
- Should person renames, merges and deletes be recorded as activities? Left out of the MVP (no activity capability needed).
- A core `ml` capability if music (audio fingerprints) or files (document embeddings) need the worker later.
- Linking a person to a household account ("this is me"), useful for privacy requests by that person.

## Sources

Accessed 2026-12-05.

- [S1] LAION, `CLIP-ViT-B-32-xlm-roberta-base-laion5B-s13B-b90k` model card (licence MIT): https://huggingface.co/laion/CLIP-ViT-B-32-xlm-roberta-base-laion5B-s13B-b90k
- [S2] Google, `siglip2-base-patch16-224` model card (licence Apache-2.0): https://huggingface.co/google/siglip2-base-patch16-224
- [S3] Tschannen et al., "SigLIP 2: Multilingual Vision-Language Encoders with Improved Semantic Understanding, Localization, and Dense Features", arXiv:2502.14786: https://arxiv.org/abs/2502.14786
- [S4] OpenAI CLIP repository (MIT licence): https://github.com/openai/CLIP
- [S5] OpenCV Zoo, YuNet face detection (files under MIT licence): https://huggingface.co/opencv/face_detection_yunet and https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet
- [S6] OpenCV Zoo, SFace face recognition (Apache-2.0 licence file in the model directory; cosine threshold 0.363 in its demo): https://github.com/opencv/opencv_zoo/tree/main/models/face_recognition_sface
- [S7] fal, AuraFace-v1 model card (licence Apache-2.0, `glintr100.onnx`, 512-dim): https://huggingface.co/fal/AuraFace-v1
- [S8] "Introducing AuraFace: Open-Source Face Recognition and Identity Preservation Models", Hugging Face blog: https://huggingface.co/blog/isidentical/auraface
- [S9] InsightFace README, licence section (pretrained models for non-commercial research only): https://github.com/deepinsight/insightface
- [S10] Immich `buffalo_l` model card (licence "insightface (other)"): https://huggingface.co/immich-app/buffalo_l
- [S11] FSF, "Various Licenses and Comments about Them" (Apache-2.0 and Expat/MIT are GPLv3-compatible): https://www.gnu.org/licenses/license-list.html
- [S12] pykeio `ort` (Rust bindings for ONNX Runtime, MIT/Apache-2.0; execution providers and CPU fallback): https://github.com/pykeio/ort and ONNX Runtime (MIT): https://github.com/microsoft/onnxruntime
- [S13] Hugging Face `tokenizers` (Apache-2.0): https://github.com/huggingface/tokenizers
- [S14] pgvector README (HNSW vs IVFFlat, build memory, `halfvec`, iterative index scans in 0.8): https://github.com/pgvector/pgvector
- [S15] LAION, "Releasing Re-LAION-5B": https://laion.ai/blog/relaion-5b/
