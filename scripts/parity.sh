#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
scripts/server.sh
cd .work/cxbuild
clang -arch x86_64 -std=gnu23 -O2 -Wall -Werror \
    -Iserver -I../cx/server -Iinclude -I../cx/include -D__WINESRC__ -DWINE_UNIX_LIB \
    -c ../../tests/regions.c -o arc/compare.o
clang -arch x86_64 -o arc/stock-regions arc/compare.o server/region.o
clang -arch x86_64 -Wl,-dead_strip -o arc/rust-regions arc/compare.o arc/region.o \
    ../../target/x86_64-apple-darwin/release/libarc_server.a -framework Security -framework CoreFoundation -liconv
arc/stock-regions >arc/original.bin
arc/rust-regions >arc/rewrite.bin
cmp arc/original.bin arc/rewrite.bin
wc -c <arc/rewrite.bin
echo "24,576 region cases · identical C ABI replies"
rm -f arc/original.bin arc/rewrite.bin
# Compile the monitor selection and desktop bounds from the exact source
# checkout, then compare their replies in-process with the Rust FFI.
sed -n -e '/^static struct rectangle monitors_get_union_rect(/,/^}/p' \
    -e '/^static struct monitor_info \*get_monitor_from_rect(/,/^}/p' \
    ../cx/server/window.c >arc/display-stock.h
clang -arch x86_64 -std=gnu23 -O2 -Wall -Werror -Iarc -I../../engine -Iserver -I../cx/server \
    -Iinclude -I../cx/include -D__WINESRC__ -DWINE_UNIX_LIB -Wl,-dead_strip \
    ../../tests/display.c ../../target/x86_64-apple-darwin/release/libarc_server.a \
    -framework Security -framework CoreFoundation -liconv -o arc/displays
arc/displays
