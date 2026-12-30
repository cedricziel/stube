#!/usr/bin/env bash
# Contract tests for the photo worker image (photo-intelligence tasks 24.1, 24.2 and 24.4).
#
# Usage: deploy/tests/ml_image_test.sh <image> [test ...]
# Needs a local Docker daemon. `fetch_models_writes_only_models_dir` downloads the published
# default model (640 MB), and the tests after it use that and the token of the next one. Every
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
ANSWER=$(mktemp)
SEARCHES=$(mktemp)
PLAIN=$(mktemp)

cleanup() {
  rm -f "$ANSWER" "$SEARCHES"
  docker ps -aq --filter "label=$LABEL" --filter "name=$RUN_ID" | xargs -r docker rm -f >/dev/null
  docker volume ls -q --filter "label=$LABEL" | grep "^$RUN_ID" | xargs -r docker volume rm >/dev/null || true
  [ ! -s "$PLAIN" ] || docker compose -p "$RUN_ID-plain" -f "$PLAIN" down -v >/dev/null 2>&1 || true
  rm -f "$PLAIN"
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

# The numbers of design D0, measured: 500 photos in batches of 16 while searches arrive,
# inside the limits of the Compose stack. Prints memory and time per photo.
reads_500_photos_within_the_limits() {
  local photos address token parts batch sent=0 started ended memory
  photos=("$(cd "$(dirname "$0")/../.." && pwd)"/server/crates/stube-ml/tests/fixtures/golden/*.jpg)
  docker run -d --name "$RUN_ID-limits" --label "$LABEL" "${HARDENED[@]}" --network "$RUN_ID" \
    --memory 1536m --cpus 2 --cpu-shares 256 -e STUBE_ML_THREADS=2 -e STUBE_ML_MAX_MEMORY=1GiB \
    -e "STUBE_ML_MODELS=$MODEL" -v "$RUN_ID-models:/models:ro" -v "$RUN_ID-token:/run/ml:ro" \
    --health-interval 2s "$IMAGE" >/dev/null
  for _ in $(seq 60); do
    [ "$(docker inspect -f '{{.State.Health.Status}}' "$RUN_ID-limits")" != healthy ] || break
    sleep 2
  done
  address=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$RUN_ID-limits")
  token=$(docker exec "$RUN_ID-limits" cat /run/ml/token)
  # The process's own memory. The kernel also counts the model files it keeps cached.
  used() { docker exec "$RUN_ID-limits" awk '/^VmRSS|^RssAnon|^VmHWM/ {printf "%s %d MB  ", $1, $2 / 1024}' /proc/1/status; }
  echo "    ready: $(used)"
  started=$(date +%s%N)
  while [ $sent -lt 500 ]; do
    parts=()
    for batch in $(seq 16); do
      parts+=(-F "image=@${photos[$(((sent + batch) % ${#photos[@]}))]};type=image/jpeg")
    done
    curl -fsS --max-time 60 -H "Authorization: Bearer $token" --json "{\"model\":\"$MODEL\",\"texts\":[\"ein Hund am Strand $sent\"]}" \
      "http://$address:8091/v1/text-embeddings" -o /dev/null -w '%{time_total}\n' >>"$SEARCHES" &
    curl -fsS --max-time 60 -H "Authorization: Bearer $token" --form-string "model=$MODEL" "${parts[@]}" \
      "http://$address:8091/v1/image-embeddings" -o "$ANSWER" || fail "no answer after $sent photos"
    python3 -c 'import json, sys; assert all(len(r["embedding"]) == 512 for r in json.load(open(sys.argv[1]))["results"])' \
      "$ANSWER" || fail "a photo was not read"
    wait $! || fail "a search got no answer after $sent photos"
    sent=$((sent + 16))
  done
  ended=$(date +%s%N)
  memory=$(docker exec "$RUN_ID-limits" cat /sys/fs/cgroup/memory.peak 2>/dev/null || echo 0)
  echo "    after $sent photos: $(used) container peak $((memory / 1024 / 1024)) MB"
  echo "    $(((ended - started) / 1000000 / sent)) ms per photo with 2 cores"
  echo "    slowest of $(wc -l <"$SEARCHES") searches meanwhile: $(sort -g "$SEARCHES" | tail -1) s"
  [ "$(docker inspect -f '{{.State.OOMKilled}} {{.RestartCount}}' "$RUN_ID-limits")" = "false 0" ] ||
    fail "ran out of memory"
}

# The guide's plain Compose example, run as written but with this image.
the_plain_example_creates_a_token_and_keeps_it() {
  local guide volume=$RUN_ID-plain_ml_token first
  guide=$(cd "$(dirname "$0")/../.." && pwd)/docs/operations/photo-worker.md
  sed -n '/^```yaml$/,/^```$/p' "$guide" | sed '1d;$d' |
    sed "s|# Your own lines stay here.|image: $IMAGE|;s|ghcr.io/cedricziel/stube-ml:edge|$IMAGE|" >"$PLAIN"
  start() { docker compose -p "$RUN_ID-plain" -f "$PLAIN" run --rm -T ml-token || fail "ml-token failed $1"; }
  # As the worker and the server read it.
  token() { docker run --rm --label "$LABEL" -v "$volume:/run/ml:ro" --entrypoint cat "$IMAGE" /run/ml/token; }
  change() { docker run --rm --label "$LABEL" -v "$volume:/run/ml" --user 0 --entrypoint sh "$IMAGE" -c "$1"; }

  start "at first"
  first=$(token)
  [ ${#first} = 64 ] || fail "the token has ${#first} characters"
  [ "$(change 'stat -c "%u %a" /run/ml/token')" = "10001 600" ] || fail "others may read the token"
  start "again"
  [ "$(token)" = "$first" ] || fail "a good token was replaced"
  change 'rm /run/ml/token'
  start "without its token"
  [ "$(token | wc -c)" = 64 ] || fail "a deleted token was not replaced"
  change ': > /run/ml/token'
  start "with an empty token"
  [ "$(token | wc -c)" = 64 ] || fail "an empty token was kept"
}

ALL_TESTS=(
  runs_non_root_with_read_only_root
  has_no_model_files
  the_plain_example_creates_a_token_and_keeps_it
  fetch_models_writes_only_models_dir
  serve_reaches_ready_without_egress
  reads_500_photos_within_the_limits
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
