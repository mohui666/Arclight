#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [ "${1:-}" != --built ]; then scripts/server.sh arm; fi
cd .work/armbuild
sed -n -e '/^struct msync_waiter$/,/^};/p' \
    -e '/^static struct msync_waiter \*msync_waiters;/p' \
    -e '/^static void remove_waiter(/,/^}/p' \
    -e '/^static void wake_waiters_for_object(/,/^}/p' \
    ../winearm/server/msync.c >arc/multiwait-stock.h
clang -std=gnu23 -arch arm64 -O2 -Wall -Werror -Iarc -Wl,-dead_strip \
    ../../tests/multiwait.c ../../target/aarch64-apple-darwin/release/libarc_server.a \
    -framework CoreFoundation -framework Security -liconv -o arc/multiwait
arc/multiwait
