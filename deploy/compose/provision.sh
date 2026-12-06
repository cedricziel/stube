#!/bin/sh
# Provisions the server's database role (distribution design D4) until
# `stube upgrade` does it: a login role without superuser, BYPASSRLS, CREATEROLE
# or TEMP, the vector extension, and /keys/db/app.url (mode 0400) for the server.
# Idempotent: a URL file it can parse keeps its password.
set -eu
PGPASSWORD=$(cat "$STUBE_OPS__ADMIN_PASSWORD_FILE")
export PGPASSWORD PGHOST="$STUBE_OPS__DB_HOST" PGUSER="$STUBE_OPS__ADMIN_USER" PGDATABASE=stube
url_file=/keys/db/app.url

umask 077
# ml/ holds the ML worker's token (task 13.4); the worker mounts only that subdirectory.
mkdir -p /keys/db /keys/ml
if [ -s "$url_file" ]; then
  password=$(sed -n 's|^postgres://stube:\([0-9a-f]*\)@.*|\1|p' "$url_file")
fi
fresh=
if [ -z "${password:-}" ]; then
  password=$(od -An -vtx1 -N32 /dev/urandom | tr -d ' \n')
  fresh=1
fi

# The password reaches psql through its environment, never its arguments.
STUBE_APP_PASSWORD=$password psql -v ON_ERROR_STOP=1 -q <<'SQL'
\getenv password STUBE_APP_PASSWORD
SELECT 'CREATE ROLE stube LOGIN NOSUPERUSER NOBYPASSRLS NOCREATEROLE'
  WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'stube') \gexec
ALTER ROLE stube PASSWORD :'password';
REVOKE TEMP ON DATABASE stube FROM PUBLIC;
GRANT CONNECT, CREATE ON DATABASE stube TO stube;
CREATE EXTENSION IF NOT EXISTS vector;
SQL

# A new password always replaces the file, also one this script could not parse.
if [ -n "$fresh" ]; then
  rm -f "$url_file.tmp"
  printf 'postgres://stube:%s@%s:5432/stube\n' "$password" "$PGHOST" >"$url_file.tmp"
  chmod 0400 "$url_file.tmp"
  mv "$url_file.tmp" "$url_file"
fi
echo "database role stube is ready"
