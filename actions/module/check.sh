#!/usr/bin/env bash
# Asks the Stube server of the image $IMAGE whether it can run the module in the folder $1.
set -euo pipefail
package=$(cd "$1" && pwd)
docker pull --quiet "$IMAGE"
# The module's own code runs in there, so it gets no network and nothing to write to.
docker run --rm --network none --read-only --cap-drop ALL \
  --volume "$package:/module:ro" "$IMAGE" module check /module |
  tee "$RUNNER_TEMP/stube-check"
cat "$RUNNER_TEMP/stube-check" >> "$GITHUB_STEP_SUMMARY"
