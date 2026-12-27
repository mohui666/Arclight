#!/bin/bash
set -eu
cd "$(dirname "$0")/.."
stage=$(mktemp -d "$PWD/.work/guard.XXXXXX")
trap 'rm -rf "$stage"' EXIT
if [ "${1:-}" != "--built" ]; then scripts/server.sh; fi
clang -Wall -Wextra -Werror -O2 -arch x86_64 -Iengine tests/guard.c -o "$stage/check" \
    -Wl,-dead_strip target/x86_64-apple-darwin/release/libarc_server.a \
    -framework Security -framework CoreFoundation -liconv
"$stage/check" "$stage/stall"
