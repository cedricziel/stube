#!/usr/bin/env bash
# The capacity dry run of the search latency job (task 2.7 of `search-ranked-refill`), run by
# `.github/workflows/search-latency-capacity.yml`.
#
#   validate-input VALUE           accept exactly `true`, refuse anything else
#   run MAIN_SHA TIP_SHA OUT_DIR   record capacity only: free disk, checkout and build sizes,
#                                  build and image-pull durations, the container's start time
#   found OUT_DIR                  print found=true only if OUT_DIR holds THIS run's finished
#                                  (complete or failed) dry-run files, never an older run's
#
# It measures how much disk and time the real job needs, and nothing else: it builds the two
# test binaries (`cargo test --no-run`, compile only) but never runs the harness, seeds no
# fixture and sends no request, so no query latency or timing exists in what it writes. Every
# file it writes is named and headed DRY-RUN-NOT-EVIDENCE, writes none of the real gate's
# files, and `search-latency-run.sh` refuses a directory that holds one. It never reads or sets
# the real job's limits (SEARCH_LATENCY_*): those stay as committed in the workflow.
#
# Ownership: OUT_DIR must not exist or must be empty; the candidate worktree lives in a
# directory this run created with `mktemp -d` and marked, and only that directory is removed;
# the one container it starts is removed by its own id. Nothing here prunes, sweeps or removes
# any other Docker object.
set -euo pipefail

SCRIPTS="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LABEL=DRY-RUN-NOT-EVIDENCE
MARKER=.owned-by-search-latency-capacity
BUILD_ARGS=(test --locked --release -p stube --test search_latency --no-run)

RUN_DIR=""
OUT_DIR=""
CONTAINER=""

fail() { echo "search-latency-capacity: $*" >&2; exit 1; }

run_key() { printf '%s-%s' "${GITHUB_RUN_ID:-}" "${GITHUB_RUN_ATTEMPT:-}"; }

validate_input() {
  [ "${1:-}" = true ] || fail "dry_run must be exactly true: this workflow only runs the capacity dry run"
}

write_state() { # state [exit status]
  [ -n "${OUT_DIR}" ] && [ -d "${OUT_DIR}" ] || return 0
  {
    echo "${LABEL}: capacity only. No fixture was seeded, no request was sent and no query latency was measured."
    echo "This is not benchmark evidence and the real gate refuses it."
    echo "run=$(run_key)"
    echo "state=$1"
    [ -z "${2:-}" ] || echo "status=$2"
  } >"${OUT_DIR}/${LABEL}.txt"
}

note() { printf '%s\n' "$*" >>"${OUT_DIR}/${LABEL}.capacity.txt"; }

free_kib() { df -Pk "$1" | awk 'NR==2 {print $4}'; }

size_kib() { du -sk "$1" 2>/dev/null | cut -f1; }

# Runs a command, then notes its wall time and the free space on / and the workspace.
timed() { # name command...
  local name="$1" started ended
  shift
  started=$(date +%s)
  "$@" || fail "step ${name} failed"
  ended=$(date +%s)
  note "step=${name} seconds=$((ended - started)) free_kib_root=$(free_kib /) free_kib_here=$(free_kib "${PWD}")"
}

image_tag() { # build dir -> the one pgvector image stube-db names
  local found tag
  found=$(grep -o '"pgvector/pgvector:[^"]*"' "$1/server/crates/stube-db/src/testing.rs" | sort -u) \
    || fail "stube-db names no pgvector image"
  [ "$(printf '%s\n' "${found}" | wc -l | tr -d ' ')" -eq 1 ] || fail "stube-db names several pgvector images"
  tag="${found//\"/}"
  [[ "${tag}" =~ ^pgvector/pgvector:[A-Za-z0-9._-]+$ ]] || fail "the pgvector image tag is malformed"
  printf '%s' "${tag}"
}

build() { # name dir
  mkdir -p "${OUT_DIR}/${LABEL}.logs"
  (cd "$2" && cargo "${BUILD_ARGS[@]}") >"${OUT_DIR}/${LABEL}.logs/build-$1.log" 2>&1
}

sizes() { # name dir
  note "size_kib name=checkout-$1 value=$(size_kib "$2")"
  note "size_kib name=target-$1 value=$(size_kib "$2/target")"
}

start_container() { # tag
  local tries=0 limit="${CAPACITY_READY_TRIES:-120}"
  CONTAINER=$(docker run --detach --label "search-latency-capacity=$(run_key)" \
    --publish 127.0.0.1::5432 --env POSTGRES_PASSWORD=capacity "$1") || fail "cannot start the container"
  until docker exec "${CONTAINER}" pg_isready -h 127.0.0.1 --username postgres >/dev/null 2>&1; do
    tries=$((tries + 1))
    [ "${tries}" -lt "${limit}" ] || fail "the container was not ready after ${limit} s"
    sleep 1
  done
}

cleanup() {
  local status=$?
  trap - EXIT
  if [ "${status}" -ne 0 ]; then write_state failed "${status}" || true; fi
  if [ -n "${CONTAINER}" ]; then docker rm --force --volumes "${CONTAINER}" >/dev/null 2>&1 || true; fi
  case "${RUN_DIR}" in
    /*/search-latency-capacity.??????)
      if [ -f "${RUN_DIR}/${MARKER}" ]; then
        if [ -d "${RUN_DIR}/candidate" ]; then
          git worktree remove --force "${RUN_DIR}/candidate" >/dev/null 2>&1 || true
        fi
        rm -rf -- "${RUN_DIR}"
      fi
      ;;
  esac
  exit "${status}"
}

run() {
  local main="${1:-}" tip="${2:-}" out="${3:-}" base tag current_main
  [ -n "${main}" ] && [ -n "${tip}" ] && [ -n "${out}" ] || fail "usage: run MAIN_SHA TIP_SHA OUT_DIR"
  [[ "${GITHUB_RUN_ID:-}" =~ ^[0-9]+$ ]] || fail "GITHUB_RUN_ID is not set: this runs as a workflow job"
  [[ "${GITHUB_RUN_ATTEMPT:-}" =~ ^[0-9]+$ ]] || fail "GITHUB_RUN_ATTEMPT is not set: this runs as a workflow job"
  [[ "${main}" =~ ^[0-9a-f]{40}$ ]] && [[ "${tip}" =~ ^[0-9a-f]{40}$ ]] || fail "a commit id is not 40 lowercase hex digits"
  [ "${main}" != "${tip}" ] || fail "main_sha and stack_tip_sha are the same commit"
  [[ "${out}" == /* ]] || fail "OUT_DIR must be an absolute path"
  base=$(git rev-parse --show-toplevel) || fail "not inside a git checkout"
  [ "$(git -C "${base}" rev-parse HEAD)" = "${main}" ] || fail "the checkout is not at main_sha"
  if [ -e "${out}" ]; then
    [ -d "${out}" ] && [ -z "$(ls -A "${out}")" ] || fail "OUT_DIR ${out} is not empty: a previous run's files"
  fi
  mkdir -p "${out}"
  OUT_DIR="${out}"
  write_state incomplete
  trap cleanup EXIT
  RUN_DIR=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/search-latency-capacity.XXXXXX") || fail "cannot create the run directory"
  : >"${RUN_DIR}/${MARKER}"

  note "${LABEL}"
  note "start free_kib_root=$(free_kib /) free_kib_here=$(free_kib "${PWD}")"
  printf '{"main_sha": "%s", "stack_tip_sha": "%s"}\n' "${main}" "${tip}" >"${RUN_DIR}/manifest.json"
  python3 "${SCRIPTS}/search-latency-provenance.py" manifest "${RUN_DIR}/manifest.json" >/dev/null \
    || fail "the candidate manifest is refused"
  current_main=$(git -C "${base}" ls-remote origin refs/heads/main | cut -f1) || fail "cannot read main from origin"
  timed fetch-tip git -C "${base}" fetch --quiet origin "${tip}"
  timed candidate-checkout git -C "${base}" worktree add --detach "${RUN_DIR}/candidate" "${main}" >/dev/null
  python3 "${SCRIPTS}/search-latency-provenance.py" candidate --root "${RUN_DIR}/candidate" \
    --manifest "${RUN_DIR}/manifest.json" --current-main "${current_main}" >/dev/null \
    || fail "the candidate is refused"

  timed build-baseline build baseline "${base}"
  sizes baseline "${base}"
  timed build-candidate build candidate "${RUN_DIR}/candidate"
  sizes candidate "${RUN_DIR}/candidate"
  note "size_kib name=cargo-registry value=$(size_kib "${CARGO_HOME:-${HOME:-/nonexistent}/.cargo}/registry")"

  tag=$(image_tag "${base}")
  timed image-pull docker pull --quiet "${tag}" >/dev/null
  note "image tag=${tag} size_bytes=$(docker image inspect --format '{{.Size}}' "${tag}")"
  timed container-start start_container "${tag}"
  docker system df | sed "s/^/docker_system_df: /" >>"${OUT_DIR}/${LABEL}.capacity.txt"
  note "end free_kib_root=$(free_kib /) free_kib_here=$(free_kib "${PWD}")"
  write_state complete
}

found() {
  local out="${1:-}"
  if [ -n "${out}" ] && [ -f "${out}/${LABEL}.txt" ] && grep -qx "run=$(run_key)" "${out}/${LABEL}.txt" \
    && grep -Eq '^state=(complete|failed)$' "${out}/${LABEL}.txt"; then
    echo found=true
  else
    echo found=false
  fi
}

case "${1:-}" in
  validate-input) validate_input "${2:-}" ;;
  run) shift; run "$@" ;;
  found) found "${2:-}" ;;
  *) fail "usage: validate-input VALUE | run MAIN_SHA TIP_SHA OUT_DIR | found OUT_DIR" ;;
esac
