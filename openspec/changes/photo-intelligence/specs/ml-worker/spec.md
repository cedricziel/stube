# Spec Delta

## Purpose

Runs photo ML models in a separate, resource-bounded process on the household's own server, so the Stube server never loads a model and no image, text or embedding ever leaves the machine.

## ADDED Requirements

### Requirement: The worker is a separate process reached over a local HTTP API

The ML worker SHALL run as its own process (`stube-ml serve`), separate from the `stube` server and from `stube worker`, and SHALL expose its API on a configured listen address (default `127.0.0.1:8091`; `0.0.0.0:8091` inside its container). The Stube server SHALL reach it only through `[modules.photos] ml_url`. The worker SHALL NOT connect to the Stube database, blob storage or any other service.

#### Scenario: Server and worker run separately

- **WHEN** `stube` and `stube-ml serve` run with `ml_url = "http://127.0.0.1:8091"` and a matching token
- **THEN** photo jobs reach the worker over HTTP, and stopping the worker does not stop the server or its other jobs

#### Scenario: Worker down does not fail server readiness

- **WHEN** the worker is not running and the server starts
- **THEN** the server's `/readyz` reports ready, and the `intelligence` section of `GET /api/photos/v1/status` reports `worker.state` `unreachable` to an admin

### Requirement: Every inference request is authenticated

Requests to `/v1/info`, `/v1/models`, `/v1/image-embeddings`, `/v1/text-embeddings` and `/v1/faces` SHALL carry `Authorization: Bearer <token>`, compared in constant time with the content of the token file (`STUBE_ML_TOKEN_FILE`); the server reads the same secret from `[modules.photos] ml_token`. The worker SHALL refuse to start when the file is missing, shorter than 32 bytes, or readable by group or others. `/healthz` and `/readyz` SHALL NOT require the token and expose no content.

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

#### Scenario: Very narrow picture

- **WHEN** one image's longer side is more than 100 times its shorter side
- **THEN** its result has `error: "image-too-large"` and the worker does not decode or scale it, while a panorama of 20 to 1 gets an embedding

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

### Requirement: Text is prepared as the model was trained

A text SHALL be filled to the model's context length with the padding token its tokenizer names, and truncation SHALL keep the end token. A model whose tokenizer names no padding token SHALL NOT load. The embedding of a text SHALL NOT depend on the other texts of the request.

#### Scenario: Short text is filled with the model's padding token

- **WHEN** a tokenizer uses 0 for its start token and 1 for `<pad>`, and `ein Hund` is tokenised
- **THEN** every place after the end token holds 1, not 0

#### Scenario: Tokenizer without a padding token

- **WHEN** a model's `tokenizer.json` has neither a padding section nor a `<pad>` token
- **THEN** the model does not load and the worker reports why

#### Scenario: Neighbours do not change a vector

- **WHEN** `ein Hund` is sent alone, and then in one request with a long text
- **THEN** both responses hold the same embedding for `ein Hund`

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

### Requirement: Model catalog pins production metadata

The worker SHALL ship `models.lock` with each model's key, task, dimension, thresholds, SPDX licence, and each file's pinned URL, size and SHA-256. Image-text rows SHALL include context length, resize/crop policy and RGB mean/std, and MAY state that the text tower expects lowercase text or reads its padding tokens. Licences SHALL be MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause or MIT AND Apache-2.0; face composite licences record each component's distinct licence.

#### Scenario: Catalog licence gate

- **WHEN** a catalog entry with licence `LicenseRef-insightface-noncommercial` is added
- **THEN** the catalog test fails naming the entry

#### Scenario: Composite face-model licences

- **WHEN** a face model combines a YuNet detector under MIT with an SFace or AuraFace recogniser under Apache-2.0
- **THEN** the catalog accepts the SPDX expression `MIT AND Apache-2.0`

### Requirement: Model fetching verifies files

`stube-ml fetch-models` SHALL download configured files to temporary files, verify size and SHA-256 before renaming them into place, and install the associated licence files beside the model weights.

#### Scenario: Fetch verifies downloads

- **WHEN** `stube-ml fetch-models --models default` runs and the download of `visual.onnx` is truncated
- **THEN** the command exits non-zero naming the model, the file and the expected and actual size, deletes the partial file, and leaves previously verified models in place

#### Scenario: Already fetched

- **WHEN** `/models` already holds every selected model with the expected digests
- **THEN** `fetch-models` makes no network request and exits 0

#### Scenario: Offline install

- **WHEN** an administrator copies the verified files into the model directory on a machine without internet access and starts the worker
- **THEN** the worker loads them without any network access

### Requirement: Model startup verifies installed files

`stube-ml serve` SHALL verify each configured file and refuse any that differs from its catalog entry.

#### Scenario: Tampered model file

- **WHEN** a byte of an installed `textual.onnx` is changed and the worker starts
- **THEN** `GET /readyz` returns 503 with problem type `urn:stube:problem:ml-worker:checksum-mismatch` naming the model key, and requests for that model return 404 `urn:stube:problem:ml-worker:model-unavailable`

### Requirement: Info and model listing

`GET /v1/info` SHALL return the worker API version, the worker version and, for each loaded model, its key and the SHA-256 of each file. `GET /v1/models` SHALL list every configured model with key, task, dimension, licence, device, state (`ready`, `unloaded`, `missing`, `checksum-mismatch`) and file digests, so the server can verify it talks to the model versions it expects.

#### Scenario: Info

- **WHEN** `GET /v1/info` is requested with the token on a worker running the default profile
- **THEN** the response names API version `1`, and lists `clip-xlmr-b32@1` and `faces-yunet-sface@1` with the SHA-256 of each of their files

#### Scenario: Listing

- **WHEN** the worker runs the default profile
- **THEN** `GET /v1/models` lists `clip-xlmr-b32@1` (task `image-text`, dimension 512) and `faces-yunet-sface@1` (task `face`, dimension 128), both with device `cpu`

#### Scenario: Info without token

- **WHEN** `GET /v1/info` is requested without the token
- **THEN** the response is 401 with problem type `urn:stube:problem:ml-worker:unauthenticated`

### Requirement: Health and healthcheck command

`GET /healthz` SHALL return 200 while the process serves requests. `GET /readyz` SHALL return 200 only after every configured model has been verified and loaded once; otherwise 503 with the failing models. A model later unloaded for idleness SHALL still count as ready. `stube-ml healthcheck` SHALL probe `/readyz` on the configured listen address without a shell and exit 0 on 200, 1 otherwise, within 3 seconds.

#### Scenario: Missing model

- **WHEN** the worker is configured for the quality profile but only default models are installed
- **THEN** `GET /readyz` returns 503 with problem type `urn:stube:problem:ml-worker:models-missing` and extension `models` listing `siglip2-b16@1` and `faces-yunet-auraface@1`, while `GET /healthz` returns 200

#### Scenario: Not ready while loading

- **WHEN** the worker has started and one model is still loading
- **THEN** `GET /readyz` returns 503 and `stube-ml healthcheck` exits 1

#### Scenario: Ready

- **WHEN** every configured model is loaded
- **THEN** `stube-ml healthcheck` exits 0

### Requirement: Batching, backpressure and resource limits

The worker SHALL bound its resources with `threads` per model session (default `min(4, max(1, cores / 2))`), `max_batch` (16), `max_queue` (64 images per model), `batch_wait` (20 ms), `max_memory` (2 GiB) and `idle_unload` (15 min). It SHALL batch concurrent requests per model, answer 503 `urn:stube:problem:ml-worker:overloaded` with `Retry-After` when a queue is full, refuse a load that would exceed `max_memory`, and unload idle models, keeping the active text model loaded.

#### Scenario: Concurrent requests share a batch

- **WHEN** four requests of 4 images each for the same model arrive within 10 ms and `max_batch` is 16
- **THEN** the worker runs one inference batch of 16 images and each request gets its own 4 results

#### Scenario: Queue full

- **WHEN** 64 images are queued for a model and another request arrives
- **THEN** that request gets 503 with problem type `urn:stube:problem:ml-worker:overloaded` and `Retry-After: 5`

#### Scenario: Memory cap

- **WHEN** `max_memory` is 1 GiB and the quality face model (estimate 1.1 GiB) is requested
- **THEN** the request gets 503 with problem type `urn:stube:problem:ml-worker:memory-limit`, and `/v1/models` shows that model as `unloaded`

#### Scenario: Every session keeps to the threads

- **WHEN** `threads` is 2 and the worker opens a text, picture or face session, at start or again after an idle unload
- **THEN** that session computes with 2 threads, however many cores the machine has

#### Scenario: Idle unload keeps the query model warm

- **WHEN** no image or face request arrives for 15 minutes
- **THEN** the image tower and face models are unloaded, the text tower stays loaded, and a text query is answered without a load delay

### Requirement: CPU inference

In the MVP the worker SHALL run every catalog model on CPU and report device `cpu`. GPU execution providers (CUDA, OpenVINO, others) are out of scope; a configured `device` other than `cpu` SHALL be refused at startup.

#### Scenario: GPU device refused

- **WHEN** `STUBE_ML_DEVICE=cuda` is set
- **THEN** `stube-ml serve` exits with status 2 naming the setting and stating that only `cpu` is supported

### Requirement: The deployed worker stays within stated limits

The Compose stack SHALL run the worker with at most 1.5 GB of memory and 2 CPU cores, at a quarter of the normal CPU weight, with 2 threads and `max_memory` 1 GiB, and SHALL start it only when the operator adds the profile `ml`. The values SHALL be changeable in `.env`. Starting the stack without the profile SHALL need neither the worker's image nor its models.

#### Scenario: Reading within the limits

- **WHEN** the worker reads 500 photos in batches of 16 while searches arrive
- **THEN** it is not stopped for lack of memory, and its highest memory use is recorded in the guide

#### Scenario: Update without the profile

- **WHEN** an operator updates an installation whose `.env` names no profile
- **THEN** no worker starts, no model is downloaded and the server becomes ready

#### Scenario: Token for an existing installation

- **WHEN** an installation without `/keys/ml/token` is updated
- **THEN** the upgrade step creates a token of 32 random bytes that server and worker can read, and a later update keeps it

### Requirement: Container image without weights

The `stube-ml` container image SHALL run as a non-root user, contain no model weights, work with a read-only root filesystem, read models only from `/models`, and default to `serve`. It SHALL carry the same version tag as the server image.

#### Scenario: No weights in the image

- **WHEN** the image's filesystem is listed
- **THEN** it contains no `.onnx` file and `/models` is empty

#### Scenario: Non-root with read-only root

- **WHEN** the image runs with a read-only root filesystem, `/models` mounted read-only and the token file mounted
- **THEN** `serve` reaches readiness as user ID 10001

### Requirement: Nothing leaves the process or the server

While serving, the worker SHALL NOT open outbound network connections, write images, texts or embeddings to disk, or log request content (image bytes, texts, embeddings, file names); logs carry only sizes, counts, durations and error codes. Only `stube-ml fetch-models` SHALL access the network, and only the URLs in `models.lock`.

#### Scenario: Request content not logged

- **WHEN** a text query `Anna Geburtstag` is embedded with log level `trace`
- **THEN** no log line contains `Anna` or `Geburtstag`

#### Scenario: No egress while serving

- **WHEN** the worker serves requests on a network with no route except to the Stube server
- **THEN** it reaches readiness, every request succeeds, and the process makes no outbound connection attempt

### Requirement: Worker metrics

`GET /metrics` on the worker SHALL expose, in OpenMetrics text format: `stube_ml_requests_total{endpoint,model,outcome}`, `stube_ml_inference_seconds{model}` (histogram per batch), `stube_ml_batch_size{model}` (histogram), `stube_ml_queue_depth{model}` (gauge) and `stube_ml_model_loaded{model}` (gauge). Labels SHALL NOT carry content or household identifiers. It SHALL NOT require the token.

#### Scenario: Metrics after a batch

- **WHEN** one batch of 8 images was embedded
- **THEN** `/metrics` shows `stube_ml_batch_size` with one observation in the bucket containing 8 and `stube_ml_requests_total{endpoint="image-embeddings",outcome="ok"}` incremented

### Requirement: Reserved problem namespace

Problem types of the worker SHALL use the namespace `urn:stube:problem:ml-worker:`, and the module registry SHALL refuse a module with id `ml-worker`, so no module can emit problem types that look like the worker's.

#### Scenario: Module id reserved

- **WHEN** a module with id `ml-worker` is registered
- **THEN** startup fails with a registry error naming the reserved id
