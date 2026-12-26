#!/bin/bash
# Runs recovery.sh as CI does, inside the PostgreSQL image of the release, with the media
# packages of the server image. Build first:
#   cargo build -p stube -p stube-photos-sandbox
#   docker run --rm -v "$PWD:/src:ro" -w /src <pgvector image> bash deploy/tests/recovery_ci.sh
# It installs packages, so run it only in a disposable container.
set -euo pipefail
apt-get update -qq
# The package list is split into words on purpose.
# shellcheck disable=SC2046
apt-get install -qq -y --no-install-recommends curl openssl python3 \
    $(sed 's/#.*//' deploy/image/runtime-packages.txt) >/dev/null
# initdb refuses root. The real programs go first: /usr/bin/pg_restore is a wrapper that
# fails under the other name the drill links it to.
runuser -u postgres -- env PATH="/usr/lib/postgresql/$PG_MAJOR/bin:$PATH" \
    bash deploy/tests/recovery.sh "${1:-target/debug/stube}"
