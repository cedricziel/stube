#!/usr/bin/env python3
"""Write the golden vectors of `stube-ml` with the upstream library and checkpoint.

Nothing here comes from the worker or from the exported ONNX files: open_clip prepares the
images, and the upstream tokenizer fills short texts with its own padding. A mistake in the
worker can therefore not repeat itself here.
"""

import argparse
import json
from pathlib import Path

from export import SOURCES, download_snapshot, load_clip

FIXTURES = Path(__file__).resolve().parents[2] / "server/crates/stube-ml/tests/fixtures"
TEXTS = [
    "ein Hund",
    "eine Katze",
    "ein Strand",
    "eine Geburtstagstorte",
    "a mountain",
    "a car",
]


def clip_vectors(work):
    import torch
    from PIL import Image
    from transformers import AutoTokenizer

    model, transform, _ = load_clip(work)
    source = SOURCES["xlm_roberta_config"]
    tokenizer_files = work / "xlm-roberta-tokenizer"
    download_snapshot(
        source["repo"],
        source["revision"],
        tokenizer_files,
        allow_patterns=["config.json", "tokenizer*", "sentencepiece*"],
    )
    tokenizer = AutoTokenizer.from_pretrained(tokenizer_files)
    images = {}
    with torch.no_grad():
        for path in sorted((FIXTURES / "golden").glob("*.jpg")):
            with Image.open(path) as image:
                pixels = transform(image).unsqueeze(0)
            images[path.name] = model.encode_image(pixels, normalize=True)[0].tolist()
        texts = {}
        for text in TEXTS:
            tokens = tokenizer(
                text, padding="max_length", max_length=128, truncation=True, return_tensors="pt"
            )
            texts[text] = model.encode_text(tokens.input_ids, normalize=True)[0].tolist()
    return {"images": images, "texts": texts}


def write(models, path):
    """One vector per line, so that a changed vector is one changed line."""
    lines = json.dumps(
        {
            key: {
                kind: {
                    name: ",".join(f"{value:.6f}" for value in vector)
                    for name, vector in vectors.items()
                }
                for kind, vectors in towers.items()
            }
            for key, towers in models.items()
        },
        indent=1,
        ensure_ascii=False,
    )
    path.write_text(lines + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work", type=Path, required=True, help="directory for the checkpoint")
    args = parser.parse_args()
    args.work.mkdir(parents=True, exist_ok=True)
    write({"clip-xlmr-b32@1": clip_vectors(args.work.resolve())}, FIXTURES / "golden-vectors.json")


if __name__ == "__main__":
    main()
