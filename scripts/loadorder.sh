#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [ "${1:-}" != --built ]; then scripts/ntdll.sh; fi
cd .work/cxbuild
flags=(-arch x86_64 -std=gnu23 -O2 -Wall -Werror -Wno-unused-parameter -Wno-unused-variable -Wno-unused-function
       -I../cx/dlls/ntdll/unix -Idlls/ntdll -I../cx/dlls/ntdll -Iinclude -I../cx/include
       -D__WINESRC__ -DFAR= -DZ_SOLO -D_NTSYSTEM_ -D_ACRTIMP= -DWINBASEAPI= -DWINE_UNIX_LIB -DWINE_NO_TRACE_MSGS)
clang "${flags[@]}" -c ../../tests/loadorder.c -o arc/test-order.o
clang "${flags[@]}" -Wl,-dead_strip ../cx/dlls/ntdll/unix/loadorder.c arc/test-order.o -o arc/order-stock
clang "${flags[@]}" -Wl,-dead_strip ../../engine/loadorder.c arc/test-order.o \
   ../../target/x86_64-apple-darwin/release/libarc_ntdll.a -o arc/order-rust
arc/order-stock >arc/order-stock.bin
arc/order-rust >arc/order-rust.bin
cmp arc/order-stock.bin arc/order-rust.bin
echo 'Native / builtin / disabled DLL decisions match WineCX'
