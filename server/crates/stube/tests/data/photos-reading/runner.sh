#!/bin/sh
# Stands in for the sandbox runner where `vips` is not installed: the preview is the photo
# itself, so the photo worker gets a picture it can read.
case "$1" in
--check-decoder) exit 0 ;;
*'"stage":"thumbnail"'*) /bin/cp "${0%/*}/../photos-hand-over/thumb.webp" thumb.webp && printf 'hash' >thumbhash.bin ;;
*'"stage":"preview"'*) /bin/cp ../source.jpg preview.jpg ;;
*) exit 1 ;;
esac
