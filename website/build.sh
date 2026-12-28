#!/usr/bin/env bash
# Assemble the public website into website/_site (or the directory given).
# Tokens, fonts, the mark and screenshots are copied from their one source.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-website/_site}
rm -rf "$out"
mkdir -p "$out"/{tokens,fonts,images}
cp website/index.html website/style.css "$out/"
cp web/packages/tokens/dist/{tokens,fonts}.css "$out/tokens/"
cp web/packages/tokens/fonts/{*.woff2,OFL.txt} "$out/fonts/"
cp docs/design/stube-mark-candidate.svg "$out/images/stube.svg"
cp docs/calendar/month.png "$out/images/calendar.png"
cp docs/contacts/contact.png "$out/images/contacts.png"

missing=0
while read -r ref; do
  [ -e "$out/$ref" ] || { echo "index.html refers to a missing file: $ref" >&2; missing=1; }
done < <(grep -oE '(src|href)="[^"]+"' "$out/index.html" | cut -d'"' -f2 | grep -vE '^(https?:|#)')
while read -r id; do
  grep -q "id=\"$id\"" "$out/index.html" || { echo "index.html links to a missing section: #$id" >&2; missing=1; }
done < <(grep -oE 'href="#[^"]+"' "$out/index.html" | cut -d'#' -f2 | tr -d '"')
exit "$missing"
