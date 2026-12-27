#!/bin/bash
# Compare against WineCX's original C implementation on a fixed snapshot
# of each online display. No mode switch or registry access.
set -euo pipefail
cd "$(dirname "$0")/.."
if [ "${1:-}" != --built ]; then scripts/mac.sh; fi
cd .work/cxbuild
src=../cx/dlls/winemac.drv/display.c
sed -n -e '/^static int apple_silicon_status;/,/^}/p' \
       -e '/^int is_apple_silicon(void)/,/^}/p' \
       -e '/^struct display_mode_descriptor$/,/^};/p' \
       -e '/^static int display_mode_bits_per_pixel(/,/^}/p' \
       -e '/^static BOOL display_mode_is_supported(/,/^}/p' \
       -e '/^static BOOL display_mode_matches_descriptor(/,/^}/p' "$src" >arc/mac-common.h
sed -n '/^static CFDictionaryRef create_mode_dict(/,/^void check_retina_status(/p' "$src" | \
    sed '$d' >arc/mac-stock.h
clang -arch x86_64 -std=gnu23 -O2 -Wall -Werror -Wno-deprecated-declarations \
    -Iarc -I../../engine -Idlls/winemac.drv -I../cx/dlls/winemac.drv -Iinclude -I../cx/include \
    -D__WINESRC__ -DWINE_UNIX_LIB -Wl,-dead_strip ../../tests/mac-modes.c \
    ../../target/x86_64-apple-darwin/release/libarc_mac.a \
    -framework CoreGraphics -framework CoreFoundation -o arc/mac-modes
arc/mac-modes
