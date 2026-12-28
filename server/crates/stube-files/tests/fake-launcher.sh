#!/bin/sh
# Stands in for the sandbox launcher: the page is rendered, and reading it fails the way a
# program that quotes the page would. The launcher starts in the output directory.
case "$1" in
*page-image*) printf 'P5\n1 1\n255\nx' >page.pgm ;;
*)
    echo 'photos sandbox decoder failure: detail=Zaunpfosten 4711' >&2
    printf 'Zaunpfosten 4711'
    exit 1
    ;;
esac
