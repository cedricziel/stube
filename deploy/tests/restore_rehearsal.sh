#!/usr/bin/env bash
# A disposable server with a real backup and restore, and test pictures for an Android
# emulator, to check by hand what the Photos app does after a restore.
# Steps and expected screens: restore_rehearsal.md. Runs on macOS or Linux with Docker.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=${STUBE_REHEARSAL_DIR:-$HOME/.stube-rehearsal}
port=${STUBE_REHEARSAL_PORT:-18123}
pictures=/sdcard/Pictures

die() { echo "$*" >&2; exit 1; }
created() { test -f "$work/project" || die "no rehearsal in $work: run 'up' first"; }

# Every value Compose reads, so that a developer's own .env or shell cannot point it elsewhere.
load() {
    created
    project=$(cat "$work/project")
    export COMPOSE_PROJECT_NAME=$project STUBE_DB_VOLUME_NAME="${project}_pg"
    export STUBE_IMAGE
    STUBE_IMAGE=$(cat "$work/image")
    export STUBE_BIND=127.0.0.1 STUBE_PORT=$port COMPOSE_PROFILES=
    export STUBE_SERVER__PUBLIC_URL="http://127.0.0.1:$port"
    cd "$work"
}
compose() { docker compose -f compose.yaml "$@"; }
backup() { compose --profile backup run --rm -T --no-deps backup backup "$@"; }
recover() {
    compose -f compose.restore.yaml run --rm -T --no-deps --entrypoint stube upgrade "$@"
}

up() {
    test ! -e "$work" || die "$work exists: run 'down' first"
    : "${STUBE_IMAGE:?set STUBE_IMAGE, for example ghcr.io/cedricziel/stube:sha-<commit of main>}"
    mkdir -p "$work/pictures"
    cp "$here"/../compose/{compose.yaml,init.sh,provision.sh,.env.example} "$work/"
    echo "rehearsal-$(od -An -vtx1 -N6 /dev/urandom | tr -d ' \n')" >"$work/project"
    echo "$STUBE_IMAGE" >"$work/image"
    cat >"$work/compose.restore.yaml" <<'YAML'
services:
  upgrade:
    volumes:
      - data:/data
      - backups:/recovery:ro
YAML
    make_pictures
    load
    ./init.sh >/dev/null
    compose up -d --wait --wait-timeout 180
    echo
    echo "Server: http://127.0.0.1:$port"
    echo "Create the household: http://127.0.0.1:$port/setup?token=$(compose exec -T stube cat /data/setup-token)"
}

# Small pictures that all differ, so that none is taken for another.
make_pictures() {
    python3 - "$work/pictures" <<'PY'
import os, struct, sys, zlib

def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

names = ["before-loose", "before-join", "before-album", "after-loose", "after-album", "after-join", "after-delete"]
for name in names:
    colour, size = os.urandom(3), 480
    rows = b"".join(
        b"\0" + (colour if (y // 60) % 2 else bytes(255 - c for c in colour)) * size for y in range(size)
    )
    head = struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0)
    with open(os.path.join(sys.argv[1], name + ".png"), "wb") as out:
        out.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
PY
}

# push <picture> <folder under Pictures, or empty>
push() {
    local folder=$pictures${2:+/$2}
    adb shell mkdir -p "$folder"
    adb push "$work/pictures/$1.png" "$folder/$1.png" >/dev/null
    adb shell content call --uri content://media --method scan_file --arg "$folder/$1.png" >/dev/null
}

case ${1:-} in
up) up ;;
connect)
    created
    adb reverse "tcp:$port" "tcp:$port"
    ;;
before)
    created
    push before-loose ""
    push before-join ""
    push before-album RehearsalOld
    ;;
backup)
    load
    set_path=$(backup create --with-blobs | tail -n1 | tr -d '\r')
    backup verify "$set_path"
    echo "${set_path#/backups/}" >set-name
    compose exec -T stube cat /keys/master.key >offline.key
    echo "Backed up: $set_path"
    ;;
after)
    created
    push after-loose ""
    push after-album RehearsalNew
    push after-join RehearsalOld
    push after-delete ""
    # An older photo joins the older album only now.
    adb shell mv "$pictures/before-join.png" "$pictures/RehearsalOld/before-join.png"
    for file in "$pictures/before-join.png" "$pictures/RehearsalOld/before-join.png"; do
        adb shell content call --uri content://media --method scan_file --arg "$file" >/dev/null
    done
    ;;
delete)
    created
    adb shell rm "$pictures/after-delete.png"
    adb shell content call --uri content://media --method scan_file --arg "$pictures/after-delete.png" >/dev/null
    ;;
restore)
    load
    test -s set-name && test -s offline.key || die "run 'backup' first"
    set_name=$(cat set-name)
    compose down
    # A replacement host: nothing is left but the backup and the key kept apart.
    docker volume rm "${project}_data" "${project}_keys" "${project}_backup_keys" "${project}_pg" >/dev/null
    compose up -d --wait db
    compose run --rm --no-deps upgrade
    recover backup verify "/recovery/$set_name" --deep
    recover restore --from "/recovery/$set_name" --key-file /dev/stdin <offline.key
    compose up -d --wait --wait-timeout 180
    echo "Restored $set_name"
    ;;
down)
    load
    compose --profile backup down --volumes --remove-orphans
    cd /
    rm -rf "$work"
    ;;
*) die "usage: $0 up|connect|before|backup|after|delete|restore|down" ;;
esac
