#!/usr/bin/env bash
# The steps of the search latency gate (task 2.7 of `search-ranked-refill`), run by
# `.github/workflows/search-latency.yml` on the approved host. It is not meant to run anywhere
# else: it starts Docker containers and builds twice in release mode.
#
#   preflight              refuse to start without enough free disk
#   inputs BUILD_DIR       print the bound inputs of one build as shell-safe KEY=VALUE lines
#   blocks BASE CAND OUT   run every timing block in the gate's order, records into OUT/records
#   gate BASE OUT          run the gate over OUT/records, reports into OUT/report
#
# Nothing here prints a database URL, and no container is removed here: each timing test
# removes only the container its own `docker run` returned.
set -euo pipefail

SCENARIOS="lexical hybrid-exact hybrid-hnsw"
BLOCK_ORDER="baseline candidate candidate baseline"
CARGO_COMMAND="cargo test --release -p stube --test search_latency -- --ignored --exact search_latency_timing --test-threads=1"
MIN_FREE_KIB="${SEARCH_LATENCY_MIN_FREE_KIB:-17000000}"
SCRIPTS="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

fail() { echo "search-latency: $*" >&2; exit 1; }

preflight() {
  local free
  free=$(df -Pk "${PWD}" | awk 'NR==2 {print $4}')
  [ "${free}" -ge "${MIN_FREE_KIB}" ] || fail "only ${free} KiB free, need ${MIN_FREE_KIB} (SEARCH_LATENCY_MIN_FREE_KIB)"
  docker info >/dev/null 2>&1 || fail "docker is not available"
  echo "disk ok: ${free} KiB free"
}

image_tag() {
  grep -o '"pgvector/pgvector:[^"]*"' "$1/server/crates/stube-db/src/testing.rs" | sort -u | tr -d '"'
}

# The bound inputs of the build in $1. Variable names match `STUBE_LATENCY_BIND_<KEY>`.
bound_inputs() {
  local dir="$1" tag digest
  tag=$(image_tag "${dir}")
  [ "$(printf '%s\n' "${tag}" | wc -l)" -eq 1 ] || fail "stube-db names none or several pgvector images"
  docker pull --quiet "${tag}" >/dev/null
  digest=$(docker image inspect --format '{{index .RepoDigests 0}}' "${tag}" | sed 's/.*@//')
  [ -z "$(env | grep '^STUBE_' | grep -v '^STUBE_LATENCY_' || true)" ] || fail "STUBE_* variables are set"
  [ -z "${RUSTFLAGS:-}" ] || fail "RUSTFLAGS is set"
  printf 'IMAGE_TAG=%s\n' "${tag}"
  printf 'IMAGE_DIGEST=%s\n' "${digest}"
  printf 'SUPPORT_HASH=%s\n' "$(python3 "${SCRIPTS}/search-latency-provenance.py" support-hash --root "${dir}")"
  printf 'HARNESS_BLOB=%s\n' "$(git -C "${dir}" hash-object server/crates/stube/tests/search_latency.rs)"
  printf 'PROFILE=release\n'
  printf 'SEED=0\n'
}

run_block() {
  local dir="$1" build="$2" scenario="$3" sequence="$4" out="$5"
  local toolchain features
  toolchain=$(rustc -vV)
  features=$(cd "${dir}" && cargo tree -p stube --edges features | sha256sum | cut -d' ' -f1)
  (
    cd "${dir}"
    # shellcheck disable=SC2046
    env $(bound_inputs "${dir}" | sed 's/^/STUBE_LATENCY_BIND_/') \
      STUBE_LATENCY_BIND_CARGO_COMMAND="${CARGO_COMMAND}" \
      STUBE_LATENCY_BIND_FEATURES="sha256:${features}" \
      STUBE_LATENCY_BIND_TOOLCHAIN="${toolchain}" \
      STUBE_LATENCY_BIND_RUSTFLAGS="" \
      STUBE_LATENCY_BIND_STUBE_ENV="" \
      STUBE_LATENCY_BUILD="${build}" \
      STUBE_LATENCY_SCENARIO="${scenario}" \
      STUBE_LATENCY_SEQUENCE="${sequence}" \
      STUBE_LATENCY_REVISION="$(git rev-parse HEAD)" \
      STUBE_LATENCY_TREE="$(git rev-parse 'HEAD^{tree}')" \
      STUBE_LATENCY_RECORD_DIR="${out}/records" \
      ${CARGO_COMMAND}
  ) >>"${out}/logs/${scenario}-${sequence}-${build}.log" 2>&1 \
    || fail "block ${scenario} ${sequence} (${build}) failed; see ${out}/logs"
}

blocks() {
  local base="$1" cand="$2" out="$3" scenario sequence build
  mkdir -p "${out}/records" "${out}/logs"
  for scenario in ${SCENARIOS}; do
    sequence=0
    for build in ${BLOCK_ORDER}; do
      if [ "${build}" = baseline ]; then run_block "${base}" "${build}" "${scenario}" "${sequence}" "${out}"
      else run_block "${cand}" "${build}" "${scenario}" "${sequence}" "${out}"; fi
      sequence=$((sequence + 1))
    done
  done
}

gate() {
  local base="$1" out="$2"
  mkdir -p "${out}/report"
  (
    cd "${base}"
    STUBE_LATENCY_RECORD_DIR="${out}/records" STUBE_LATENCY_OUT_DIR="${out}/report" \
      cargo test --release -p stube --test search_latency -- --ignored --exact search_latency_gate --test-threads=1
  ) >"${out}/logs/gate.log" 2>&1 || { cat "${out}/report/p95.md" 2>/dev/null || true; fail "the gate failed; see ${out}/logs/gate.log"; }
  gzip -k "${out}/report/samples.csv"
  sha256sum "${out}/report/samples.csv.gz"
}

case "${1:-}" in
  preflight) preflight ;;
  inputs) bound_inputs "${2:?build dir}" ;;
  blocks) blocks "${2:?baseline dir}" "${3:?candidate dir}" "${4:?out dir}" ;;
  gate) gate "${2:?baseline dir}" "${3:?out dir}" ;;
  *) fail "usage: preflight | inputs DIR | blocks BASE CAND OUT | gate BASE OUT" ;;
esac
