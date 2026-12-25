"""HTTP half of the disposable recovery drill. Only called by recovery.sh."""
import base64
import hmac
import html
import http.client
import json
from pathlib import Path
import re
import secrets
import struct
import subprocess
import sys
import time
from urllib.parse import urlencode, urlsplit
import zlib


address, phase = sys.argv[1:3]
assert re.fullmatch(r"127\.0\.0\.1:[0-9]+", address)
origin = "http://" + address


def totp(secret):
    digest = hmac.digest(base64.b32decode(secret), struct.pack(">Q", int(time.time()) // 30), "sha1")
    offset = digest[-1] & 15
    value = int.from_bytes(digest[offset:offset+4], "big") & 0x7fffffff
    return f"{value % 1000000:06}"


def field(page, name):
    return html.unescape(re.search(f'name="{name}" value="([^"]+)"', page).group(1))


class Browser:
    def __init__(self, cookies=None):
        self.cookies = cookies or {}
        self.csrf = ""

    def request(self, path, method="GET", body=None, headers=None, expected=(200,)):
        if path.startswith(origin + "/"):
            path = path[len(origin):]
        assert path.startswith("/")
        conn = http.client.HTTPConnection(address, timeout=30)
        request_headers = {"Origin": origin, "Sec-Fetch-Site": "same-origin", **(headers or {})}
        if self.cookies:
            request_headers["Cookie"] = "; ".join(f"{k}={v}" for k, v in self.cookies.items())
        conn.request(method, path, body=body, headers=request_headers)
        response = conn.getresponse()
        data = response.read()
        conn.close()
        for header, value in response.getheaders():
            if header.lower() == "set-cookie":
                name, token = value.split(";")[0].split("=", 1)
                self.cookies[name] = token
        if response.status not in expected:
            problem = json.loads(data).get("type") if "problem+json" in response.getheader("Content-Type", "") else ""
            raise AssertionError((method, path.split("?")[0].split("/invite/")[0], response.status, problem))
        self.location = response.getheader("Location")
        return data

    def form(self, path, **fields):
        self.request(path, "POST", urlencode(fields), {"Content-Type": "application/x-www-form-urlencoded"}, (303,))

    def enrol(self, path, name, **fields):
        self.form(path, username=name, display_name=name.title(), **fields)
        page = self.request("/account/security").decode()
        secret = re.search('id="totp-secret">([^<]+)', page).group(1)
        password = secrets.token_urlsafe(24)
        self.login = [name, password, secret, int(time.time()) // 30]
        self.form("/account/security/password", password=password, code=totp(secret),
                  csrf=field(page.split('data-form="password"')[1], "csrf"), enrolment=field(page, "enrolment"))
        return self.authorize()

    def sign_in(self, name, password, secret, enrolled):
        time.sleep(max(0, (enrolled + 1) * 30 + 1 - time.time()))
        self.form("/login/password", username=name, password=password, code=totp(secret))
        self.authorize()

    def authorize(self):
        self.request("/bff/login", expected=(303,))
        consent = self.request(self.location, expected=(200, 303)).decode()
        if not self.location:
            self.form("/oauth/authorize", request=field(consent, "request"), csrf=field(consent, "csrf"), decision="allow")
        self.request(self.location, expected=(303,))
        session = self.api("/bff/session")
        self.csrf = session["csrf_token"]
        return session["account_id"].split(":")[-1]

    def api(self, path, payload=None):
        if payload is None:
            return json.loads(self.request(path))
        return json.loads(self.request(path, "POST", json.dumps(payload), {
            "Content-Type": "application/json", "X-Stube-CSRF": self.csrf,
            "Idempotency-Key": f'"{secrets.token_hex(16)}"',
        }, (200, 201)))


def png():
    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 24, 24, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress((b"\0" + b"\x35\x64\x92" * 24) * 24)) + chunk(b"IEND", b""))


def scalar(query):
    prefix = ["docker", "compose", "exec", "-T", "db", "psql", "-U", "stube_admin", "-d", "stube"] if "--compose" in sys.argv else ["psql"]
    return subprocess.check_output([*prefix, "-XAt", "-v", "ON_ERROR_STOP=1", "-c", query], text=True).strip()


originals = {"shared.txt": b"Picnic at noon\n", "private.txt": b"Private journal entry\n", "lake.png": png()}
proof = Path("client.json")
if phase == "create":
    owner, member = Browser(), Browser()
    owner.enrol("/setup", "alice", token=Path("data/setup-token").read_text().strip(), household="Home")
    invitation = owner.api("/api/v1/household/invitations", {"role": "member"})
    bob = member.enrol(urlsplit(invitation["url"]).path, "bob")
    credential = owner.api("/api/v1/me/app-passwords", {"name": "drill", "scopes": ["files:read", "files:write"]})
    basic = base64.b64encode(("alice:" + credential["password"]).encode()).decode()
    files = {}
    for name, content in originals.items():
        Browser().request("/dav/files/home/" + name, "PUT", content,
                          {"Authorization": "Basic " + basic, "Content-Type": "image/png" if name.endswith(".png") else "text/plain"},
                          (201, 204))
        files[name] = scalar(f"SELECT id FROM m_files.nodes WHERE name='{name}'")
        assert files[name]
    owner.api("/api/v1/shares", {"object": "stube:files:file:" + files["shared.txt"],
                                 "subject": "stube:core:account:" + bob, "role": "viewer"})
    album = owner.api("/api/photos/v1/albums", {"title": "At the lake"})["id"].split(":")[-1]
    for _ in range(120):
        asset_id = scalar("SELECT id FROM m_photos.assets WHERE file_name='lake.png'")
        if asset_id:
            break
        time.sleep(0.5)
    assert asset_id, "uploaded photo never entered Photos"
    asset = "stube:photos:asset:" + asset_id
    owner.api(f"/api/photos/v1/albums/{album}/assets", {"assets": [asset]})
    proof.write_text(json.dumps([owner.login, member.login, files, album, asset]))
else:
    owner_login, member_login, files, album, asset = json.loads(proof.read_text())
    owner, member = Browser(), Browser()
    owner.request("/setup", expected=(404,))
    owner.sign_in(*owner_login)
    member.sign_in(*member_login)

for name, content in originals.items():
    path = "/api/files/v1/files/" + files[name] + "/content"
    assert owner.request(path) == content
    if name == "shared.txt":
        assert member.request(path) == content
    else:
        member.request(path, expected=(404,))
album_path = f"/api/photos/v1/albums/{album}"
assert owner.api(album_path)["title"] == "At the lake"
assert [item["id"] for item in owner.api(album_path + "/assets")["items"]] == [asset]
print(phase, "originals, invited member share, private denials and album membership passed")
