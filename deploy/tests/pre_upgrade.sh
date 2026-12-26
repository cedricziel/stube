#!/usr/bin/env bash
# The copy before an update, and the way back with it, with two server binaries: the one
# before the update and the one after. A throwaway PostgreSQL 16 container and temporary
# folders; nothing else is touched. Run by hand, it needs `psql`, `pg_dump` and `pg_restore`
# 16 or newer on the PATH, Docker and python3:
#
#   STUBE_OLD_BIN=/path/to/older/stube STUBE_NEW_BIN=/path/to/newer/stube deploy/tests/pre_upgrade.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
old=${STUBE_OLD_BIN:?set STUBE_OLD_BIN, a server before the update}
new=${STUBE_NEW_BIN:?set STUBE_NEW_BIN, the server after it}
work=$(cd "$(mktemp -d)" && pwd -P) # a real path: the backup tool refuses symbolic links, and macOS keeps /tmp behind one
container=
pids=()
fail() { echo "pre-upgrade drill: $*" >&2; exit 1; }
cleanup() {
    for pid in ${pids[@]+"${pids[@]}"}; do kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; done
    if [ -n "$container" ]; then docker rm -fv "$container" >/dev/null 2>&1 || true; fi
    rm -rf "$work"
}
trap cleanup EXIT
free_port() { python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }

db_port=$(free_port)
port=$(free_port)
mkdir -p "$work/data" "$work/keys" "$work/dest"
printf secret >"$work/pw"
touch "$work/dest/.stube-backup"
container=$(docker run -d --rm -e POSTGRES_PASSWORD=secret -p "127.0.0.1:$db_port:5432" pgvector/pgvector:pg16)
export PGPASSWORD=secret
admin_psql() { psql -h 127.0.0.1 -p "$db_port" -U postgres -v ON_ERROR_STOP=1 -q "$@"; }
for _ in $(seq 150); do docker exec "$container" pg_isready -q -h 127.0.0.1 && break; sleep 0.2; done

# The deployment's own provisioning script, pointed at the temporary folders and the mapped port.
sed -e "s#/keys#$work/keys#g" -e "s#/backups#$work/keyb#g" \
    -e 's#:5432/stube#:%s/stube#' -e 's#"\$PGHOST" >#"$PGHOST" "$PGPORT" >#' \
    "$here/../compose/provision.sh" >"$work/provision.sh"
provision() {
    PGPORT=$db_port STUBE_OPS__DB_HOST=127.0.0.1 STUBE_OPS__ADMIN_USER=postgres \
        STUBE_OPS__ADMIN_PASSWORD_FILE=$work/pw sh "$work/provision.sh" >/dev/null
}
fresh_database() {
    admin_psql -d postgres -c "DROP DATABASE IF EXISTS stube WITH (FORCE)" -c "CREATE DATABASE stube"
    provision
}
fresh_database

ops() { # the offline commands, as the Compose `upgrade` service runs them
    env STUBE_OPS__SECRETS_DIR="${SECRETS:-$work/keys/db}" STUBE_OPS__DB_HOST=127.0.0.1 STUBE_OPS__DB_PORT=$db_port \
        STUBE_OPS__ADMIN_USER=postgres STUBE_OPS__ADMIN_PASSWORD_FILE="$work/pw" \
        STUBE_SERVER__DATA_DIR="$work/data" STUBE_SERVER__MASTER_KEY_FILE="$work/keys/master.key" \
        STUBE_SERVER__UPDATE_RECORD_FILE="$work/update.json" "$@"
}
upgrade() { SECRETS=$work/keyb/db ops "$@"; }
sets() { ls "$work/dest/pre-upgrade" 2>/dev/null | grep -v '^\.' || true; }

# Photos wants a libvips and its sandbox launcher (`cargo build -p stube-photos-sandbox`, found
# next to STUBE_NEW_BIN unless STUBE_PHOTOS_SANDBOX says where). This drill does not need previews:
# a photo is stored and listed in an album without them. Set STUBE_DRILL_VIPS to a real vips for them.
mkdir -p "$work/bin"
printf '#!/bin/sh\n[ "$1" = --version ] && echo vips-8.15.0 && exit 0\nexit 1\n' >"$work/bin/vips"
chmod +x "$work/bin/vips"

start() { # start <binary>: a server on the data and key folders
    local files=()
    # Only the newer server reads PDFs, and only it has the setting.
    if [ "$1" = "$new" ]; then files=(STUBE_MODULES__FILES__ALLOW_WEAK_SANDBOX=true); fi
    env -u STUBE_CONFIG STUBE_MODULES__PHOTOS__VIPS_PATH="${STUBE_DRILL_VIPS:-$work/bin/vips}" \
        STUBE_MODULES__PHOTOS__ALLOW_WEAK_SANDBOX=true STUBE_PHOTOS_SANDBOX="${STUBE_PHOTOS_SANDBOX:-$(dirname "$new")/stube-photos-sandbox}" \
        ${files[@]+"${files[@]}"} STUBE_SERVER__LISTEN="127.0.0.1:$port" STUBE_OBSERVABILITY__ADMIN_LISTEN="127.0.0.1:$(free_port)" \
        STUBE_SERVER__DATA_DIR="$work/data" STUBE_SERVER__MASTER_KEY_FILE="$work/keys/master.key" \
        STUBE_SERVER__PUBLIC_URL="http://127.0.0.1:$port" STUBE_DATABASE__URL="$(cat "$work/keys/db/app.url")" \
        RUST_LOG=warn "$1" >"$work/server.log" 2>&1 &
    server=$!
    pids+=("$server")
    for _ in $(seq 600); do curl -sf "http://127.0.0.1:$port/readyz" >/dev/null && return; sleep 0.2; done
    cat "$work/server.log" >&2
    fail "$1 did not become ready"
}
stop() { kill "$server" 2>/dev/null || true; wait "$server" 2>/dev/null || true; }
client() { PU_PSQL="psql -h 127.0.0.1 -p $db_port -U postgres -d stube" python3 "$here/pre_upgrade_client.py" "$@"; }

echo "== before the update: the older server, a household, files, a photo"
start "$old"
client setup "$port" "$work/state.json" "$(cat "$work/data/setup-token")"
stop

echo "== the update plan, and the copy"
out=$(upgrade "$new" upgrade --plan 2>&1) || fail "plan failed: $out"
echo "$out" | grep -q 'to be updated' || fail "the plan names nothing pending: $out"
test -z "$(sets)" || fail "the plan wrote a set"

out=$(upgrade env -u STUBE_BACKUP__DIR "$new" upgrade 2>&1) || fail "no destination must not stop the update: $out"
echo "$out" | grep -q 'runs without a copy' || fail "no destination is not said: $out"
test -z "$(sets)" || fail "a set was written without a destination"
grep -q '"outcome":"no_destination"' "$work/update.json" || fail "the record does not say no destination: $(cat "$work/update.json")"

rm "$work/dest/.stube-backup"
if out=$(upgrade env STUBE_BACKUP__DIR="$work/dest" "$new" upgrade 2>&1); then fail "a destination without its marker must stop the update"; else code=$?; fi
test "$code" = 2 || fail "exit status $code, expected 2: $out"
echo "$out" | grep -q 'before anything was changed' || fail "the stop is not clear: $out"
upgrade env STUBE_BACKUP__DIR="$work/dest" STUBE_UPGRADE__WITHOUT_COPY=true "$new" upgrade 2>&1 | grep -q 'updating without a copy' || fail "the switch does not go on"
grep -q '"outcome":"without_copy"' "$work/update.json" || fail "the record does not say without a copy: $(cat "$work/update.json")"
grep -q 'marker' "$work/update.json" || fail "the record does not say why: $(cat "$work/update.json")"
test -z "$(sets)" || fail "a set was written without a marker"
touch "$work/dest/.stube-backup"

set_path=$(upgrade env STUBE_BACKUP__DIR="$work/dest" "$new" upgrade 2>"$work/upgrade.err") || { cat "$work/upgrade.err" >&2; fail "the copy failed"; }
test -s "$set_path/database.dump" && test -s "$set_path/manifest.json" || fail "no complete set: $set_path"
test ! -d "$set_path/blobs" || fail "a copy before an update must hold no files"
grep -q '"kind":"pre-upgrade"' "$set_path/manifest.json" || fail "wrong kind"
grep -q '"outcome":"copied"' "$work/update.json" || fail "the record does not say copied: $(cat "$work/update.json")"
test ! -e "$work/update.json.tmp" || fail "a temporary record is left"
echo "set: $(du -sh "$set_path" | cut -f1)"
# A retry always copies anew; sets of the same state collapse to the newest one.
again=$(upgrade env STUBE_BACKUP__DIR="$work/dest" "$new" upgrade 2>/dev/null)
test "$again" != "$set_path" || fail "a retry made no new set"
test -d "$again" && test ! -e "$set_path" || fail "a retry left two sets of one state"
test "$(sets | wc -l | tr -d ' ')" = 1 || fail "expected one set: $(sets)"
set_path=$again
ops "$new" backup verify "$set_path" --deep >/dev/null || fail "deep verification failed"

echo "== the update: the newer server migrates, then the household goes on"
start "$new"
client change "$port" "$work/state.json"
stop
# The older server refuses the migrated database: that is why the copy matters.
env STUBE_SERVER__LISTEN="127.0.0.1:$(free_port)" STUBE_SERVER__DATA_DIR="$work/data" \
    STUBE_SERVER__MASTER_KEY_FILE="$work/keys/master.key" STUBE_SERVER__PUBLIC_URL="http://127.0.0.1:$port" \
    STUBE_DATABASE__URL="$(cat "$work/keys/db/app.url")" RUST_LOG=warn "$old" >"$work/refused.log" 2>&1 &
refused=$!
for _ in $(seq 100); do kill -0 "$refused" 2>/dev/null || break; sleep 0.3; done
if kill -0 "$refused" 2>/dev/null; then kill "$refused"; fail "the older server runs on the migrated database"; fi
grep -qi 'newer' "$work/refused.log" || fail "the older server's refusal is not clear: $(cat "$work/refused.log")"

echo "== going back: a file's content gone from the store is listed, exit status 3"
gone=$(psql -h 127.0.0.1 -p "$db_port" -U postgres -d stube -tAc "SELECT household_id || '/' || encode(hash,'hex') FROM core.blobs WHERE size = 36")
test -n "$gone" || fail "no blob of gone.txt"
hash=${gone#*/}
object=$(find "$work/data/blobs" -type f -name "$hash")
mv "$object" "$work/gone.object"
fresh_database
if out=$(ops "$new" restore --from "$set_path" --keep-files 2>&1); then fail "a restore with a missing file must exit 3"; else code=$?; fi
test "$code" = 3 || fail "exit status $code, expected 3: $out"
echo "$out" | grep -q "$hash" || fail "the missing file is not named: $out"
mv "$work/gone.object" "$object"

echo "== going back: a database-only set needs --keep-files, then restores onto the untouched files"
fresh_database
if out=$(ops "$new" restore --from "$set_path" 2>&1); then fail "restore without --keep-files must refuse"; else code=$?; fi
test "$code" = 2 || fail "exit status $code, expected 2: $out"
echo "$out" | grep -q -- '--keep-files' || fail "the refusal does not name --keep-files: $out"
# The newer tool restores; the older server then runs on what it restored.
ops "$new" restore --from "$set_path" --keep-files >/dev/null || fail "restore --keep-files failed"
start "$old"
client check "$port" "$work/state.json"
stop
echo "pre-upgrade drill: ok"
