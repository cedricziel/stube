#!/usr/bin/env bash
# Contract tests for the photo worker image (photo-intelligence tasks 24.1 and 24.2).
#
# Usage: deploy/tests/ml_image_test.sh <image> [test ...]
# Needs a local Docker daemon. `fetch_models_writes_only_models_dir` downloads the published
# default model (640 MB) and `serve_reaches_ready_without_egress` starts from it. Every
# container, volume and network carries the label dev.stube.test=ml-image and is removed on exit.
set -euo pipefail

IMAGE=${1:?usage: ml_image_test.sh <image> [test ...]}
shift
RUN_ID=stube-ml-image-test-$$
LABEL=dev.stube.test=ml-image
MODEL=clip-xlmr-b32@1
# What the Compose stack gives every Stube container.
HARDENED=(--read-only --cap-drop ALL --security-opt no-new-privileges:true)
FAILED=()

cleanup() {
  docker ps -aq --filter "label=$LABEL" --filter "name=$RUN_ID" | xargs -r docker rm -f >/dev/null
  docker volume ls -q --filter "label=$LABEL" | grep "^$RUN_ID" | xargs -r docker volume rm >/dev/null || true
  docker network rm "$RUN_ID" >/dev/null 2>&1 || true
}
trap cleanup EXIT

fail() {
  echo "    $*" >&2
  return 1
}

# Runs `sh -c "$1"` in the image, as its own user.
in_image() {
  docker run --rm --label "$LABEL" --entrypoint sh "$IMAGE" -c "$1"
}

runs_non_root_with_read_only_root() {
  [ "$(in_image 'id -u')" = 10001 ] || fail "does not run as 10001"
  docker run --rm --label "$LABEL" "${HARDENED[@]}" "$IMAGE" --help | grep -q '^usage: stube-ml' ||
    fail "the binary does not start on a read-only root"
  in_image 'test -r /licenses/onnxruntime-LICENSE && test -r /licenses/onnxruntime-ThirdPartyNotices.txt && test -s /licenses/THIRD-PARTY.txt' ||
    fail "licences are missing"
}

has_no_model_files() {
  local found
  found=$(docker run --rm --label "$LABEL" --user 0 --entrypoint sh "$IMAGE" -c \
    'find / -xdev \( -name "*.onnx" -o -name tokenizer.json \) -print; find /models -mindepth 1')
  [ -z "$found" ] || fail "the image holds model files: $found"
}

# Without any writable place but /models, so a write elsewhere fails the command.
fetch_models_writes_only_models_dir() {
  docker volume create --label "$LABEL" "$RUN_ID-models" >/dev/null
  docker run --name "$RUN_ID-fetch" --label "$LABEL" "${HARDENED[@]}" \
    -e "STUBE_ML_MODELS=$MODEL" -v "$RUN_ID-models:/models" "$IMAGE" fetch-models
  [ -z "$(docker diff "$RUN_ID-fetch" | grep -vx 'C /models\|A /models')" ] ||
    fail "wrote outside /models: $(docker diff "$RUN_ID-fetch")"
}

serve_reaches_ready_without_egress() {
  docker volume create --label "$LABEL" "$RUN_ID-token" >/dev/null
  docker run --rm --label "$LABEL" --user 0 --entrypoint sh -v "$RUN_ID-token:/run/ml" "$IMAGE" -c \
    'umask 077; od -An -vtx1 -N32 /dev/urandom | tr -d " \n" >/run/ml/token; chown -R 10001:10001 /run/ml'
  docker network create --internal --label "$LABEL" "$RUN_ID" >/dev/null
  docker run -d --name "$RUN_ID-serve" --label "$LABEL" "${HARDENED[@]}" --network "$RUN_ID" \
    -e "STUBE_ML_MODELS=$MODEL" -v "$RUN_ID-models:/models:ro" -v "$RUN_ID-token:/run/ml:ro" \
    --health-interval 2s "$IMAGE" >/dev/null
  local status
  for _ in $(seq 60); do
    status=$(docker inspect -f '{{.State.Health.Status}}' "$RUN_ID-serve")
    [ "$status" != healthy ] || break
    sleep 2
  done
  if [ "$status" != healthy ]; then
    docker logs "$RUN_ID-serve" 2>&1 | tail -n 20 >&2
    fail "is $status, not healthy"
  fi
  docker stop --time 20 "$RUN_ID-serve" >/dev/null
  [ "$(docker inspect -f '{{.State.ExitCode}}' "$RUN_ID-serve")" = 0 ] || fail "had to be killed"
}

ALL_TESTS=(
  runs_non_root_with_read_only_root
  has_no_model_files
  fetch_models_writes_only_models_dir
  serve_reaches_ready_without_egress
)
if [ $# -gt 0 ]; then TESTS=("$@"); else TESTS=("${ALL_TESTS[@]}"); fi
for test in "${TESTS[@]}"; do
  echo "--- $test"
  # Keep each test fail-fast while collecting failures from the others.
  set +e
  (set -e; "$test")
  status=$?
  set -e
  if [ $status -ne 0 ]; then
    FAILED+=("$test")
    echo "FAIL $test" >&2
  fi
done
if [ ${#FAILED[@]} -gt 0 ]; then
  echo "${#FAILED[@]} of ${#TESTS[@]} image tests failed: ${FAILED[*]}" >&2
  exit 1
fi
echo "all ${#TESTS[@]} image tests passed"
