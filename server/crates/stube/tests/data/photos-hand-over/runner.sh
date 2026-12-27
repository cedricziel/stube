#!/bin/sh
# Stands in for the sandbox runner: writes what a decoder would have written, from a
# fixture, so that derivation runs where `vips` is not installed.
here=${0%/*}
case "$1" in
--check-decoder) exit 0 ;;
*'"stage":"thumbnail"'*) /bin/cp "$here/thumb.webp" thumb.webp && printf 'hash' >thumbhash.bin ;;
*'"stage":"preview"'*) /bin/cp "$here/thumb.webp" preview.jpg ;;
*) exit 1 ;;
esac
