#!/usr/bin/env bash
# Checks stube-sdk's public API against the latest release with cargo-semver-checks.
#
# The SDK's API is the module contract (design D1/D2), so the allowed kind of change
# follows MODULE_CONTRACT_VERSION, not the shared Cargo package version:
#   contract major bumped -> breaking changes allowed
#   contract minor bumped -> additive changes allowed
#   contract unchanged    -> checked as a patch release
set -euo pipefail

contract_file=server/crates/stube-sdk/src/module.rs

# The latest stable release tag (no pre-releases such as v1.0.0-rc.1).
if [ -z "$(git tag --list 'v[0-9]*' | grep -v -- '-' || true)" ]; then
    echo "sdk-semver: no release tag yet; skipping cargo semver-checks"
    exit 0
fi
baseline=$(git describe --tags --abbrev=0 --match 'v[0-9]*' --exclude '*-*')

contract_version() {
    grep -oE 'MODULE_CONTRACT_VERSION: semver::Version = semver::Version::new\([0-9]+, [0-9]+, [0-9]+\)' \
        | grep -oE '[0-9]+, [0-9]+, [0-9]+' | tr -d ' '
}
current=$(contract_version < "$contract_file")
previous=$(git show "$baseline:$contract_file" | contract_version)
if [ -z "$current" ] || [ -z "$previous" ]; then
    echo "sdk-semver: cannot read MODULE_CONTRACT_VERSION at HEAD or $baseline" >&2
    exit 1
fi

IFS=, read -r cur_major cur_minor _ <<<"$current"
IFS=, read -r prev_major prev_minor _ <<<"$previous"
if [ "$cur_major" != "$prev_major" ]; then
    release_type=major
elif [ "$cur_minor" != "$prev_minor" ]; then
    release_type=minor
else
    release_type=patch
fi

if ! command -v cargo-semver-checks >/dev/null; then
    echo "sdk-semver: install cargo-semver-checks (cargo install cargo-semver-checks --locked)" >&2
    exit 1
fi

echo "sdk-semver: contract ${previous//,/.} ($baseline) -> ${current//,/.}: checking as a $release_type change"
cargo semver-checks --package stube-sdk --baseline-rev "$baseline" --release-type "$release_type"
