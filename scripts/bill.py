"""Review a camera scan on this computer before filing it in Stube Home."""

import argparse
from dataclasses import dataclass
from pathlib import Path
import subprocess
import sys

MAX_IMAGE = 20 * 1024 * 1024
MAX_TEXT = 256 * 1024


class Stop(Exception):
    """Safe message to display without exposing input or credentials."""


@dataclass(frozen=True)
class Scan:
    image: bytes
    name: str
    text: str


def recognize(image: bytes) -> str:
    try:
        result = subprocess.run(
            ["tesseract", "stdin", "stdout", "-l", "eng"],
            input=image, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            check=True, timeout=60,
        )
        return result.stdout.decode("utf-8")
    except (OSError, UnicodeError, subprocess.SubprocessError) as error:
        raise Stop("Check the image and your English Tesseract installation.") from error


def printable(value: str) -> str:
    return "".join(c if c.isprintable() else " " for c in value).strip()


def review(image: bytes) -> Scan:
    if len(image) > MAX_IMAGE:
        raise Stop("Choose an image up to 20 MiB.")
    if image.startswith(b"\xff\xd8\xff"):
        name = "original.jpg"
    elif image.startswith(b"\x89PNG\r\n\x1a\n"):
        name = "original.png"
    else:
        raise Stop("Choose a JPEG or PNG camera scan.")
    lines = [printable(line) for line in recognize(image).splitlines()]
    body = "\n".join(lines).strip()
    if not body:
        raise Stop("No text recognized. Try a clearer photo.")
    if len(body.encode()) > MAX_TEXT:
        raise Stop("Too much text. Scan just one page.")
    print(body)
    suggestion = body.splitlines()[0]
    supplier = printable(input(f"Supplier [{suggestion}]: ")) or suggestion
    text = f"Supplier: {supplier}\n\n{body}\n"
    if len(text.encode()) > MAX_TEXT:
        raise Stop("The transcript exceeds 256 KiB.")
    if input(f"Confirm {supplier} and this text? [yes/no] ").strip().lower() != "yes":
        raise Stop("Cancelled.")
    return Scan(image, name, text)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    args = parser.parse_args()
    try:
        with args.image.open("rb") as source:
            image = source.read(MAX_IMAGE + 1)
    except OSError as error:
        raise Stop("Cannot read the image.") from error
    review(image)
    print("Review complete. Nothing was saved.")


if __name__ == "__main__":
    try:
        main()
    except Stop as error:
        sys.exit(str(error))
    except (EOFError, KeyboardInterrupt):
        sys.exit("Cancelled.")
