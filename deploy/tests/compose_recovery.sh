#!/usr/bin/env bash
# GitHub-hosted Linux image runner only. The bind mount survives project removal.
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(docker context inspect --format '{{.Endpoints.docker.Host}}')" = unix:///var/run/docker.sock
test "$(findmnt -no FSTYPE -T /dev/shm)" = tmpfs
drill=$(realpath deploy/tests/household.py)
work=$(mktemp -d)
offsite=$(mktemp -d /dev/shm/stube.XXXXXXXX)
project="recovery-$(openssl rand -hex 12)"
export COMPOSE_PROJECT_NAME=$project STUBE_DB_VOLUME_NAME="${project}_pg"
export STUBE_IMAGE=stube:ci STUBE_BACKUP_PATH="$offsite/sets"
export STUBE_PORT=18089 STUBE_SERVER__PUBLIC_URL=http://127.0.0.1:18089
cp deploy/compose/{compose*.yaml,init.sh,provision.sh,.env.example} "$work/"
cd "$work"
./init.sh
copies() { docker compose -f compose.yaml -f compose.backup.yaml --profile backup "$@"; }
recover() {
    docker compose -f compose.yaml -f compose.recovery.yaml run --rm -T --no-deps --entrypoint stube upgrade "$@"
}
cleanup() {
    copies down --volumes --remove-orphans || true
    sudo -n rm -rf -- "$offsite"
    rm -rf -- "$work"
}
trap cleanup EXIT
sudo -n install -d -o 10001 -g 10001 -m 0700 "$STUBE_BACKUP_PATH"
sudo -n touch "$STUBE_BACKUP_PATH/.stube-backup"
docker compose up -d --wait --wait-timeout 180
umask 077
mkdir data
docker compose exec -T stube cat /data/setup-token > data/setup-token
docker compose exec -T stube cat /keys/master.key > offline.key
python3 "$drill" 127.0.0.1:18089 create --compose
copies up -d --no-deps backup
wait_for_copy() {
    for _ in {1..90}; do
        if copies logs --no-log-prefix backup | grep 'verified scheduled backup'; then return 0; fi
        sleep 2
    done
    copies logs --no-log-prefix backup >&2
    return 1
}
wait_for_copy
set_name=$(sudo -n ls -1 "$STUBE_BACKUP_PATH/scheduled")
copies exec -T backup stube backup verify "/backups/scheduled/$set_name"
sudo -n mv "$STUBE_BACKUP_PATH/.stube-backup" "$STUBE_BACKUP_PATH/disconnected"
if copies exec -T backup stube backup schedule --once 2>failure; then exit 1; fi
grep -q reconnect failure
for _ in {1..45}; do
    if ! copies exec -T backup stube backup healthcheck >/dev/null 2>&1; then break; fi
    sleep 2
done
if copies exec -T backup stube backup healthcheck; then exit 1; fi
copies logs --no-log-prefix backup | grep 'reconnect the marked destination'
sudo -n mv "$STUBE_BACKUP_PATH/disconnected" "$STUBE_BACKUP_PATH/.stube-backup"
sudo -n mv "$STUBE_BACKUP_PATH/scheduled" "$STUBE_BACKUP_PATH/first-copy"
copies up -d --wait --wait-timeout 120 --no-deps --force-recreate backup
copies exec -T backup stube backup healthcheck
wait_for_copy
next_name=$(sudo -n ls -1 "$STUBE_BACKUP_PATH/scheduled")
test -n "$next_name" && test "$next_name" != "$set_name" || exit 1
set_name=$next_name
copies exec -T backup stube backup verify "/backups/scheduled/$set_name"
python3 "$drill" 127.0.0.1:18089 diverge --compose
copies down --volumes --remove-orphans
docker compose up -d --wait db
docker compose run --rm --no-deps upgrade
recover backup verify "/recovery/scheduled/$set_name" --deep
recover restore --from "/recovery/scheduled/$set_name" --key-file /dev/stdin < offline.key
docker compose up -d --wait --wait-timeout 180
docker compose exec -T stube test ! -f /data/setup-token
python3 "$drill" 127.0.0.1:18089 restored --compose
