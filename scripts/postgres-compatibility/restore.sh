#!/usr/bin/env bash
set -euo pipefail

compat_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
compat_target_dir="${CARGO_TARGET_DIR:-$compat_root/target}"
compat_binary="${STUBE_BINARY:-$compat_target_dir/debug/stube}"
compat_target_image="pgvector/pgvector:0.8.7-pg19-trixie@sha256:ace863afa68a13560603dc7366fad0adb4f5ddd0a21c8f06418195f32e03fa08"
# Keep PostgreSQL 17 as the historical source for the live major-version restore path.
compat_source_image="pgvector/pgvector:0.8.7-pg17-trixie@sha256:89947206f52eac3a9df9b663df7e76987cbdc623be6576b3a524953d568700d7"
compat_app_role="stube_compat_app"
compat_database="stube_compat"
compat_household_one="10000000-0000-7000-8000-000000000001"
compat_household_two="20000000-0000-7000-8000-000000000002"

if [[ ! -x "$compat_binary" ]]; then
  echo "build Stube first or set STUBE_BINARY to its executable path" >&2
  exit 2
fi

compat_binary="$(cd "$(dirname "$compat_binary")" && pwd)/$(basename "$compat_binary")"

if ! command -v docker >/dev/null || ! command -v curl >/dev/null; then
  echo "the PostgreSQL compatibility check needs Docker and curl" >&2
  exit 2
fi

compat_docker_context="${DOCKER_CONTEXT:-$(docker context show)}"
if [[ -n "${DOCKER_CONTEXT:-}" ]]; then
  compat_docker_endpoint=$(docker context inspect "$compat_docker_context" --format '{{(index .Endpoints "docker").Host}}')
elif [[ -n "${DOCKER_HOST:-}" ]]; then
  compat_docker_endpoint="$DOCKER_HOST"
else
  compat_docker_endpoint=$(docker context inspect "$compat_docker_context" --format '{{(index .Endpoints "docker").Host}}')
fi
case "$compat_docker_endpoint" in
  unix://*|npipe://*) ;;
  *) echo "refusing non-local Docker endpoint" >&2; exit 2 ;;
esac

compat_run_id="stube-pgcompat-$(python3 -c 'import uuid; print(uuid.uuid4().hex)')"
compat_network_name="$compat_run_id-net"
compat_source_name="$compat_run_id-pg17"
compat_target_name="$compat_run_id-pg19"
compat_work_dir=$(mktemp -d)
chmod 700 "$compat_work_dir"
compat_source_container_id=""
compat_target_container_id=""
compat_server_pid=""
compat_cleanup() {
  compat_exit_status=$?
  trap - EXIT INT TERM
  if [[ -n "$compat_server_pid" ]]; then
    kill "$compat_server_pid" 2>/dev/null || true
    wait "$compat_server_pid" 2>/dev/null || true
  fi
  local compat_cleanup_failed=0
  local compat_filter="label=dev.stube.postgres-compatibility=$compat_run_id"
  local compat_ids compat_id
  if compat_ids=$(docker ps -aq --filter "$compat_filter"); then
    for compat_id in $compat_ids; do
      docker rm -fv "$compat_id" >/dev/null || compat_cleanup_failed=1
    done
  else
    compat_cleanup_failed=1
  fi
  if compat_ids=$(docker network ls -q --filter "$compat_filter"); then
    for compat_id in $compat_ids; do
      docker network rm "$compat_id" >/dev/null || compat_cleanup_failed=1
    done
  else
    compat_cleanup_failed=1
  fi
  if ! compat_ids=$(docker ps -aq --filter "$compat_filter") || [[ -n "$compat_ids" ]]; then
    compat_cleanup_failed=1
  fi
  if ! compat_ids=$(docker network ls -q --filter "$compat_filter") || [[ -n "$compat_ids" ]]; then
    compat_cleanup_failed=1
  fi
  rm -rf "$compat_work_dir" || compat_cleanup_failed=1
  if [[ "$compat_cleanup_failed" == 0 ]]; then
    echo "postgres compatibility cleanup: ok"
  else
    echo "postgres compatibility cleanup: failed for run $compat_run_id" >&2
    [[ "$compat_exit_status" != 0 ]] || compat_exit_status=1
  fi
  exit "$compat_exit_status"
}
trap compat_cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

compat_free_port() {
  python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'
}

compat_wait_database() {
  local compat_container_id="$1"
  for _ in $(seq 1 150); do
    if docker exec "$compat_container_id" pg_isready -q -h 127.0.0.1 -U postgres -d postgres; then
      return 0
    fi
    sleep 0.2
  done
  echo "PostgreSQL container did not become ready" >&2
  return 1
}

compat_wait_ready() {
  local compat_url="$1"
  local compat_pid="$2"
  local compat_log="$3"
  for _ in $(seq 1 300); do
    if curl -fsS "$compat_url/readyz" 2>/dev/null | grep -q '"status":"ready"'; then
      return 0
    fi
    if ! kill -0 "$compat_pid" 2>/dev/null; then
      break
    fi
    sleep 0.2
  done
  sed -E 's#(postgres(ql)?://)[^:/@]+:[^@]+@#\1[redacted]@#g' "$compat_log" | tail -n 100 >&2
  echo "Stube did not become ready at $compat_url" >&2
  return 1
}

compat_start_server() {
  local compat_database_url="$1"
  local compat_instance="$2"
  local compat_port="$3"
  local compat_log="$4"
  local compat_data_dir="$compat_work_dir/$compat_instance-data"
  mkdir -p "$compat_work_dir/$compat_instance-work" "$compat_data_dir"
  (
    cd "$compat_work_dir/$compat_instance-work"
    for compat_var in ${!STUBE_@}; do unset "$compat_var"; done
    # The server decodes no media here; these stubs mirror
    # server/crates/stube/tests/common/photos_tools.rs so photos stays enabled.
    exec env \
      STUBE_MODULES__PHOTOS__VIPS_PATH=/usr/bin/false \
      STUBE_MODULES__PHOTOS__FFMPEG_PATH=/usr/bin/false \
      STUBE_MODULES__PHOTOS__FFPROBE_PATH=/usr/bin/false \
      STUBE_MODULES__PHOTOS__SANDBOX_RUNNER_PATH=/usr/bin/true \
      STUBE_OBSERVABILITY__ADMIN_LISTEN=127.0.0.1:0 \
      STUBE_SERVER__LISTEN="127.0.0.1:$compat_port" \
      STUBE_SERVER__PUBLIC_URL="http://127.0.0.1:$compat_port" \
      STUBE_SERVER__DATA_DIR="$compat_data_dir" \
      STUBE_DATABASE__URL="$compat_database_url" \
      RUST_LOG=warn \
      "$compat_binary"
  ) >"$compat_log" 2>&1 &
  compat_server_pid=$!
  compat_wait_ready "http://127.0.0.1:$compat_port" "$compat_server_pid" "$compat_log"
}

compat_stop_server() {
  if [[ -n "$compat_server_pid" ]]; then
    kill "$compat_server_pid" 2>/dev/null || true
    wait "$compat_server_pid" 2>/dev/null || true
    compat_server_pid=""
  fi
}

compat_admin_sql() {
  local compat_container_id="$1"
  local compat_database_name="$2"
  local compat_sql_file="$3"
  docker exec -i -e PGPASSWORD=postgres "$compat_container_id" \
    psql -q -v ON_ERROR_STOP=1 -h 127.0.0.1 -U postgres -d "$compat_database_name" <"$compat_sql_file"
}

compat_app_sql() {
  local compat_container_id="$1"
  local compat_database_name="$2"
  local compat_sql_file="$3"
  docker exec -i -e PGPASSWORD="$compat_app_password" "$compat_container_id" \
    psql -q -v ON_ERROR_STOP=1 -h 127.0.0.1 -U "$compat_app_role" -d "$compat_database_name" <"$compat_sql_file"
}

compat_capture_sql() {
  local compat_container_id="$1"
  local compat_database_name="$2"
  local compat_statement="$3"
  docker exec -e PGPASSWORD=postgres "$compat_container_id" \
    psql -qAt -v ON_ERROR_STOP=1 -h 127.0.0.1 -U postgres -d "$compat_database_name" -c "$compat_statement"
}

docker network create --label "dev.stube.postgres-compatibility=$compat_run_id" "$compat_network_name" >/dev/null
compat_source_container_id=$(docker run -d --name "$compat_source_name" \
  --label "dev.stube.postgres-compatibility=$compat_run_id" \
  --network "$compat_network_name" --network-alias pg17 \
  -e POSTGRES_PASSWORD=postgres -p 127.0.0.1::5432 "$compat_source_image")
compat_target_container_id=$(docker run -d --name "$compat_target_name" \
  --label "dev.stube.postgres-compatibility=$compat_run_id" \
  --network "$compat_network_name" --network-alias pg19 \
  -e POSTGRES_PASSWORD=postgres -p 127.0.0.1::5432 "$compat_target_image")
compat_wait_database "$compat_source_container_id"
compat_wait_database "$compat_target_container_id"

compat_source_port=$(docker port "$compat_source_container_id" 5432/tcp | sed -E 's/^.*:([0-9]+)$/\1/')
compat_target_port=$(docker port "$compat_target_container_id" 5432/tcp | sed -E 's/^.*:([0-9]+)$/\1/')
compat_app_password=$(python3 -c 'import secrets; print(secrets.token_hex(24))')
compat_extension_sql="$compat_work_dir/create-vector.sql"
printf 'CREATE EXTENSION vector;\n' >"$compat_extension_sql"
for compat_container_id in "$compat_source_container_id" "$compat_target_container_id"; do
  compat_role_sql="$compat_work_dir/create-role.sql"
  cat >"$compat_role_sql" <<SQL
CREATE ROLE $compat_app_role LOGIN PASSWORD '$compat_app_password' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
CREATE DATABASE $compat_database;
REVOKE TEMPORARY ON DATABASE $compat_database FROM PUBLIC;
GRANT CONNECT, CREATE ON DATABASE $compat_database TO $compat_app_role;
SQL
  chmod 600 "$compat_role_sql"
  compat_admin_sql "$compat_container_id" postgres "$compat_role_sql"
  compat_admin_sql "$compat_container_id" "$compat_database" "$compat_extension_sql"
done

compat_source_vector=$(compat_capture_sql "$compat_source_container_id" "$compat_database" "SELECT extversion FROM pg_extension WHERE extname = 'vector'")
compat_target_vector=$(compat_capture_sql "$compat_target_container_id" "$compat_database" "SELECT extversion FROM pg_extension WHERE extname = 'vector'")
[[ "$compat_source_vector" == 0.8.7 && "$compat_target_vector" == 0.8.7 ]]

compat_source_url="postgres://$compat_app_role:$compat_app_password@127.0.0.1:$compat_source_port/$compat_database"
compat_target_url="postgres://$compat_app_role:$compat_app_password@127.0.0.1:$compat_target_port/$compat_database"
compat_source_log="$compat_work_dir/source-server.log"
compat_target_log="$compat_work_dir/target-server.log"
compat_source_server_port=$(compat_free_port)
compat_start_server "$compat_source_url" source "$compat_source_server_port" "$compat_source_log"
compat_stop_server

compat_source_key="$compat_work_dir/source-data/master.key"
test -f "$compat_source_key"
test "$(python3 -c 'import os, sys; print(oct(os.stat(sys.argv[1]).st_mode & 0o777)[2:])' "$compat_source_key")" = 600
compat_app_sql "$compat_source_container_id" "$compat_database" "$compat_root/scripts/postgres-compatibility/seed.sql"
compat_capture_sql "$compat_source_container_id" "$compat_database" \
  "SELECT source || ':' || version || ':' || name || ':' || encode(checksum, 'hex') FROM core.schema_migrations ORDER BY source, version" \
  >"$compat_work_dir/migrations-before.txt"
compat_capture_sql "$compat_source_container_id" "$compat_database" \
  "SELECT version || ':' || encode(key_check, 'hex') FROM core.sealing_keys ORDER BY version" \
  >"$compat_work_dir/keys-before.txt"

if [[ "${STUBE_POSTGRES_COMPATIBILITY_FAIL_AFTER_SEED:-0}" == 1 ]]; then
  echo "injected restore failure after seeding" >&2
  exit 86
fi

docker exec -e PGPASSWORD=postgres "$compat_target_container_id" \
  pg_dump --host=pg17 --port=5432 --username=postgres --format=custom \
    --no-owner --no-acl --quote-all-identifiers --exclude-extension=vector \
    --file=/tmp/stube-compatibility.dump --dbname="$compat_database"
docker cp "$compat_target_container_id:/tmp/stube-compatibility.dump" "$compat_work_dir/database.dump" >/dev/null
docker exec -i -e PGPASSWORD=postgres "$compat_target_container_id" \
  pg_restore --host=127.0.0.1 --port=5432 --username=postgres --dbname="$compat_database" \
    --role="$compat_app_role" --no-owner --no-acl --no-comments --exit-on-error \
    /tmp/stube-compatibility.dump

compat_capture_sql "$compat_target_container_id" "$compat_database" \
  "SELECT source || ':' || version || ':' || name || ':' || encode(checksum, 'hex') FROM core.schema_migrations ORDER BY source, version" \
  >"$compat_work_dir/migrations-after-restore.txt"
compat_capture_sql "$compat_target_container_id" "$compat_database" \
  "SELECT version || ':' || encode(key_check, 'hex') FROM core.sealing_keys ORDER BY version" \
  >"$compat_work_dir/keys-after-restore.txt"
cmp "$compat_work_dir/migrations-before.txt" "$compat_work_dir/migrations-after-restore.txt"
cmp "$compat_work_dir/keys-before.txt" "$compat_work_dir/keys-after-restore.txt"

compat_target_data="$compat_work_dir/target-data"
mkdir -p "$compat_target_data"
cp "$compat_source_key" "$compat_target_data/master.key"
chmod 600 "$compat_target_data/master.key"
compat_key_query="$compat_work_dir/key-query.sql"
cat >"$compat_key_query" <<'SQL'
SET stube.scope = 'instance';
SELECT count(*) FROM core.sealing_keys WHERE length(key_check) = 32;
SQL
compat_app_key_count=$(docker exec -i -e PGPASSWORD="$compat_app_password" "$compat_target_container_id" \
  psql -qAt -v ON_ERROR_STOP=1 -h 127.0.0.1 -U "$compat_app_role" -d "$compat_database" <"$compat_key_query")
[[ "$compat_app_key_count" == 1 ]]

compat_household_query="$compat_work_dir/household-query.sql"
cat >"$compat_household_query" <<'SQL'
SET stube.scope = '';
SET stube.household_id = :'household';
SELECT current_user,
  (SELECT count(*) FROM core.blobs WHERE hash = decode(:'own_hash', 'hex')),
  (SELECT count(*) FROM core.blobs WHERE hash = decode(:'other_hash', 'hex')),
  (SELECT count(*) FROM core.blob_refs WHERE owner_id = :'own_object' AND hash = decode(:'own_hash', 'hex')),
  (SELECT count(*) FROM core.blob_refs WHERE owner_id = :'other_object'),
  (SELECT count(*) FROM core.search_documents WHERE object_id = :'own_object' AND title = :'own_title' AND body = :'own_body'),
  (SELECT count(*) FROM core.search_documents WHERE object_id = :'other_object'),
  (SELECT count(*) FROM core.search_embeddings WHERE object_id = :'own_object' AND vector_dims(embedding) = 3 AND embedding = :'own_vector'::vector),
  (SELECT count(*) FROM core.search_embeddings WHERE object_id = :'other_object'),
  (SELECT count(*) FROM core.jobs WHERE id = :'own_job' AND kind = 'compatibility.probe' AND state = 'scheduled' AND payload->>'fixture' = :'own_fixture'),
  (SELECT count(*) FROM core.jobs WHERE id = :'other_job');
SQL
for compat_household in "$compat_household_one" "$compat_household_two"; do
  if [[ "$compat_household" == "$compat_household_one" ]]; then
    compat_own_hash=$(printf 'a1%.0s' {1..32})
    compat_other_hash=$(printf 'b2%.0s' {1..32})
    compat_own_object="30000000-0000-7000-8000-000000000003"
    compat_other_object="50000000-0000-7000-8000-000000000005"
    compat_own_job="40000000-0000-7000-8000-000000000004"
    compat_other_job="60000000-0000-7000-8000-000000000006"
    compat_own_title="First fixture document"
    compat_own_body="alpha restore record"
    compat_own_vector="[0.1, 0.2, 0.3]"
    compat_own_fixture="one"
  else
    compat_own_hash=$(printf 'b2%.0s' {1..32})
    compat_other_hash=$(printf 'a1%.0s' {1..32})
    compat_own_object="50000000-0000-7000-8000-000000000005"
    compat_other_object="30000000-0000-7000-8000-000000000003"
    compat_own_job="60000000-0000-7000-8000-000000000006"
    compat_other_job="40000000-0000-7000-8000-000000000004"
    compat_own_title="Second fixture document"
    compat_own_body="beta restore record"
    compat_own_vector="[0.4, 0.5, 0.6]"
    compat_own_fixture="two"
  fi
  compat_visible=$(docker exec -i -e PGPASSWORD="$compat_app_password" "$compat_target_container_id" \
    psql -qAt -F '|' -v ON_ERROR_STOP=1 -v household="$compat_household" \
      -v own_hash="$compat_own_hash" -v other_hash="$compat_other_hash" \
      -v own_object="$compat_own_object" -v other_object="$compat_other_object" \
      -v own_job="$compat_own_job" -v other_job="$compat_other_job" \
      -v own_title="$compat_own_title" -v own_body="$compat_own_body" \
      -v own_vector="$compat_own_vector" -v own_fixture="$compat_own_fixture" \
      -h 127.0.0.1 -U "$compat_app_role" -d "$compat_database" <"$compat_household_query")
  [[ "$compat_visible" == "$compat_app_role|1|0|1|0|1|0|1|0|1|0" ]]
done

compat_role_flags=$(compat_capture_sql "$compat_target_container_id" postgres \
  "SELECT CASE WHEN rolsuper THEN 't' ELSE 'f' END || '|' || CASE WHEN rolbypassrls THEN 't' ELSE 'f' END FROM pg_roles WHERE rolname = '$compat_app_role'")
[[ "$compat_role_flags" == f\|f ]]
compat_start_server "$compat_target_url" target "$(compat_free_port)" "$compat_target_log"
compat_stop_server
compat_capture_sql "$compat_target_container_id" "$compat_database" \
  "SELECT source || ':' || version || ':' || name || ':' || encode(checksum, 'hex') FROM core.schema_migrations ORDER BY source, version" \
  >"$compat_work_dir/migrations-after-start.txt"
cmp "$compat_work_dir/migrations-before.txt" "$compat_work_dir/migrations-after-start.txt"

echo "postgres compatibility: PostgreSQL 17 logical dump restored on PostgreSQL 19"
echo "postgres compatibility: migrations, key check, blob references, search vectors, jobs, and two-household RLS passed"
