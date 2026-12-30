#!/usr/bin/env bash
# The Compose provisioner gives the photo worker a token once and keeps it (photo-intelligence
# task 24.5). A stand-in for `psql` answers, so this needs no database.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/bin" "$work/keys" "$work/backups"
printf '#!/bin/sh\ncat >/dev/null\n' >"$work/bin/psql"
chmod +x "$work/bin/psql"
echo synthetic >"$work/password"
sed "s|/keys/|$work/keys/|g;s|/backups/|$work/backups/|g" "$ROOT/deploy/compose/provision.sh" >"$work/provision"
token=$work/keys/ml/token

provision() {
  PATH="$work/bin:$PATH" STUBE_OPS__DB_HOST=db STUBE_OPS__ADMIN_USER=stube_admin \
    STUBE_OPS__ADMIN_PASSWORD_FILE="$work/password" sh "$work/provision" >"$work/output" 2>&1
}

fail() {
  echo "FAIL created_once_and_kept: $*" >&2
  exit 1
}

provision
[ "$(stat -c %a "$token")" = 400 ] || fail "others may read the token"
[ "$(wc -c <"$token")" -ge 32 ] || fail "the token is short"
cp "$token" "$work/first"
provision
cmp -s "$token" "$work/first" || fail "a good token was replaced"
chmod 600 "$token"
echo short >"$token"
provision
[ "$(wc -c <"$token")" -ge 32 ] || fail "a short token was kept"
! cmp -s "$token" "$work/first" || fail "the new token is the old one"
! grep -qF "$(cat "$token")" "$work/output" || fail "the token was printed"
echo "created_once_and_kept passed"
