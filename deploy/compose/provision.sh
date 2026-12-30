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
# ml/ holds the photo worker's token; the worker mounts only that subdirectory.
mkdir -p /keys/db /keys/ml
token_file=/keys/ml/token
if [ ! -f "$token_file" ] || [ "$(wc -c <"$token_file")" -lt 32 ]; then
  od -An -vtx1 -N32 /dev/urandom | tr -d ' \n' >"$token_file.tmp"
  chmod 0400 "$token_file.tmp"
  mv -f "$token_file.tmp" "$token_file"
fi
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

# This separate volume is /keys in the scheduler. Never expose the application
# URL or master key there, or give the server the cross-household reader.
mkdir -p /backups/db
reader=/backups/db/backup.url
secret=
if [ -s "$reader" ]; then
  secret=$(sed -n 's|^postgres://stube_backup:\([0-9a-f]\{64\}\)@.*|\1|p' "$reader")
fi
if [ -z "$secret" ]; then
  secret=$(od -An -vtx1 -N32 /dev/urandom | tr -d ' \n')
fi
STUBE_READER_PASSWORD=$secret psql -v ON_ERROR_STOP=1 -q <<'SQL'
\getenv reader_password STUBE_READER_PASSWORD
BEGIN;
SELECT 'CREATE ROLE stube_backup LOGIN NOSUPERUSER BYPASSRLS NOCREATEDB NOCREATEROLE'
  WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'stube_backup') \gexec
ALTER ROLE stube_backup PASSWORD :'reader_password';
ALTER ROLE stube_backup SET idle_in_transaction_session_timeout = 0;
GRANT pg_read_all_data TO stube_backup;
REVOKE ALL ON DATABASE stube FROM stube_backup;
GRANT CONNECT ON DATABASE stube TO stube_backup;
-- The one thing it may change: how the last backup went. Before the server's migration
-- adds the function, that migration grants it.
DO $$
BEGIN
  IF to_regprocedure('core.record_backup_outcome(text)') IS NOT NULL THEN
    REVOKE ALL ON FUNCTION core.record_backup_outcome(text) FROM PUBLIC;
    GRANT EXECUTE ON FUNCTION core.record_backup_outcome(text) TO stube_backup;
  END IF;
END $$;
DO $$
BEGIN
  IF EXISTS (SELECT FROM pg_roles WHERE rolname='stube_backup' AND
      (rolsuper OR NOT rolbypassrls OR rolcreaterole OR rolcreatedb OR rolreplication))
    OR EXISTS (SELECT FROM pg_roles WHERE rolname NOT IN ('stube_backup','pg_read_all_data')
               AND pg_has_role('stube_backup',oid,'MEMBER'))
    OR has_database_privilege('stube_backup',current_database(),'CREATE,TEMP')
    OR EXISTS (SELECT FROM pg_namespace WHERE has_schema_privilege('stube_backup',oid,'CREATE'))
    OR EXISTS (SELECT FROM pg_class WHERE CASE WHEN relkind='S' THEN has_sequence_privilege('stube_backup',oid,'UPDATE,USAGE') ELSE false END)
    OR EXISTS (SELECT FROM pg_class WHERE relnamespace <> 'pg_catalog'::regnamespace AND relkind IN ('r','p','v','f') AND
       (has_table_privilege('stube_backup',oid,'INSERT,UPDATE,DELETE,TRUNCATE,TRIGGER')
        OR has_any_column_privilege('stube_backup',oid,'INSERT,UPDATE')))
  THEN RAISE EXCEPTION 'stube_backup must be a read-only BYPASSRLS role';
  END IF;
END $$;
COMMIT;
SQL
rm -f "$reader.tmp"
printf 'postgres://stube_backup:%s@%s:5432/stube\n' "$secret" "$PGHOST" >"$reader.tmp"
chmod 0400 "$reader.tmp"
mv "$reader.tmp" "$reader"
