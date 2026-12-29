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
        self.etag = response.getheader("ETag")
        return data

    def form(self, path, **fields):
        self.request(path, "POST", urlencode(fields), {"Content-Type": "application/x-www-form-urlencoded"}, (303,))

    def enrol(self, path, name, **fields):
        fields.update(username=name, display_name=name.title())
        if path == "/setup":
            self.form(path, **fields)
            page = self.request("/account/security").decode()
            # A newer server shows the authenticator key only when asked for it.
            if 'data-form="authenticator"' in page:
                csrf = field(page.split('data-form="authenticator"')[1], "csrf")
                page = self.request("/account/security/authenticator", "POST", urlencode({"csrf": csrf}),
                                    {"Content-Type": "application/x-www-form-urlencoded"}).decode()
            path = "/account/security/password"
            fields = {"csrf": field(page.split('data-form="password"')[1], "csrf")}
        else:
            # An invitation creates the account and its first credential together.
            page = self.request(path).decode()
        secret = re.search('id="totp-secret">([^<]+)', page).group(1)
        password = secrets.token_urlsafe(24)
        self.login = [name, password, secret, int(time.time()) // 30]
        self.form(path, password=password, code=totp(secret), enrolment=field(page, "enrolment"), **fields)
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


def home_space(browser):
    return next(s for s in browser.api("/api/files/v1/spaces")["items"] if s["kind"] == "home")


def sync_state(browser):
    root = home_space(browser)["root"].split(":")[-1]
    return browser.api(f"/api/files/v1/folders/{root}/children")["state"]


def dav(password, name, method, content=None, headers=None, expected=(200,)):
    basic = base64.b64encode(("alice:" + password).encode()).decode()
    client = Browser()
    client.request("/dav/files/home/" + name, method, content,
                   {"Authorization": "Basic " + basic, **(headers or {})}, expected)
    return client.etag


def write(password, name, content):
    dav(password, name, "PUT", content, {"Content-Type": "text/plain"}, (201, 204))


def title_index_schema():
    return scalar("SELECT extnamespace::regnamespace FROM pg_extension WHERE extname='pg_trgm' "
                  "AND to_regclass('core.search_documents_title_trgm') IS NOT NULL")


def check_title_search(file_id, trigram):
    assert title_index_schema() == trigram
    target = "stube:files:file:" + file_id

    def found(browser, query):
        items = browser.api("/api/v1/search?query=" + query)["items"]
        return any(item["id"] == target for item in items)

    for _ in range(120):
        if found(owner, "Mietvertrag"):
            break
        time.sleep(0.5)
    else:
        raise AssertionError("private title never entered search")
    assert not found(member, "Mietvertrag")
    assert found(owner, "Mietvertag") == bool(trigram)
    assert not found(member, "Mietvertag")
    print(phase, "private title search passed, trigram index:", trigram or "absent")


originals = {"Mietvertrag.txt": b"Lease", "shared.txt": b"Picnic at noon\n", "private.txt": b"Private journal entry\n", "lake.png": png()}
proof = Path("client.json")
if phase == "create":
    owner, member = Browser(), Browser()
    owner.enrol("/setup", "alice", token=Path("data/setup-token").read_text().strip(), household="Home")
    invitation = owner.api("/api/v1/household/invitations", {"role": "member"})
    bob = member.enrol(urlsplit(invitation["url"]).path, "bob")
    credential = owner.api("/api/v1/me/app-passwords", {"name": "drill", "scopes": ["files:read", "files:write"]})
    basic = base64.b64encode(("alice:" + credential["password"]).encode()).decode()
    dav_password = credential["password"]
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
    files["bob"] = bob
    files["trigram"] = title_index_schema()
    states = {"before the backup": sync_state(owner)}
    proof.write_text(json.dumps([owner.login, member.login, files, album, asset, dav_password, states]))
elif phase == "diverge":
    # What the old server goes on to do after the backup: clients keep what it told them.
    owner_login, member_login, files, album, asset, dav_password, states = json.loads(proof.read_text())
    owner = Browser()
    owner.sign_in(*owner_login)
    write(dav_password, "private.txt", b"Written after the backup\n")
    states["after the backup"] = sync_state(owner)
    files["held tag"] = dav(dav_password, "private.txt", "GET")
    owner.api("/api/v1/shares", {"object": "stube:files:file:" + files["private.txt"],
                                 "subject": "stube:core:account:" + files["bob"], "role": "viewer"})
    states["after a new share"] = sync_state(owner)
    owner_login[3] = int(time.time()) // 30
    proof.write_text(json.dumps([owner_login, member_login, files, album, asset, dav_password, states]))
    print("old server moved on after the backup")
    sys.exit()
else:
    owner_login, member_login, files, album, asset, dav_password, states = json.loads(proof.read_text())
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
check_title_search(files["Mietvertrag.txt"], files["trigram"])
album_path = f"/api/photos/v1/albums/{album}"
assert owner.api(album_path)["title"] == "At the lake"
assert [item["id"] for item in owner.api(album_path + "/assets")["items"]] == [asset]
if phase == "restored":
    restores = owner.api("/api/v1/me/households")["items"][0]["restores"]
    assert len(restores) == 1 and restores[0]["backup_taken_at"], restores
    # As many changes as the old server made: the old client's tag must still not match.
    write(dav_password, "private.txt", b"Written after the restore\n")
    dav(dav_password, "private.txt", "PUT", b"The old client's copy\n",
        {"Content-Type": "text/plain", "If-Match": files["held tag"]}, (412,))
    print("a tag from before the restore is refused")
    # More changes than the old server made, so no state is refused just for being ahead.
    for number in range(8):
        write(dav_password, "private.txt", f"Written after the restore {number}\n".encode())
    space = home_space(owner)["id"].split(":")[-1]
    for when, state in states.items():
        owner.request(f"/api/files/v1/spaces/{space}/changes?since={state}", expected=(410,))
    print("sync states from", ", ".join(states), "are refused")
print(phase, "originals, invited member share, private denials and album membership passed")
