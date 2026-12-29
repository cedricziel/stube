"""The client of pre_upgrade.sh: what a household does before the update and after the copy, and
what it finds once the copy is restored. Synthetic data only.

usage: pre_upgrade_client.py <setup|change|check> <port> <state.json> [setup-token]
"""
import base64
import hmac
import html
import http.client
import json
import re
import secrets
import struct
import sys
import time
from pathlib import Path
from urllib.parse import quote, urlencode

phase, port, state_path = sys.argv[1], sys.argv[2], Path(sys.argv[3])
address = f"127.0.0.1:{port}"
origin = "http://" + address
state = json.loads(state_path.read_text()) if state_path.exists() else {}


def save():
    state_path.write_text(json.dumps(state))


def totp(secret):
    digest = hmac.digest(base64.b32decode(secret), struct.pack(">Q", int(time.time()) // 30), "sha1")
    offset = digest[-1] & 15
    return f"{(int.from_bytes(digest[offset:offset + 4], 'big') & 0x7fffffff) % 1000000:06}"


def field(page, name):
    return html.unescape(re.search(f'name="{name}" value="([^"]+)"', page).group(1))


class Browser:
    def __init__(self):
        self.cookies = {}
        self.csrf = ""
        self.location = None

    def request(self, path, method="GET", body=None, headers=None, expected=(200,), timeout=60):
        conn = http.client.HTTPConnection(address, timeout=timeout)
        request_headers = {"Origin": origin, "Sec-Fetch-Site": "same-origin", **(headers or {})}
        if self.cookies:
            request_headers["Cookie"] = "; ".join(f"{k}={v}" for k, v in self.cookies.items())
        conn.request(method, path, body=body, headers=request_headers)
        response = conn.getresponse()
        data = response.read()
        conn.close()
        for header, value in response.getheaders():
            if header.lower() == "set-cookie":
                name, cookie = value.split(";")[0].split("=", 1)
                self.cookies[name] = cookie
        if response.status not in expected:
            raise AssertionError((method, path.split("?")[0], response.status, data[:300]))
        self.location = response.getheader("Location")
        return data

    def form(self, path, **fields):
        self.request(path, "POST", urlencode(fields), {"Content-Type": "application/x-www-form-urlencoded"}, (303,))

    def authorize(self):
        self.request("/bff/login", expected=(303,))
        consent = self.request(self.location, expected=(200, 303)).decode()
        if not self.location:
            self.form("/oauth/authorize", request=field(consent, "request"), csrf=field(consent, "csrf"), decision="allow")
        self.request(self.location, expected=(303,))
        self.csrf = json.loads(self.request("/bff/session"))["csrf_token"]

    def enrol(self, name, token):
        self.form("/setup", username=name, display_name=name.title(), token=token, household="Home")
        page = self.request("/account/security").decode()
        # A newer server shows the authenticator key only when asked for it.
        if 'data-form="authenticator"' in page:
            csrf = field(page.split('data-form="authenticator"')[1], "csrf")
            page = self.request("/account/security/authenticator", "POST", urlencode({"csrf": csrf}),
                                {"Content-Type": "application/x-www-form-urlencoded"}).decode()
        fields = {"csrf": field(page.split('data-form="password"')[1], "csrf")}
        secret = re.search('id="totp-secret">([^<]+)', page).group(1)
        password = secrets.token_urlsafe(24)
        state["login"] = [name, password, secret, int(time.time()) // 30]
        save()
        self.form("/account/security/password", password=password, code=totp(secret),
                  enrolment=field(page, "enrolment"), **fields)
        self.authorize()

    def sign_in(self):
        name, password, secret, enrolled = state["login"]
        time.sleep(max(0, (enrolled + 1) * 30 + 1 - time.time()))
        # a code is valid once per window
        window = int(time.time()) // 30
        if state.get("last_window") == window:
            time.sleep(31 - time.time() % 30)
        state["last_window"] = int(time.time()) // 30
        save()
        self.form("/login/password", username=name, password=password, code=totp(secret))
        self.authorize()

    def api(self, path, payload=None, expected=(200, 201)):
        if payload is None:
            return json.loads(self.request(path))
        return json.loads(self.request(path, "POST", json.dumps(payload), {
            "Content-Type": "application/json", "X-Stube-CSRF": self.csrf,
            "Idempotency-Key": f'"{secrets.token_hex(16)}"',
        }, expected))


def dav(method, name, body=None, headers=None, expected=(200, 201, 204)):
    basic = base64.b64encode(("alice:" + state["dav"]).encode()).decode()
    Browser().request("/dav/files/home/" + quote(name), method, body,
                      {"Authorization": "Basic " + basic, **(headers or {})}, expected, timeout=120)


def pdf(words):
    content = "BT /F1 14 Tf 72 720 Td (" + words + ") Tj ET"
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>", b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
        b"<< /Length %d >>\nstream\n%s\nendstream" % (len(content), content.encode()),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    body, offsets = b"%PDF-1.4\n", []
    for number, obj in enumerate(objects, 1):
        offsets.append(len(body))
        body += b"%d 0 obj\n" % number + obj + b"\nendobj\n"
    xref = len(body)
    body += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
    for offset in offsets:
        body += b"%010d 00000 n \n" % offset
    return body + b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objects) + 1, xref)


def search(owner, query):
    return sorted(item["title"] for item in owner.api("/api/v1/search?" + urlencode({"query": query}))["items"])


def wait_for(owner, query, title=None, seconds=90):
    """Seconds until a hit (with `title` if given) shows, or None."""
    start = time.time()
    while time.time() - start < seconds:
        hits = search(owner, query)
        if (title in hits) if title else hits:
            return round(time.time() - start, 1)
        time.sleep(2)
    return None


import os, subprocess, zlib, hashlib


def png(seed):
    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))
    pixel = bytes([seed, (seed * 7) % 256, (seed * 13) % 256])
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 24, 24, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress((b"\0" + pixel * 24) * 24)) + chunk(b"IEND", b""))


def psql(query):
    out = subprocess.run(os.environ["PU_PSQL"].split() + ["-tAc", query], capture_output=True, text=True, check=True)
    return out.stdout.strip()


def dav_get(name):
    basic = base64.b64encode(("alice:" + state["dav"]).encode()).decode()
    return Browser().request("/dav/files/home/" + quote(name), "GET", None, {"Authorization": "Basic " + basic}, (200,), 120)


MIME = {"txt": "text/plain", "png": "image/png", "pdf": "application/pdf"}
FILES = {"alphafile.txt": b"alpha\n", "bravofile.txt": b"bravo\n", "gone.txt": b"this file is deleted after the copy\n",
         "lake.png": png(40), "ledger.pdf": pdf("Quarterly ledger emberwolf4417 entry")}

owner = Browser()
if phase == "setup":
    owner.enrol("alice", sys.argv[4])
    state["dav"] = owner.api("/api/v1/me/app-passwords", {"name": "pu", "scopes": ["files:read", "files:write"]})["password"]
    save()
else:
    owner.sign_in()

if phase == "setup":
    for name, body in FILES.items():
        dav("PUT", name, body, {"Content-Type": MIME[name.rsplit(".", 1)[1]]})
    state["sums"] = {n: hashlib.sha256(b).hexdigest() for n, b in FILES.items()}
    album = owner.api("/api/photos/v1/albums", {"title": "At the lake"})["id"].split(":")[-1]
    for _ in range(240):
        asset = psql("SELECT id FROM m_photos.assets WHERE file_name='lake.png'")
        if asset:
            break
        time.sleep(0.5)
    assert asset, "the photo never entered Photos"
    owner.api(f"/api/photos/v1/albums/{album}/assets", {"assets": ["stube:photos:asset:" + asset]})
    state.update(album=album, asset="stube:photos:asset:" + asset)
    save()
    for q in ["alphafile", "gone", "lake", "ledger"]:
        assert wait_for(owner, q) is not None, q
    print("before the update: files, photo and album are in")
elif phase == "change":
    dav("DELETE", "gone.txt")
    dav("PUT", "later.txt", b"written after the copy\n", {"Content-Type": "text/plain"})
    dav("PUT", "later.png", png(90), {"Content-Type": "image/png"})
    assert wait_for(owner, "later") is not None
    print("after the copy: one file deleted, one file and one photo added")
elif phase == "check":
    owner.request("/setup", expected=(404,))
    for name, digest in state["sums"].items():
        assert hashlib.sha256(dav_get(name)).hexdigest() == digest, name
    items = [i["id"] for i in owner.api(f"/api/photos/v1/albums/{state['album']}/assets")["items"]]
    assert items == [state["asset"]], items
    for name in ("later.txt", "later.png"):
        try:
            dav_get(name)
        except AssertionError:
            continue
        raise AssertionError(name + " is still there")
    for query in ("alphafile", "gone", "lake", "ledger"):
        assert wait_for(owner, query) is not None, query
    assert search(owner, "later") == [], search(owner, "later")
    # The content of later.txt is still in the file store, but the restored database does not
    # know it: uploading the same bytes again must work and read back identically.
    dav("PUT", "later.txt", b"written after the copy\n", {"Content-Type": "text/plain"})
    assert dav_get("later.txt") == b"written after the copy\n"
    dav("PUT", "restored.txt", b"after the restore\n", {"Content-Type": "text/plain"})
    assert wait_for(owner, "restored") is not None
    print("after going back: sign-in, every original, the album and search work; what came after the copy is gone")
