#!/bin/sh
# Raises max_connections of a CI PostgreSQL service container and restarts it.
# Parallel tests that each start a Stube server need more than the default 100 (#2379),
# and a GitHub Actions service cannot be given server arguments.
#
# Usage: scripts/ci-postgres-connections.sh <container>
set -eu
container=$1
docker exec "$container" psql -U postgres -c 'ALTER SYSTEM SET max_connections = 300'
docker restart "$container"
timeout 60 sh -c "until docker exec '$container' pg_isready -h 127.0.0.1; do sleep 1; done"
docker exec "$container" psql -U postgres -tc 'SHOW max_connections' | grep -w 300
