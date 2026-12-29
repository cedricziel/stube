#!/usr/bin/env bash
# The decoder tests that need Linux, the real media programs and the sandbox launcher
# (the ignored `derive_worker` tests of stube-photos and the `real_` tests of stube-files'
# `pdf_text` and `scan_text`, and of stube's `files_document_text` and `files_office_search`),
# run as the server image runs them: a container of the image's base with the packages of
# deploy/image/runtime-packages.txt, user 10001, the launcher with its weak mode off.
#
# Usage: deploy/tests/decoder_tests.sh        (from anywhere; needs cargo and Docker)
# Every container, network and image it creates carries the name stube-decoder-tests-<pid>
# and is removed on exit.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
RUN_ID=stube-decoder-tests-$$
OUT=$(mktemp -d)
# mktemp makes it 0700 and the tests run as user 10001, which must be able to reach the
# mounted files: without this the launcher is not found and every decoder test reports
# sandbox-unavailable.
chmod 0755 "$OUT"
cd "$ROOT"

cleanup() {
  docker rm -f "$RUN_ID-db" >/dev/null 2>&1 || true
  docker network rm "$RUN_ID" >/dev/null 2>&1 || true
  docker rmi -f "$RUN_ID" >/dev/null 2>&1 || true
  rm -rf "$OUT"
}
trap cleanup EXIT

# The built test binary of one cargo test target, copied to $OUT/$1.
build_test() {
  local name=$1
  shift
  cargo test --locked --no-run --message-format=json "$@" >"$OUT/$name.json"
  python3 - "$OUT/$name.json" >"$OUT/$name.path" <<'PY'
import json, sys
paths = [json.loads(line).get("executable") for line in open(sys.argv[1]) if line.startswith("{")]
print([path for path in paths if path][-1])
PY
  cp "$(cat "$OUT/$name.path")" "$OUT/$name"
}

cargo build --locked -p stube-photos-sandbox -p stube-document-text
cp target/debug/stube-photos-sandbox target/debug/stube-document-text "$OUT/"
build_test photos -p stube-photos --lib
build_test pdf_text -p stube-files --test pdf_text
build_test scan_text -p stube-files --test scan_text
build_test document_text -p stube --test files_document_text
build_test office_search -p stube --test files_office_search
build_test thumbnails -p stube-thumbnails --lib

# The runtime base of server/Dockerfile (same digest), with the same package list.
base=$(sed -n 's/^FROM \(debian:trixie-slim@sha256:[0-9a-f]*\) AS runtime$/\1/p' server/Dockerfile)
[ -n "$base" ] || { echo "no runtime base in server/Dockerfile" >&2; exit 1; }
cp deploy/image/runtime-packages.txt "$OUT/runtime-packages.txt"
docker build -q -t "$RUN_ID" -f - "$OUT" <<DOCKERFILE
FROM $base
COPY runtime-packages.txt /tmp/runtime-packages.txt
# The package list is split into words on purpose.
RUN apt-get update \\
 && apt-get install -y --no-install-recommends \$(sed 's/#.*//' /tmp/runtime-packages.txt) \\
 && rm -rf /var/lib/apt/lists/*
DOCKERFILE

# The pinned database of the release, as image_test.sh starts it.
database=$(python3 -c '
import sys, tomllib
d = tomllib.load(open(sys.argv[1], "rb"))["database"]
print(d["image"] + ":" + d["tag"] + "@" + d["digest"])' deploy/image/versions.toml)
docker network create "$RUN_ID" >/dev/null
docker run -d --name "$RUN_ID-db" --network "$RUN_ID" -e POSTGRES_PASSWORD=postgres "$database" >/dev/null
for _ in $(seq 60); do
  docker exec "$RUN_ID-db" pg_isready -U postgres -q -h 127.0.0.1 2>/dev/null && break
  sleep 1
done

run() {
  docker run --rm --network "$RUN_ID" --user 10001:10001 \
    -e STUBE_TEST_DATABASE_URL="postgres://postgres:postgres@$RUN_ID-db:5432/postgres" \
    -e STUBE_PHOTOS_SANDBOX=/out/stube-photos-sandbox \
    -e RUST_TEST_THREADS=2 \
    -v "$OUT:/out:ro" --entrypoint "/out/$1" "$RUN_ID" "${@:2}"
}
# Before the tests, ask the launcher to confine one harmless program as the tests will, so a
# launcher that cannot be reached or cannot confine says why here and not as
# `sandbox-unavailable` inside a test. A launcher with its weak mode off must succeed.
preflight() {
  local request='{"executable":"/usr/bin/true","stage":"thumbnail","arguments":[],"input":"/etc/hostname","output_dir":"/tmp","memory_bytes":268435456,"cpu_seconds":10,"output_bytes":1048576,"allow_weak_sandbox":false}'
  local status=0
  docker run --rm --user 10001:10001 --tmpfs /tmp -v "$OUT:/out:ro" \
    --entrypoint /out/stube-photos-sandbox "$RUN_ID" "$request" >"$OUT/preflight.log" 2>&1 || status=$?
  if [ "$status" -eq 0 ]; then
    echo "launcher check: ok"
    return
  fi
  echo "launcher check failed (exit $status); the launcher said:" >&2
  cat "$OUT/preflight.log" >&2
  echo "the launcher's directory and file, as user 10001 sees them:" >&2
  docker run --rm --user 10001:10001 -v "$OUT:/out:ro" --entrypoint /bin/sh "$RUN_ID" \
    -c 'id; ls -ld /out /out/stube-photos-sandbox; uname -r; cat /sys/kernel/security/lsm; echo' >&2 || true
  exit 1
}
preflight
run photos --include-ignored derive_worker
run pdf_text --ignored real_
run scan_text --ignored real_
run document_text --ignored real_
run office_search --ignored real_
run thumbnails --ignored real_
