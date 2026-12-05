# Spec Delta

## Purpose

Runs photo ML models in a separate, resource-bounded process on the household's own server, so the Stube server never loads a model and no image, text or embedding ever leaves the machine.

## ADDED Requirements

### Requirement: The worker is a separate process reached over a local HTTP API

The ML worker SHALL run as its own process (`stube-ml serve`), separate from the `stube` server and from `stube worker`, and SHALL expose a versioned HTTP API under `/v1` on a configured listen address (default `127.0.0.1:8091`). The Stube server SHALL reach it only through the configured base URL (`[modules.photos] ml_url`). The worker SHALL NOT connect to the Stube database, blob storage or any other service.

#### Scenario: Server and worker run separately

- **WHEN** `stube` and `stube-ml serve` run with `ml_url = "http://127.0.0.1:8091"` and a matching token
- **THEN** photo jobs reach the worker over HTTP, and stopping the worker does not stop the server or its other jobs

#### Scenario: Worker down does not fail server readiness

- **WHEN** the worker is not running and the server starts
- **THEN** `/readyz` of the server reports ready, and `GET /api/photos/v1/intelligence` reports `worker.state` `unreachable`

### Requirement: Every inference request is authenticated

Requests to `/v1/models`, `/v1/image-embeddings`, `/v1/text-embeddings` and `/v1/faces` SHALL carry `Authorization: Bearer <token>`, compared in constant time with the content of the token file (`STUBE_ML_TOKEN_FILE`); the server reads the same secret from `[modules.photos] ml_token`. The worker SHALL refuse to start when the file is missing, shorter than 32 bytes, or readable by group or others. Health and metrics endpoints SHALL NOT require the token and expose no content.

#### Scenario: Missing token

- **WHEN** a client posts an image to `/v1/image-embeddings` without an `Authorization` header
- **THEN** the response is 401 with problem type `urn:stube:problem:ml-worker:unauthenticated` and `WWW-Authenticate: Bearer`, and no model runs

#### Scenario: Wrong token

- **WHEN** a client sends a bearer token that differs from the file's content
- **THEN** the response is 401 with problem type `urn:stube:problem:ml-worker:unauthenticated`

#### Scenario: Weak token file refused

- **WHEN** `stube-ml serve` starts with a token file of 16 bytes, or with mode `0644`
- **THEN** the process exits with status 2 and names the file and the rule, without printing its content

### Requirement: Image embeddings

`POST /v1/image-embeddings` SHALL accept `multipart/form-data` with one `model` field naming a catalog key of task `image-text` and 1 to `max_batch` `image` parts (JPEG, PNG or WebP, each at most 32 MiB and 50 megapixels). It SHALL return one result per image, in request order: either an L2-normalised embedding of the model's dimension or a per-image error code. A bad image SHALL NOT fail the other images of the batch.

#### Scenario: Batch of images

- **WHEN** the server posts 8 JPEG previews with `model=clip-xlmr-b32@1`
- **THEN** the response is 200 with 8 results, each an array of 512 finite floats with L2 norm 1 ± 1e-3, and `model` echoes `clip-xlmr-b32@1`

#### Scenario: One corrupt image

- **WHEN** a batch contains 3 valid JPEGs and one truncated file
- **THEN** the response is 200; the truncated image's result has `error: "image-invalid"` and the three others have embeddings

#### Scenario: Decompression bomb

- **WHEN** an image part declares 30000 × 30000 pixels
- **THEN** its result has `error: "image-too-large"` and the worker does not allocate the decoded image

#### Scenario: Unknown or unloaded model

- **WHEN** the request names `model=clip-foo@1`, which is not in the catalog or not installed
- **THEN** the response is 404 with problem type `urn:stube:problem:ml-worker:model-unavailable`

#### Scenario: Batch too large

- **WHEN** a request carries more image parts than `max_batch`
- **THEN** the response is 413 with problem type `urn:stube:problem:ml-worker:batch-too-large` and extension `max_batch`

### Requirement: Text embeddings

`POST /v1/text-embeddings` SHALL accept JSON `{"model", "texts"}` with 1 to 32 texts of at most 1,000 characters each and return L2-normalised embeddings in the same space as the model's image embeddings, so cosine similarity between a text and an image embedding ranks images by how well they match the text. Texts SHALL be tokenised with the model's own tokenizer and truncated to its context length.

#### Scenario: Text and image share a space

- **WHEN** the fixture set (dog, beach, birthday cake, mountain, cat, car) is embedded and the text `ein Hund` is embedded with `clip-xlmr-b32@1`
- **THEN** the dog image has the highest cosine similarity to the text embedding

#### Scenario: Empty text rejected

- **WHEN** `texts` is `[""]` or holds 33 entries
- **THEN** the response is 400 with problem type `urn:stube:problem:ml-worker:validation` and a JSON pointer to the offending member

### Requirement: Face detection and face embeddings

`POST /v1/faces` SHALL accept the same multipart shape with a `model` of task `face` and return, per image, its decoded size and every detected face with a box normalised to [0, 1], five landmarks, a detection score, a quality score in [0, 1] and an L2-normalised embedding computed from the landmark-aligned face. Faces below the catalog entry's score threshold or minimum size SHALL be omitted.

#### Scenario: Two people

- **WHEN** the fixture `two-people.jpg` is posted with `model=faces-yunet-sface@1`
- **THEN** the result lists exactly two faces, each box overlapping the annotated box with IoU ≥ 0.7, each embedding of dimension 128

#### Scenario: No face

- **WHEN** the fixture `mountain.jpg` is posted
- **THEN** the result lists no faces and no error

#### Scenario: Same person, different photos

- **WHEN** two fixture photos of the same person and one of a different person are posted
- **THEN** the cosine distance between the same person's two embeddings is below the catalog's `assign_distance` for the model, and both distances to the other person are above it

### Requirement: Model catalog with pinned checksums

The worker SHALL ship a catalog (`models.lock`) giving each model key (`<id>@<version>`) its task, dimension, thresholds, SPDX licence, and each file's URL, size and SHA-256. Only MIT, Apache-2.0, BSD-2-Clause and BSD-3-Clause licences SHALL be accepted. `stube-ml fetch` SHALL download to temporary files and verify size and SHA-256 before renaming them into place, with licence files next to the weights. `stube-ml serve` SHALL verify each configured file and refuse any that is missing or differs.

#### Scenario: Fetch verifies downloads

- **WHEN** `stube-ml fetch --models default` runs and the download of `visual.onnx` is truncated
- **THEN** the command exits non-zero naming the file and the expected and actual size, and the model directory contains no file under the final name

#### Scenario: Tampered model file

- **WHEN** a byte of an installed `textual.onnx` is changed and the worker starts
- **THEN** `/v1/health/ready` returns 503 with problem type `urn:stube:problem:ml-worker:checksum-mismatch` naming the model key, and requests for that model return 404 `urn:stube:problem:ml-worker:model-unavailable`

#### Scenario: Offline install

- **WHEN** an administrator copies the verified files into the model directory on a machine without internet access and starts the worker
- **THEN** the worker loads them without any network access

#### Scenario: Catalog licence gate

- **WHEN** a catalog entry with licence `LicenseRef-insightface-noncommercial` is added
- **THEN** the catalog test fails naming the entry

### Requirement: Model listing

`GET /v1/models` SHALL list every configured model with key, task, dimension, licence, device (`cpu`, `cuda` or `openvino`), state (`ready`, `unloaded`, `missing`, `checksum-mismatch`) and the SHA-256 of each file, so the server can verify it talks to the model version it expects.

#### Scenario: Listing

- **WHEN** the worker runs the default profile on CPU
- **THEN** `GET /v1/models` lists `clip-xlmr-b32@1` (task `image-text`, dimension 512) and `faces-yunet-sface@1` (task `face`, dimension 128), both with device `cpu`

### Requirement: Health

`GET /v1/health/live` SHALL return 200 while the process serves requests. `GET /v1/health/ready` SHALL return 200 only when every configured model is installed and verified; otherwise 503 with the failing models. A model unloaded for idleness SHALL count as ready.

#### Scenario: Missing model

- **WHEN** the worker is configured for the quality profile but only default models are installed
- **THEN** `/v1/health/ready` returns 503 with problem type `urn:stube:problem:ml-worker:models-missing` and extension `models` listing `siglip2-b16@1` and `faces-yunet-auraface@1`, while `/v1/health/live` returns 200

### Requirement: Batching, backpressure and resource limits

The worker SHALL bound its resources with `threads` (default `min(4, max(1, cores / 2))`), `max_batch` (16), `max_queue` (64 images per model), `batch_wait` (20 ms), `max_memory` (2 GiB) and `idle_unload` (15 min). It SHALL batch concurrent requests per model, answer 503 `urn:stube:problem:ml-worker:overloaded` with `Retry-After` when a queue is full, refuse a load that would exceed `max_memory`, and unload idle models, keeping the active text model loaded.

#### Scenario: Concurrent requests share a batch

- **WHEN** four requests of 4 images each for the same model arrive within 10 ms and `max_batch` is 16
- **THEN** the worker runs one inference batch of 16 images and each request gets its own 4 results

#### Scenario: Queue full

- **WHEN** 64 images are queued for a model and another request arrives
- **THEN** that request gets 503 with problem type `urn:stube:problem:ml-worker:overloaded` and `Retry-After: 5`

#### Scenario: Memory cap

- **WHEN** `max_memory` is 1 GiB and the quality face model (estimate 1.1 GiB) is requested
- **THEN** the request gets 503 with problem type `urn:stube:problem:ml-worker:memory-limit`, and `/v1/models` shows that model as `unloaded`

#### Scenario: Idle unload keeps the query model warm

- **WHEN** no image or face request arrives for 15 minutes
- **THEN** the image tower and face models are unloaded, the text tower stays loaded, and a text query is answered without a load delay

### Requirement: CPU first with optional GPU

The worker SHALL run every catalog model on CPU. When `device` is `cuda` or `openvino` and the execution provider initialises, it SHALL run models there; when the provider is unavailable it SHALL log a warning once, fall back to CPU and report the actual device in `/v1/models`. Embeddings produced on any device SHALL stay within cosine distance 0.01 of the CPU result for the golden fixtures, so switching devices needs no re-embedding.

#### Scenario: GPU not present

- **WHEN** `device = "cuda"` is configured on a machine without a CUDA device
- **THEN** the worker starts, serves on CPU and `/v1/models` reports device `cpu` for every model

### Requirement: Nothing leaves the process or the server

While serving, the worker SHALL NOT open outbound network connections, write images, texts or embeddings to disk, or log request content (image bytes, texts, embeddings, file names); logs carry only sizes, counts, durations and error codes. Only `stube-ml fetch` SHALL access the network, and only the URLs in `models.lock`.

#### Scenario: Request content not logged

- **WHEN** a text query `Anna Geburtstag` is embedded with log level `trace`
- **THEN** no log line contains `Anna` or `Geburtstag`

#### Scenario: No egress while serving

- **WHEN** the worker serves requests inside a network namespace with no route except loopback
- **THEN** every request succeeds, and the process makes no connection attempt other than accepting on its listen address

### Requirement: Worker metrics

`GET /metrics` SHALL expose, in OpenMetrics text format: `stube_ml_requests_total{endpoint,model,outcome}`, `stube_ml_inference_seconds{model,device}` (histogram per batch), `stube_ml_batch_size{model}` (histogram), `stube_ml_queue_depth{model}` (gauge) and `stube_ml_model_loaded{model}` (gauge). Labels SHALL NOT carry content or household identifiers.

#### Scenario: Metrics after a batch

- **WHEN** one batch of 8 images was embedded
- **THEN** `/metrics` shows `stube_ml_batch_size` with one observation in the bucket containing 8 and `stube_ml_requests_total{endpoint="image-embeddings",outcome="ok"}` incremented
