#!/usr/bin/env python3
"""Export the pinned photo-intelligence models for the Stube release."""

import argparse
import hashlib
import json
import shutil
import urllib.request
from pathlib import Path

ONNX_OPSET = 18
TEXT_QUANTIZATION = "QInt8"
SOURCES = {
    "clip": {
        "repo": "laion/CLIP-ViT-B-32-xlm-roberta-base-laion5B-s13B-b90k",
        "revision": "506d40eb551f4801a1c27fc20a31c7b8f590deda",
        "license": "MIT",
    },
    "xlm_roberta_config": {
        "repo": "FacebookAI/xlm-roberta-base",
        "revision": "e73636d4f797dec63c3081bb6ed5c7b0bb3f2089",
    },
    "siglip": {
        "repo": "google/siglip2-base-patch16-224",
        "revision": "75de2d55ec2d0b4efc50b3e9ad70dba96a7b2fa2",
        "license": "Apache-2.0",
    },
    "auraface": {
        "repo": "fal/AuraFace-v1",
        "revision": "af6d057c9b0ec4071d4c49c80e3539258798b609",
        "license": "Apache-2.0",
    },
    "opencv": {
        "repo": "opencv/opencv_zoo",
        "revision": "48b10fa505aeb51fbd127fc60a5c660040e823b7",
        "license": "MIT AND Apache-2.0",
    },
    "open_clip_license": {
        "repo": "mlfoundations/open_clip",
        "revision": "43dd80c461b73130df4dedad7f53724e7a0baff5",
    },
    "siglip_license": {
        "repo": "google-research/big_vision",
        "revision": "7f662cea36eedf97ec34719202edfe3f1953de5b",
    },
}

ARTIFACTS = {
    "clip-xlmr-b32-visual.onnx",
    "clip-xlmr-b32-textual.onnx",
    "clip-xlmr-b32-tokenizer.json",
    "clip-xlmr-b32-LICENSE",
    "clip-xlmr-b32-NOTICE",
    "siglip2-b16-visual.onnx",
    "siglip2-b16-textual.onnx",
    "siglip2-b16-tokenizer.json",
    "siglip2-b16-LICENSE",
    "siglip2-b16-NOTICE",
}

VERSIONS = {
    "torch": "2.16.0+cpu",
    "torchvision": "0.29.2+cpu",
    "numpy": "2.6.0",
    "open_clip_torch": "2.32.0",
    "transformers": "5.27.1",
    "huggingface_hub": "2.8.0",
    "tokenizers": "0.23.3",
    "onnx": "1.22.0",
    "onnxruntime": "1.32.0",
}


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def download_snapshot(repo, revision, destination, allow_patterns=None):
    from huggingface_hub import snapshot_download

    snapshot_download(
        repo_id=repo,
        revision=revision,
        local_dir=destination,
        allow_patterns=allow_patterns,
    )


def export_tower(torch, model, method, example, path, input_names):
    import torch.nn as nn

    class Tower(nn.Module):
        def __init__(self):
            super().__init__()
            self.model = model

        def forward(self, *inputs):
            return getattr(self.model, method)(*inputs, normalize=False)

    torch.onnx.export(
        Tower().eval(),
        example,
        path,
        input_names=input_names,
        output_names=["embeddings"],
        dynamic_axes={name: {0: "batch"} for name in input_names}
        | {"embeddings": {0: "batch"}},
        opset_version=ONNX_OPSET,
        dynamo=False,
    )


def load_clip(work):
    """The pinned CLIP checkpoint, its image transform and the folder of its files."""
    import open_clip

    source = SOURCES["clip"]
    snapshot = work / "clip"
    download_snapshot(source["repo"], source["revision"], snapshot)
    text_config = SOURCES["xlm_roberta_config"]
    config_snapshot = work / "xlm-roberta-config"
    download_snapshot(
        text_config["repo"],
        text_config["revision"],
        config_snapshot,
        allow_patterns=["config.json"],
    )
    model_config = open_clip.get_model_config("xlm-roberta-base-ViT-B-32")
    hf_text_config = {
        **model_config["text_cfg"],
        "hf_model_name": str(config_snapshot),
        "hf_model_pretrained": False,
    }
    model, _, transform = open_clip.create_model_and_transforms(
        "xlm-roberta-base-ViT-B-32",
        pretrained=str(snapshot / "open_clip_pytorch_model.bin"),
        device="cpu",
        text_cfg=hf_text_config,
    )
    return model.eval(), transform, snapshot


def export_clip(work, output):
    import torch

    model, _, snapshot = load_clip(work)
    export_tower(
        torch,
        model,
        "encode_image",
        torch.zeros(1, 3, 224, 224),
        output / "clip-xlmr-b32-visual.onnx",
        ["pixel_values"],
    )
    export_tower(
        torch,
        model,
        "encode_text",
        torch.ones(1, 128, dtype=torch.long),
        output / "clip-xlmr-b32-textual-fp32.onnx",
        ["input_ids"],
    )
    shutil.copyfile(snapshot / "tokenizer.json", output / "clip-xlmr-b32-tokenizer.json")


def export_siglip(work, output):
    import torch
    from transformers import AutoModel

    source = SOURCES["siglip"]
    snapshot = work / "siglip"
    download_snapshot(source["repo"], source["revision"], snapshot)
    model = AutoModel.from_pretrained(snapshot).eval()

    class ImageTower(torch.nn.Module):
        def __init__(self):
            super().__init__()
            self.model = model

        def forward(self, pixel_values):
            outputs = self.model.get_image_features(
                pixel_values=pixel_values,
                interpolate_pos_encoding=True,
            )
            return outputs.pooler_output

    class TextTower(torch.nn.Module):
        def __init__(self):
            super().__init__()
            self.model = model

        def forward(self, input_ids, attention_mask):
            outputs = self.model.get_text_features(
                input_ids=input_ids, attention_mask=attention_mask
            )
            return outputs.pooler_output

    image_tower = ImageTower().eval()
    text_tower = TextTower().eval()
    torch.onnx.export(
        image_tower,
        (torch.zeros(1, 3, 224, 224),),
        output / "siglip2-b16-visual.onnx",
        input_names=["pixel_values"],
        output_names=["embeddings"],
        opset_version=ONNX_OPSET,
        dynamo=False,
    )
    torch.onnx.export(
        text_tower,
        (torch.ones(1, 64, dtype=torch.long), torch.ones(1, 64, dtype=torch.long)),
        output / "siglip2-b16-textual-fp32.onnx",
        input_names=["input_ids", "attention_mask"],
        output_names=["embeddings"],
        dynamic_axes={
            "input_ids": {0: "batch", 1: "sequence"},
            "attention_mask": {0: "batch", 1: "sequence"},
            "embeddings": {0: "batch"},
        },
        opset_version=ONNX_OPSET,
        dynamo=False,
    )
    shutil.copyfile(snapshot / "tokenizer.json", output / "siglip2-b16-tokenizer.json")
    return torch, image_tower, text_tower, snapshot


def validate_siglip_reference(torch, image_tower, text_tower, snapshot, output):
    import numpy as np
    import onnxruntime as ort
    from PIL import Image
    from transformers import AutoImageProcessor
    from tokenizers import Tokenizer

    image_session = ort.InferenceSession(
        str(output / "siglip2-b16-visual.onnx"), providers=["CPUExecutionProvider"]
    )
    coordinates = np.linspace(0, 255, 224, dtype=np.uint8)
    horizontal, vertical = np.meshgrid(coordinates, coordinates)
    image = Image.fromarray(
        np.stack((horizontal, vertical, (horizontal // 2 + vertical // 2)), axis=-1)
    )
    processor = AutoImageProcessor.from_pretrained(snapshot)
    pixels = processor(images=image, return_tensors="pt").pixel_values
    with torch.no_grad():
        image_reference = image_tower(pixels).cpu().numpy()
    image_actual = image_session.run(None, {"pixel_values": pixels.numpy()})[0]
    np.testing.assert_allclose(image_actual, image_reference, rtol=1e-4, atol=1e-5)

    tokenizer = Tokenizer.from_file(str(snapshot / "tokenizer.json"))
    encodings = [
        tokenizer.encode("a red car on a quiet road"),
        tokenizer.encode("two dogs playing in green grass"),
    ]
    for encoding in encodings:
        encoding.truncate(64)
        encoding.pad(64)
    input_ids = torch.tensor([encoding.ids for encoding in encodings], dtype=torch.int64)
    attention_mask = torch.tensor(
        [encoding.attention_mask for encoding in encodings], dtype=torch.int64
    )
    with torch.no_grad():
        text_reference = text_tower(input_ids, attention_mask).cpu().numpy()
    text_session = ort.InferenceSession(
        str(output / "siglip2-b16-textual.onnx"), providers=["CPUExecutionProvider"]
    )
    text_actual = text_session.run(
        None,
        {"input_ids": input_ids.numpy(), "attention_mask": attention_mask.numpy()},
    )[0]

    def normalize_embeddings(values):
        return values / np.linalg.norm(values, axis=-1, keepdims=True)

    text_similarity = np.sum(
        normalize_embeddings(text_actual) * normalize_embeddings(text_reference), axis=-1
    )
    if np.any(text_similarity < 0.99):
        raise AssertionError(
            f"quantized SigLIP text embeddings disagree with the reference: {text_similarity}"
        )


def quantize_text(output):
    from onnxruntime.quantization import QuantType, quantize_dynamic

    for model in ("clip-xlmr-b32", "siglip2-b16"):
        source = output / f"{model}-textual-fp32.onnx"
        target = output / f"{model}-textual.onnx"
        weight_type = getattr(QuantType, TEXT_QUANTIZATION)
        quantize_dynamic(str(source), str(target), weight_type=weight_type)
        source.unlink()


def download_url(url, destination):
    request = urllib.request.Request(url, headers={"User-Agent": "stube-ml-export"})
    with urllib.request.urlopen(request, timeout=60) as response, destination.open("wb") as out:
        shutil.copyfileobj(response, out)


def fetch_license(repo, revision, source_path, destination):
    url = f"https://raw.githubusercontent.com/{repo}/{revision}/{source_path}"
    download_url(url, destination)


def write_licenses(work, output):
    fetch_license(
        SOURCES["open_clip_license"]["repo"],
        SOURCES["open_clip_license"]["revision"],
        "LICENSE",
        work / "clip-LICENSE",
    )
    fetch_license(
        SOURCES["siglip_license"]["repo"],
        SOURCES["siglip_license"]["revision"],
        "LICENSE",
        work / "siglip-LICENSE",
    )
    shutil.copyfile(work / "clip-LICENSE", output / "clip-xlmr-b32-LICENSE")
    shutil.copyfile(work / "siglip-LICENSE", output / "siglip2-b16-LICENSE")
    for model, key in (("clip-xlmr-b32", "clip"), ("siglip2-b16", "siglip")):
        source = SOURCES[key]
        license_source = SOURCES["open_clip_license" if key == "clip" else "siglip_license"]
        license_url = (
            f"https://raw.githubusercontent.com/{license_source['repo']}/"
            f"{license_source['revision']}/LICENSE"
        )
        notice = (
            f"{model} model weights\n"
            f"Source: https://huggingface.co/{source['repo']}/tree/{source['revision']}\n"
            f"Weight license per model card: {source['license']}\n"
            f"Bundled LICENSE text source: {license_url}\n"
            f"Exporter: tools/ml-export/export.py, ONNX opset {ONNX_OPSET}\n"
            f"Text tower quantization: {TEXT_QUANTIZATION}\n"
        )
        (output / f"{model}-NOTICE").write_text(notice)


def write_metadata(output):
    records = []
    for path in sorted(output.iterdir()):
        if not path.is_file() or path.name == "artifacts.json":
            continue
        records.append({"name": path.name, "size": path.stat().st_size, "sha256": sha256(path)})
    metadata = {
        "versions": VERSIONS,
        "opset": ONNX_OPSET,
        "text_quantization": TEXT_QUANTIZATION,
        "sources": SOURCES,
        "artifacts": records,
    }
    (output / "artifacts.json").write_text(json.dumps(metadata, indent=2) + "\n")


def validate_exports(output):
    import numpy as np
    import onnx
    import onnxruntime as ort

    dimensions = {
        "clip-xlmr-b32": 512,
        "siglip2-b16": 768,
    }
    for path in sorted(output.glob("*.onnx")):
        model = onnx.load(path)
        onnx.checker.check_model(model)
        default_opset = next(
            (opset.version for opset in model.opset_import if opset.domain in ("", "ai.onnx")),
            None,
        )
        if default_opset != ONNX_OPSET:
            raise RuntimeError(f"{path.name} uses ONNX opset {default_opset}, expected {ONNX_OPSET}")
        session = ort.InferenceSession(str(path), providers=["CPUExecutionProvider"])
        feed = {}
        for item in session.get_inputs():
            shape = [1 if not isinstance(size, int) else size for size in item.shape]
            if item.name in ("input_ids", "attention_mask"):
                shape[1] = 128 if path.name.startswith("clip-") else 64
            data_type = {"tensor(float)": np.float32, "tensor(int64)": np.int64}.get(item.type)
            if data_type is None:
                raise RuntimeError(f"{path.name} has unsupported input type {item.type}")
            feed[item.name] = np.zeros(shape, dtype=data_type)
        result = session.run(None, feed)[0]
        expected = next((size for model_name, size in dimensions.items() if path.name.startswith(model_name)), None)
        if expected is not None and result.shape[-1] != expected:
            raise RuntimeError(f"{path.name} emits dimension {result.shape[-1]}, expected {expected}")
        if "-textual.onnx" in path.name:
            quantized_ops = {node.op_type for node in model.graph.node}
            if not quantized_ops.intersection({"DynamicQuantizeLinear", "MatMulInteger"}):
                raise RuntimeError(f"{path.name} contains no dynamic INT8 operators")


def export(output):
    output.mkdir(parents=True, exist_ok=True)
    work = output / ".work"
    work.mkdir(exist_ok=True)
    export_clip(work, output)
    siglip_reference = export_siglip(work, output)
    quantize_text(output)
    validate_siglip_reference(*siglip_reference, output)
    write_licenses(work, output)
    validate_exports(output)
    names = {
        path.name
        for path in output.iterdir()
        if path.is_file() and path.name != "artifacts.json"
    }
    if names != ARTIFACTS:
        raise RuntimeError(f"artifact set differs from catalog: {sorted(names ^ ARTIFACTS)}")
    write_metadata(output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True, help="directory for release assets")
    args = parser.parse_args()
    export(args.output.resolve())


if __name__ == "__main__":
    main()
