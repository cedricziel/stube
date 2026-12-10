#!/usr/bin/env python3
"""Generate ML reference vectors from checksum-pinned worker assets."""

import hashlib
import json
import os
import tomllib
from pathlib import Path

import numpy as np
import onnxruntime as ort
from PIL import Image, ImageOps
from tokenizers import Tokenizer

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT / "server/crates/stube-ml/tests/fixtures"
OUTPUT = FIXTURES / "golden-vectors.json"
MODEL_DIR = Path(os.environ.get("STUBE_ML_MODELS_DIR", "/models"))
MODEL_LOCK = ROOT / "server/crates/stube-ml-proto/models.lock"
LOCK_ENTRIES = {
    model["key"]: model for model in tomllib.loads(MODEL_LOCK.read_text())["model"]
}
IMAGES = [
    {"file": "golden/dog-bo.jpg", "labels": ["dog"]},
    {"file": "golden/dog-fala.jpg", "labels": ["dog"]},
    {"file": "golden/dog-barney.jpg", "labels": ["dog"]},
    {"file": "golden/cat-socks.jpg", "labels": ["cat"]},
    {"file": "golden/cat-larry.jpg", "labels": ["cat"]},
    {"file": "golden/cat-domestic.jpg", "labels": ["cat"]},
    {"file": "golden/obama-senate.jpg", "labels": ["person", "obama"]},
    {"file": "golden/obama-profile.jpg", "labels": ["person", "obama"]},
    {"file": "golden/biden-2009.jpg", "labels": ["person", "biden"]},
    {"file": "golden/biden-2021.jpg", "labels": ["person", "biden"]},
    {"file": "golden/trump-2017.jpg", "labels": ["person", "trump"]},
    {"file": "faces/two-people.jpg", "labels": ["person"]},
]
TEXTS = [
    {"text": "a black and white dog sitting on grass", "label": "dog"},
    {"text": "a photograph of a cat", "label": "cat"},
    {"text": "a portrait of Barack Obama", "label": "obama"},
    {"text": "a portrait of Joe Biden", "label": "biden"},
    {"text": "a portrait of Donald Trump", "label": "trump"},
    {"text": "a portrait of a person", "label": "person"},
]
MODELS = {
    model["key"]: {
        "edge": model["input"],
        "context": model["context_length"],
        "resize": model["resize"],
        "mean": model["mean"],
        "std": model["std"],
    }
    for model in LOCK_ENTRIES.values()
    if model["task"] == "image-text" and not model["key"].startswith("test-")
}


def verify_assets():
    for key, model in LOCK_ENTRIES.items():
        if key.startswith("test-"):
            continue
        for asset in model["files"]:
            path = MODEL_DIR / key / asset["name"]
            hasher = hashlib.sha256()
            with path.open("rb") as source:
                for chunk in iter(lambda: source.read(1024 * 1024), b""):
                    hasher.update(chunk)
            digest = hasher.hexdigest()
            if path.stat().st_size != asset["size"] or digest != asset["sha256"]:
                raise ValueError(f"{path} does not match the pinned catalog size and SHA-256")


def unit(values):
    values = np.asarray(values, dtype=np.float32).reshape(-1)
    norm = np.linalg.norm(values)
    if not np.isfinite(norm) or norm == 0:
        raise ValueError("reference model returned a non-finite or zero vector")
    return (values / norm).tolist()


def preprocess(path, config):
    with Image.open(path) as source:
        image = ImageOps.exif_transpose(source).convert("RGB")
    edge = config["edge"]
    if config["resize"] == "shortest-edge":
        scale = edge / min(image.size)
        resized = (round(image.width * scale), round(image.height * scale))
        image = image.resize(resized, Image.Resampling.BICUBIC)
        left = (image.width - edge) // 2
        top = (image.height - edge) // 2
        image = image.crop((left, top, left + edge, top + edge))
    else:
        image = image.resize((edge, edge), Image.Resampling.BICUBIC)
    pixels = np.asarray(image, dtype=np.float32) / 255.0
    mean = np.asarray(config["mean"], dtype=np.float32)
    std = np.asarray(config["std"], dtype=np.float32)
    pixels = ((pixels - mean) / std).astype(np.float32)
    return np.transpose(pixels, (2, 0, 1))[None, ...]


def vectors_for_model(key, config):
    model_dir = MODEL_DIR / key
    visual = ort.InferenceSession(str(model_dir / "visual.onnx"), providers=["CPUExecutionProvider"])
    textual = ort.InferenceSession(str(model_dir / "textual.onnx"), providers=["CPUExecutionProvider"])
    tokenizer = Tokenizer.from_file(str(model_dir / "tokenizer.json"))
    tokenizer.enable_truncation(max_length=config["context"])
    tokenizer.enable_padding(length=config["context"])

    image_vectors = {}
    for image in IMAGES:
        name = image["file"]
        tensor = preprocess(FIXTURES / name, config)
        feed = {visual.get_inputs()[0].name: tensor}
        image_vectors[name] = unit(visual.run(None, feed)[0])

    text_vectors = {}
    for item in TEXTS:
        encoded = tokenizer.encode(item["text"])
        feed = {}
        for input_meta in textual.get_inputs():
            if input_meta.name == "input_ids":
                feed[input_meta.name] = np.asarray([encoded.ids], dtype=np.int64)
            elif input_meta.name == "attention_mask":
                feed[input_meta.name] = np.asarray([encoded.attention_mask], dtype=np.int64)
            else:
                raise ValueError(f"unsupported text input {input_meta.name} for {key}")
        text_vectors[item["text"]] = unit(textual.run(None, feed)[0])
    return {
        "image_cosine_tolerance": 0.001,
        "text_cosine_tolerance": 0.01,
        "images": image_vectors,
        "texts": text_vectors,
    }


def main():
    verify_assets()
    models = {key: vectors_for_model(key, config) for key, config in MODELS.items()}
    OUTPUT.write_text(json.dumps({"images": IMAGES, "texts": TEXTS, "models": models}, indent=2) + "\n")


if __name__ == "__main__":
    main()
