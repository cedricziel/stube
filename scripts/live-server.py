"""Run a command against a disposable Stube server. Python 3.9+, stdlib, Docker.

usage: python3 scripts/live-server.py path/to/stube -- COMMAND [ARG...]

Starts PostgreSQL in a container, its data in memory, and the server on a free loopback port, creates
a synthetic household with one member, and signs them in as Hub, as a browser and
in an assistant.
COMMAND reads the address, tokens and cookies from the JSON file named by
STUBE_LIVE. Everything is removed afterwards. The exit status is COMMAND's.
Set STUBE_TEST_DATABASE_URL to create the database and role on that server instead of in a container.
Set STUBE_LIVE_HOST=localhost for a server that offers passkeys: an address has none.
Set STUBE_LIVE_MEMBERS=2 for a second member, whose tokens and cookies are in "other", or to 3 for one
more in "third".
Set STUBE_LIVE_TABLES=1 to enable Tables for the household and give the members'
web sessions, Hub tokens and MCP tokens tables:read and tables:write.
Set STUBE_LIVE_WORKFLOWS=1 to enable Tables, Tasks and Workflows, give the members all their scopes,
and run a worker for the default queue.
"""
import base64
import contextlib
import hashlib
import hmac
import html
import json
import os
from pathlib import Path
import re
import secrets
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time
from urllib.error import HTTPError
from urllib.parse import parse_qs, urlencode, urlsplit, urlunsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener

HUB = "dev.stube.general.auth:/oauth/callback"
AGENT = "http://127.0.0.1:33418/callback"
SCOPES = "openid offline_access core:read core:write files:read files:write"
AGENT_SCOPES = "core:read core:write files:read files:write"
TABLES_SCOPES = "tables:read tables:write"
TASKS_SCOPES = "tasks:read tasks:write"
WORKFLOWS_SCOPES = "workflows:read workflows:write"
# PUT /api/v1/household/modules/{id} is RouteMeta::rest(PUT): core:write only.
TOGGLE_SCOPES = "core:write"


def workflows_live():
    return os.environ.get("STUBE_LIVE_WORKFLOWS") == "1"


def tables_live():
    return os.environ.get("STUBE_LIVE_TABLES") == "1" or workflows_live()


def live_scopes(base):
    extra = []
    if tables_live():
        extra.append(TABLES_SCOPES)
    if workflows_live():
        extra.extend([TASKS_SCOPES, WORKFLOWS_SCOPES])
    return " ".join([base, *extra])


def enable_modules(browser, module_ids):
    """Turn on optional modules through the household admin route."""
    token = browser.tokens("stube-app", HUB, TOGGLE_SCOPES, "/api")["access_token"]
    for module_id in module_ids:
        body = browser.request(
            f"/api/v1/household/modules/{module_id}",
            json.dumps({"enabled": True}).encode(),
            {
                "Authorization": "Bearer " + token,
                "Content-Type": "application/json",
                "Idempotency-Key": f'"live-{module_id}"',
            },
            method="PUT",
        )
        assert json.loads(body)["enabled"] is True


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def totp(secret):
    digest = hmac.digest(base64.b32decode(secret), struct.pack(">Q", int(time.time()) // 30), "sha1")
    offset = digest[-1] & 15
    value = int.from_bytes(digest[offset:offset + 4], "big") & 0x7FFFFFFF
    return f"{value % 1000000:06}"


def field(page, name):
    return html.unescape(re.search(f'name="{name}" value="([^"]+)"', page).group(1))


def ready(origin):
    try:
        build_opener().open(origin + "/readyz", timeout=5).close()
    except OSError:
        return False
    return True


def healthy(port):
    try:
        with build_opener().open(f"http://127.0.0.1:{port}/healthz", timeout=5) as response:
            return json.loads(response.read())["status"] == "ok"
    except (OSError, ValueError):
        return False


def with_database(url, database, user, password):
    parts = urlsplit(url)
    host = parts.netloc.rsplit("@", 1)[-1]
    return urlunsplit(parts._replace(netloc=f"{user}:{password}@{host}", path="/" + database))


def psql_command(url, *statements):
    return ["psql", url, "-q", "-v", "ON_ERROR_STOP=1",
            *(arg for s in statements for arg in ("-c", s))]


def run_psql(command):
    try:
        subprocess.run(command, check=True)
    except subprocess.CalledProcessError as error:
        print(f"psql failed with exit status {error.returncode}", file=sys.stderr)
        raise SystemExit(1) from None


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *_):
        return None


class Browser:
    """One person's browser session on the server at `origin`."""

    def __init__(self, origin):
        self.origin, self.cookies = origin, {}
        self.opener = build_opener(NoRedirect)

    def request(self, path, body=None, headers=None, method=None):
        path = path[len(self.origin):] if path.startswith(self.origin + "/") else path
        sent = {"Origin": self.origin, "Sec-Fetch-Site": "same-origin", **(headers or {})}
        if self.cookies:
            sent["Cookie"] = "; ".join(f"{k}={v}" for k, v in self.cookies.items())
        request = Request(self.origin + path, body, sent, method=method)
        try:
            response = self.opener.open(request, timeout=30)
        except HTTPError as error:
            response = error
        data = response.read().decode()
        assert response.status < 400, (path.split("?")[0], response.status)
        for value in response.headers.get_all("Set-Cookie") or []:
            name, token = value.split(";")[0].split("=", 1)
            self.cookies[name] = token
        self.location = response.headers.get("Location")
        return data

    def form(self, path, **fields):
        return self.request(path, urlencode(fields).encode(), {"Content-Type": "application/x-www-form-urlencoded"})

    def enrol(self, name, token):
        self.form("/setup", token=token, username=name, display_name=name.title(), household="Example home")
        page = self.request("/account/security")
        page = self.form("/account/security/authenticator",
                         csrf=field(page.split('data-form="authenticator"')[1], "csrf"))
        secret = re.search('id="totp-secret">([^<]+)', page).group(1)
        self.form("/account/security/password", password=secrets.token_urlsafe(24), code=totp(secret),
                  enrolment=field(page, "enrolment"), csrf=field(page.split('data-form="password"')[1], "csrf"))
        self.sign_in()

    def sign_in(self):
        self.request("/bff/login")
        self.request(self.allow(self.location))

    def join(self, name, url):
        """Create an account with the invitation at `url`."""
        page = self.request(url)
        secret = re.search('id="totp-secret">([^<]+)', page).group(1)
        self.form(url, username=name, display_name=name.title(), enrolment=field(page, "enrolment"),
                  password=secrets.token_urlsafe(24), code=totp(secret))
        self.sign_in()

    def live(self):
        return {"session": json.loads(self.request("/bff/session")), "cookies": self.cookies,
                "hub": self.hub_tokens(), "agent": self.agent_tokens()}

    def allow(self, url):
        """Accept an authorization request. Returns the callback address."""
        page = self.request(url)
        if not self.location:
            self.form("/oauth/authorize", request=field(page, "request"), csrf=field(page, "csrf"),
                      household=field(page, "household"), decision="allow")
        return self.location

    def tokens(self, client, callback, scope, resource):
        verifier = secrets.token_urlsafe(48)
        challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()
        answer = self.allow("/oauth/authorize?" + urlencode({
            "response_type": "code", "client_id": client, "redirect_uri": callback, "scope": scope,
            "code_challenge": challenge, "code_challenge_method": "S256", "state": secrets.token_hex(8),
            "nonce": secrets.token_hex(8), "resource": self.origin + resource}))
        assert answer.startswith(callback), "sign-in was refused"
        return json.loads(self.form("/oauth/token", grant_type="authorization_code", client_id=client,
                                    code=parse_qs(urlsplit(answer).query)["code"][0],
                                    redirect_uri=callback, code_verifier=verifier))

    def hub_tokens(self):
        return self.tokens("stube-app", HUB, live_scopes(SCOPES), "/api")

    def agent_tokens(self):
        """An assistant that may not change or delete anything without a question."""
        client = json.loads(self.request("/oauth/register", json.dumps({
            "client_name": "Example assistant", "redirect_uris": [AGENT], "token_endpoint_auth_method": "none",
        }).encode(), {"Content-Type": "application/json"}))
        return self.tokens(client["client_id"], AGENT, live_scopes(AGENT_SCOPES), "/mcp")


@contextlib.contextmanager
def server(binary):
    """A ready server and its data directory."""
    name, password = "stube_live_" + secrets.token_hex(6), secrets.token_hex(16)
    port, worker_port = free_port(), free_port()
    with tempfile.TemporaryDirectory(prefix="stube-live-") as work, contextlib.ExitStack() as undo:
        admin_url = os.environ.get("STUBE_TEST_DATABASE_URL")
        if admin_url:
            def local_psql(url, *statements):
                run_psql(psql_command(url, *statements))

            def drop():
                try:
                    subprocess.run(psql_command(admin_url,
                                                f"DROP DATABASE IF EXISTS {name} WITH (FORCE)",
                                                f"DROP ROLE IF EXISTS {name}"), check=True)
                except subprocess.CalledProcessError:
                    print(f"database {name} could not be removed", file=sys.stderr)

            undo.callback(drop)
            local_psql(admin_url, f"CREATE ROLE {name} LOGIN PASSWORD '{password}'",
                       f"CREATE DATABASE {name}",
                       f"GRANT CONNECT, CREATE ON DATABASE {name} TO {name}",
                       f"REVOKE TEMPORARY ON DATABASE {name} FROM PUBLIC")
            admin_db = urlunsplit(urlsplit(admin_url)._replace(path="/" + name))
            local_psql(admin_db, "CREATE EXTENSION IF NOT EXISTS vector")
            db_url = with_database(admin_url, name, name, password)
        else:
            db_port = free_port()
            undo.callback(subprocess.run, ["docker", "rm", "-fv", name], stdout=subprocess.DEVNULL)
            subprocess.run(["docker", "run", "-d", "--rm", "--name", name, "-e", "POSTGRES_PASSWORD=postgres",
                            "--tmpfs", "/var/lib/postgresql/data", "-p", f"127.0.0.1:{db_port}:5432",
                            "pgvector/pgvector:pg16", "-c", "fsync=off"],
                           check=True, stdout=subprocess.DEVNULL)

            def psql(database, *statements):
                run_psql(["docker", "exec", name, "psql", "-qU", "postgres", "-d", database, "-v", "ON_ERROR_STOP=1",
                          *(arg for s in statements for arg in ("-c", s))])

            # Over TCP: the image's init-time server listens on the socket only, then restarts.
            for _ in range(150):
                if subprocess.run(["docker", "exec", name, "pg_isready", "-qh", "127.0.0.1"], check=False).returncode == 0:
                    break
                time.sleep(0.2)
            psql("postgres", f"CREATE ROLE {name} LOGIN PASSWORD '{password}'", f"CREATE DATABASE {name}",
                 f"GRANT CONNECT, CREATE ON DATABASE {name} TO {name}", f"REVOKE TEMPORARY ON DATABASE {name} FROM PUBLIC")
            psql(name, "CREATE EXTENSION vector")
            db_url = f"postgres://{name}:{password}@127.0.0.1:{db_port}/{name}"
        origin = f"http://{os.environ.get('STUBE_LIVE_HOST', '127.0.0.1')}:{port}"
        # No developer configuration may leak in, except how this host runs a module's tools.
        env = {k: v for k, v in os.environ.items() if not k.startswith("STUBE_") or k.startswith("STUBE_MODULES__")}
        env.update(RUST_LOG="warn", STUBE_SERVER__LISTEN=f"127.0.0.1:{port}", STUBE_SERVER__PUBLIC_URL=origin,
                   STUBE_OBSERVABILITY__ADMIN_LISTEN=f"127.0.0.1:{free_port()}",
                   STUBE_SERVER__DATA_DIR=f"{work}/data",
                   STUBE_MCP__ENABLED="true",
                   STUBE_DATABASE__URL=db_url)
        log = undo.enter_context(open(f"{work}/server.log", "w+", encoding="utf-8"))
        process = subprocess.Popen([binary], cwd=work, env=env, stdout=log, stderr=log)
        undo.callback(process.wait)
        undo.callback(process.kill)
        for _ in range(300):
            if ready(origin) or process.poll() is not None:
                break
            time.sleep(0.2)
        if not ready(origin):
            log.seek(0)
            sys.exit("The server did not become ready.\n" + log.read())
        if workflows_live():
            worker_env = {k: v for k, v in env.items()
                          if k not in ("STUBE_SERVER__LISTEN", "STUBE_SERVER__PUBLIC_URL")}
            worker_env["STUBE_OBSERVABILITY__ADMIN_LISTEN"] = f"127.0.0.1:{worker_port}"
            worker_log = undo.enter_context(open(f"{work}/worker.log", "w+", encoding="utf-8"))
            worker = subprocess.Popen([binary, "worker", "--queues", "default"], cwd=work, env=worker_env,
                                      stdout=worker_log, stderr=worker_log)
            undo.callback(worker.wait)
            undo.callback(worker.kill)
            for _ in range(150):
                if healthy(worker_port) or worker.poll() is not None:
                    break
                time.sleep(0.2)
            if not healthy(worker_port):
                worker_log.seek(0)
                sys.exit("The worker did not become ready.\n" + worker_log.read())
        yield origin, Path(work)


def main():
    if len(sys.argv) < 4 or sys.argv[2] != "--":
        sys.exit(__doc__)
    # A closed terminal or a stopped job must clean up like a finished one.
    for stop in (signal.SIGHUP, signal.SIGTERM):
        signal.signal(stop, lambda number, _: sys.exit(128 + number))
    with server(os.path.abspath(sys.argv[1])) as (origin, work):
        alex = Browser(origin)
        alex.enrol("alex", (work / "data/setup-token").read_text().strip())
        modules = []
        if tables_live():
            modules.append("tables")
        if workflows_live():
            modules.extend(["tasks", "workflows"])
        if modules:
            enable_modules(alex, modules)
            # Sign in after enabling so the web session's grant includes the module scopes.
            alex.sign_in()
        live = {"origin": origin, **alex.live()}
        members = int(os.environ.get("STUBE_LIVE_MEMBERS", "1"))
        for name, key in (("robin", "other"), ("kim", "third"))[:members - 1]:
            invitation = json.loads(Browser(origin).request("/api/v1/household/invitations", b'{"role": "member"}', {
                "Authorization": "Bearer " + live["hub"]["access_token"], "Content-Type": "application/json",
                "Idempotency-Key": f'"invite-{name}"'}))
            person = Browser(origin)
            person.join(name, invitation["url"])
            live[key] = person.live()
        file = work / "live.json"
        file.touch(0o600)
        file.write_text(json.dumps(live))
        return subprocess.run(sys.argv[3:], env={**os.environ, "STUBE_LIVE": str(file)}, check=False).returncode


if __name__ == "__main__":
    sys.exit(main())
