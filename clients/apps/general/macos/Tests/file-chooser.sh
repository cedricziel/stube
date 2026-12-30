#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# The plugin is needed only to find a page's web view, which the running app shows.
sed -e '/^import webview_flutter_wkwebview$/d' -e '/^extension FileChooser {$/,$d' \
  Runner/FileChooser.swift > "$tmp/FileChooser.swift"
flutter_bin=$(dirname "$(realpath "$(command -v flutter)")")
frameworks="$flutter_bin/cache/artifacts/engine/darwin-x64/FlutterMacOS.xcframework/macos-arm64_x86_64"
swiftc -F "$frameworks" -framework FlutterMacOS -Xlinker -rpath -Xlinker "$frameworks" \
  "$tmp/FileChooser.swift" Tests/FileChooserTest.swift -o "$tmp/file-chooser"
"$tmp/file-chooser"
