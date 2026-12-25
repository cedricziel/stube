#!/usr/bin/env bash
# A disposable server with a real backup and restore, and test pictures for an Android
# emulator, to check by hand what the Photos app does after a restore.
# Steps and expected screens: restore_rehearsal.md. Runs on macOS or Linux with Docker.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=${STUBE_REHEARSAL_DIR:-$HOME/.stube-rehearsal}
# Absolute, because the commands change directory and `down` removes it.
case $work in /*) ;; *) work=$PWD/$work ;; esac
port=${STUBE_REHEARSAL_PORT:-18123}
proxy_port=${STUBE_REHEARSAL_PROXY_PORT:-$((port + 1))}
pictures=/sdcard/Pictures

die() { echo "$*" >&2; exit 1; }
case $work in /*) ;; *) die "STUBE_REHEARSAL_DIR must be an absolute path: $work" ;; esac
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

stop_proxy() {
    test -s "$work/proxy.pid" || return 0
    kill "$(cat "$work/proxy.pid")" 2>/dev/null || true
    rm "$work/proxy.pid"
}

# Chrome on Android drops a `__Host-` cookie over plain http, so sign-in would loop: rename it on
# the way to the emulator and back on the way to the server. Test setup only.
start_proxy() {
    stop_proxy
    cat >"$work/proxy.py" <<'PY'
import socket, sys, threading

SERVER, BROWSER = b"__Host-stube", b"xxHost-stube"


# The cookie's name is only in the headers, so they are read whole before they are rewritten.
# One request per connection, so that every header block is the first on its connection.
def headers(source, data):
    while b"\r\n\r\n" not in data:
        more = source.recv(65536)
        if not more:
            raise OSError("closed within the headers")
        data += more
    head, _, rest = data.partition(b"\r\n\r\n")
    return head, rest


def forward(source, target, rest):
    target.sendall(rest)
    while data := source.recv(65536):
        target.sendall(data)
    target.shutdown(socket.SHUT_WR)


def request(device, server):
    try:
        head, rest = headers(device, b"")
        lines = [line for line in head.split(b"\r\n") if not line.lower().startswith(b"connection:")]
        lines.append(b"Connection: close")
        server.sendall(b"\r\n".join(lines).replace(BROWSER, SERVER) + b"\r\n\r\n")
        forward(device, server, rest)
    except OSError:
        pass


def response(server, device):
    try:
        rest = b""
        while True:
            head, rest = headers(server, rest)
            device.sendall(head.replace(SERVER, BROWSER) + b"\r\n\r\n")
            # An interim answer such as 100 Continue has another header block after it.
            if not head.split(b" ")[1].startswith(b"1"):
                break
        forward(server, device, rest)
    except OSError:
        pass
    device.close()
    server.close()


listener = socket.create_server(("127.0.0.1", int(sys.argv[1])))
while True:
    device = listener.accept()[0]
    try:
        server = socket.create_connection(("127.0.0.1", int(sys.argv[2])))
    except OSError:
        device.close()
        continue
    threading.Thread(target=request, args=(device, server), daemon=True).start()
    threading.Thread(target=response, args=(server, device), daemon=True).start()
PY
    nohup python3 -I "$work/proxy.py" "$proxy_port" "$port" >"$work/proxy.log" 2>&1 &
    echo $! >"$work/proxy.pid"
    sleep 1
    kill -0 "$(cat "$work/proxy.pid")" 2>/dev/null || die "the proxy did not start: $(cat "$work/proxy.log")"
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
    start_proxy
    adb reverse "tcp:$port" "tcp:$proxy_port"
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
    docker volume rm --force "${project}_data" "${project}_keys" "${project}_backup_keys" "${project}_pg" >/dev/null
    compose up -d --wait db
    compose run --rm --no-deps upgrade
    recover backup verify "/recovery/$set_name" --deep
    recover restore --from "/recovery/$set_name" --key-file /dev/stdin <offline.key
    compose up -d --wait --wait-timeout 180
    echo "Restored $set_name"
    ;;
logs)
    load
    compose logs stube
    ;;
down)
    load
    stop_proxy
    compose --profile backup down --volumes --remove-orphans
    cd /
    rm -rf "$work"
    ;;
*) die "usage: $0 up|connect|before|backup|after|delete|restore|logs|down" ;;
esac
