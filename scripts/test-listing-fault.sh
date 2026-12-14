#!/usr/bin/env bash
# Fail the second directory read after the first buffer of real entries.
set -eu
root=$(mktemp -d)
fixture="$root/entries"
mkdir "$fixture"
trap 'rm -rf "$root"' EXIT
export SFM_LISTING_FIXTURE="$fixture"
for n in {1..512}; do printf ok > "$fixture/$(printf '%0200d' "$n")"; done
strace -f -P "$fixture" -e trace=getdents64 -e inject=getdents64:error=EIO:when=2 \
    -o "$fixture.trace" "$1" --ignored --exact common::libfs::tests::directory_listing_survives_getdents_error
grep 'EIO.*INJECTED' "$fixture.trace"
