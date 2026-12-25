"""Review a camera scan on this computer before filing it in Stube Home."""

import argparse
from base64 import b64encode
from getpass import GetPassWarning, getpass
import warnings
import re
import xml.etree.ElementTree as ET
from http.client import HTTPException, HTTPSConnection
from secrets import token_hex
from urllib.parse import urlsplit
from dataclasses import dataclass
from pathlib import Path
import subprocess
import sys

MAX_IMAGE = 20 * 1024 * 1024
MAX_TEXT = 256 * 1024


class Stop(Exception):
    """Safe message to display without exposing input or credentials."""


class InvalidBody(Stop):
    """Unusable response content after a successful status."""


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


def age(identity: Path, mode: str, data: bytes) -> bytes:
    try:
        return subprocess.run(
            ["age", mode, "-i", identity], input=data, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, check=True, timeout=60,
        ).stdout
    except (OSError, subprocess.SubprocessError) as error:
        raise Stop("Check age, your private key and the integrity of the bill.") from error


class Home:
    root = "/dav/files/home/"

    def __init__(self, origin, username, password, identity):
        self.identity = identity
        try:
            url = urlsplit(origin)
            if (url.scheme != "https" or not url.hostname or url.username is not None
                    or url.path not in ("", "/") or url.query or url.fragment):
                raise ValueError
            self.host, self.port = url.hostname, url.port
        except ValueError as error:
            raise Stop("Use an HTTPS origin such as https://stube.example.") from error
        if not username or ":" in username:
            raise Stop("Enter a valid Stube username.")
        credentials = b64encode(f"{username}:{password}".encode()).decode("ascii")
        self.authorization = "Basic " + credentials

    def request(self, method, path, expected, body=None, headers=None, limit=4096):
        connection = HTTPSConnection(self.host, self.port, timeout=30)
        try:
            connection.request(method, self.root + path, body, {
                "Authorization": self.authorization, **(headers or {}),
            })
            response = connection.getresponse()
            if response.status not in expected:
                raise Stop(f"Stube returned HTTP {response.status} for {method}.")
            expected_length = response.length
            data = response.read(limit + 1)
            if len(data) > limit:
                raise InvalidBody("Response too large.")
            if expected_length is not None and len(data) != expected_length:
                raise InvalidBody("Incomplete response from Stube.")
            return response.status, data
        except (OSError, HTTPException, UnicodeError) as error:
            raise Stop("Could not complete the secure connection to Stube.") from error
        finally:
            connection.close()

    def save(self, scan: Scan) -> str:
        image = age(self.identity, "-e", scan.image)
        transcript = age(self.identity, "-e", scan.text.encode())
        folder = "Bill-" + token_hex(16)
        path = folder + "/"
        try:
            self.request("MKCOL", path, {201})
            for name, body in [(scan.name + ".age", image), ("bill.txt.age", transcript)]:
                self.request("PUT", path + name, {201}, body, {
                    "If-None-Match": "*", "Content-Type": "application/octet-stream",
                })
        except Stop as error:
            raise Stop(f"{error} Check Home/{folder} for an incomplete upload.") from error
        return folder

    def find(self, phrase: str):
        query = " ".join(phrase.casefold().split())
        if not query:
            raise Stop("Enter a phrase from the bill.")
        _, listing = self.request("PROPFIND", "", {207}, headers={"Depth": "1"},
                                  limit=4 * 1024 * 1024)
        try:
            root = ET.fromstring(listing)
        except ET.ParseError as error:
            raise Stop("Cannot read the Home listing.") from error
        for href in root.findall("{DAV:}response/{DAV:}href"):
            match = re.fullmatch(r"/dav/files/home/(Bill-[a-f0-9]{32})/", href.text or "")
            if not match:
                continue
            folder = match[1]
            try:
                status, data = self.request("GET", folder + "/bill.txt.age", {200, 404},
                                            limit=MAX_TEXT + 4096)
            except InvalidBody:
                print(f"Search incomplete. Invalid transcript size in {folder}.", file=sys.stderr)
                continue
            if status == 404:
                continue
            try:
                text = age(self.identity, "-d", data).decode("utf-8")
            except (Stop, UnicodeError):
                print(f"Search incomplete. Cannot read {folder}. Check age and your key.",
                      file=sys.stderr)
                continue
            supplier, _, body = text.partition("\n")
            if supplier.startswith("Supplier: ") and query in " ".join(body.casefold().split()):
                yield folder, printable(supplier.removeprefix("Supplier: "))


def connect(origin, identity):
    username = input("Stube username: ").strip()
    with warnings.catch_warnings():
        warnings.simplefilter("error", GetPassWarning)
        try:
            password = getpass("Stube app password: ")
        except GetPassWarning as error:
            raise Stop("Run from a terminal that can hide your password.") from error
    return Home(origin, username, password, identity)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("origin", help="Stube HTTPS origin")
    parser.add_argument("--key", type=Path, required=True, help="your private age identity file")
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--scan", type=Path, help="review and file a JPEG or PNG")
    action.add_argument("--find", action="store_true", help="find a printed phrase")
    args = parser.parse_args()
    try:
        private = args.key.is_file() and not args.key.stat().st_mode & 0o077
    except OSError:
        private = False
    if not private:
        raise Stop("Use a private age key file readable only by you (chmod 600).")
    if args.find:
        phrase = input("Printed phrase: ")
        matches = list(connect(args.origin, args.key).find(phrase))
        for folder, supplier in matches:
            print(f"{supplier} — Home/{folder}")
        if not matches:
            print("No matches in readable bills.")
        return
    try:
        with args.scan.open("rb") as source:
            image = source.read(MAX_IMAGE + 1)
    except OSError as error:
        raise Stop("Cannot read the image.") from error
    scan = review(image)
    print("Save the encrypted original and transcript to Stube Home.")
    home = connect(args.origin, args.key)
    print("Saved in Home/" + home.save(scan))


if __name__ == "__main__":
    try:
        main()
    except Stop as error:
        sys.exit(str(error))
    except (EOFError, KeyboardInterrupt):
        sys.exit("Cancelled.")
