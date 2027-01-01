#!/bin/sh
# Publishes the module in the folder $2 as the release of the tag $1, as a Stube server
# expects it. Needs `gh` with a token that may write the repository's contents.
set -eu
tag=$1
package=$2
version=$(sed -n "s/^ *version *= *[\"']\([^\"']*\)[\"'].*/\1/p" "$package/module.toml")
if [ "$tag" != "v$version" ]; then
  echo "The tag $tag does not match the version $version in module.toml." >&2
  exit 1
fi
gh release create "$tag" --verify-tag --generate-notes \
  "$package/module.toml" "$package/module.wasm"
# Only an administrator can read the setting, so the published release tells.
immutable=unknown
for wait in 0 2 5 10 30 60; do
  sleep "$wait"
  immutable=$(gh release view "$tag" --json isImmutable --jq .isImmutable) || immutable=unknown
  [ "$immutable" = true ] && exit 0
done
# A tag of a locked release can never be used again, so only a clear answer deletes one.
if [ "$immutable" != false ]; then
  echo "GitHub did not say whether the release $tag is locked. It was kept. If its page shows" >&2
  echo "\"Immutable\", everything is fine. Otherwise delete it and run this workflow again." >&2
  exit 1
fi
gh release delete "$tag" --yes || echo "Delete the release $tag by hand." >&2
echo "Stube accepts only releases that nobody can change. In the repository's settings," >&2
echo "turn on immutable releases, then run this workflow again." >&2
exit 1
