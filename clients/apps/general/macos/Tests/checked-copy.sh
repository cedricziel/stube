#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
flutter_bin=$(dirname "$(realpath "$(command -v flutter)")")
frameworks="$flutter_bin/cache/artifacts/engine/darwin-x64/FlutterMacOS.xcframework/macos-arm64_x86_64"
swiftc -F "$frameworks" -framework FlutterMacOS -Xlinker -rpath -Xlinker "$frameworks" \
  Runner/CheckedCopy.swift Tests/CheckedCopyTest.swift -o "$tmp/checked-copy"
"$tmp/checked-copy"
