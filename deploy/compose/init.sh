#!/bin/sh
# Prepares this directory for `docker compose up`: creates .env from
# .env.example and the database administrator password, each only once.
set -eu
cd "$(dirname "$0")"
umask 077

if [ ! -e .env ]; then
  cp .env.example .env
  echo "created .env: set STUBE_SERVER__PUBLIC_URL before starting"
fi

# Containers read the provisioning script as uid 10001 through a bind mount.
chmod 0644 provision.sh

mkdir -p secrets
if [ ! -s secrets/db_admin_password ]; then
  od -An -vtx1 -N32 /dev/urandom | tr -d ' \n' >secrets/db_admin_password
  # The containers read the file through a bind mount as another user; the
  # directory (mode 0700) keeps other host users out.
  chmod 0644 secrets/db_admin_password
  echo "created secrets/db_admin_password"
fi
