#!/bin/bash
# Disposable local cluster. No external database, Docker project or real keys.
set -euo pipefail
umask 077
bin=$(realpath "${1:-target/debug/stube}")
household=$(realpath deploy/tests/household.py)
work=$(mktemp -d)
pid=
cleanup() {
    if [ -n "$pid" ]; then kill "$pid" || true; wait "$pid" || true; fi
    pg_ctl -D "$work/db" -m immediate stop >/dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT
port() { python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])'; }
export PGHOST=127.0.0.1 PGPORT=$(port) PGUSER=stube_admin PGDATABASE=stube
export STUBE_OPS__DB_HOST=$PGHOST STUBE_OPS__ADMIN_USER=$PGUSER
export STUBE_OPS__DB_PORT=$PGPORT
export STUBE_OPS__ADMIN_PASSWORD_FILE="$work/password"
export STUBE_OPS__SECRETS_DIR="$work/reader/db" STUBE_BACKUP__DIR="$work/offsite"
export STUBE_SERVER__DATA_DIR="$work/data"
mkdir -m 700 "$work"/{reader,keys,offsite}
openssl rand -hex 32 >"$work/password"
export PGPASSWORD=$(cat "$work/password")
initdb -D "$work/db" -U stube_admin --auth-host=scram-sha-256 --auth-local=trust --pwfile="$work/password" >/dev/null
pg_ctl -D "$work/db" -o "-h 127.0.0.1 -k $work -p $PGPORT" -l "$work/log" start
createdb stube
sed "s|/keys/|$work/keys/|g;s|/backups/|$work/reader/|g;s|:5432/|:$PGPORT/|g" deploy/compose/provision.sh >"$work/provision"
sh "$work/provision"
url="$work/keys/db/app.url"
cp "$url" "$work/reader/db/bad"
mv "$work/reader/db/backup.url" "$work/good"
mv "$work/reader/db/bad" "$work/reader/db/backup.url"
status=0
"$bin" backup create --with-blobs 2>"$work/error" || status=$?
test "$status" = 2 && grep -q BYPASSRLS "$work/error" || exit 1
mv "$work/good" "$work/reader/db/backup.url"
cd "$work"
addr=127.0.0.1:$(port)
start() {
    env -u STUBE_OPS__SECRETS_DIR -u STUBE_BACKUP__DIR -u STUBE_OPS__ADMIN_PASSWORD_FILE \
        -u STUBE_OPS__ADMIN_USER -u STUBE_OPS__DB_PORT -u STUBE_OPS__DB_HOST -u PGPASSWORD -u STUBE_CONFIG \
        STUBE_SERVER__LISTEN="$addr" STUBE_SERVER__PUBLIC_URL="http://$addr" \
        STUBE_SERVER__MASTER_KEY_FILE="$work/keys/master.key" STUBE_DATABASE__URL_FILE="$url" \
        STUBE_OBSERVABILITY__ADMIN_ENABLED=false "$bin" >server.log 2>&1 &
    pid=$!
    for _ in {1..300}; do
        if curl -sf "http://$addr/readyz" >/dev/null; then return; fi
        kill -0 "$pid" || break
        sleep 0.1
    done
    echo 'Stube failed to start' >&2
    exit 1
}
start
python3 "$household" "$addr" create
house=0190aa00-0000-7000-8000-000000000001
hash=af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262
psql -v ON_ERROR_STOP=1 -c "INSERT INTO core.blobs(household_id,hash,size,sha256,state)
    VALUES ('$house',decode('$hash','hex'),0,sha256(''::bytea),'present')"
status=0
"$bin" backup create --with-blobs || status=$?
test "$status" = 3
# A run that fails, as on a full destination, leaves nothing of its own behind.
test -z "$(ls -A offsite/manual)"
mkdir -p "data/blobs/v1/$house/af/13"
touch "data/blobs/v1/$house/af/13/$hash"
set_path=$("$bin" backup create --with-blobs)
test -f "$set_path/blobs/v1/$house/af/13/$hash"
test ! -e "$set_path/master.key"
test "$(stat -c %a "$set_path")" = 700
test -z "$(find "$set_path" -type f ! -perm 600)"
pg_restore --list "$set_path/database.dump" >toc
grep -q 'TABLE DATA core blobs' toc
grep -q 'TABLE DATA m_files ' toc
grep -q 'TABLE DATA m_photos ' toc
# A server with trigram support carries its near-title index in the dump.
grep -q 'INDEX core search_documents_title_trgm' toc
# A backup from before the near-title index, with no extension in its database; it is
# verified with the other sets below.
psql -v ON_ERROR_STOP=1 -c "DROP EXTENSION pg_trgm CASCADE"
old_set=$("$bin" backup create --with-blobs)
! pg_restore --list "$old_set/database.dump" | grep -q search_documents_title_trgm
psql -v ON_ERROR_STOP=1 -c "SET search_path = core, public" -c "SELECT core.search_ensure_trigram()"
mv data/blobs/v1/README.txt readme
ln -s "$work/reader/db/backup.url" data/blobs/v1/README.txt
sets=$(ls offsite/manual)
status=0
"$bin" backup create --with-blobs || status=$?
test "$status" = 3
test "$(ls offsite/manual)" = "$sets"
if grep -R -F -q -f "$work/reader/db/backup.url" offsite; then exit 1; fi
mv -f readme data/blobs/v1/README.txt
reject() {
    local expected=$1 status=0
    shift
    "$@" || status=$?
    test "$status" = "$expected"
}
trigram_index() { psql -Atc "SELECT count(*) FROM pg_indexes WHERE indexname = 'search_documents_title_trgm'"; }
trigram_extension() { psql -Atc "SELECT count(*) FROM pg_extension WHERE extname = 'pg_trgm'"; }
# A successful dump process can still produce an unreadable archive.
last_good() { psql -Atc "SELECT last_success_at FROM core.backup_status"; }
good=$(last_good)
test -n "$good"
mkdir broken
printf '#!/bin/sh\nprintf invalid\n' >broken/pg_dump
chmod 700 broken/pg_dump
PATH="$work/broken:$PATH" reject 3 "$bin" backup create --with-blobs
test "$(ls offsite/manual)" = "$sets"
test "$(last_good)" = "$good"
test "$(psql -Atc 'SELECT last_outcome FROM core.backup_status')" = failed
# A set from a newer server: its database records a migration this one does not have.
psql -v ON_ERROR_STOP=1 -c "INSERT INTO core.schema_migrations(source,version,name,checksum)
    VALUES ('core/db',999,'from_a_newer_server',sha256(''::bytea))"
newer_set=$("$bin" backup create --with-blobs)
psql -v ON_ERROR_STOP=1 -c "DELETE FROM core.schema_migrations WHERE version=999"
"$bin" backup verify "$set_path"
mv "$set_path/blobs" saved
reject 3 "$bin" backup verify "$set_path" 2>error
grep -q "$set_path/blobs/v1/" error
mv saved "$set_path/blobs"
cp "$set_path/database.dump" good.dump
printf X >>"$set_path/database.dump"
reject 3 "$bin" backup verify "$set_path" 2>error
grep -q 'database.dump' error
mv good.dump "$set_path/database.dump"
touch offsite/.stube-backup
good=$(last_good)
pg_ctl -D "$work/db" -m fast stop
reject 1 "$bin" backup schedule --once 2>unrecorded
grep -q 'could not record' unrecorded
grep -q 'database operation failed' unrecorded
pg_ctl -D "$work/db" -o "-h 127.0.0.1 -k $work -p $PGPORT" -l "$work/log" start
test "$(last_good)" = "$good"
test "$(psql -Atc 'SELECT last_outcome FROM core.backup_status')" = ok
rm offsite/.stube-backup
reject 1 "$bin" backup schedule --once 2>failure
grep -q 'reconnect' failure
touch offsite/.stube-backup
"$bin" backup schedule --once
set_path=$(realpath offsite/scheduled/*)
test -f "$set_path/manifest.json"
# The backup login records how a run went, through its one function.
recorded() { psql -Atc "SELECT last_outcome, last_success_at IS NOT NULL FROM core.backup_status"; }
test "$(recorded)" = 'ok|t'
"$bin" backup schedule --once
test "$(find offsite/scheduled -name manifest.json | wc -l)" = 1
mv offsite disconnected
mkdir offsite
reject 1 "$bin" backup schedule --once
test -z "$(ls -A offsite)"
test "$(recorded)" = 'failed|t'
rmdir offsite
mv disconnected offsite
export STUBE_OPS__SECRETS_DIR="$work/keys/db"
PATH="$work" reject 1 "$bin" backup verify "$set_path"
STUBE_OPS__DB_HOST=wrong reject 2 "$bin" backup verify "$set_path" --deep 2>error
grep -q 'provisioning' error
ln -s "$(command -v pg_restore)" real-restore
mkdir check-client
cat >check-client/pg_restore <<'CHECK'
#!/bin/sh
if [ "$1" = --no-owner ]; then
    case "$PGUSER" in stube_drill_*) ;; *) exit 1 ;; esac
    test "$PGUSER" = "$PGDATABASE" || exit 1
    if [ -f delay-restore ]; then
        sleep 3
    else
        test "$(psql -XAtc "SELECT EXISTS (SELECT FROM pg_locks
        WHERE locktype='advisory' AND granted AND database=(SELECT oid FROM pg_database WHERE datname='stube')
        AND objid = (hashtextextended(current_database(), 0) & 4294967295)::oid)")" = t || exit 1
    fi
fi
exec ./real-restore "$@"
CHECK
chmod +x check-client/pg_restore
original_path=$PATH
export PATH="$PWD/check-client:$PATH"
"$bin" backup verify "$set_path" --deep
test "$(psql -Atc "SELECT count(*) FROM pg_roles WHERE rolname LIKE 'stube_drill_%'")" = 0
"$bin" backup verify "$old_set" --deep
test "$(psql -Atc "SELECT count(*) FROM pg_roles WHERE rolname LIKE 'stube_drill_%'")" = 0
cp "$set_path/manifest.json" good.json
python3 - "$set_path/manifest.json" <<'PY'
import json, sys
path = sys.argv[1]
manifest = json.load(open(path))
manifest['rows']['core.blobs'] += 1
with open(path, 'w') as f:
    json.dump(manifest, f)
PY
psql -v ON_ERROR_STOP=1 -c "ALTER ROLE stube_admin SET idle_session_timeout = '2s'"
touch delay-restore
reject 3 "$bin" backup verify "$set_path" --deep
test "$(psql -Atc "SELECT count(*) FROM pg_database WHERE datname LIKE 'stube_drill_%'")" = 0
test "$(psql -Atc "SELECT count(*) FROM pg_roles WHERE rolname LIKE 'stube_drill_%'")" = 0
export PATH=$original_path
psql -v ON_ERROR_STOP=1 -c "ALTER ROLE stube_admin RESET idle_session_timeout"
mv good.json "$set_path/manifest.json"
export STUBE_SERVER__MASTER_KEY_FILE="$work/keys/master.key"
restore() { "$bin" restore --from "$set_path" "$@"; }
reject 2 restore
python3 "$household" "$addr" diverge
kill "$pid"; wait "$pid"; pid=
reject 2 restore
cp keys/master.key offline.key
pg_ctl -D db -m fast stop
rm -rf db data keys reader
mkdir -m 700 keys reader
initdb -D "$work/db" -U stube_admin --auth-host=scram-sha-256 --auth-local=trust --pwfile="$work/password" >/dev/null
pg_ctl -D "$work/db" -o "-h 127.0.0.1 -k $work -p $PGPORT" -l "$work/log" start
createdb stube
sh provision
reject 2 restore
printf '1:%s\n' "$(openssl rand -base64 32)" >foreign.key
reject 2 restore --key-file foreign.key
cp "$set_path/database.dump" good.dump
printf X >>"$set_path/database.dump"
reject 3 restore --key-file offline.key
mv good.dump "$set_path/database.dump"
reject 2 "$bin" restore --from "$newer_set" --key-file offline.key 2>error
grep -q 'newer build of Stube than this server' error
test ! -e data/blobs
test ! -e keys/master.key
test "$(psql -Atc "SELECT count(*) FROM pg_namespace WHERE nspname='core'")" = 0
restore --key-file offline.key
test "$(stat -c %a keys/master.key)" = 600
cmp offline.key keys/master.key
test -f "data/blobs/v1/$house/af/13/$hash"
# The restored record was of the old server, so it is gone, and the grant is back.
test "$(psql -Atc "SELECT count(*) FROM core.backup_status")" = 0
grants="SELECT has_function_privilege('stube_backup', f, 'EXECUTE'),
    has_function_privilege('public', f, 'EXECUTE')
    FROM (VALUES ('core.record_backup_outcome(text)')) AS v(f)"
test "$(psql -Atc "$grants")" = 't|f'
# The same command again, as after a try that got as far as writing the key.
reject 2 restore --key-file offline.key 2>error
grep -q 'already holds data' error
cmp offline.key keys/master.key
# The restore leaves the near-title index out and needs no extension; the next start builds both.
test "$(trigram_index)" = 0
test "$(trigram_extension)" = 0
start
python3 "$household" "$addr" restored
test ! -f data/setup-token
test "$(trigram_index)" = 1
test "$(trigram_extension)" = 1
# Where the extension cannot be created, the server still starts and finds titles by their words.
kill "$pid"; wait "$pid"; pid=
psql -v ON_ERROR_STOP=1 -c "DROP EXTENSION pg_trgm CASCADE" \
    -c "CREATE FUNCTION public.deny_extension() RETURNS event_trigger LANGUAGE plpgsql AS \$\$
        BEGIN RAISE EXCEPTION 'extensions are not allowed here' USING ERRCODE = 'insufficient_privilege'; END \$\$" \
    -c "CREATE EVENT TRIGGER deny_extension ON ddl_command_start WHEN TAG IN ('CREATE EXTENSION')
        EXECUTE FUNCTION public.deny_extension()"
start
test "$(trigram_index)" = 0
test "$(trigram_extension)" = 0
grep -q 'near-title search is off' server.log
# Once the extension is allowed again the next start brings near titles back by itself.
kill "$pid"; wait "$pid"; pid=
psql -v ON_ERROR_STOP=1 -c "DROP EVENT TRIGGER deny_extension"
start
test "$(trigram_index)" = 1
echo 'clean replacement ready'
