#!/usr/bin/env bash
# A real Compose update that makes its copy first, and the way back, with two images and the
# Compose files that belong to each. Synthetic data, throwaway Compose projects and volumes
# (named after this run); nothing else is touched. Run by hand, it needs Docker with Compose,
# git and python3, and the images present locally:
#
#   STUBE_NEW_IMAGE=stube:new STUBE_OLD_IMAGE=stube:old STUBE_OLD_REV=<commit of the old image> \
#       deploy/tests/compose_going_back.sh
#
# What it checks, in this order:
#   1. the new Compose files with an OLD image: `upgrade` fails and the running server is left alone
#   2. the new Compose files with a destination that is full, the way the guide updates
#      (`run --rm --no-deps upgrade` first): exit 2, the old server answers all the time and its
#      container is untouched, nothing in the database changed, no set is left behind; then plain
#      `up -d` with the same destination, which Compose answers by replacing the server's container
#      before the step fails (nothing in the data changes, the older server is started again)
#   3. the OLD Compose files with a NEW image (image-only change): the update goes on, no copy, and
#      the server records that the step did not run (and leaves that alone on a restart)
#   4. the update as the guide says (`pull`, `run --rm --no-deps upgrade`, `up -d`) with the new
#      Compose files, a destination and a changed database image (same PostgreSQL major): the old
#      server answers until `up`, one database-only copy is left, the data survives
#   5. going back as docs/operations/backup.md says: restore with the new image and --keep-files into
#      a new database volume, then the old Compose files and image
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd -P)
root=$(cd "$here/../.." && pwd -P)
new_image=${STUBE_NEW_IMAGE:?set STUBE_NEW_IMAGE, the image after the update}
old_image=${STUBE_OLD_IMAGE:?set STUBE_OLD_IMAGE, the image before it}
old_rev=${STUBE_OLD_REV:?set STUBE_OLD_REV, the commit whose deploy/compose belongs to the old image}
work=$(cd "$(mktemp -d)" && pwd -P) # a real path: the backup tool refuses symbolic links
run=gb$$
projects=()
fail() {
    echo "compose going-back: $*" >&2
    for project in ${projects[@]+"${projects[@]}"}; do
        docker ps -a --filter "label=com.docker.compose.project=$project" --format '  {{.Names}} {{.Image}} {{.Status}}' >&2 || true
    done
    exit 1
}
free_port() { python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }

cleanup() {
    [ -n "${poll_pid:-}" ] && { kill "$poll_pid" 2>/dev/null || true; }
    for project in ${projects[@]+"${projects[@]}"}; do
        for dir in "$work/new" "$work/old"; do
            (cd "$dir" 2>/dev/null && COMPOSE_PROJECT_NAME=$project docker compose down --volumes --remove-orphans >/dev/null 2>&1) || true
        done
    done
    docker rm -f "$run-holder" >/dev/null 2>&1 || true
    docker volume rm -f "$run-small" >/dev/null 2>&1 || true
    for volume in $(docker volume ls -q --filter "name=^$run" 2>/dev/null); do docker volume rm -f "$volume" >/dev/null 2>&1 || true; done
    rm -rf "$work"
}
trap cleanup EXIT

# The Compose folder of this checkout (new) and of the old revision (old), sharing one secret.
mkdir -p "$work/oldtree"
cp -R "$root/deploy/compose" "$work/new"
git -C "$root" archive "$old_rev" deploy/compose | tar -x -C "$work/oldtree"
cp -R "$work/oldtree/deploy/compose" "$work/old"
(cd "$work/new" && ./init.sh >/dev/null)
(cd "$work/old" && ./init.sh >/dev/null)
cp "$work/new/secrets/db_admin_password" "$work/old/secrets/db_admin_password"

setenv() { # setenv <dir> <KEY> <value>
    grep -v "^$2=" "$1/.env" >"$1/.env.tmp" || true
    printf '%s=%s\n' "$2" "$3" >>"$1/.env.tmp"
    mv "$1/.env.tmp" "$1/.env"
}
dc() { # dc <dir> <project> <image> docker-compose-arguments...
    local dir=$1 project=$2 image=$3
    shift 3
    (cd "$dir" && COMPOSE_PROJECT_NAME=$project STUBE_IMAGE=$image docker compose "$@")
}
configure() { # configure <project> <db volume suffix> <port>
    for dir in "$work/new" "$work/old"; do
        setenv "$dir" STUBE_SERVER__PUBLIC_URL "http://127.0.0.1:$3"
        setenv "$dir" STUBE_PORT "$3"
        setenv "$dir" STUBE_BIND 127.0.0.1
        setenv "$dir" STUBE_DB_VOLUME_NAME "$1_db_$2"
    done
}
ready() { # ready <port>
    for _ in $(seq 240); do curl -sf "http://127.0.0.1:$1/readyz" >/dev/null && return 0; sleep 0.5; done
    return 1
}
container_of() { dc "$1" "$2" "$3" ps -q stube; }
poll_start() { # poll_start <port> <file>: one line per failed readyz probe, every 0.2 s
    : >"$2"
    (while :; do curl -sf -m 2 "http://127.0.0.1:$1/readyz" >/dev/null || date +%s >>"$2"; sleep 0.2; done) &
    poll_pid=$!
}
poll_stop() { kill "$poll_pid" 2>/dev/null || true; wait "$poll_pid" 2>/dev/null || true; }
started_at() { docker inspect --format '{{.State.StartedAt}} {{.State.Status}}' "$1"; }

# The destination: a folder with its marker, for the real update.
mkdir -p "$work/dest/pre-upgrade"
touch "$work/dest/.stube-backup"
chmod 0777 "$work/dest" "$work/dest/pre-upgrade"
sets() { find "$work/dest/pre-upgrade" -mindepth 1 -maxdepth 1 -not -name '.*' -exec basename {} \; 2>/dev/null; }

#### B: experiments on a stack with an empty household: the old stack first
project_b=${run}b
projects+=("$project_b")
port_b=$(free_port)
configure "$project_b" a "$port_b"
echo "== the old stack (old Compose files, old image)"
dc "$work/old" "$project_b" "$old_image" up -d --wait >/dev/null || fail "the old stack did not start"
ready "$port_b" || fail "the old server is not ready"
server_b=$(container_of "$work/old" "$project_b" "$old_image")
before=$(started_at "$server_b")

echo "== 1. new Compose files with the old image"
if out=$(dc "$work/new" "$project_b" "$old_image" up -d 2>&1); then fail "the new Compose files with an old image must not start"; fi
echo "$out" | tail -3
upgrade_log=$(dc "$work/new" "$project_b" "$old_image" logs upgrade 2>&1 | tail -3)
grep -q "unknown argument .upgrade." <<<"$upgrade_log" || fail "the older image does not say why: $upgrade_log"
test "$(started_at "$server_b")" = "$before" || fail "the running server was touched"
curl -sf "http://127.0.0.1:$port_b/readyz" >/dev/null || fail "the running server stopped answering"

echo "== 2. a destination that is full"
docker volume create --driver local --opt type=tmpfs --opt device=tmpfs --opt o=size=64k,uid=10001,gid=10001 "$run-small" >/dev/null
docker run -d --name "$run-holder" -v "$run-small:/d" --entrypoint /bin/sh "$new_image" -c 'touch /d/.stube-backup; sleep 3600' >/dev/null
for _ in $(seq 50); do docker exec "$run-holder" test -e /d/.stube-backup && break; sleep 0.2; done
cat >"$work/new/compose.small.yaml" <<YAML
services:
  upgrade:
    environment: { STUBE_BACKUP__DIR: /destination }
    volumes: ["$run-small:/destination"]
volumes:
  $run-small: { external: true }
YAML
echo "-- 2a. as the guide updates: the step on its own first"
poll_start "$port_b" "$work/poll-b"
if out=$(COMPOSE_FILE=compose.yaml:compose.small.yaml dc "$work/new" "$project_b" "$new_image" run --rm --no-deps upgrade 2>&1); then poll_stop; fail "a full destination must stop the step"; fi
poll_stop
echo "$out" | tail -3
grep -q 'stopped before anything was changed' <<<"$out" || fail "the stop is not clear: $out"
test "$(started_at "$server_b")" = "$before" || fail "the step touched the running server"
test ! -s "$work/poll-b" || fail "the running server stopped answering during the step"
test "$(docker exec "$run-holder" ls -A /d/pre-upgrade 2>/dev/null | wc -l | tr -d ' ')" = 0 || fail "a partial set was left behind"
echo "-- 2b. plain up -d with the same destination"
if out=$(COMPOSE_FILE=compose.yaml:compose.small.yaml dc "$work/new" "$project_b" "$new_image" up -d 2>&1); then fail "a full destination must stop the update"; fi
upgrade_log=$(COMPOSE_FILE=compose.yaml:compose.small.yaml dc "$work/new" "$project_b" "$new_image" logs upgrade 2>&1 | tail -6)
echo "$upgrade_log" | tail -3
grep -q 'stopped before anything was changed' <<<"$upgrade_log" || fail "the stop is not clear: $upgrade_log"
grep -qi 'full' <<<"$upgrade_log" || fail "the cause is not named: $upgrade_log"
left=$(docker exec "$run-holder" ls -A /d/pre-upgrade 2>/dev/null | wc -l | tr -d ' ')
test "$left" = 0 || fail "a partial set was left behind: $(docker exec "$run-holder" ls -A /d/pre-upgrade)"
# Nothing was changed: the database is where it was. Compose has replaced the server's container
# before the step failed (it does when the image changes), so the older server is started again.
files_version() { dc "$work/old" "$project_b" "$old_image" exec -T db psql -U stube_admin -d stube -tAc "SELECT max(version) FROM core.schema_migrations WHERE source = 'm_files'"; }
test "$(files_version)" = 12 || fail "the database was changed: m_files at $(files_version)"
docker rm -f "$run-holder" >/dev/null

dc "$work/old" "$project_b" "$old_image" up -d --wait >/dev/null || fail "the older server did not start again"
ready "$port_b" || fail "the older server is not ready again"

echo "== 3. old Compose files with the new image: the update goes on, without a copy"
dc "$work/old" "$project_b" "$new_image" up -d --wait >/dev/null || fail "an image-only update did not start"
ready "$port_b" || fail "the new server is not ready on the old Compose files"
test "$(sets | wc -l | tr -d ' ')" = 0 || fail "an image-only update made a copy"
# The step did not run for this update, so the server says so (and a restart leaves that as it is).
record=$(dc "$work/old" "$project_b" "$new_image" exec -T stube cat /keys/update.json) || fail "the server left no record of an update without the step"
grep -q '"outcome":"no_step"' <<<"$record" || fail "the record does not say that the step did not run: $record"
dc "$work/old" "$project_b" "$new_image" restart stube >/dev/null
ready "$port_b" || fail "the server did not come back after a restart"
test "$(dc "$work/old" "$project_b" "$new_image" exec -T stube cat /keys/update.json)" = "$record" || fail "a restart changed the record"
dc "$work/old" "$project_b" "$new_image" down --volumes >/dev/null

#### A: the real update and the way back
project_a=${run}a
projects+=("$project_a")
port_a=$(free_port)
configure "$project_a" a "$port_a"
state="$work/state.json"
psql_a() { echo "docker compose --project-directory $work/old -p $project_a exec -T db psql -U stube_admin -d stube"; }
client() { STUBE_IMAGE=$old_image PU_PSQL="$(psql_a)" python3 "$here/pre_upgrade_client.py" "$@"; }

echo "== the old stack with a household: files, a photo, an album"
dc "$work/old" "$project_a" "$old_image" up -d --wait >/dev/null || fail "the old stack did not start"
ready "$port_a" || fail "the old server is not ready"
token=$(dc "$work/old" "$project_a" "$old_image" exec -T stube cat /data/setup-token)
client setup "$port_a" "$state" "$token"

echo "== 4. the update as the guide says: the step on its own, then up -d (the database image changes too)"
setenv "$work/new" STUBE_BACKUP_PATH "$work/dest"
setenv "$work/new" COMPOSE_FILE compose.yaml:compose.backup.yaml
# Same PostgreSQL major, a different image reference: Compose sees a changed database service.
setenv "$work/new" STUBE_DB_IMAGE pgvector/pgvector:0.8.7-pg19-trixie
db_before=$(dc "$work/old" "$project_a" "$old_image" ps -q db)
poll_start "$port_a" "$work/poll-a"
dc "$work/new" "$project_a" "$new_image" run --rm --no-deps upgrade >/dev/null 2>"$work/run.err" || { poll_stop; fail "the step on its own failed: $(tail -5 "$work/run.err")"; }
test ! -s "$work/poll-a" || { poll_stop; fail "the old server stopped answering during the step"; }
first_set=$(sets)
test "$(echo "$first_set" | wc -l | tr -d ' ')" = 1 || { poll_stop; fail "expected one set after the step, found: $first_set"; }
dc "$work/new" "$project_a" "$new_image" up -d --wait >/dev/null || { poll_stop; fail "the update did not start: $(dc "$work/new" "$project_a" "$new_image" logs upgrade 2>&1 | tail -5)"; }
ready "$port_a" || { poll_stop; fail "the new server is not ready"; }
poll_stop
echo "server was unreachable for about $(awk 'END {printf "%.0f", NR * 0.3}' "$work/poll-a") s during up"
test "$(dc "$work/new" "$project_a" "$new_image" ps -q db)" != "$db_before" || fail "the database container was not replaced: the changed image did not take effect"
set_name=$(sets)
test "$(echo "$set_name" | wc -l | tr -d ' ')" = 1 || fail "expected one pre-upgrade set after up, found: $set_name"
echo "set after the step: $first_set; after up: $set_name"
test -s "$work/dest/pre-upgrade/$set_name/database.dump" || fail "no complete set"
grep -q '"kind":"pre-upgrade"' "$work/dest/pre-upgrade/$set_name/manifest.json" || fail "wrong kind"
test ! -d "$work/dest/pre-upgrade/$set_name/blobs" || fail "the copy holds files"
grep -q '"outcome":"copied"' <<<"$(dc "$work/new" "$project_a" "$new_image" exec -T stube cat /keys/update.json)" || fail "the update left no record of its copy"
# A step that ran for this update is not taken for a missing one, also not after a restart.
record_a=$(dc "$work/new" "$project_a" "$new_image" exec -T stube cat /keys/update.json)
dc "$work/new" "$project_a" "$new_image" restart stube >/dev/null
ready "$port_a" || fail "the server did not come back after a restart"
test "$(dc "$work/new" "$project_a" "$new_image" exec -T stube cat /keys/update.json)" = "$record_a" || fail "a restart changed the record of the step"
echo "set $set_name: $(du -sh "$work/dest/pre-upgrade/$set_name" | cut -f1)"
STUBE_IMAGE=$new_image client change "$port_a" "$state"

echo "== 5. going back, as docs/operations/backup.md says"
dc "$work/new" "$project_a" "$new_image" down >/dev/null
setenv "$work/new" STUBE_DB_VOLUME_NAME "${project_a}_db_b"
setenv "$work/old" STUBE_DB_VOLUME_NAME "${project_a}_db_b"
dc "$work/new" "$project_a" "$new_image" up -d --wait db >/dev/null
dc "$work/new" "$project_a" "$new_image" run --rm --no-deps upgrade >/dev/null || fail "provisioning the new database failed"
recover() { dc "$work/new" "$project_a" "$new_image" -f compose.yaml -f compose.recovery.yaml run --rm -T --no-deps --entrypoint stube upgrade "$@"; }
recover backup verify "/recovery/pre-upgrade/$set_name" --deep >/dev/null || fail "deep verification failed"
if out=$(recover restore --from "/recovery/pre-upgrade/$set_name" 2>&1); then fail "a database-only set restored without --keep-files"; fi
grep -q -- '--keep-files' <<<"$out" || fail "the refusal does not name the flag: $out"
recover restore --from "/recovery/pre-upgrade/$set_name" --keep-files || fail "restore --keep-files failed"
dc "$work/new" "$project_a" "$new_image" down >/dev/null
dc "$work/old" "$project_a" "$old_image" up -d --wait >/dev/null || fail "the older version did not start on the restored database"
ready "$port_a" || fail "the older server is not ready"
client check "$port_a" "$state"
echo "compose going-back: ok"
