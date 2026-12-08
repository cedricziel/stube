#!/usr/bin/env python3
"""Generate deterministic, CPU-only models used by photo-intelligence tests."""

import argparse
import hashlib
import json
from pathlib import Path

import onnx
import torch
from torch import nn
from torch.nn import functional as F

SEED = 20261208
EDGE = 32
DIMENSION = 16
CONTEXT = 16
VOCAB = [
    "[PAD]",
    "[UNK]",
    "[CLS]",
    "[SEP]",
    "[MASK]",
    "a",
    "photo",
    "image",
    "dog",
    "cat",
    "person",
    "face",
    "beach",
    "mountain",
    "red",
    "blue",
    "green",
    "car",
    "bird",
    "tree",
    "sky",
    "water",
    "house",
    "child",
    "adult",
    "sunset",
    "flower",
    "food",
    "snow",
    "street",
    "portrait",
    "##s",
]
MODEL_BASE = "https://github.com/cedricziel/stube/releases/download/models-2027.1"


class TinyTower(nn.Module):
    def __init__(self):
        super().__init__()
        layer = nn.TransformerEncoderLayer(
            d_model=DIMENSION,
            nhead=4,
            dim_feedforward=DIMENSION * 2,
            dropout=0,
            activation="gelu",
            batch_first=True,
            norm_first=True,
        )
        self.encoder = nn.TransformerEncoder(layer, num_layers=2, enable_nested_tensor=False)
        self.norm = nn.LayerNorm(DIMENSION)
        self.projection = nn.Linear(DIMENSION, DIMENSION, bias=False)

    def finish(self, tokens):
        return F.normalize(self.projection(self.norm(tokens.mean(dim=1))), dim=-1)


class TinyVisual(TinyTower):
    def __init__(self):
        super().__init__()
        self.patch = nn.Conv2d(3, DIMENSION, kernel_size=8, stride=8, bias=False)
        self.position = nn.Parameter(torch.randn(1, 16, DIMENSION) * 0.02)

    def forward(self, pixel_values):
        tokens = self.patch(pixel_values).flatten(2).transpose(1, 2)
        return self.finish(self.encoder(tokens + self.position))


class TinyText(TinyTower):
    def __init__(self):
        super().__init__()
        self.embedding = nn.Embedding(len(VOCAB), DIMENSION)
        self.position = nn.Parameter(torch.randn(1, CONTEXT, DIMENSION) * 0.02)

    def forward(self, input_ids):
        tokens = self.embedding(input_ids)
        positions = self.position[:, : tokens.shape[1], :]
        return self.finish(self.encoder(tokens + positions))


class TinyDetector(nn.Module):
    def __init__(self):
        super().__init__()
        self.kernel = nn.Conv2d(3, 1, kernel_size=8, stride=8, bias=False)
        with torch.no_grad():
            self.kernel.weight.zero_()
            self.kernel.weight[:, 0, :, :] = 1 / 64

    def forward(self, image):
        return self.kernel(image)


class TinyRecognizer(nn.Module):
    def __init__(self):
        super().__init__()
        self.projection = nn.Linear(3, DIMENSION)

    def forward(self, face):
        pixels = face.mean(dim=(2, 3))
        return F.normalize(self.projection(pixels), dim=-1)


def export(model, inputs, path, input_names, output_names):
    model.eval()
    torch.onnx.export(
        model,
        inputs,
        path,
        input_names=input_names,
        output_names=output_names,
        dynamic_axes={input_names[0]: {0: "batch"}, output_names[0]: {0: "batch"}},
        opset_version=17,
        dynamo=False,
    )
    onnx.checker.check_model(onnx.load(path))


def tokenizer_json():
    vocab = {token: index for index, token in enumerate(VOCAB)}
    specials = [
        {
            "id": vocab[token],
            "content": token,
            "single_word": False,
            "lstrip": False,
            "rstrip": False,
            "normalized": False,
            "special": True,
        }
        for token in VOCAB[:5]
    ]
    pair = [
        {"SpecialToken": {"id": "[CLS]", "type_id": 0}},
        {"Sequence": {"id": "A", "type_id": 0}},
        {"SpecialToken": {"id": "[SEP]", "type_id": 0}},
        {"Sequence": {"id": "B", "type_id": 1}},
        {"SpecialToken": {"id": "[SEP]", "type_id": 1}},
    ]
    return {
        "version": "1.0",
        "truncation": {
            "direction": "Right",
            "max_length": CONTEXT,
            "strategy": "LongestFirst",
            "stride": 0,
        },
        "padding": {
            "strategy": {"Fixed": CONTEXT},
            "direction": "Right",
            "pad_to_multiple_of": None,
            "pad_id": 0,
            "pad_type_id": 0,
            "pad_token": "[PAD]",
        },
        "added_tokens": specials,
        "normalizer": {
            "type": "BertNormalizer",
            "clean_text": True,
            "handle_chinese_chars": True,
            "strip_accents": None,
            "lowercase": True,
        },
        "pre_tokenizer": {"type": "BertPreTokenizer"},
        "post_processor": {
            "type": "TemplateProcessing",
            "single": [
                {"SpecialToken": {"id": "[CLS]", "type_id": 0}},
                {"Sequence": {"id": "A", "type_id": 0}},
                {"SpecialToken": {"id": "[SEP]", "type_id": 0}},
            ],
            "pair": pair,
            "special_tokens": {
                "[CLS]": {"id": "[CLS]", "ids": [vocab["[CLS]"]], "tokens": ["[CLS]"]},
                "[SEP]": {"id": "[SEP]", "ids": [vocab["[SEP]"]], "tokens": ["[SEP]"]},
            },
        },
        "decoder": {"type": "WordPiece", "prefix": "##", "cleanup": True},
        "model": {
            "type": "WordPiece",
            "unk_token": "[UNK]",
            "continuing_subword_prefix": "##",
            "max_input_chars_per_word": 100,
            "vocab": vocab,
        },
    }


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def model_entry(output, key, task, files, index_name=None):
    fields = [
        "[[model]]",
        f'key = "{key}@1"',
        f'task = "{task}"',
        f"dimension = {DIMENSION}",
        f"input = {EDGE}",
        f"context_length = {CONTEXT}" if task == "image-text" else "",
        'resize = "exact"' if task == "image-text" else "",
        'crop = "none"' if task == "image-text" else "",
        "mean = [0.5, 0.5, 0.5]" if task == "image-text" else "",
        "std = [0.5, 0.5, 0.5]" if task == "image-text" else "",
        'licence = "MIT"',
        "memory_estimate_mib = 1",
        'profiles = ["test"]',
        'source = "generated in-repo (photo-intelligence D17)"',
    ]
    if index_name:
        fields.append(f'index_name = "{index_name}"')
    fields.append("files = [")
    for name in files:
        path = output / f"{key}@1" / name
        release_name = f"{key}-{name}"
        fields.append(
            f'  {{ name = "{name}", url = "{MODEL_BASE}/{release_name}", size = {path.stat().st_size}, sha256 = "{sha256(path)}" }},'
        )
    fields.append("]")
    if task == "face":
        fields.extend(
            [
                "",
                "[model.thresholds]",
                "min_score = 0.9",
                "min_size_px = 2",
                "min_quality = 0.2",
                "assign_distance = 0.55",
                "cluster_distance = 0.5",
                "min_faces = 3",
            ]
        )
    return "\n".join(fields)


def generate(output):
    output.mkdir(parents=True, exist_ok=True)
    torch.manual_seed(SEED)
    torch.set_num_threads(1)

    clip = output / "test-tiny-clip@1"
    face = output / "test-tiny-face@1"
    clip.mkdir(exist_ok=True)
    face.mkdir(exist_ok=True)
    export(
        TinyVisual(),
        torch.zeros(1, 3, EDGE, EDGE),
        clip / "visual.onnx",
        ["pixel_values"],
        ["image_embedding"],
    )
    export(
        TinyText(),
        torch.zeros(1, CONTEXT, dtype=torch.long),
        clip / "textual.onnx",
        ["input_ids"],
        ["text_embedding"],
    )
    (clip / "tokenizer.json").write_text(json.dumps(tokenizer_json(), separators=(",", ":")) + "\n")
    export(
        TinyDetector(),
        torch.zeros(1, 3, EDGE, EDGE),
        face / "detector.onnx",
        ["image"],
        ["scores"],
    )
    export(
        TinyRecognizer(),
        torch.zeros(1, 3, EDGE, EDGE),
        face / "recognizer.onnx",
        ["face"],
        ["embedding"],
    )

    entries = [
        model_entry(
            output,
            "test-tiny-clip",
            "image-text",
            ["visual.onnx", "textual.onnx", "tokenizer.json"],
        ),
        model_entry(
            output,
            "test-tiny-face",
            "face",
            ["detector.onnx", "recognizer.onnx"],
            "ml_faces_hnsw_test_tiny",
        ),
    ]
    (output / "test-models.lock").write_text("\n\n".join(entries) + "\n")


if __name__ == "__main__":
    default_output = Path(__file__).parents[2] / "server/crates/stube-ml/tests/models"
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=default_output)
    generate(parser.parse_args().output.resolve())
