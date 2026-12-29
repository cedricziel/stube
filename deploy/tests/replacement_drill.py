"""Two-host recovery drill. Synthetic data only. Python 3.9+, stdlib.

usage: python3 replacement_drill.py create|diverge|check PORT

Both hosts run Compose with STUBE_SERVER__PUBLIC_URL=http://127.0.0.1:PORT.
Run it in the directory holding compose.yaml. It keeps its state in ./client.json.

1. Source: save the setup token to ./data/setup-token, run `create`.
2. Take a backup, then run `diverge` and stop the source.
3. Copy the set, the master key and client.json to the replacement, restore
   there as docs/operations/backup.md says, then run `check` once (it signs out).

Exit status 1 when any expectation fails.
"""
import base64
import hashlib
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

phase, port = sys.argv[1], int(sys.argv[2])
address = "127.0.0.1:%d" % port
origin = "http://" + address
STATE = Path("client.json")
failures = []


def result(name, expected, actual):
    ok = expected == actual
    print("%s  %s: expected %r, got %r" % ("PASS" if ok else "FAIL", name, expected, actual))
    if not ok:
        failures.append(name)


def totp(secret, step):
    digest = hmac.digest(base64.b32decode(secret), struct.pack(">Q", step), "sha1")
    offset = digest[-1] & 15
    value = int.from_bytes(digest[offset:offset + 4], "big") & 0x7FFFFFFF
    return "%06d" % (value % 1000000)


def field(page, name):
    return html.unescape(re.search('name="%s" value="([^"]+)"' % name, page).group(1))


class Browser:
    def __init__(self, cookies=None):
        self.cookies = dict(cookies or {})
        self.csrf = ""

    def raw(self, path, method="GET", body=None, headers=None):
        if path.startswith(origin + "/"):
            path = path[len(origin):]
        conn = http.client.HTTPConnection(address, timeout=60)
        sent = {"Origin": origin, "Sec-Fetch-Site": "same-origin"}
        sent.update(headers or {})
        if self.cookies:
            sent["Cookie"] = "; ".join("%s=%s" % kv for kv in self.cookies.items())
        conn.request(method, path, body=body, headers=sent)
        response = conn.getresponse()
        data = response.read()
        conn.close()
        for header, value in response.getheaders():
            if header.lower() == "set-cookie":
                name, token = value.split(";")[0].split("=", 1)
                self.cookies[name] = token
        self.location = response.getheader("Location")
        return response.status, data

    def request(self, path, method="GET", body=None, headers=None, expected=(200,)):
        status, data = self.raw(path, method, body, headers)
        if status not in expected:
            raise AssertionError((method, path.split("?")[0].split("/invite/")[0], status, data[:300]))
        return data

    def status(self, path):
        return self.raw(path)[0]

    def form(self, path, **fields):
        self.request(path, "POST", urlencode(fields),
                     {"Content-Type": "application/x-www-form-urlencoded"}, (303,))

    def call(self, method, path, payload=None, expected=(200, 201, 204)):
        headers = {"X-Stube-CSRF": self.csrf, "Idempotency-Key": '"%s"' % secrets.token_hex(16)}
        body = None
        if payload is not None:
            headers["Content-Type"] = "application/json"
            body = json.dumps(payload)
        data = self.request(path, method, body, headers, expected)
        return json.loads(data) if data else None

    def get(self, path):
        return json.loads(self.request(path))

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
            page = self.request(path).decode()
        secret = re.search('id="totp-secret">([^<]+)', page).group(1)
        password = secrets.token_urlsafe(24)
        step = int(time.time()) // 30
        self.form(path, password=password, code=totp(secret, step), enrolment=field(page, "enrolment"), **fields)
        login = {"name": name, "password": password, "secret": secret, "step": step}
        return login, self.authorize()

    def sign_in(self, login):
        # A TOTP step is accepted once.
        time.sleep(max(0, (login["step"] + 1) * 30 + 1 - time.time()))
        login["step"] = int(time.time()) // 30
        self.form("/login/password", username=login["name"], password=login["password"],
                  code=totp(login["secret"], login["step"]))
        return self.authorize()

    def authorize(self):
        self.request("/bff/login", expected=(303,))
        consent = self.request(self.location, expected=(200, 303)).decode()
        if not self.location:
            self.form("/oauth/authorize", request=field(consent, "request"),
                      csrf=field(consent, "csrf"), decision="allow")
        self.request(self.location, expected=(303,))
        session = self.get("/bff/session")
        self.csrf = session["csrf_token"]
        return session["account_id"].split(":")[-1]


def resume(cookies):
    """An old browser coming back with the cookies it kept."""
    return Browser(cookies)


def png():
    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 24, 24, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress((b"\0" + b"\x35\x64\x92" * 24) * 24)) + chunk(b"IEND", b""))


def scalar(query):
    return subprocess.check_output(
        ["docker", "compose", "exec", "-T", "db", "psql", "-U", "stube_admin", "-d", "stube",
         "-XAt", "-v", "ON_ERROR_STOP=1", "-c", query], text=True).strip()


def dav(user, password, path, method="GET", content=None, headers=None):
    basic = base64.b64encode(("%s:%s" % (user, password)).encode()).decode()
    sent = {"Authorization": "Basic " + basic}
    sent.update(headers or {})
    return Browser().raw("/dav/files/home/" + path, method, content, sent)


def home(browser):
    return next(s for s in browser.get("/api/files/v1/spaces")["items"] if s["kind"] == "home")


def children(browser):
    return browser.get("/api/files/v1/folders/%s/children" % home(browser)["root"].split(":")[-1])


def names(browser):
    return {item["name"]: item["id"].split(":")[-1] for item in children(browser)["items"]}


def content(browser, file_id):
    status, data = browser.raw("/api/files/v1/files/%s/content" % file_id)
    return status, hashlib.sha256(data).hexdigest() if status == 200 else None


def search_hits(browser, query, file_id):
    items = browser.get("/api/v1/search?query=" + query)["items"]
    return any(item["id"] == "stube:files:file:" + file_id for item in items)


ORIGINALS = {
    "alice": ["Mietvertrag.txt", "shared.txt", "private.txt", "lake.png", "video.bin"],
    "bob": ["bob-private.txt"],
}


def create():
    owner, member = Browser(), Browser()
    alice, alice_id = owner.enrol("/setup", "alice", token=Path("data/setup-token").read_text().strip(),
                                  household="Home")
    invitation = owner.call("POST", "/api/v1/household/invitations", {"role": "member"})
    bob, bob_id = member.enrol(urlsplit(invitation["url"]).path, "bob")
    s = {"alice": alice, "bob": bob, "ids": {"alice": alice_id, "bob": bob_id}, "files": {}, "sha256": {}}

    bodies = {"Mietvertrag.txt": b"Lease\n", "shared.txt": b"Picnic at noon\n",
              "private.txt": b"Private journal entry\n", "lake.png": png(),
              "video.bin": secrets.token_bytes(3 * 1024 * 1024), "bob-private.txt": b"Bob's diary\n"}
    for user, browser in (("alice", owner), ("bob", member)):
        credential = browser.call("POST", "/api/v1/me/app-passwords",
                                  {"name": "drill", "scopes": ["files:read", "files:write"]})
        s[user]["dav"] = credential["password"]
        for name in ORIGINALS[user]:
            status, _ = dav(user, s[user]["dav"], name, "PUT", bodies[name],
                            {"Content-Type": "image/png" if name.endswith(".png") else "text/plain"})
            assert status in (201, 204), (name, status)
            s["sha256"][name] = hashlib.sha256(bodies[name]).hexdigest()
        ids = names(browser)
        for name in ORIGINALS[user]:
            s["files"][name] = ids[name]

    share = owner.call("POST", "/api/v1/shares", {
        "object": "stube:files:file:" + s["files"]["shared.txt"],
        "subject": "stube:core:account:" + bob_id, "role": "viewer"})
    s["share"] = share["id"]
    album = owner.call("POST", "/api/photos/v1/albums", {"title": "At the lake"})["id"].split(":")[-1]
    asset_id = ""
    for _ in range(120):
        asset_id = scalar("SELECT id FROM m_photos.assets WHERE file_name='lake.png'")
        if asset_id:
            break
        time.sleep(0.5)
    assert asset_id, "uploaded photo never entered Photos"
    s["album"], s["asset"] = album, "stube:photos:asset:" + asset_id
    owner.call("POST", "/api/photos/v1/albums/%s/assets" % album, {"assets": [s["asset"]]})
    for _ in range(120):
        if search_hits(owner, "Mietvertrag", s["files"]["Mietvertrag.txt"]):
            break
        time.sleep(0.5)
    else:
        raise AssertionError("private title never entered search")

    # An app password that will be deleted after the backup.
    laptop = owner.call("POST", "/api/v1/me/app-passwords", {"name": "laptop", "scopes": ["files:read"]})
    s["laptop"] = {"id": laptop["id"], "password": laptop["password"]}
    s["cookies"] = {"alice_live": owner.cookies, "bob_to_sign_out": member.cookies}
    s["state_before"] = children(owner)["state"]

    result("member reads the shared file", (200, s["sha256"]["shared.txt"]), content(member, s["files"]["shared.txt"]))
    result("member is denied the private file", 404, content(member, s["files"]["private.txt"])[0])
    result("owner is denied the member's private file", 404, content(owner, s["files"]["bob-private.txt"])[0])
    STATE.write_text(json.dumps(s))
    print("created; sha256 of originals:")
    for name, digest in s["sha256"].items():
        print("  %s  %s" % (digest, name))


def diverge():
    """What the old server goes on to do after the backup."""
    s = json.loads(STATE.read_text())
    owner = resume(s["cookies"]["alice_live"])
    owner.csrf = owner.get("/bff/session")["csrf_token"]
    member = resume(s["cookies"]["bob_to_sign_out"])
    member.csrf = member.get("/bff/session")["csrf_token"]
    pw = s["alice"]["dav"]
    for name, body in (("private.txt", b"Written after the backup\n"), ("after-backup.txt", b"New file\n")):
        status, _ = dav("alice", pw, name, "PUT", body, {"Content-Type": "text/plain"})
        assert status in (201, 204), (name, status)
    owner.call("POST", "/api/v1/shares", {
        "object": "stube:files:file:" + s["files"]["private.txt"],
        "subject": "stube:core:account:" + s["ids"]["bob"], "role": "viewer"})
    result("new share after the backup works on the old server", 200, content(member, s["files"]["private.txt"])[0])
    owner.call("DELETE", "/api/v1/shares/%s" % s["share"])
    result("ended share is gone on the old server", 404, content(member, s["files"]["shared.txt"])[0])
    owner.call("DELETE", "/api/v1/me/app-passwords/%s" % s["laptop"]["id"])
    result("deleted app password refused on the old server", 401,
           dav("alice", s["laptop"]["password"], "shared.txt")[0])
    member.call("POST", "/api/v1/me/sign-out", {"keep_current": False})
    result("signed-out session refused on the old server", 401,
           resume(s["cookies"]["bob_to_sign_out"]).status("/bff/session"))
    later = Browser()
    later.sign_in(s["alice"])
    s["cookies"]["alice_after_backup"] = later.cookies
    later.call("DELETE", "/api/v1/household/members/stube:core:account:%s" % s["ids"]["bob"])
    result("removed member loses the DAV password on the old server", 401,
           dav("bob", s["bob"]["dav"], "bob-private.txt")[0])
    s["state_after"] = children(later)["state"]
    STATE.write_text(json.dumps(s))


def check():
    """On the replacement."""
    s = json.loads(STATE.read_text())
    result("setup stays closed", 404, Browser().status("/setup"))

    # Old sessions first, before anything signs in again.
    result("session live at the backup still works", 200,
           resume(s["cookies"]["alice_live"]).status("/bff/session"))
    result("session signed out after the backup is back (documented)", 200,
           resume(s["cookies"]["bob_to_sign_out"]).status("/bff/session"))
    result("session created after the backup is refused", 401,
           resume(s["cookies"]["alice_after_backup"]).status("/bff/session"))

    owner, member = Browser(), Browser()
    result("alice signs in", s["ids"]["alice"], owner.sign_in(s["alice"]))
    result("bob signs in (removed after the backup, back as documented)", s["ids"]["bob"],
           member.sign_in(s["bob"]))

    for user, browser in (("alice", owner), ("bob", member)):
        for name in ORIGINALS[user]:
            result("%s reads own %s, same bytes" % (user, name), (200, s["sha256"][name]),
                   content(browser, s["files"][name]))
    for name in ORIGINALS["alice"]:
        if name == "shared.txt":
            result("bob reads shared.txt (ended share is back, documented)", (200, s["sha256"][name]),
                   content(member, s["files"][name]))
        else:
            result("bob is denied alice's %s" % name, 404, content(member, s["files"][name])[0])
    result("alice is denied bob's private file", 404, content(owner, s["files"]["bob-private.txt"])[0])
    result("alice's home holds exactly the backed-up files", sorted(ORIGINALS["alice"]), sorted(names(owner)))
    result("bob's home holds exactly the backed-up files", sorted(ORIGINALS["bob"]), sorted(names(member)))

    target = s["files"]["Mietvertrag.txt"]
    result("alice finds the private title", True, search_hits(owner, "Mietvertrag", target))
    result("bob does not find the private title", False, search_hits(member, "Mietvertrag", target))

    album = "/api/photos/v1/albums/%s" % s["album"]
    result("album title", "At the lake", owner.get(album)["title"])
    result("album contents", [s["asset"]], [i["id"] for i in owner.get(album + "/assets")["items"]])
    shares = owner.get("/api/v1/shares?object=stube:files:file:%s" % s["files"]["shared.txt"])["items"]
    result("shared.txt has its share", [s["share"]], [x["id"] for x in shares])
    shares = owner.get("/api/v1/shares?object=stube:files:file:%s" % s["files"]["private.txt"])["items"]
    result("private.txt has no share", [], shares)

    status, data = dav("alice", s["laptop"]["password"], "shared.txt")
    result("app password deleted after the backup works again (documented)", 200, status)

    restores = owner.get("/api/v1/me/households")["items"][0]["restores"]
    result("the server reports one restore", 1, len(restores or []))
    print("restore record:", restores)
    space = home(owner)["id"].split(":")[-1]
    for label in ("state_before", "state_after"):
        result("sync %s is refused" % label, 410,
               owner.status("/api/files/v1/spaces/%s/changes?since=%s" % (space, s[label])))

    # The way back to safety the operator has to ask each person for.
    member.call("POST", "/api/v1/me/sign-out", {"keep_current": False})
    result("after 'Sign out everywhere' the restored old session is refused", 401,
           resume(s["cookies"]["bob_to_sign_out"]).status("/bff/session"))


{"create": create, "diverge": diverge, "check": check}[phase]()
if failures:
    print("\n%d FAILED: %s" % (len(failures), "; ".join(failures)))
    sys.exit(1)
print("\n%s: all expectations held" % phase)
