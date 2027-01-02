---
name: verify
description: Launch a throwaway Stube server, exercise its HTTP endpoints, and clean up. Use before opening a PR or reporting an OpenSpec change done.
---

# Verify Stube

Runs a disposable server and worker on free local ports, against a throwaway PostgreSQL database and a temporary data directory, with no access to user data. The database role is not a superuser and cannot create temporary tables, as in production. The script waits for both processes to become healthy, checks the endpoints that exist today, and cleans up even when a check fails.

The database comes from `STUBE_TEST_DATABASE_URL` (an admin URL; a database and role are created and dropped) when it is set, otherwise from a `pgvector/pgvector:pg16` Docker container that is removed afterwards. Either way `psql` runs inside a client that is available: the local one, or the container's. The admin connection installs pgvector in the new database first, the superuser step `core/search` needs, before the non-superuser role starts.

On a host without `vips` or the photo sandbox the server does not start. The checks decode no media, so export the four `STUBE_MODULES__PHOTOS__*` placeholders from `scripts/postgres-compatibility/restore.sh` first.

```bash
set -euo pipefail
cargo build -q -p stube
bin="$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd)/stube"
cargo build -q -p stube-ml
ml_bin="$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd)/stube-ml"
components="$PWD/server/crates/stube-wasm/tests/components"
work=$(mktemp -d)
free_port() { python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
port=$(free_port)
admin_port=$(free_port)
name="stube_verify_$(date +%s)_$$"
password=$(python3 -c 'import secrets; print(secrets.token_hex(16))')
container=""
pid=""
ml_pid=""
worker_pid=""
cleanup() {
  [ -n "$pid" ] && { kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; }
  [ -n "$ml_pid" ] && { kill "$ml_pid" 2>/dev/null || true; wait "$ml_pid" 2>/dev/null || true; }
  [ -n "$worker_pid" ] && { kill "$worker_pid" 2>/dev/null || true; wait "$worker_pid" 2>/dev/null || true; }
  if [ -n "$container" ]; then
    docker rm -fv "$container" >/dev/null 2>&1 || true
  elif [ -n "${STUBE_TEST_DATABASE_URL:-}" ]; then
    psql "$STUBE_TEST_DATABASE_URL" -q -c "DROP DATABASE IF EXISTS $name WITH (FORCE)" -c "DROP ROLE IF EXISTS $name" >/dev/null 2>&1 || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

if [ -n "${STUBE_TEST_DATABASE_URL:-}" ]; then
  admin_psql() { psql "$STUBE_TEST_DATABASE_URL" -v ON_ERROR_STOP=1 -q "$@"; }
  admin_db_psql() { psql "$(python3 -c '
import sys, urllib.parse as u
url, db = sys.argv[1:]
p = u.urlsplit(url)
print(u.urlunsplit(p._replace(path="/" + db)))
' "$STUBE_TEST_DATABASE_URL" "$1")" -v ON_ERROR_STOP=1 -q -c "$2"; }
  admin_url="$STUBE_TEST_DATABASE_URL"
else
  db_port=$(free_port)
  container=$(docker run -d --rm -e POSTGRES_PASSWORD=postgres -p "127.0.0.1:$db_port:5432" pgvector/pgvector:pg16)
  admin_psql() { docker exec -i "$container" psql -U postgres -v ON_ERROR_STOP=1 -q "$@"; }
  admin_db_psql() { docker exec -i "$container" psql -U postgres -d "$1" -v ON_ERROR_STOP=1 -q -c "$2"; }
  # Over TCP: the image's init-time server listens on the socket only, then restarts.
  for _ in $(seq 150); do docker exec "$container" pg_isready -q -h 127.0.0.1 && break; sleep 0.2; done
  admin_url="postgres://postgres:postgres@127.0.0.1:$db_port/postgres"
fi
admin_psql -c "CREATE ROLE $name LOGIN PASSWORD '$password'" -c "CREATE DATABASE $name"
admin_psql -c "GRANT CONNECT, CREATE ON DATABASE $name TO $name" -c "REVOKE TEMPORARY ON DATABASE $name FROM PUBLIC"
# pgvector is a hard requirement of `core/search` and is not a trusted extension: the
# superuser installs it once, as a deployment does, before the non-superuser role starts.
admin_db_psql "$name" "CREATE EXTENSION IF NOT EXISTS vector"

# From the empty work directory and without STUBE_CONFIG, so no developer
# stube.toml (app links, modules) leaks into the run.
cd "$work"
mkdir -p "$work/ml-models"
python3 -c 'import secrets; print(secrets.token_urlsafe(32))' >"$work/ml-token"
chmod 600 "$work/ml-token"
ml_port=$(free_port)
env -u STUBE_CONFIG \
STUBE_ML_LISTEN="127.0.0.1:$ml_port" \
STUBE_ML_TOKEN_FILE="$work/ml-token" \
STUBE_ML_MODEL_DIR="$work/ml-models" \
STUBE_ML_MODELS=faces-yunet-sface@1 \
RUST_LOG=warn "$ml_bin" serve >"$work/ml.log" 2>&1 &
ml_pid=$!
# One module from the operator's folder that works and one that does not.
mkdir -p "$work/modules/shelf" "$work/modules/broken"
cp "$components/contract-1.63.wasm" "$work/modules/shelf/module.wasm"
printf 'id = "shelf"\nname = "Shelf"\nversion = "1.0.0"\ncontract = "^1.63"\n' >"$work/modules/shelf/module.toml"
env -u STUBE_CONFIG \
STUBE_WASM_MODULES__FOLDER="$work/modules" \
STUBE_SERVER__LISTEN=127.0.0.1:$port \
STUBE_OBSERVABILITY__ADMIN_LISTEN=127.0.0.1:$admin_port \
STUBE_SERVER__DATA_DIR="$work/data" \
STUBE_DATABASE__URL="$(python3 -c '
import sys, urllib.parse as u
url, name, password = sys.argv[1:]
p = u.urlsplit(url)
host = p.netloc.rsplit("@", 1)[-1]  # keeps [ipv6] brackets and the port
print(u.urlunsplit(p._replace(netloc=f"{name}:{password}@{host}", path="/" + name)))
' "$admin_url" "$name" "$password")" \
RUST_LOG=warn "$bin" >"$work/server.log" 2>&1 &
pid=$!
cd - >/dev/null

for _ in $(seq 100); do curl -sf "http://127.0.0.1:$ml_port/healthz" >/dev/null && break; sleep 0.1; done
curl -sf "http://127.0.0.1:$ml_port/healthz" | grep -q '"status":"live"'
printf 'invalid image' >"$work/not-image"
ml_status=$(curl -s -o "$work/ml-faces-response" -w '%{http_code}' \
  -H "Authorization: Bearer $(cat "$work/ml-token")" \
  -F 'model=faces-yunet-sface@1' -F "image=@$work/not-image" \
  "http://127.0.0.1:$ml_port/v1/faces")
test "$ml_status" = 404
python3 - "$work/ml-faces-response" <<'PY'
import json, sys
doc = json.load(open(sys.argv[1]))
assert doc["type"] == "urn:stube:problem:ml-worker:model-unavailable", doc
PY

for _ in $(seq 300); do curl -sf "http://127.0.0.1:$port/readyz" >/dev/null && break; sleep 0.1; done
curl -sf "http://127.0.0.1:$port/readyz" | grep -q '"status":"ready"' || { cat "$work/server.log"; exit 1; }
curl -sf "http://127.0.0.1:$port/healthz" | grep -q '"status":"ok"'
# An approved version whose files changed: the next process leaves it out and starts anyway.
admin_db_psql "$name" "INSERT INTO core.module_packages
  (id, repository, repository_id, version, state, module_id, module_name, manifest, component,
   sha256, actions, job_id, requested_by, approved_by, approved_at)
  VALUES (gen_random_uuid(), 'ada/pantry', 7, '1.0.0', 'approved', 'pantry', 'Pantry', '', '',
   '', '[]', gen_random_uuid(), gen_random_uuid(), gen_random_uuid(), now())"
# A worker opens contexts for owners of its selected queues and starts no public API.
worker_admin_port=$(free_port)
cd "$work"
env -u STUBE_CONFIG \
STUBE_OBSERVABILITY__ADMIN_LISTEN="127.0.0.1:$worker_admin_port" \
STUBE_SERVER__DATA_DIR="$work/data" \
STUBE_DATABASE__URL="$(python3 -c '
import sys, urllib.parse as u
url, name, password = sys.argv[1:]
p = u.urlsplit(url)
host = p.netloc.rsplit("@", 1)[-1]
print(u.urlunsplit(p._replace(netloc=f"{name}:{password}@{host}", path="/" + name)))
' "$admin_url" "$name" "$password")" \
RUST_LOG=warn "$bin" worker --queues default >"$work/worker.log" 2>&1 &
worker_pid=$!
cd - >/dev/null
for _ in $(seq 100); do curl -sf "http://127.0.0.1:$worker_admin_port/healthz" >/dev/null && break; sleep 0.1; done
curl -sf "http://127.0.0.1:$worker_admin_port/healthz" | grep -q '"status":"ok"' || { cat "$work/worker.log"; exit 1; }
grep 'left an installed module out' "$work/worker.log" | grep -q pantry
curl -sf -D "$work/discovery-headers" "http://127.0.0.1:$port/.well-known/stube" | python3 -c '
import json, sys
doc = json.load(sys.stdin)
assert doc["name"] == "stube", doc
assert doc["public_url"].startswith("http://127.0.0.1:"), doc
assert isinstance(doc["links"], dict), doc
assert isinstance(doc["modules"], list), doc
for module in doc["modules"]:
    assert module["api"] == "/api/" + module["id"] + "/v1", module
    assert isinstance(module["protocols"], list), module
# Files is compiled in by default (the `files` feature).
assert any(m["id"] == "files" for m in doc["modules"]), doc
assert "webdav" in next(m for m in doc["modules"] if m["id"] == "files")["protocols"], doc
# Photos is compiled in by default (the `photos` feature).
assert any(m["id"] == "photos" for m in doc["modules"]), doc
# Tasks documents its lists, items and chores for household search.
assert {"tasks/chore", "tasks/item", "tasks/list"} <= set(doc["search"]["source_types"]), doc
# Calendar, Contacts and Tasks ship in the default build and the image, and phones can sync them.
for module, protocol in (("calendar", "caldav"), ("contacts", "carddav"), ("tasks", "caldav")):
    found = next(m for m in doc["modules"] if m["id"] == module)
    assert protocol in found["protocols"], doc
assert doc["notifications"] == {"href": "/api/v1/notifications"}, doc
print("discovery ok:", doc)
'
for pair in caldav:calendar carddav:contacts; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/.well-known/${pair%:*}" | grep -q '^301$'
  grep -qi "^location: .*/dav/${pair#*:}/" "$work/h"
done
grep -qi '^cache-control: public, max-age=300' "$work/discovery-headers"
# The OpenAPI document is public, 3.1, and does not document itself.
curl -sf -D "$work/openapi-headers" -o "$work/openapi.json" "http://127.0.0.1:$port/api/openapi.json"
grep -qi '^content-type: application/json' "$work/openapi-headers"
python3 - "$work/openapi.json" <<'PY'
import json, sys
doc = json.load(open(sys.argv[1]))
assert doc["openapi"].startswith("3.1."), doc
assert doc["info"]["version"], doc
assert doc["paths"]["/.well-known/stube"]["get"], doc
assert "/api/openapi.json" not in doc["paths"], doc
assert doc["paths"]["/api/v1/tags"]["post"]["operationId"] == "createTag", doc
assert doc["paths"]["/api/v1/tag-assignments"]["post"]["operationId"] == "changeTagAssignments", doc
assert doc["paths"]["/api/tables/v1/tables"]["post"]["operationId"] == "createTable"
assert doc["paths"]["/api/tables/v1/tables/{id}/fields"]["post"]["operationId"] == "addTableField"
assert doc["paths"]["/api/tables/v1/apps"]["get"]["operationId"] == "listTableApps", doc
assert doc["paths"]["/api/tables/v1/apps"]["post"]["operationId"] == "publishTableApp", doc
assert doc["paths"]["/api/tables/v1/apps/{id}"]["get"]["operationId"] == "getTableApp", doc
assert doc["paths"]["/api/tables/v1/apps/{id}"]["delete"]["operationId"] == "unpublishTableApp", doc
assert doc["paths"]["/api/tables/v1/tables/{id}/rows"]["get"]["operationId"] == "listTableRows"
assert doc["paths"]["/api/tables/v1/tables/{id}/rows/{row}"]["patch"]["operationId"] == "editTableRow"
assert doc["paths"]["/api/tables/v1/tables/{id}/members"]["get"]["operationId"] == "listTableMembers"
assert doc["paths"]["/api/tables/v1/tables/{id}/members/{account}"]["put"]["operationId"] == "shareTable"
assert doc["paths"]["/api/tables/v1/tables/{id}/members/{account}"]["delete"]["operationId"] == "revokeTable"
account_param = next(p for p in doc["paths"]["/api/tables/v1/tables/{id}/members/{account}"]["put"]["parameters"] if p["name"] == "account")
assert "UUID" in account_param["description"] and "stube:core:account:" in account_param["description"], account_param
export = doc["paths"]["/api/tables/v1/tables/{id}/export"]["get"]
assert export["operationId"] == "readTable", export
id_param = next(p for p in export["parameters"] if p["name"] == "id")
assert "UUID" in id_param["description"], id_param
assert export["responses"]["200"]["content"]["application/zip"]["schema"]["format"] == "binary", export
assert doc["paths"]["/api/tasks/v1/lists"]["get"]["operationId"] == "listTaskLists"
assert doc["paths"]["/api/tasks/v1/lists"]["post"]["operationId"] == "createTaskList"
assert doc["paths"]["/api/tasks/v1/lists/{id}"]["put"]["operationId"] == "renameTaskList"
assert doc["paths"]["/api/photos/v1/timeline/buckets"]["get"]["operationId"] == "listTimelineBuckets", doc
assert doc["paths"]["/api/photos/v1/timeline/buckets/{key}"]["get"]["operationId"] == "getTimelineBucket", doc
assert doc["paths"]["/api/photos/v1/map/clusters"]["get"]["operationId"] == "listMapClusters", doc
assert doc["paths"]["/api/photos/v1/map/basemap"]["get"]["operationId"] == "getMapBasemap", doc
# An answer says whether pictures were compared too; older servers did not, so it is optional.
answer = doc["components"]["schemas"]["SearchResponse"]
assert answer["properties"]["semantic"]["type"] == "boolean" and "semantic" not in answer["required"], answer
assert doc["paths"]["/api/v1/search/reindex"]["post"]["operationId"] == "startSearchReindex", doc
assert doc["paths"]["/api/v1/search/reindex/{id}"]["get"]["operationId"] == "getSearchReindex", doc
PY
# The page behind shared links: kept out of search engines, the link never sent on.
curl -sf -D "$work/share-headers" -o /dev/null "http://127.0.0.1:$port/s/"
grep -qi '^x-robots-tag: noindex' "$work/share-headers"
grep -qi '^referrer-policy: no-referrer' "$work/share-headers"
if grep -qi '^set-cookie:' "$work/share-headers"; then echo "cookie set by the share page"; exit 1; fi
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/does-not-exist" | grep -q '^404$'
grep -qi '^content-type: application/problem+json' "$work/h"
# A browser gets a page there instead, with the pages' headers.
curl -s -D "$work/h" -o "$work/page" -H 'accept: text/html' "http://127.0.0.1:$port/does-not-exist"
head -n1 "$work/h" | grep -q ' 404'
grep -qi '^content-type: text/html' "$work/h"
grep -qi "^content-security-policy:.*frame-ancestors 'none'" "$work/h"
grep -q 'href="/">Open Stube</a>' "$work/page"
# Metrics only on the admin listener, labelled by route template, never by raw path.
curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/metrics" | grep -q '^404$'
curl -sf "http://127.0.0.1:$admin_port/metrics" >"$work/metrics"
grep -q '^stube_build_info{version="' "$work/metrics"
grep -q 'stube_http_server_request_duration_seconds_count{.*route="/.well-known/stube"' "$work/metrics"
grep -q 'route="unmatched"' "$work/metrics"
if grep -q 'does-not-exist' "$work/metrics"; then echo "raw path in metrics"; exit 1; fi
# The offer to save recovery codes needs a session.
curl -s -o /dev/null -w '%{http_code} %{redirect_url}' "http://127.0.0.1:$port/account/security/recovery-codes/offer" | grep -q '^303 .*/login$'
# Identity: sign-in pages with a strict CSP, and the first-run setup token (0600)
# that opens /setup while no admin exists.
curl -sf -D "$work/login-headers" -o /dev/null "http://127.0.0.1:$port/login"
grep -qi "^content-security-policy:.*frame-ancestors 'none'" "$work/login-headers"
test -n "$(find "$work/data/setup-token" -perm 600)"
curl -sf -o /dev/null "http://127.0.0.1:$port/setup?token=$(cat "$work/data/setup-token")"
curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/setup?token=wrong" | grep -q '^404$'
# A recovery link comes from `stube admin recovery-link` or Admin: an unknown one is a page,
# never a cookie.
curl -s -D "$work/recover-headers" -o /dev/null -X POST -H "Origin: http://127.0.0.1:$port" "http://127.0.0.1:$port/recover/wrong"
head -n1 "$work/recover-headers" | grep -q ' 404'
if grep -qi '^set-cookie:' "$work/recover-headers"; then echo "cookie set for an unknown recovery link"; exit 1; fi
# Upstream sign-in: /login offers an enabled provider, one that cannot be reached leaves
# the other ways, and an unknown one is not found. The issuer never resolves (RFC 6761).
# Managing providers needs an instance admin; linking needs a session.
admin_db_psql "$name" "INSERT INTO core.identity_providers (id, slug, display_name, issuer, client_id, scopes, enabled, allow_account_creation, trusted_for_auto_join) VALUES (gen_random_uuid(), 'idp', 'Home ID', 'https://idp.invalid', 'stube', '{openid}', true, false, false)"
curl -sf "http://127.0.0.1:$port/login" | grep -q 'href="/login/federated/idp">Sign in with Home ID'
curl -s -o "$work/federated" -w '%{http_code}' "http://127.0.0.1:$port/login/federated/idp" | grep -q '^502$'
grep -q 'Continue with password' "$work/federated"
curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/login/federated/idp/callback?state=x&code=y" | grep -q '^401$'
curl -s -o /dev/null -w '%{http_code}' -H 'Sec-Fetch-Mode: no-cors' "http://127.0.0.1:$port/login/federated/idp" | grep -q '^403$'
curl -s -o /dev/null -w '%{http_code}' -H 'Sec-Fetch-Mode: navigate' -H 'Sec-Fetch-Dest: iframe' "http://127.0.0.1:$port/login/federated/idp" | grep -q '^403$'
curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/login/federated/unknown" | grep -q '^404$'
curl -s -D "$work/h" -o /dev/null "http://127.0.0.1:$port/account/link/idp"
grep -qi '^location: /login' "$work/h"
curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/v1/admin/identity-providers" | grep -q '^401$'
# A device setup link needs an account; the page behind it is the same for everyone, and a
# wrong token gets a page and no file.
curl -s -o /dev/null -w '%{http_code}' -X POST "http://127.0.0.1:$port/api/v1/me/device-setups" | grep -q '^401$'
curl -sf "http://127.0.0.1:$port/device-setup" | grep -q '/static/device-setup.js'
curl -sf "http://127.0.0.1:$port/static/device-setup.js" | grep -q 'replaceState'
curl -s -D "$work/device-setup-headers" -o /dev/null -X POST -H "Origin: http://127.0.0.1:$port" -d token=wrong "http://127.0.0.1:$port/device-setup"
head -n1 "$work/device-setup-headers" | grep -q ' 404'
grep -qi '^content-type: text/html' "$work/device-setup-headers"
# Listing accounts, and making or revoking a recovery link, needs an instance administrator.
curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/v1/admin/accounts" | grep -q '^401$'
for method in POST DELETE; do
  curl -s -o /dev/null -w '%{http_code}' -X "$method" "http://127.0.0.1:$port/api/v1/admin/accounts/019f0000-0000-7000-8000-000000000001/recovery-link" | grep -q '^401$'
done
curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/v1/me/federated-identities" | grep -q '^401$'
# The sign-in pages serve their own typeface.
curl -sf -D "$work/font-headers" -o /dev/null "http://127.0.0.1:$port/static/fonts/atkinson-hyperlegible-next-latin.woff2"
grep -qi '^content-type: font/woff2' "$work/font-headers"
# The webview handoff needs the app's bearer token: without one it is a 401 problem,
# stored nowhere, and never a page.
curl -s -X POST -D "$work/handoff-headers" -o "$work/handoff" "http://127.0.0.1:$port/bff/handoff"
head -n1 "$work/handoff-headers" | grep -q ' 401'
grep -qi '^content-type: application/problem+json' "$work/handoff-headers"
grep -q 'urn:stube:problem:unauthenticated' "$work/handoff"
# Redeeming needs the code in the Stube-Handoff-Code header: an unknown code, and a link with
# the code only in the query (what a bookmark or the address bar sends), are a page, never a cookie.
curl -s -D "$work/redeem-headers" -o "$work/redeem" -H 'Stube-Handoff-Code: nope' "http://127.0.0.1:$port/bff/handoff?return_to=/app"
head -n1 "$work/redeem-headers" | grep -q ' 400'
grep -q 'Sign-in link expired' "$work/redeem"
if grep -qi '^set-cookie:' "$work/redeem-headers"; then echo "cookie set for an unknown code"; exit 1; fi
curl -s -D "$work/redeem-headers" -o "$work/redeem" "http://127.0.0.1:$port/bff/handoff?code=nope&return_to=/app"
head -n1 "$work/redeem-headers" | grep -q ' 400'
if grep -qi '^set-cookie:' "$work/redeem-headers"; then echo "cookie set for a query code"; exit 1; fi
curl -sf "http://127.0.0.1:$port/bff/handoff/done" | grep -q 'Signed in'
# OAuth discovery and the JWK Set (one EdDSA and one RS256 key).
curl -sf "http://127.0.0.1:$port/.well-known/openid-configuration" | grep -q '"code_challenge_methods_supported":\["S256"\]'
curl -sf "http://127.0.0.1:$port/oauth/jwks.json" | python3 -c '
import json, sys
algs = sorted(k["alg"] for k in json.load(sys.stdin)["keys"])
assert algs == ["EdDSA", "RS256"], algs
'
# Dynamic client registration: a public loopback client gets an ID and no secret.
curl -sf -H 'content-type: application/json' \
  -d '{"client_name":"Verify","redirect_uris":["http://127.0.0.1:33418/cb"],"token_endpoint_auth_method":"none"}' \
  "http://127.0.0.1:$port/oauth/register" | python3 -c '
import json, sys
doc = json.load(sys.stdin)
assert doc["client_id"] and "client_secret" not in doc, doc
'
curl -s -o /dev/null -w '%{http_code}' -H 'content-type: application/json' \
  -d '{"redirect_uris":["https://a.example/cb"],"grant_types":["client_credentials"]}' \
  "http://127.0.0.1:$port/oauth/register" | grep -q '^400$'
# A TV asks for a code and waits. Only `stube-tv` may, only for reading photos, music and the
# names of the person and household, never the names alone, and
# the page where a person answers needs a session. A link alone answers nothing.
curl -sf "http://127.0.0.1:$port/.well-known/openid-configuration" | grep -q '"device_authorization_endpoint"'
curl -sf -d 'client_id=stube-tv&scope=photos:read music:read openid profile' "http://127.0.0.1:$port/oauth/device_authorization" >"$work/tv"
tv_link=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["verification_uri_complete"])' "$work/tv")
curl -s -D "$work/h" -o /dev/null "$tv_link"
grep -qi '^location: /login?next=%2Fdevice%3Fuser_code%3D' "$work/h"
curl -s -d grant_type=urn:ietf:params:oauth:grant-type:device_code -d client_id=stube-tv \
  -d "device_code=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["device_code"])' "$work/tv")" \
  "http://127.0.0.1:$port/oauth/token" | grep -q '"authorization_pending"'
curl -s -d 'client_id=stube-tv&scope=openid profile' "http://127.0.0.1:$port/oauth/device_authorization" | grep -q '"invalid_scope"'
curl -s -d 'client_id=stube-tv&scope=photos:write' "http://127.0.0.1:$port/oauth/device_authorization" | grep -q '"invalid_scope"'
curl -s -d 'client_id=stube-app&scope=photos:read' "http://127.0.0.1:$port/oauth/device_authorization" | grep -q '"unauthorized_client"'
# The Watch and the Files app get their codes from Hub: they cannot start a request, a made-up
# code opens nothing, and asking for a code needs Hub's token.
for hub_client in watch:tasks:read files-provider:files:read; do
  id=${hub_client%%:*} scope=${hub_client#*:}
  curl -s -d "client_id=stube-$id&scope=$scope" "http://127.0.0.1:$port/oauth/device_authorization" | grep -q '"unauthorized_client"'
  curl -s -d grant_type=urn:ietf:params:oauth:grant-type:device_code -d "client_id=stube-$id" \
    -d device_code=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA "http://127.0.0.1:$port/oauth/token" | grep -q '"invalid_grant"'
  curl -s -o /dev/null -w '%{http_code}' -X POST "http://127.0.0.1:$port/api/v1/me/$id-sign-ins" | grep -q '^401$'
done
# App-link association files are absent without [identity.app_links].
for file in assetlinks.json apple-app-site-association; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/.well-known/$file" | grep -q '^404$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST "http://127.0.0.1:$port/.well-known/assetlinks.json" | grep -q '^405$'
grep -qi '^content-type: application/problem+json' "$work/h"
# The share page answers without sign-in, sends no referrer and stays out of search engines.
curl -sf -D "$work/h" -o /dev/null "http://127.0.0.1:$port/s/"
grep -qi '^referrer-policy: no-referrer' "$work/h"
grep -qi '^x-robots-tag: noindex' "$work/h"
# The share page's module lookup needs no sign-in and knows only modules with a built bundle.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/ui/link-entry/nothing" | grep -q '^404$'
grep -qi '^x-content-type-options: nosniff' "$work/h"
# The web desktop's API, and the token lists, need a signed-in person: a problem,
# never a page.
for path in ui/manifest ui/desktop me/tokens me/app-passwords me/recovery-codes household/former-members notifications notifications/preferences tags; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/v1/$path" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# Signing out everywhere needs a signed-in person.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST -H 'content-type: application/json' \
  -d '{"keep_current":false}' "http://127.0.0.1:$port/api/v1/me/sign-out" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# So does signing a member out of the household.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST -H 'content-type: application/json' -d '{}' \
  "http://127.0.0.1:$port/api/v1/household/members/0190aa00-0000-7000-8000-000000000001/sign-out" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# So do making, changing and deleting a tag.
tag="http://127.0.0.1:$port/api/v1/tags/stube:core:tag:0190aa00-0000-7000-8000-000000000001"
curl -s -o /dev/null -w '%{http_code}' -X POST -H 'content-type: application/json' -d '{"name":"Flat"}' \
  "http://127.0.0.1:$port/api/v1/tags" | grep -q '^401$'
curl -s -o /dev/null -w '%{http_code}' -X PATCH -H 'content-type: application/json' -d '{"name":"Flat"}' \
  "$tag" | grep -q '^401$'
curl -s -o /dev/null -w '%{http_code}' -X DELETE "$tag" | grep -q '^401$'
# And reading and changing the tags on objects.
on="http://127.0.0.1:$port/api/v1/tag-assignments"
folder="stube:files:folder:0190aa00-0000-7000-8000-000000000001"
curl -s -o /dev/null -w '%{http_code}' "$on?objects=$folder" | grep -q '^401$'
curl -s -o /dev/null -w '%{http_code}' -X POST -H 'content-type: application/json' \
  -d "{\"objects\":[\"$folder\"]}" "$on" | grep -q '^401$'
# And listing what has a tag.
curl -s -o /dev/null -w '%{http_code}' "$tag/objects" | grep -q '^401$'
# Music artist, album, track and cover reads require a signed-in household reader.
for path in tracks tracks/0190aa00-0000-7000-8000-000000000001 \
  tracks/0190aa00-0000-7000-8000-000000000001/lyrics \
  tracks/0190aa00-0000-7000-8000-000000000001/stream \
  artists artists/0190aa00-0000-7000-8000-000000000002 \
  albums albums/0190aa00-0000-7000-8000-000000000003 \
  artwork/0190aa00-0000-7000-8000-000000000004; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' \
    "http://127.0.0.1:$port/api/music/v1/$path" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# Listing calendars, reading days and adding, changing or deleting an event need a signed-in member.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' \
  "http://127.0.0.1:$port/api/calendar/v1/calendars" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST -H 'Content-Type: application/json' -d '{}' \
  "http://127.0.0.1:$port/api/calendar/v1/events" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X PATCH -H 'Content-Type: application/json' -H 'If-Match: "verify"' -d '{}' \
  "http://127.0.0.1:$port/api/calendar/v1/events/0190aa00-0000-7000-8000-000000000001" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' \
  "http://127.0.0.1:$port/api/calendar/v1/occurrences?from=2027-03-01&to=2027-04-01&time_zone=UTC" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X DELETE -H 'If-Match: "verify"' \
  "http://127.0.0.1:$port/api/calendar/v1/events/0190aa00-0000-7000-8000-000000000001" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# So do adding a calendar and changing its name.
curl -s -o /dev/null -w '%{http_code}' -X POST -H 'Content-Type: application/json' -d '{"name":"Club"}' \
  "http://127.0.0.1:$port/api/calendar/v1/calendars" | grep -q '^401$'
curl -s -o /dev/null -w '%{http_code}' -X PATCH -H 'Content-Type: application/json' -d '{"name":"Club"}' \
  "http://127.0.0.1:$port/api/calendar/v1/calendars/0190aa00-0000-7000-8000-000000000001" | grep -q '^401$'
# So do deleting a calendar and bringing it back.
curl -s -o /dev/null -w '%{http_code}' -X DELETE \
  "http://127.0.0.1:$port/api/calendar/v1/calendars/0190aa00-0000-7000-8000-000000000001" | grep -q '^401$'
curl -s -o /dev/null -w '%{http_code}' -X POST \
  "http://127.0.0.1:$port/api/calendar/v1/calendars/0190aa00-0000-7000-8000-000000000001/restore" | grep -q '^401$'
# So does a phone that looks into a calendar that someone added, or gives it a colour.
for method in PROPFIND PROPPATCH; do
  curl -s -o /dev/null -w '%{http_code}' -X "$method" \
    "http://127.0.0.1:$port/dav/calendar/0190aa00-0000-7000-8000-000000000001/" | grep -q '^401$'
done
# So do importing a calendar file, which is not read before, and saving a calendar.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST -H 'Content-Type: text/calendar' -d 'BEGIN:VCALENDAR' \
  "http://127.0.0.1:$port/api/calendar/v1/calendars/0190aa00-0000-7000-8000-000000000001/import?dry_run=true" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' \
  "http://127.0.0.1:$port/api/calendar/v1/calendars/0190aa00-0000-7000-8000-000000000001/export" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# An address may make 60 requests without a sign-in in 12 seconds. Start a new budget well before.
sleep 12
# So does a phone that looks into the lists of tasks, or writes there.
for method in PROPFIND PUT DELETE; do
  curl -s -o /dev/null -w '%{http_code}' -X "$method" "http://127.0.0.1:$port/dav/tasks/shopping/a.ics" | grep -q '^401$'
done
# Search and its household settings need a signed-in person.
for path in search search/settings; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/v1/$path" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# Reindex status and start require a signed-in household manager.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST \
  "http://127.0.0.1:$port/api/v1/search/reindex" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' \
  "http://127.0.0.1:$port/api/v1/search/reindex/0190aa00-0000-7000-8000-000000000001" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# Changing a share by its id needs a signed-in person, whatever version is named.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X PATCH \
  -H 'content-type: application/json' -H 'If-Match: "verify"' -d '{"role":"viewer"}' \
  "http://127.0.0.1:$port/api/v1/shares/stube:core:share:0190aa00-0000-7000-8000-000000000001" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# Leaving a household share needs a signed-in member.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST \
  "http://127.0.0.1:$port/api/v1/shares/stube:core:share:0190aa00-0000-7000-8000-000000000001/leave" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# The share page's media worker, where the shell is built: below /s/, asking only this server.
if curl -sf -D "$work/h" -o /dev/null "http://127.0.0.1:$port/s/media-worker.js"; then
  grep -qi "^content-security-policy: default-src 'none'; connect-src 'self'" "$work/h"
fi
# The blob read route answers only a signed-in caller, whether the blob exists or not.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/v1/blobs/$(printf 'ab%.0s' $(seq 32))?via=stube:files:file:0190aa00-0000-7000-8000-000000000001" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# WebDAV challenges with Basic and Bearer before any content.
for method in PROPFIND LOCK UNLOCK; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X "$method" "http://127.0.0.1:$port/dav/files/" | grep -q '^401$'
  for scheme in Basic Bearer; do
    grep -Eiq "^www-authenticate:[[:space:]]+$scheme([[:space:],]|$)" "$work/h"
  done
done
# The instance-admin mount API answers a problem, never a listing, without a token.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/v1/admin/files/mounts" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X PUT \
  -H 'content-type: application/json' -d '{"households":[]}' \
  "http://127.0.0.1:$port/api/v1/admin/files/mounts/media/households" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# The Photos timeline routes are registered, documented, and require a signed-in caller.
for path in \
  /api/photos/v1/phone-backups \
  /api/photos/v1/timeline/buckets \
  /api/photos/v1/timeline/buckets/2026-07; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port$path" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# So are the routes about the people in photos.
for path in persons persons/0190aa00-0000-7000-8000-000000000001/faces assets/0190aa00-0000-7000-8000-000000000001/faces faces/0190aa00-0000-7000-8000-000000000001/thumbnail; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/photos/v1/$path" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# So is naming one of them.
curl -s -o /dev/null -w '%{http_code}' -X PATCH -H 'content-type: application/json' -H 'If-Match: "1"' -d '{"name":"Oma"}' \
  "http://127.0.0.1:$port/api/photos/v1/persons/0190aa00-0000-7000-8000-000000000001" | grep -q '^401$'
# So does making one person of two.
curl -s -o /dev/null -w '%{http_code}' -X POST -H 'content-type: application/json' -d '{"sources":[]}' \
  "http://127.0.0.1:$port/api/photos/v1/persons/0190aa00-0000-7000-8000-000000000001/merge" | grep -q '^401$'
# So do making somebody new of some faces, taking photos off a person, saying whose face one is and deleting a person or all faces.
for call in 'POST persons/0190aa00-0000-7000-8000-000000000001/split' 'POST persons/0190aa00-0000-7000-8000-000000000001/assets/remove' 'PUT faces/0190aa00-0000-7000-8000-000000000001/person' 'DELETE persons/0190aa00-0000-7000-8000-000000000001' 'DELETE faces'; do
  curl -s -o /dev/null -w '%{http_code}' -X "${call% *}" -H 'content-type: application/json' -d '{}' \
    "http://127.0.0.1:$port/api/photos/v1/${call#* }" | grep -q '^401$'
done
# Backup status requires a signed-in web or Hub session.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/v1/system/backup" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# Turning the reading of scans on or off needs a signed-in household admin.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X PATCH \
  -H 'content-type: application/json' -d '{"read_scans":false}' \
  "http://127.0.0.1:$port/api/v1/settings/files/household" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# So does turning face recognition on or off.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X PATCH \
  -H 'content-type: application/json' -d '{"face_recognition":true}' \
  "http://127.0.0.1:$port/api/v1/settings/photos/household" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# Asking for a mount rescan needs a signed-in household admin too.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST \
  "http://127.0.0.1:$port/api/files/v1/mounts/stube:files:mount:0190aa00-0000-7000-8000-000000000001/scan" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# Detaching one needs the same.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X DELETE \
  "http://127.0.0.1:$port/api/files/v1/mounts/stube:files:mount:0190aa00-0000-7000-8000-000000000001" | grep -q '^401$'
# Folder archives require a signed-in reader before any ZIP bytes are streamed.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' \
  "http://127.0.0.1:$port/api/files/v1/folders/0190aa00-0000-7000-8000-000000000001/archive" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# A file's preview requires a signed-in member before anything is read or queued.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' \
  "http://127.0.0.1:$port/api/files/v1/files/0190aa00-0000-7000-8000-000000000001/thumbnail" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# So does a document's text, before the reader starts.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' \
  "http://127.0.0.1:$port/api/files/v1/files/0190aa00-0000-7000-8000-000000000001/text" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# Pairing lists and transfer checks both require authentication.
for suffix in "" "/0190aa00-0000-7000-8000-000000000002"; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' \
    "http://127.0.0.1:$port/api/files/v1/folders/0190aa00-0000-7000-8000-000000000001/sync-pairings$suffix" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# Only a signed-in user can report a Mac pairing.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST \
  -H 'content-type: application/json' -d '{"kind":"check"}' \
  "http://127.0.0.1:$port/api/files/v1/folders/0190aa00-0000-7000-8000-000000000001/sync-pairings/0190aa00-0000-7000-8000-000000000002/contact" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# An address may make 60 requests without a sign-in in 12 seconds. Start a new budget.
sleep 12
# A stop request requires authentication even with a valid key.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST \
  -H 'idempotency-key: "verify-stop"' \
  "http://127.0.0.1:$port/api/files/v1/folders/0190aa00-0000-7000-8000-000000000001/sync-pairings/0190aa00-0000-7000-8000-000000000002/stop" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# A guest's form download is refused with a page that opens, never a problem or a file.
for kind in files folders; do
  status=$(curl -s -D "$work/h" -o "$work/link-download" -w '%{http_code}' --data 'access_token=nope' \
    "http://127.0.0.1:$port/api/files/v1/$kind/0190aa00-0000-7000-8000-000000000001/link-download")
  test "$status" = 403
  grep -q '<h1>This link does not work</h1>' "$work/link-download"
  if grep -qi '^content-disposition' "$work/h"; then exit 1; fi
done
# Copying a node requires an authenticated household principal.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST \
  -H 'content-type: application/json' -H 'idempotency-key: "verify-copy"' \
  -d '{"parent":"stube:files:folder:0190aa00-0000-7000-8000-000000000001"}' \
  "http://127.0.0.1:$port/api/files/v1/nodes/0190aa00-0000-7000-8000-000000000002/copy" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# Asking which of a client's nodes still exist requires an authenticated caller.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST \
  -H 'content-type: application/json' \
  -d '{"ids":["stube:files:file:0190aa00-0000-7000-8000-000000000001"]}' \
  "http://127.0.0.1:$port/api/files/v1/nodes/exists" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# Marking notifications read and dismissing one need a signed-in person.
for request in "POST read" "DELETE stube:core:notification:0190aa00-0000-7000-8000-000000000001"; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X "${request%% *}" \
    -H 'content-type: application/json' -H 'Idempotency-Key: "verify-notify"' -d '{"all":true}' \
    "http://127.0.0.1:$port/api/v1/notifications/${request#* }" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# Household job routes reject unauthenticated reads and replayable mutations.
job_id=0190aa00-0000-7000-8000-000000000001
for path in "/api/v1/jobs" "/api/v1/jobs/$job_id"; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' \
    "http://127.0.0.1:$port$path" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
for action in retry cancel; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST \
    -H 'Idempotency-Key: "verify-job-admin"' \
    "http://127.0.0.1:$port/api/v1/jobs/$job_id/$action" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# Correcting a task needs a signed-in member.
for path in shopping chores; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X PUT -H 'content-type: application/json' -d '{}' \
    "http://127.0.0.1:$port/api/tasks/v1/$path/0190aa00-0000-7000-8000-000000000001" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# Deleting, seeing what was deleted, clearing, undoing, restoring, moving and adding many need one too.
for call in 'DELETE shopping/0190aa00-0000-7000-8000-000000000001?revision=1' \
  'GET lists/0190aa00-0000-7000-8000-000000000001/deletions' \
  'DELETE chores/0190aa00-0000-7000-8000-000000000001?revision=1' \
  'DELETE lists/0190aa00-0000-7000-8000-000000000001?revision=1' \
  'POST lists/0190aa00-0000-7000-8000-000000000001/restore' \
  'POST shopping/batch' 'POST shopping/clear-completed' 'POST deletions/0190aa00-0000-7000-8000-000000000001/restore' \
  'POST shopping/0190aa00-0000-7000-8000-000000000001/move' 'POST chores/0190aa00-0000-7000-8000-000000000001/move'; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X "${call% *}" -H 'content-type: application/json' -d '{}' \
    "http://127.0.0.1:$port/api/tasks/v1/${call#* }" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# A whole contact needs a signed-in member.
for path in nobody.vcf nobody.vcf/photo; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/contacts/v1/cards/$path" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# So does changing or deleting one.
for method in PATCH DELETE; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X "$method" -H 'If-Match: "verify"' "http://127.0.0.1:$port/api/contacts/v1/cards/nobody.vcf" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# Notebooks, the links and tags in notes, and a rename need a signed-in member.
note=0190aa00-0000-7000-8000-000000000001
for call in 'GET notebooks' 'POST notebooks' "DELETE notebooks/$note" "GET notebooks/$note/notes" \
  "GET notebooks/$note/tags" "GET files/$note/note-links" "POST files/$note/note-rename"; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X "${call% *}" -H 'content-type: application/json' \
    "http://127.0.0.1:$port/api/files/v1/${call#* }" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# So does saving an address book as a file.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/contacts/v1/books/0190aa00-0000-7000-8000-000000000001/export" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# Listing, adding, renaming, deleting and restoring an address book need one too.
book=0190aa00-0000-7000-8000-000000000001
for call in 'GET books' 'POST books' "PATCH books/$book" "DELETE books/$book" "POST books/$book/restore"; do
  curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X "${call% *}" -H 'content-type: application/json' \
    "http://127.0.0.1:$port/api/contacts/v1/${call#* }" | grep -q '^401$'
  grep -qi '^content-type: application/problem+json' "$work/h"
done
# Exporting a table needs a signed-in reader before any ZIP bytes are streamed.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/tables/v1/tables/0190aa00-0000-7000-8000-000000000001/export" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# Importing a contacts file needs one too.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST -H 'content-type: text/vcard' -d 'BEGIN:VCARD' "http://127.0.0.1:$port/api/contacts/v1/books/0190aa00-0000-7000-8000-000000000001/import" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# So do supplier, date and amount of a file.
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/files/v1/nodes/0190aa00-0000-7000-8000-000000000001/paperwork" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
# A module from the folder is served behind the same sign-in, and a faulty one is only logged.
python3 -c '
import json, sys
paths = json.load(open(sys.argv[1]))["paths"]
assert "/api/shelf/v1/actions/new_list" in paths
assert not any(path.startswith("/api/broken/") for path in paths)
' "$work/openapi.json"
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' -X POST -H 'content-type: application/json' -d '{"title":"Pantry"}' \
  "http://127.0.0.1:$port/api/shelf/v1/actions/new_list" | grep -q '^401$'
grep -qi '^content-type: application/problem+json' "$work/h"
grep 'left a module out' "$work/server.log" | grep -q 'modules/broken'
# An address may make 60 requests without a sign-in in 12 seconds. Start a new budget.
sleep 12
# With a real web session, a feed address on loopback is refused at once, localhost is
# refused by the job, and a personal access token is refused before anything is stored.
python3 - "$port" "$work/data/setup-token" <<'PY'
import base64, hashlib, hmac, html, json, re, secrets, struct, sys, time
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import HTTPRedirectHandler, Request, build_opener

port, token_file = sys.argv[1], sys.argv[2]
origin = f"http://127.0.0.1:{port}"

class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *_):
        return None

class Browser:
    def __init__(self):
        self.cookies, self.location, self.opener = {}, None, build_opener(NoRedirect)

    def request(self, path, body=None, headers=None, method=None):
        if path.startswith(origin + "/"):
            path = path[len(origin):]
        sent = {"Origin": origin, "Sec-Fetch-Site": "same-origin", **(headers or {})}
        if self.cookies:
            sent["Cookie"] = "; ".join(f"{k}={v}" for k, v in self.cookies.items())
        request = Request(origin + path, body, sent, method=method)
        try:
            response = self.opener.open(request, timeout=30)
        except HTTPError as error:
            response = error
        data = response.read().decode()
        for value in response.headers.get_all("Set-Cookie") or []:
            name, token = value.split(";")[0].split("=", 1)
            self.cookies[name] = token
        self.location = response.headers.get("Location")
        return response.status, data

    def form(self, path, **fields):
        return self.request(path, urlencode(fields).encode(),
                            {"Content-Type": "application/x-www-form-urlencoded"})

    def send_json(self, method, path, body, csrf=None, token=None, key=None):
        headers = {"Content-Type": "application/json"}
        if csrf:
            headers["X-Stube-CSRF"] = csrf
        if token:
            headers["Authorization"] = "Bearer " + token
        if key:
            headers["Idempotency-Key"] = '"' + key + '"'
        return self.request(path, json.dumps(body).encode(), headers, method)

def field(page, name):
    return html.unescape(re.search(f'name="{name}" value="([^"]+)"', page).group(1))

def totp(secret):
    digest = hmac.digest(base64.b32decode(secret), struct.pack(">Q", int(time.time()) // 30), "sha1")
    offset = digest[-1] & 15
    value = int.from_bytes(digest[offset:offset + 4], "big") & 0x7FFFFFFF
    return f"{value % 1000000:06d}"

def sign_in(browser):
    status, _ = browser.request("/bff/login")
    assert status < 400, status
    status, page = browser.request(browser.location)
    assert status < 400, status
    if not browser.location:
        status, _ = browser.form("/oauth/authorize", request=field(page, "request"),
                                 csrf=field(page, "csrf"), household=field(page, "household"),
                                 decision="allow")
        assert status < 400, status
    assert browser.location and "/bff/callback" in browser.location, browser.location
    status, _ = browser.request(browser.location)
    assert status < 400, status

def calendars(browser):
    status, body = browser.request("/api/calendar/v1/calendars")
    assert status == 200, (status, body)
    return json.loads(body)["items"]

browser = Browser()
token = open(token_file).read().strip()
status, _ = browser.form("/setup", token=token, username="verify", display_name="Verify",
                         household="Verify home")
assert status < 400, status
status, page = browser.request("/account/security")
assert status == 200, status
status, page = browser.form("/account/security/authenticator",
                            csrf=field(page.split('data-form="authenticator"')[1], "csrf"))
assert status < 400, status
secret = re.search(r'id="totp-secret">([^<]+)', page).group(1)
status, _ = browser.form("/account/security/password", password=secrets.token_urlsafe(24),
                         code=totp(secret), enrolment=field(page, "enrolment"),
                         csrf=field(page.split('data-form="password"')[1], "csrf"))
assert status < 400, status
sign_in(browser)
status, body = browser.request("/bff/session")
assert status == 200, status
csrf = json.loads(body)["csrf_token"]
assert "__Host-stube_web" in browser.cookies
status, _ = browser.send_json("PUT", "/api/v1/household/modules/calendar", {"enabled": True},
                              csrf=csrf, key=secrets.token_hex(16))
assert status == 200, status
sign_in(browser)
status, body = browser.request("/bff/session")
assert status == 200, status
csrf = json.loads(body)["csrf_token"]

before = calendars(browser)
status, body = browser.send_json("POST", "/api/calendar/v1/subscriptions",
                                 {"address": "https://127.0.0.1/feed.ics", "name": "Loopback"},
                                 csrf=csrf, key=secrets.token_hex(16))
assert status == 400, (status, body)
assert json.loads(body)["type"] == "urn:stube:problem:validation", body
assert len(calendars(browser)) == len(before), "a refused address stored a calendar"

status, body = browser.send_json("POST", "/api/calendar/v1/subscriptions",
                                 {"address": "https://localhost/feed.ics", "name": "Local feed"},
                                 csrf=csrf, key=secrets.token_hex(16))
assert status == 201, (status, body)
local = json.loads(body)
assert local["subscription"]["state"] == "waiting", body
assert "server" not in local["subscription"], body
calendar_id = local["id"]
deadline = time.time() + 30
while True:
    item = next(item for item in calendars(browser) if item["id"] == calendar_id)
    subscription = item["subscription"]
    if subscription.get("state") == "failing":
        break
    assert time.time() < deadline, subscription
    time.sleep(0.1)
assert subscription.get("problem") == "address", subscription
assert subscription.get("refreshed_at") is None, subscription
assert subscription.get("server") == "localhost", subscription

status, body = browser.send_json("POST", "/api/v1/me/tokens",
    {"name": "verify", "scopes": ["calendar:read", "calendar:write"]}, csrf=csrf)
assert status == 201, (status, body)
pat = json.loads(body)["token"]
assert pat.startswith("stube_pat_"), body
delegated = Browser()
status, body = delegated.send_json("POST", "/api/calendar/v1/subscriptions",
    {"address": "https://school.example/feed.ics", "name": "Delegated"}, token=pat,
    key=secrets.token_hex(16))
assert status == 403, (status, body)
assert json.loads(body)["type"] == "urn:stube:problem:forbidden", body
assert len(calendars(browser)) == len(before) + 1, "a personal access token stored a calendar"
print("calendar subscriptions: ok")
PY
if grep -qF "$password" "$work/server.log"; then echo "database password leaked into the log"; exit 1; fi
echo "verify: ok"
```

For supplier, date and amount of a file, run `cargo test -p stube-files --test paperwork` and `cargo test -p stube --test paperwork` against the throwaway test database. For its suggestions, run `cargo test -p stube-files --lib paperwork::suggest` and `cargo test -p stube --test paperwork_suggest`.

For Contacts changes, run `cargo test -p stube --test contacts --test contacts_read --test contacts_photo --test contacts_change --test contacts_private --test contacts_import --test contacts_export --test contacts_added` against the throwaway test database. This checks both address books alongside CardDAV, including guest denial and a private contact that nobody else finds.

## Verify Flutter iOS builds

Copy `clients/` into a temporary directory before building. FVM selects the Flutter version in `.fvmrc`. The lanes use Flutter's `--no-codesign` option to build unsigned `.app` products without creating or uploading IPAs.

```bash
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -R clients "$work/clients"
cd "$work/clients"
export BUNDLE_PATH="$work/bundle"
export BUNDLE_APP_CONFIG="$work/bundle-config"
export FVM_CACHE_PATH="$work/fvm-cache"
bundle install
fvm install
bundle exec fastlane lanes
bundle exec fastlane ios photos_unsigned
bundle exec fastlane ios general_unsigned
```

`photos_unsigned` builds the `share` flavor, which embeds the Share extension, and fails unless `PlugIns/ShareExtension.appex` is in the built app; its last line lists what it found. `general_unsigned` has no extension. Both run on a Mac only: there is no macOS CI job for them.

### The iPhone Share extension: portal and profile steps

These are the Apple Developer account owner's, and no lane makes them. Until they are done the signed lanes (default scheme `Runner`, no extension) are unchanged and the unsigned lane above is the only build of the extension.

1. Register App ID `dev.stube.photos.share` and App Group `group.dev.stube.photos`; enable the group on `dev.stube.photos.share` and on `dev.stube.photos`.
2. Add only the missing `match` profile for `dev.stube.photos.share` and refresh the app's; never `match nuke` (rule from `ios-fastlane-builds`).
3. The signed Photos lane takes two bundle ids and its entitlement check covers `PlugIns/*.appex` (task 6.1); it is the change that makes a signed build carry the extension.

## Verify the Mac's remote stop

`scripts/live-server.py` starts a throwaway server with one synthetic member, runs one command against it and removes everything. This test runs Hub's folder check and stop code against it. The native channel and the keystore are fakes and no screen is shown. It is skipped without the server, so CI does not run it.

```bash
cargo build -p stube
server="$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd)/stube"
(cd clients/apps/general && python3 ../../../scripts/live-server.py "$server" -- flutter test test/mac_stop_live_test.dart)
```

A `STUBE_MODULES__*` variable reaches the server, for a host without `vips` or the photo sandbox.

## Verify the text of a letter

These tests upload a letter to a whole server, read it through REST and MCP and find it by its words, with the real reader in the real launcher. They need Linux with Landlock and a test database as above. CI runs them with the decoder tests.

```bash
cargo build -p stube-photos-sandbox -p stube-document-text
STUBE_PHOTOS_SANDBOX="$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd)/stube-photos-sandbox" \
  cargo test -p stube --test files_document_text --test files_office_search -- --ignored real_
```

## Verify a lost refresh reply

This test puts a link that loses the reply between `TokenManager` and a real server, and checks that the person stays signed in. CI skips it, like the one above.

```bash
cargo build -p stube
server="$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd)/stube"
(cd clients/packages/stube_core && python3 ../../../scripts/live-server.py "$server" -- dart test test/refresh_retry_live_test.dart)
```

## Verify joining by invitation

This test creates an invitation as the owner, joins with a passkey on a phone-sized screen and opens the apps, all in headless Chromium. Set `GUIDE_SHOTS="$PWD/docs/images"` to redraw the pictures in `docs/invite-someone.md` and `docs/join-a-household.md`. CI skips it, like the ones above.

```bash
cargo build -p stube
STUBE_LIVE_HOST=localhost python3 scripts/live-server.py target/debug/stube -- \
  pnpm exec vitest run --project module-host-page-e2e guide-pictures-live
```

## Hub Watch distribution

Run `python3 scripts/tests/test_fastlane_config.py` with Ruby on PATH. From `clients` on a signing Mac with the watchOS SDK, use `bundle exec fastlane ios general` to export a signed Hub IPA without uploading. The lane verifies the embedded Watch app, companion ID, team and versions. In GitHub Actions use **Apple signed archives** on main with **general** selected and **TestFlight** off. Keep the paired-device shopping test separate from archive verification.

For Hub Tasks, register `dev.stube.general.watchkitapp.hubtasks` and associate `group.dev.stube.general.watch` with that ID and `dev.stube.general.watchkitapp`. Regenerate the Watch App Store profile and create the extension profile in Match before signing. With Flutter configured, build from `clients/apps/general/ios` using `xcodebuild -project Runner.xcodeproj -target HubWatch -configuration Release -sdk watchos CODE_SIGNING_ALLOWED=NO build`. Check for `HubWatch.app/PlugIns/HubComplication.appex` and matching versions. On a synthetic pair check tap, privacy redaction, expiry and sign-out.

## Apple TV client

At the last of two or more photos, check that Play/Pause and the VoiceOver action Replay slideshow restart at the first photo and wait for its preview.

For signing changes, run `python3 scripts/tests/test_fastlane_config.py`. With Xcode 27, XcodeGen and signing access, run `bundle exec fastlane ios tv_archive version:1.0.0 build_number:1` from `clients`. Inspect the exported IPA for the tvOS platform, version, signed identifier and Top Shelf images. Only the separate tv_beta lane uploads.

Run `make tv-check` from the repository root on macOS with Xcode 27 and XcodeGen. It builds a disposable copy outside the repository with Debug tvOS simulator signing for team `WPW3QSLZ2F` and checks the binary's `application-identifier` is `WPW3QSLZ2F.dev.getstube.tv`; it does not launch a simulator. Run `swift test` separately in `clients/apps/tv` with injected credential storage for playback and sign-in tests. With a disposable household, approve the matching code on a phone and check remote selection of an album, a still, a video and a track. Check changing album covers, Left/Right between stills, Play/Pause, Back to the last photo, background re-entry, Sign out and revoked access after restart. Never capture live codes or credentials.

With a synthetic track, check artwork and a missing cover, pause and resume with the remote, skip near either end, replay at completion and use Back to stop. With VoiceOver, focus progress and check spoken units, including a track over an hour and one without a known duration. Confirm that video still uses AVKit.

On Music, check searching by part of a title keeps typing local until submission, Clear returns to title order, paging and retry keep the search, an unmatched title shows the empty state, and the remote reaches the search field, Search and Clear.

Play an album whose third track is not audio. Each track must follow the one before, the broken one must offer Next track, and focus must then be on Play/Pause. Check Previous before and after three seconds, Replay after the last track, an album with two discs and one without a cover. Open an artist with own albums and appearances, play one of each and return with Back. Show lyrics on a track with timed ones, skip, let a track with plain ones and one without any follow, and scroll the plain ones. Leave Now Playing and wait on Photos for a track change, then return through the track name on Music. Play a video, which must pause the music, and go to the Home screen, which must end it.

In a long album, open a photo, move well past the first screen of the grid and press Back. Focus must land on the last photo viewed, and the next press must move on from there. Shuffle an album with more than one page while music plays: the slides must start by themselves, pass the end and never meet the screen saver. With a single album, Down from the switch must reach it, in Photos and in Music. Under All photos, open an older month and repeat this there. Check that an archived photo is missing. The photo viewer and Now Playing cover the tab bar, and Now Playing starts with focus on Play/Pause.

On Account, check the server address, both libraries and the app version. Sign out must ask first with focus on Cancel. Back keeps the TV signed in. A confirmed sign-out returns to the sign-in screen and stays signed out after a relaunch.

## Verify notes on every surface

This test makes a notebook with the API, writes into it with an assistant, and works on it on the desktop and in the page Hub loads. It renames a note and checks that all four see the same. It moves a note and takes the move back on the desktop, in that page and with the assistant. A second member then sees only the notebook shared with them, also in search and in the notes that link to a note, and nothing after the access ends. The folder leaves Notes unchanged. CI skips it, like the ones above.

```bash
make web && cargo build -p stube
STUBE_LIVE_HOST=localhost STUBE_LIVE_MEMBERS=2 python3 scripts/live-server.py target/debug/stube -- \
  pnpm exec vitest run --project module-host-page-e2e clients/packages/stube_module/web/e2e/notes-live.test.ts
```

Unsaved text on the device is checked in the same way: pages that reload or close without a connection, a save whose answer was lost, two tabs, a change by somebody else, a second member in the same browser, a note that is deleted while its text waits, and new notes that were never confirmed.

```bash
STUBE_LIVE_HOST=localhost STUBE_LIVE_MEMBERS=2 python3 scripts/live-server.py target/debug/stube -- \
  pnpm exec vitest run --project module-host-page-e2e clients/packages/stube_module/web/e2e/notes-kept-live.test.ts
```

Moving notes in and out follows `docs/notes-in-and-out.md` in Chromium: upload a synthetic export, use it as a notebook, and take it out as a ZIP with the same files and dates. Run `make web` and `cargo build -p stube` first. `GUIDE_SHOTS=<folder>` draws the guide's pictures.

```sh
STUBE_LIVE_HOST=localhost python3 scripts/live-server.py target/debug/stube -- \
  pnpm exec vitest run --project module-host-page-e2e clients/packages/stube_module/web/e2e/notes-in-and-out-live.test.ts
```

## Verify sharing from the page

One person adds a task list and an address book and shares each with a second person from the page. The second person sees them, read-only, until the share ends. A third person never sees them. CI skips it, like the ones above.

```bash
make web && cargo build -p stube
STUBE_LIVE_HOST=localhost STUBE_LIVE_MEMBERS=3 python3 scripts/live-server.py target/debug/stube -- \
  pnpm exec vitest run --project module-host-page-e2e clients/packages/stube_module/web/e2e/sharing-live.test.ts
```

## Keep this current

When a change adds an endpoint, a module, a storage backend or the MCP endpoint, add a check for it here. Every backing service gets a throwaway instance (or a database and role created for this run) on a free port, with a temporary data directory; never point at an existing database. To investigate a failure, run the script with `set -x` and keep `$work/server.log` by removing `rm -rf "$work"` from `cleanup`.

## The proof of the interface language

Run it when joining, the start page, Settings → Language or Hub's account page change their words. CI skips both. The web test draws `joining/language.png` and `joining/de/language.png` with `GUIDE_SHOTS="$PWD/docs/images"`.

```bash
make web && cargo build -p stube
STUBE_LIVE_HOST=localhost python3 scripts/live-server.py target/debug/stube -- \
  pnpm exec vitest run --project module-host-page-e2e interface-language-live
server="$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd)/stube"
(cd clients/apps/general && STUBE_LIVE_HOST=localhost python3 ../../../scripts/live-server.py "$server" -- flutter test test/interface_language_live_test.dart)
```

## Language choice

Chooses a language in web Settings on a live server and checks that the page loads again with it. Run `make web` and `cargo build -p stube` first. `LANGUAGE_SHOTS=<folder>` saves the screen.

```bash
STUBE_LIVE_HOST=localhost python3 scripts/live-server.py target/debug/stube -- \
  pnpm exec vitest run --project module-host-page-e2e language-live
```

## Verify published household apps across web and Hub

This two-member workflow runs only against a disposable server. The owner publishes, removes and republishes a table app through the real web UI. The second member opens it in Hub's real launcher and saves the original row there. The owner then verifies the saved row on the web. REST and MCP reads confirm the row, and the live test verifies revocation. The web half uses headless Chromium. The Hub half runs on the Flutter host, not a physical device. Physical-device and real-input checks remain open in [#2993](https://github.com/cedricziel/stube/issues/2993).

```bash
make web-browsers
cargo build -p stube
server="$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd)/stube"
(cd clients/apps/general && \
  STUBE_LIVE_HOST=localhost STUBE_LIVE_MEMBERS=2 STUBE_LIVE_TABLES=1 \
  python3 ../../../scripts/live-server.py "$server" -- \
  flutter test test/household_apps_live_test.dart)
```

## Verify pantry rules on web, Hub, REST and MCP

This two-member workflow runs only against a disposable server with Tables, Tasks, Workflows and a worker (`STUBE_LIVE_WORKFLOWS=1`). One member sets up a pantry rule in the real web editor; the second owns the table and shares it. Lowering stock in the real Tables page makes the worker add the item, which shows in Tasks and the rule history. Hub's host page loads the real bundle at 390 px, shows the same rule and run, and turns the rule off; the web then shows Off. REST and MCP agree on the rule and run. The second member sees no rule, a rule link shows nothing of it, and ending table access leaves only the stopped sentence without label or names. `WORKFLOWS_LIVE_SHOTS=<dir>` saves the screens. The Hub half uses Hub's host page with the real bundle in Chromium, not a physical device. It injects no database fault, so retry after a failed run stays in the Rust `pantry_crossing_end_to_end` test. CI skips it.

```bash
make web && cargo build -p stube
STUBE_LIVE_HOST=localhost STUBE_LIVE_MEMBERS=2 STUBE_LIVE_WORKFLOWS=1 \
  python3 scripts/live-server.py target/debug/stube -- \
  pnpm exec vitest run --project module-host-page-e2e clients/packages/stube_module/web/e2e/workflows-live.test.ts
```
