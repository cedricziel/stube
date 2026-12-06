---
name: verify
description: Launch a throwaway Stube server, exercise its HTTP endpoints, and clean up. Use before opening a PR or reporting an OpenSpec change done.
---

# Verify Stube

Runs a disposable server on a free local port with no access to user data, checks the endpoints that exist today, and stops it even when a check fails.

```bash
set -euo pipefail
cargo build -q -p stube
work=$(mktemp -d)
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
STUBE_LISTEN=127.0.0.1:$port RUST_LOG=warn ./target/debug/stube >"$work/server.log" 2>&1 &
pid=$!
trap 'kill $pid 2>/dev/null || true; wait $pid 2>/dev/null || true; rm -rf "$work"' EXIT

for _ in $(seq 50); do curl -sf "http://127.0.0.1:$port/healthz" >/dev/null && break; sleep 0.1; done

curl -sf "http://127.0.0.1:$port/healthz" | grep -q '"status":"ok"'
curl -sf -D "$work/discovery-headers" "http://127.0.0.1:$port/.well-known/stube" | python3 -c '
import json, sys
doc = json.load(sys.stdin)
assert doc["name"] == "stube", doc
assert doc["public_url"].startswith("http://127.0.0.1:"), doc
assert isinstance(doc["links"], dict), doc
assert isinstance(doc["modules"], list), doc
# Empty until the server registers compiled-in modules (core-foundation group 12).
for module in doc["modules"]:
    assert module["api"] == "/api/" + module["id"] + "/v1", module
    assert isinstance(module["protocols"], list), module
print("discovery ok:", doc)
'
grep -qi '^cache-control: public, max-age=300' "$work/discovery-headers"
curl -s -D "$work/h" -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/does-not-exist" | grep -q '^404$'
grep -qi '^content-type: application/problem+json' "$work/h"
echo "verify: ok"
```

The trap deletes the server log on exit. To investigate a failure, run `./target/debug/stube` by hand with `RUST_LOG=debug`.

## Keep this current

When a change adds an endpoint, a module, a storage backend or the MCP endpoint, add a check for it here. Once the server needs PostgreSQL or a blob store, start a throwaway instance on a free port with a temporary data directory, and never point at an existing database.
