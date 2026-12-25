#!/bin/bash
# Exercise the Compose provisioner on a private Unix socket, never an existing DB.
set -euo pipefail
work=$(mktemp -d)
trap 'pg_ctl -D "$work/db" -m immediate stop >/dev/null 2>&1 || true; rm -rf "$work"' EXIT
export STUBE_OPS__DB_HOST="$work" STUBE_OPS__ADMIN_USER=stube_admin
export STUBE_OPS__ADMIN_PASSWORD_FILE="$work/password" PGHOST="$work" PGUSER=stube_admin PGDATABASE=stube PGPORT=5432
echo synthetic >"$work/password"
initdb -D "$work/db" -U stube_admin -A trust >/dev/null
pg_ctl -D "$work/db" -o "-h '' -k $work -p 5432" -l "$work/log" start
createdb stube
mkdir "$work/keys" "$work/backups"
sed "s|/keys/|$work/keys/|g;s|/backups/|$work/backups/|g" deploy/compose/provision.sh >"$work/provision"
sh "$work/provision"
url="$work/backups/db/backup.url"
test "$(stat -c %a "$url")" = 400
cp "$url" "$work/first"
sh "$work/provision"
cmp "$url" "$work/first"
psql -v ON_ERROR_STOP=1 <<'SQL'
SET ROLE stube;
CREATE SCHEMA core;
CREATE TABLE core.items(household int);
INSERT INTO core.items VALUES (1),(2);
ALTER TABLE core.items ENABLE ROW LEVEL SECURITY;
ALTER TABLE core.items FORCE ROW LEVEL SECURITY;
SQL
test "$(psql -U stube_backup -Atc 'SELECT count(*) FROM core.items')" = 2
test "$(psql -U stube -Atc 'SELECT count(*) FROM core.items')" = 0
for statement in 'DELETE FROM core.items' 'CREATE SCHEMA other' 'SET ROLE stube'; do
    if psql -U stube_backup -c "$statement"; then exit 1; fi
done
if psql -U stube -c 'SET ROLE stube_backup'; then exit 1; fi
psql -v ON_ERROR_STOP=1 -c 'REVOKE pg_read_all_data FROM stube_backup'
old=$(psql -Atc "SELECT rolpassword FROM pg_authid WHERE rolname='stube_backup'")
psql -v ON_ERROR_STOP=1 -c 'GRANT UPDATE ON core.items TO stube_backup'
if sh "$work/provision"; then echo 'accepted writable backup role' >&2; exit 1; fi
test "$(psql -Atc "SELECT pg_has_role('stube_backup','pg_read_all_data','MEMBER')")" = f
test "$(psql -Atc "SELECT rolpassword FROM pg_authid WHERE rolname='stube_backup'")" = "$old"
psql -v ON_ERROR_STOP=1 -c 'REVOKE UPDATE ON core.items FROM stube_backup' \
   -c 'CREATE SEQUENCE core.position' -c 'GRANT UPDATE ON SEQUENCE core.position TO stube_backup'
if sh "$work/provision"; then echo 'accepted sequence write privilege' >&2; exit 1; fi
