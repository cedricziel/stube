# Export photo-intelligence models

`export.py` exports the CLIP and SigLIP assets listed in `stube-ml-proto/models.lock`.
It pins each upstream model revision, exports image and text towers with ONNX opset 18,
quantizes both text towers to signed INT8, and writes licences, notices and SHA-256 metadata.
YuNet, SFace and AuraFace files stay on their pinned upstream sources in `models.lock`.

Install the pinned dependencies and choose an empty output directory with enough free space for
the source checkpoints, ONNX exports and quantized models. The two source checkpoints take
about 3 GB together. The exported models need additional space.

```sh
python3 -m venv .venv
. .venv/bin/activate
python -m pip install --extra-index-url https://download.pytorch.org/whl/cpu -r tools/ml-export/requirements.txt
python tools/ml-export/export.py --output /tmp/stube-models-2027.2
```

The exporter writes the release assets and `artifacts.json`. Review the source revisions,
licence files, model output shapes and artifact digests before uploading assets. Upload the
assets to a new `models-YYYY.N` release, then record each asset's URL, byte size and SHA-256
in `server/crates/stube-ml-proto/models.lock`. Do not replace placeholder sizes or hashes
with values from the source checkpoints.

Run the fast, offline exporter checks with:

```sh
python3 -m unittest tools/ml-export/test_export.py
```

## Golden vectors

`reference.py` writes `server/crates/stube-ml/tests/fixtures/golden-vectors.json`, which
`tests/golden.rs` compares with the worker. It uses only the upstream library, checkpoint and
tokenizer, never the exported files or the worker, so that both sides cannot make the same
mistake. Run it in the environment above after changing a golden photo, a search or the pinned
checkpoint. It downloads about 1.5 GB into the work folder.

```sh
python tools/ml-export/reference.py --work /tmp/stube-ml-reference
```

To compare, fetch the published model and run the test:

```sh
STUBE_ML_MODELS=clip-xlmr-b32@1 STUBE_ML_MODEL_DIR=/tmp/models cargo run -p stube-ml -- fetch-models
STUBE_ML_MODELS_DIR=/tmp/models cargo test -p stube-ml --test golden -- --ignored
```
