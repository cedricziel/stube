#!/usr/bin/env bash
# Contract tests for the server image (distribution tasks 11.2 to 11.4).
#
# Usage: deploy/tests/image_test.sh <image> [test ...]
#   EXPECT_VERSION, EXPECT_REVISION: the build arguments the image was built with.
# Needs a local Docker daemon. Every container, volume and network it creates
# carries the label dev.stube.test=image and is removed on exit.
set -euo pipefail

IMAGE=${1:?usage: image_test.sh <image> [test ...]}
shift
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
RUN_ID=stube-image-test-$$
LABEL=dev.stube.test=image
FAILED=()
VOLUME_NAME=
STARTED_SERVER=

cleanup() {
  docker ps -aq --filter "label=$LABEL" --filter "name=$RUN_ID" | xargs -r docker rm -f >/dev/null
  docker volume ls -q --filter "label=$LABEL" | grep "^$RUN_ID" | xargs -r docker volume rm >/dev/null || true
  docker network rm "$RUN_ID" >/dev/null 2>&1 || true
}
trap cleanup EXIT

fail() {
  echo "    $*" >&2
  return 1
}

# The pinned database: "<major> <image>:<tag>@<digest>".
read -r DATABASE_MAJOR DATABASE_IMAGE < <(python3 -c '
import sys, tomllib
d = tomllib.load(open(sys.argv[1], "rb"))["database"]
print(d["major"], d["image"] + ":" + d["tag"] + "@" + d["digest"])' "$ROOT/deploy/image/versions.toml")

# Starts the pinned database with a role the server accepts; prints nothing.
# Each test then creates its own database, because the first start records its key there.
start_database() {
  if docker inspect "$RUN_ID-db" >/dev/null 2>&1; then
    wait_database
    return 0
  fi
  docker network create --label "$LABEL" "$RUN_ID" >/dev/null 2>&1 || true
  docker run -d --name "$RUN_ID-db" --label "$LABEL" --network "$RUN_ID" --network-alias db \
    -e POSTGRES_PASSWORD=admin "$DATABASE_IMAGE" >/dev/null
  wait_database
  docker exec "$RUN_ID-db" psql -q -U postgres -d postgres -v ON_ERROR_STOP=1 \
    -c "CREATE ROLE stube LOGIN PASSWORD 'stube' NOSUPERUSER NOBYPASSRLS NOCREATEROLE" >/dev/null
}

wait_database() {
  for _ in $(seq 60); do
    # pg_isready also sees Docker's temporary init server; wait for its final exec.
    if docker exec "$RUN_ID-db" sh -c '[ "$(cat /proc/1/comm)" = postgres ]' >/dev/null 2>&1 &&
      docker exec "$RUN_ID-db" pg_isready -U postgres -d postgres -q 2>/dev/null &&
      docker exec "$RUN_ID-db" psql -q -U postgres -d postgres -v ON_ERROR_STOP=1 \
        -c 'SELECT 1' >/dev/null 2>&1; then
      return 0
    fi
    sleep 1
  done
  docker logs "$RUN_ID-db" 2>&1 | tail -n 20 >&2
  fail "$RUN_ID-db did not reach stable readiness"
}

# Creates database $1 that the role `stube` may use.
new_database() {
  start_database
  docker exec "$RUN_ID-db" psql -q -U postgres -v ON_ERROR_STOP=1 \
    -d postgres \
    -c "CREATE DATABASE $1" \
    -c "REVOKE TEMP ON DATABASE $1 FROM PUBLIC" \
    -c "GRANT CONNECT, CREATE ON DATABASE $1 TO stube" >/dev/null
  docker exec "$RUN_ID-db" psql -q -U postgres -d "$1" -c "CREATE EXTENSION IF NOT EXISTS vector" >/dev/null
}

volume() {
  docker volume create --label "$LABEL" "$RUN_ID-$1" >/dev/null
  VOLUME_NAME=$RUN_ID-$1
}

# Starts the server container for database $1 with extra `docker run` options.
start_server() {
  local name=$RUN_ID-server-$1 database=$1
  shift
  new_database "$database"
  docker run -d --name "$name" --label "$LABEL" --network "$RUN_ID" -p 127.0.0.1::8080 \
    -e "STUBE_DATABASE__URL=postgres://stube:stube@db:5432/$database" \
    -e STUBE_SERVER__PUBLIC_URL=https://stube.test \
    "$@" "$IMAGE" >/dev/null
  STARTED_SERVER=$name
}

wait_ready() {
  local port
  port=$(docker port "$1" 8080/tcp | head -n1 | cut -d: -f2)
  for _ in $(seq 90); do
    if curl -fsS "http://127.0.0.1:$port/readyz" >/dev/null 2>&1; then
      return 0
    fi
    if [ "$(docker inspect -f '{{.State.Running}}' "$1")" != true ]; then
      break
    fi
    sleep 1
  done
  docker logs "$1" 2>&1 | tail -n 20 >&2
  fail "$1 did not reach readiness"
}

test_web_stage_failure_fails_the_build() {
  local context
  context=$(mktemp -d)
  trap 'rm -rf "$context"' RETURN
  git -C "$ROOT" archive HEAD | tar -x -C "$context"
  echo "broken: [" >>"$context/pnpm-lock.yaml"
  local log
  if log=$(docker build --progress plain --target web -f "$context/server/Dockerfile" "$context" 2>&1); then
    fail "the web stage built with a broken lock file"
  fi
  grep -q "pnpm-lock.yaml" <<<"$log" || fail "the web stage failed for another reason: $(tail -n 5 <<<"$log")"
}

test_contents_have_no_node_cargo_git_or_source() {
  local container listing
  container=$(docker create --label "$LABEL" --name "$RUN_ID-export" "$IMAGE")
  listing=$(docker export "$container" | tar -t)
  docker rm "$container" >/dev/null
  local found
  found=$(grep -E '(^|/)(node|npm|cargo|rustc|\.git)(/|$)|\.(rs|svelte)$' <<<"$listing" || true)
  [ -z "$found" ] || fail "forbidden paths in the image: $(head -n5 <<<"$found" | tr '\n' ' ')"
}

test_labels_match_release_inputs() {
  label() { docker inspect -f "{{index .Config.Labels \"org.opencontainers.image.$1\"}}" "$IMAGE"; }
  [ "$(label source)" = https://github.com/cedricziel/stube ] || fail "source label is $(label source)"
  [ "$(label version)" = "${EXPECT_VERSION:?}" ] || fail "version label is $(label version)"
  [ "$(label revision)" = "${EXPECT_REVISION:?}" ] || fail "revision label is $(label revision)"
  [ "$(label licenses)" = AGPL-3.0-only ] || fail "licenses label is $(label licenses)"
  grep -qx "Commit: $EXPECT_REVISION" < <(docker run --rm --entrypoint cat "$IMAGE" /licenses/SOURCE.txt) ||
    fail "/licenses/SOURCE.txt does not name $EXPECT_REVISION"
  docker run --rm --entrypoint test "$IMAGE" -s /licenses/LICENSE || fail "/licenses/LICENSE is missing"
}

test_pg_dump_major_matches_pinned_database() {
  local major=$DATABASE_MAJOR tool version
  for tool in pg_dump pg_restore; do
    version=$(docker run --rm --entrypoint "$tool" "$IMAGE" --version)
    [[ "$version" =~ \ $major\. ]] || fail "$tool reports '$version', expected major $major"
  done
}

test_starts_read_only_with_cap_drop_all() {
  local data keys server
  volume data
  data=$VOLUME_NAME
  volume keys
  keys=$VOLUME_NAME
  start_server read_only --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges \
    -v "$data:/data" -v "$keys:/keys"
  server=$STARTED_SERVER
  wait_ready "$server"
  if docker exec -u 0 "$server" sh -c ': > /usr/local/bin/x' 2>/dev/null; then
    fail "wrote /usr/local/bin/x on a read-only root"
  fi
  [ "$(docker inspect -f '{{.State.Running}}' "$server")" = true ] || fail "the server stopped after the write attempt"
}

test_runs_as_arbitrary_non_root_user_on_owned_volumes() {
  local data keys server
  volume data-568
  data=$VOLUME_NAME
  volume keys-568
  keys=$VOLUME_NAME
  # `nocopy`: an empty volume is otherwise re-seeded from the image on every mount,
  # which resets its root to the image's 10001 owner.
  docker run --rm --user 0 --entrypoint chown -v "$data:/data:nocopy" -v "$keys:/keys:nocopy" "$IMAGE" 568:568 /data /keys
  start_server user_568 --user 568:568 --read-only --tmpfs /tmp -v "$data:/data:nocopy" -v "$keys:/keys:nocopy"
  server=$STARTED_SERVER
  wait_ready "$server"
  local mode
  mode=$(docker exec "$server" stat -c '%a %u' /keys/master.key)
  [ "$mode" = "600 568" ] || fail "master.key is '$mode', expected '600 568'"
}

test_subcommand_default_is_serve() {
  # The server tests start the image without arguments; this pins the entry point that makes that `serve`.
  local entrypoint cmd
  entrypoint=$(docker inspect -f '{{json .Config.Entrypoint}}' "$IMAGE")
  cmd=$(docker inspect -f '{{json .Config.Cmd}}' "$IMAGE")
  [ "$entrypoint" = '["stube"]' ] || fail "entry point is $entrypoint"
  [ "$cmd" = null ] || fail "default command is $cmd; \`stube\` takes no subcommand until distribution task 1.2"
  [ "$(docker inspect -f '{{.Config.User}}' "$IMAGE")" = 10001:10001 ] || fail "default user is not 10001:10001"
}

test_third_party_licenses_list_every_direct_dependency() {
  local listing missing=()
  listing=$(docker run --rm --entrypoint cat "$IMAGE" /licenses/THIRD-PARTY.txt)
  local name
  while read -r name; do
    grep -q "^$name " <<<"$listing" || missing+=("$name")
  done < <(direct_dependencies)
  [ ${#missing[@]} -eq 0 ] || fail "THIRD-PARTY.txt lacks: ${missing[*]}"
}

# Names of the registry dependencies the shipped code declares: the normal and build
# dependencies of the workspace crates in the binary and the `dependencies` of the web packages.
direct_dependencies() {
  local crate
  # The workspace crates linked into the binary, then each one's direct registry dependencies
  # (one `cargo tree` per crate: a later root that was already printed is not expanded).
  for crate in $(cd "$ROOT" && cargo tree --locked -p stube -e normal,build --prefix none --format '{p}' |
    awk '/\(\// { print $1 }' | sort -u); do
    (cd "$ROOT" && cargo tree --locked -p "$crate" -e normal,build --depth 1 --prefix none --format '{p}')
  done | grep -v ' (/' | awk 'NF { print $1 }' | sort -u
  find "$ROOT/web" "$ROOT/server" -name package.json -not -path '*/node_modules/*' -not -path '*/fixtures/*' -print0 |
    xargs -0 python3 -c '
import json, sys
for path in sys.argv[1:]:
    for name, spec in json.load(open(path)).get("dependencies", {}).items():
        if not spec.startswith("workspace:"):
            print(name)
' | sort -u
}

ALL_TESTS=(
  test_contents_have_no_node_cargo_git_or_source
  test_labels_match_release_inputs
  test_pg_dump_major_matches_pinned_database
  test_subcommand_default_is_serve
  test_third_party_licenses_list_every_direct_dependency
  test_starts_read_only_with_cap_drop_all
  test_runs_as_arbitrary_non_root_user_on_owned_volumes
  test_web_stage_failure_fails_the_build
)
if [ $# -gt 0 ]; then TESTS=("$@"); else TESTS=("${ALL_TESTS[@]}"); fi
for test in "${TESTS[@]}"; do
  echo "--- $test"
  # Keep each test fail-fast while collecting failures from the others.
  set +e
  (set -e; "$test")
  status=$?
  set -e
  if [ $status -ne 0 ]; then
    FAILED+=("$test")
    echo "FAIL $test" >&2
  fi
done
if [ ${#FAILED[@]} -gt 0 ]; then
  echo "${#FAILED[@]} of ${#TESTS[@]} image tests failed: ${FAILED[*]}" >&2
  exit 1
fi
echo "all ${#TESTS[@]} image tests passed"
