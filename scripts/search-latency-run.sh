#!/usr/bin/env bash
# The steps of the search latency gate (task 2.7 of `search-ranked-refill`), run by
# `.github/workflows/search-latency.yml`. It starts Docker containers and builds twice in
# release mode, so it is not meant to run on a developer machine.
#
#   preflight                      refuse to start without enough free disk and a Docker daemon
#   run MAIN_SHA TIP_SHA OUT_DIR   the whole gate: candidate, bound inputs, 6 proof runs, 12 blocks,
#                                  report
#   evidence-found OUT_DIR         print found=true only if OUT_DIR holds THIS workflow run's
#                                  finished (complete or failed) evidence, never an older run's
#
# Every refusal stops the run before any measurement: each command whose failure matters is
# checked on its own line, nothing relies on the status of a command substitution that is not
# assigned and checked, and the bound inputs travel in a quoted array, never a split string.
# A run that executed no test, or that left other than the 12 expected records or the 6 expected
# proof records, is a failure, never a pass. The proof runs (untimed, one per scenario and build,
# on a container that logs plans) come first, under the same bound inputs as the timing blocks:
# a proof that fails or is absent stops the run before any timing.
#
# Build settings: the environment and Cargo configuration that decide how the build behaves
# are refused when set (`CARGO_PROFILE_*`, `CARGO_BUILD_*`, `CARGO_TARGET_*`, the rustflags and
# wrapper variables) or present (any `.cargo/config*` in the checkout, a parent, or CARGO_HOME).
# The toolchain is read inside each build directory. Every cargo command runs `--locked`, and
# before and after every block the tracked tree and Cargo.lock must be unchanged.
#
# Ownership: OUT_DIR must not exist or must be empty, so a previous run's artifacts cannot be
# mistaken for this run's. The candidate worktree lives in a directory this run created with
# `mktemp -d` and marked; only that directory is removed, on success and on failure, after
# every artifact is already in OUT_DIR. Nothing here removes, prunes or sweeps Docker objects.
set -euo pipefail

SCRIPTS="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCENARIOS=(lexical hybrid-exact hybrid-hnsw)
BLOCK_ORDER=(baseline candidate candidate baseline)
EXPECTED_RECORDS=12
EXPECTED_PROOFS=6
TIMING_ARGS=(test --locked --release -p stube --test search_latency -- --ignored --exact search_latency_timing --test-threads=1)
PROOF_ARGS=(test --locked --release -p stube --test search_latency -- --ignored --exact search_latency_proof --test-threads=1)
GATE_ARGS=(test --locked --release -p stube --test search_latency -- --ignored --exact search_latency_gate --test-threads=1)
MARKER=.owned-by-search-latency-run

RUN_DIR=""
OUT_DIR=""
RUN_START=0
BASE_BOUND=()
CAND_BOUND=()
BOUND=()
BASE_SETTINGS=""
BASE_PROFILE=""
PROFILE=""
CAND_SETTINGS=""
SETTINGS=""
BASE_LOCK=""
CAND_LOCK=""
FEATURES_NORMALIZER="${SCRIPTS}/search-latency-normalize-tree.py"

fail() { echo "search-latency: $*" >&2; exit 1; }

run_key() { printf '%s-%s' "${GITHUB_RUN_ID:-}" "${GITHUB_RUN_ATTEMPT:-}"; }

write_status() { # state [exit status]
  [ -n "${OUT_DIR}" ] && [ -d "${OUT_DIR}" ] || return 0
  {
    echo "run=$(run_key)"
    echo "state=$1"
    [ -z "${2:-}" ] || echo "status=$2"
  } >"${OUT_DIR}/STATUS.tmp" && mv "${OUT_DIR}/STATUS.tmp" "${OUT_DIR}/STATUS"
}

# A capacity dry run (`search-latency-capacity.sh`) leaves files named DRY-RUN-NOT-EVIDENCE*;
# a directory holding one is never evidence and this script refuses to use or report it.
holds_dry_run() { # dir
  [ -d "$1" ] && [ -n "$(find "$1" -maxdepth 1 -name 'DRY-RUN-NOT-EVIDENCE*' -print -quit)" ]
}

evidence_found() {
  local out="${1:-}"
  if [ -n "${out}" ] && ! holds_dry_run "${out}" && [ -f "${out}/STATUS" ] && grep -qx "run=$(run_key)" "${out}/STATUS" \
    && grep -Eq '^state=(complete|failed)$' "${out}/STATUS"; then
    echo found=true
  else
    echo found=false
  fi
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum; else shasum -a 256; fi
}

# A full lowercase commit id that is not all zeros.
check_hex() { # name value length
  [[ "$2" =~ ^[0-9a-f]+$ ]] && [ "${#2}" -eq "$3" ] && [[ ! "$2" =~ ^0+$ ]] \
    || fail "$1 is not a $3-digit lowercase hex value"
}

check_commit() { # name value
  check_hex "$1" "$2" 40
  git cat-file -e "$2^{commit}" 2>/dev/null || fail "$1 is not a commit of this repository"
}

# A setting is a positive whole number of at most twelve digits and has no default: an unset or
# empty one means the committed workflow constant has not been given a reviewed measured value.
require_setting() { # name unit
  local value="${!1:-}"
  [[ "${value}" =~ ^[1-9][0-9]{0,11}$ ]] \
    || fail "$1 is not set to a positive number of $2 (the workflow constant stays empty until a measured value is reviewed)"
}

preflight() {
  local min line free
  require_setting SEARCH_LATENCY_CHILD_TIMEOUT_SECS seconds
  require_setting SEARCH_LATENCY_MIN_FREE_KIB KiB
  require_setting SEARCH_LATENCY_BUILD_BUDGET_SECS seconds
  require_setting SEARCH_LATENCY_JOB_TIMEOUT_MINUTES minutes
  min="${SEARCH_LATENCY_MIN_FREE_KIB}"
  [ $(((EXPECTED_RECORDS + EXPECTED_PROOFS) * SEARCH_LATENCY_CHILD_TIMEOUT_SECS + SEARCH_LATENCY_BUILD_BUDGET_SECS)) -le $((SEARCH_LATENCY_JOB_TIMEOUT_MINUTES * 60)) ] \
    || fail "the job budget is exceeded: $((EXPECTED_RECORDS + EXPECTED_PROOFS)) x ${SEARCH_LATENCY_CHILD_TIMEOUT_SECS} s of child limit plus ${SEARCH_LATENCY_BUILD_BUDGET_SECS} s of build is more than ${SEARCH_LATENCY_JOB_TIMEOUT_MINUTES} minutes"
  line=$(df -Pk "${PWD}") || fail "cannot read free disk"
  free=$(printf '%s\n' "${line}" | awk 'NR==2 {print $4}') || fail "cannot read free disk"
  [[ "${free}" =~ ^[0-9]+$ ]] || fail "cannot read free disk"
  [ "${free}" -ge "${min}" ] || fail "only ${free} KiB free, need ${min} (SEARCH_LATENCY_MIN_FREE_KIB)"
  docker info >/dev/null 2>&1 || fail "docker is not available"
  echo "disk ok: ${free} KiB free (floor ${min})"
}

# The first Python that can read TOML (3.11 or newer), for the profile tables.
toml_python() {
  local candidate
  for candidate in python3 python3.15 python3.14 python3.13 python3.12 python3.11; do
    if command -v "${candidate}" >/dev/null 2>&1 && "${candidate}" -c 'import tomllib' 2>/dev/null; then
      printf '%s\n' "${candidate}"
      return 0
    fi
  done
  return 1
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

# The environment that decides how cargo builds is refused when set at all, so the two
# builds cannot differ in it unseen.
refuse_build_environment() {
  local name
  for name in "${!STUBE_@}"; do
    case "${name}" in STUBE_LATENCY_*) ;; *) fail "${name} is set: STUBE_* variables are refused" ;; esac
  done
  for name in "${!CARGO_PROFILE_@}" "${!CARGO_BUILD_@}" "${!CARGO_TARGET_@}"; do
    fail "${name} is set: build setting overrides are refused"
  done
  for name in RUSTFLAGS CARGO_ENCODED_RUSTFLAGS RUSTDOCFLAGS CARGO_ENCODED_RUSTDOCFLAGS RUSTC RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER; do
    [ -z "${!name+set}" ] || fail "${name} is set: build flag overrides are refused"
  done
}

# Cargo configuration changes the build without appearing on a command line: refuse any in
# CARGO_HOME or in the build directory or one of its parents.
refuse_cargo_config() { # dir
  local home="${CARGO_HOME:-${HOME:-/nonexistent}/.cargo}" path dir
  for path in "${home}/config.toml" "${home}/config"; do
    [ ! -e "${path}" ] || fail "${path} exists: Cargo configuration is refused"
  done
  dir=$(cd "$1" && pwd -P) || fail "cannot resolve $1"
  while :; do
    for path in "${dir}/.cargo/config.toml" "${dir}/.cargo/config"; do
      [ ! -e "${path}" ] || fail "${path} exists: Cargo configuration is refused"
    done
    [ "${dir}" != / ] || break
    dir="${dir%/*}"
    [ -n "${dir}" ] || dir=/
  done
}

# The tracked tree and Cargo.lock must be exactly as checked out.
check_tree() { # dir label expected-lock-hash
  local changes lock
  git -C "$1" diff --quiet HEAD -- Cargo.lock || fail "$2's Cargo.lock changed"
  changes=$(git -C "$1" status --porcelain --untracked-files=no) || fail "cannot read the status of $2"
  [ -z "${changes}" ] || fail "$2 has changes to tracked files"
  lock=$(git -C "$1" hash-object "$1/Cargo.lock") || fail "cannot hash $2's Cargo.lock"
  [ -z "${3:-}" ] || [ "${lock}" = "$3" ] || fail "$2's Cargo.lock changed"
  printf '%s' "${lock}"
}

# The bound inputs of the build in $1 (named $2) as `STUBE_LATENCY_BIND_<KEY>=<value>` entries
# in BOUND, and the build settings lines in SETTINGS.
collect_inputs() {
  local dir="$1" build="$2" tag digest manifest support blob toolchain cargo_v features tree root
  BOUND=()
  refuse_build_environment
  refuse_cargo_config "${dir}"
  tag=$(image_tag "${dir}")
  docker pull --quiet "${tag}" >/dev/null || fail "pulling ${tag} failed"
  # The bound identity is the local image ID (`{{.Id}}`), the kind a running container reports
  # as `{{.Image}}`; the registry manifest digest is a different value and is only recorded.
  digest=$(docker image inspect --format '{{.Id}}' "${tag}") || fail "cannot read the id of ${tag}"
  [[ "${digest}" =~ ^sha256:[0-9a-f]{64}$ ]] || fail "the image id is not sha256 followed by 64 hex digits"
  manifest=$(docker image inspect --format '{{index .RepoDigests 0}}' "${tag}") \
    || fail "cannot read the manifest digest of ${tag}"
  manifest="${manifest##*@}"
  [[ "${manifest}" =~ ^sha256:[0-9a-f]{64}$ ]] || fail "the manifest digest is not sha256 followed by 64 hex digits"
  support=$(python3 "${SCRIPTS}/search-latency-provenance.py" support-hash --root "${dir}") \
    || fail "cannot hash the test-support sources"
  check_hex support_hash "${support}" 40
  blob=$(git -C "${dir}" hash-object server/crates/stube/tests/search_latency.rs) \
    || fail "cannot hash the harness"
  check_hex harness_blob "${blob}" 40
  toolchain=$(cd "${dir}" && rustc -vV) || fail "cannot read the toolchain of ${build}"
  [[ "${toolchain}" == *"commit-hash: "* ]] || fail "rustc -vV did not print a full identity"
  cargo_v=$(cd "${dir}" && cargo -vV) || fail "cannot read the cargo version of ${build}"
  tree=$(cd "${dir}" && cargo tree -p stube --locked --edges features) \
    || fail "cannot resolve the feature set of ${build}"
  root=$(cd "${dir}" && pwd -P) || fail "cannot resolve ${dir}"
  features=$(printf '%s\n' "${tree}" | python3 "${FEATURES_NORMALIZER}" "${dir}" "${root}") \
    || fail "cannot normalize the feature tree"
  printf '%s\n' "${features}" >"${OUT_DIR}/features-${build}.txt"
  features=$(sha256_of <"${OUT_DIR}/features-${build}.txt" | cut -d' ' -f1) || fail "cannot hash the feature tree"
  check_hex features "${features}" 64
  # The effective profile is the root manifest's [profile.*] tables (the cargo configuration
  # and CARGO_PROFILE_* are refused above), kept readable and compared between the builds.
  reader=$(toml_python) || fail "no Python 3.11 or newer with tomllib to read the build profile"
  profile=$("${reader}" "${SCRIPTS}/search-latency-profile.py" "${dir}/Cargo.toml") \
    || fail "cannot read the build profile of ${build}"
  printf '%s\n' "${profile}" >"${OUT_DIR}/profile-${build}.txt"
  PROFILE=$(printf '%s\n' "${profile}" | git hash-object --stdin) || fail "cannot hash the build profile"
  check_hex profile "${PROFILE}" 40
  SETTINGS="cargo_version=$(printf '%s' "${cargo_v}" | sha256_of | cut -d' ' -f1)
profile_tables_hash=${PROFILE}"
  printf 'image_id=%s\nmanifest_digest=%s\n' "${digest}" "${manifest}" >"${OUT_DIR}/image-${build}.txt"
  printf '%s\n' "${toolchain}" >"${OUT_DIR}/toolchain-${build}.txt"
  printf '%s\n' "${cargo_v}" >"${OUT_DIR}/cargo-version-${build}.txt"
  BOUND=(
    "STUBE_LATENCY_BIND_IMAGE_TAG=${tag}"
    "STUBE_LATENCY_BIND_IMAGE_DIGEST=${digest}"
    "STUBE_LATENCY_BIND_SUPPORT_HASH=${support}"
    "STUBE_LATENCY_BIND_HARNESS_BLOB=${blob}"
    "STUBE_LATENCY_BIND_CARGO_COMMAND=cargo ${TIMING_ARGS[*]}"
    "STUBE_LATENCY_BIND_PROFILE=release"
    "STUBE_LATENCY_BIND_FEATURES=sha256:${features}"
    "STUBE_LATENCY_BIND_SEED=0"
    "STUBE_LATENCY_BIND_TOOLCHAIN=${toolchain}"
    "STUBE_LATENCY_BIND_RUSTFLAGS="
    "STUBE_LATENCY_BIND_STUBE_ENV="
  )
}

# libtest must have run exactly one test and passed it: zero tests exits 0 and proves nothing.
check_one_test() { # log label
  grep -q '^running 1 test$' "$1" || fail "$2 did not run exactly one test"
  grep -q 'test result: ok\. 1 passed; 0 failed' "$1" || fail "$2 did not pass its one test"
}

run_block() { # build dir scenario sequence out
  local build="$1" dir="$2" scenario="$3" sequence="$4" out="$5" revision tree
  local log="${out}/logs/${scenario}-${sequence}-${build}.log"
  local -a bound
  if [ "${build}" = baseline ]; then bound=("${BASE_BOUND[@]}"); else bound=("${CAND_BOUND[@]}"); fi
  local expected_lock
  if [ "${build}" = baseline ]; then expected_lock="${BASE_LOCK}"; else expected_lock="${CAND_LOCK}"; fi
  check_tree "${dir}" "the ${build} checkout" "${expected_lock}" >/dev/null
  revision=$(git -C "${dir}" rev-parse HEAD) || fail "cannot read ${build}'s revision"
  tree=$(git -C "${dir}" rev-parse 'HEAD^{tree}') || fail "cannot read ${build}'s tree"
  (
    cd "${dir}"
    env "${bound[@]}" \
      "STUBE_LATENCY_BUILD=${build}" \
      "STUBE_LATENCY_SCENARIO=${scenario}" \
      "STUBE_LATENCY_SEQUENCE=${sequence}" \
      "STUBE_LATENCY_REVISION=${revision}" \
      "STUBE_LATENCY_TREE=${tree}" \
      "STUBE_LATENCY_RECORD_DIR=${out}/records" \
      "STUBE_LATENCY_CHILD_TIMEOUT_SECS=${SEARCH_LATENCY_CHILD_TIMEOUT_SECS}" \
      cargo "${TIMING_ARGS[@]}"
  ) >"${log}" 2>&1 || fail "block ${scenario} ${sequence} (${build}) failed; see ${log}"
  check_tree "${dir}" "the ${build} checkout after block ${scenario} ${sequence}" "${expected_lock}" >/dev/null
  check_one_test "${log}" "block ${scenario} ${sequence} (${build})"
  [ -f "${out}/records/${scenario}-${sequence}.json" ] \
    || fail "block ${scenario} ${sequence} (${build}) left no record"
}

# One untimed proof run of one scenario on one build, under the block's bound inputs and
# identity but no sequence, writing only to the proof directory.
run_proof() { # build dir scenario out
  local build="$1" dir="$2" scenario="$3" out="$4" revision tree
  local log="${out}/logs/proof-${scenario}-${build}.log"
  local -a bound
  if [ "${build}" = baseline ]; then bound=("${BASE_BOUND[@]}"); else bound=("${CAND_BOUND[@]}"); fi
  local expected_lock
  if [ "${build}" = baseline ]; then expected_lock="${BASE_LOCK}"; else expected_lock="${CAND_LOCK}"; fi
  check_tree "${dir}" "the ${build} checkout" "${expected_lock}" >/dev/null
  revision=$(git -C "${dir}" rev-parse HEAD) || fail "cannot read ${build}'s revision"
  tree=$(git -C "${dir}" rev-parse 'HEAD^{tree}') || fail "cannot read ${build}'s tree"
  (
    cd "${dir}"
    env "${bound[@]}" \
      "STUBE_LATENCY_BUILD=${build}" \
      "STUBE_LATENCY_SCENARIO=${scenario}" \
      "STUBE_LATENCY_REVISION=${revision}" \
      "STUBE_LATENCY_TREE=${tree}" \
      "STUBE_LATENCY_PROOF_DIR=${out}/proofs" \
      "STUBE_LATENCY_CHILD_TIMEOUT_SECS=${SEARCH_LATENCY_CHILD_TIMEOUT_SECS}" \
      cargo "${PROOF_ARGS[@]}"
  ) >"${log}" 2>&1 || fail "proof ${scenario} (${build}) failed; see ${log}"
  check_tree "${dir}" "the ${build} checkout after proof ${scenario}" "${expected_lock}" >/dev/null
  check_one_test "${log}" "proof ${scenario} (${build})"
  [ -f "${out}/proofs/${build}-${scenario}.json" ] \
    || fail "proof ${scenario} (${build}) left no record"
}

cleanup() {
  local status=$?
  trap - EXIT
  if [ "${status}" -ne 0 ]; then write_status failed "${status}" || true; fi
  # Only the directory this run created and marked, never an unvalidated path.
  case "${RUN_DIR}" in
    /*/search-latency.??????)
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
  local main="${1:-}" tip="${2:-}" out="${3:-}" base current_main run_id scenario sequence build count
  [ -n "${main}" ] && [ -n "${tip}" ] && [ -n "${out}" ] || fail "usage: run MAIN_SHA TIP_SHA OUT_DIR"
  [[ "${GITHUB_RUN_ID:-}" =~ ^[0-9]+$ ]] || fail "GITHUB_RUN_ID is not set: this runs as a workflow job"
  [[ "${GITHUB_RUN_ATTEMPT:-}" =~ ^[0-9]+$ ]] || fail "GITHUB_RUN_ATTEMPT is not set: this runs as a workflow job"
  check_commit main_sha "${main}"
  check_commit stack_tip_sha "${tip}"
  [ "${main}" != "${tip}" ] || fail "main_sha and stack_tip_sha are the same commit"
  [[ "${out}" == /* ]] || fail "OUT_DIR must be an absolute path"
  base=$(git rev-parse --show-toplevel) || fail "not inside a git checkout"
  [ "$(git -C "${base}" rev-parse HEAD)" = "${main}" ] || fail "the checkout is not at main_sha"
  [ -z "$(git -C "${base}" status --porcelain --untracked-files=no)" ] || fail "the baseline checkout has changes to tracked files"
  preflight
  ! holds_dry_run "${out}" || fail "OUT_DIR ${out} holds a capacity dry run's DRY-RUN-NOT-EVIDENCE files, which are not evidence"
  if [ -e "${out}" ]; then
    [ -d "${out}" ] && [ -z "$(ls -A "${out}")" ] || fail "OUT_DIR ${out} is not empty: a previous run's artifacts"
  fi
  mkdir -p "${out}/records" "${out}/proofs" "${out}/logs"
  OUT_DIR="${out}"
  RUN_START=$(date +%s) || fail "cannot read the clock"
  write_status incomplete
  trap cleanup EXIT

  RUN_DIR=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/search-latency.XXXXXX") || fail "cannot create the run directory"
  : >"${RUN_DIR}/${MARKER}"
  run_id="${RUN_DIR##*/}"

  printf '{"main_sha": "%s", "stack_tip_sha": "%s"}\n' "${main}" "${tip}" >"${out}/candidate-manifest.json"
  python3 "${SCRIPTS}/search-latency-provenance.py" manifest "${out}/candidate-manifest.json" >/dev/null \
    || fail "the candidate manifest is refused"
  current_main=$(git -C "${base}" ls-remote origin refs/heads/main | cut -f1) || fail "cannot read main from origin"
  git -C "${base}" fetch --quiet origin "${tip}" || fail "cannot fetch the stack tip"
  git -C "${base}" worktree add --detach "${RUN_DIR}/candidate" "${main}" >/dev/null \
    || fail "cannot create the candidate worktree"
  python3 "${SCRIPTS}/search-latency-provenance.py" candidate --root "${RUN_DIR}/candidate" \
    --manifest "${out}/candidate-manifest.json" --current-main "${current_main}" >"${out}/candidate.txt" \
    || fail "the candidate is refused"

  # Everything that can refuse is done before the first block.
  BASE_LOCK=$(check_tree "${base}" "the baseline checkout" "")
  CAND_LOCK=$(check_tree "${RUN_DIR}/candidate" "the candidate checkout" "")
  collect_inputs "${base}" baseline
  BASE_BOUND=("${BOUND[@]}")
  BASE_SETTINGS="${SETTINGS}"
  BASE_PROFILE="${PROFILE}"
  collect_inputs "${RUN_DIR}/candidate" candidate
  CAND_BOUND=("${BOUND[@]}")
  CAND_SETTINGS="${SETTINGS}"
  [ "${BASE_PROFILE}" = "${PROFILE}" ] \
    || fail "the baseline and candidate effective build profiles differ; see profile-baseline.txt and profile-candidate.txt"
  [ "${BASE_BOUND[*]}" = "${CAND_BOUND[*]}" ] || fail "the baseline and candidate bound inputs differ"
  [ "${BASE_SETTINGS}" = "${CAND_SETTINGS}" ] || fail "the baseline and candidate build settings differ"
  check_tree "${base}" "the baseline checkout after resolving features" "${BASE_LOCK}" >/dev/null
  check_tree "${RUN_DIR}/candidate" "the candidate checkout after resolving features" "${CAND_LOCK}" >/dev/null
  {
    echo "run=${run_id}"
    echo "main_sha=${main}"
    echo "stack_tip_sha=${tip}"
    echo "image_version=${ImageVersion:-unknown}"
    echo "cargo_incremental=${CARGO_INCREMENTAL:-unset}"
    echo "child_timeout_secs=${SEARCH_LATENCY_CHILD_TIMEOUT_SECS}"
    echo "${BASE_SETTINGS}"
  } >"${out}/run.txt"

  # The proofs come first: a plan that does not bind stops the run before anything is timed.
  for scenario in "${SCENARIOS[@]}"; do
    run_proof baseline "${base}" "${scenario}" "${out}"
    run_proof candidate "${RUN_DIR}/candidate" "${scenario}" "${out}"
  done
  count=$(find "${out}/proofs" -maxdepth 1 -type f -name '*.json' | wc -l | tr -d ' ') || fail "cannot count the proof records"
  [ "${count}" -eq "${EXPECTED_PROOFS}" ] || fail "${count} proof records, expected ${EXPECTED_PROOFS}"

  for scenario in "${SCENARIOS[@]}"; do
    sequence=0
    for build in "${BLOCK_ORDER[@]}"; do
      if [ "${build}" = baseline ]; then run_block baseline "${base}" "${scenario}" "${sequence}" "${out}"
      else run_block candidate "${RUN_DIR}/candidate" "${scenario}" "${sequence}" "${out}"; fi
      sequence=$((sequence + 1))
    done
  done
  count=$(find "${out}/records" -maxdepth 1 -type f -name '*.json' | wc -l | tr -d ' ') || fail "cannot count the records"
  [ "${count}" -eq "${EXPECTED_RECORDS}" ] || fail "${count} records, expected ${EXPECTED_RECORDS}"

  mkdir -p "${out}/report"
  (
    cd "${base}"
    env "STUBE_LATENCY_RECORD_DIR=${out}/records" "STUBE_LATENCY_PROOF_DIR=${out}/proofs" "STUBE_LATENCY_OUT_DIR=${out}/report" \
      cargo "${GATE_ARGS[@]}"
  ) >"${out}/logs/gate.log" 2>&1 || {
    cat "${out}/report/p95.md" 2>/dev/null || true
    fail "the gate failed; see ${out}/logs/gate.log"
  }
  check_tree "${base}" "the baseline checkout after the gate" "${BASE_LOCK}" >/dev/null
  check_one_test "${out}/logs/gate.log" "the gate"
  [ -f "${out}/report/p95.md" ] && [ -f "${out}/report/result.json" ] && [ -f "${out}/report/samples.csv" ] \
    || fail "the gate wrote no report"
  [ "$(grep -c '^running ' "${out}/logs/gate.log")" -eq 1 ] || fail "the gate log shows more than one test run"
  python3 -c 'import os, sys; sys.exit(0 if os.path.getmtime(sys.argv[1]) >= float(sys.argv[2]) else 1)' \
    "${out}/report/result.json" "${RUN_START}" || fail "result.json was not created by this run"
  gzip -k "${out}/report/samples.csv" || fail "cannot compress the samples"
  sha256_of <"${out}/report/samples.csv.gz" | tee "${out}/report/samples.csv.gz.sha256"
  cat "${out}/report/p95.md"
  write_status complete
}

case "${1:-}" in
  preflight) preflight ;;
  run) shift; run "$@" ;;
  evidence-found) evidence_found "${2:-}" ;;
  *) fail "usage: preflight | run MAIN_SHA TIP_SHA OUT_DIR | evidence-found OUT_DIR" ;;
esac
