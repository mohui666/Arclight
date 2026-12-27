#!/bin/bash
# Build WineCX's Darwin NT library from the same revision as the server.
# Keep the exported ABI identical, including the Unix syscall table.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PWD/.work/host/bin:$HOME/.cargo/bin:$PATH"
source scripts/flags.sh
export LC_ALL=C
cargo build --locked --offline --release --target x86_64-apple-darwin -p arc-ntdll
cd .work/cxbuild
mkdir -p arc
make -j"${JOBS:-3}" dlls/ntdll/ntdll.so
patch -s -o - ../cx/dlls/ntdll/unix/msync.c <../../engine/ntdll-msync.patch >arc/ntdll-msync.c
grep -q arc_client_wait arc/ntdll-msync.c
for src in arc/ntdll-msync.c ../../engine/loadorder.c; do
clang -arch x86_64 -std=gnu23 -m64 -c -o "arc/$(basename "$src" .c).o" "$src" \
  -I../../engine -I../cx/dlls/ntdll/unix -Idlls/ntdll -I../cx/dlls/ntdll -Iinclude -I../cx/include \
  -D__WINESRC__ -DFAR= -DZ_SOLO -D_NTSYSTEM_ -D_ACRTIMP= -DWINBASEAPI= -DWINE_UNIX_LIB \
  -Wall -pipe -fcf-protection=none -fvisibility=hidden -fno-stack-protector -fno-strict-aliasing \
  -Wdeclaration-after-statement -Wpointer-arith -Wstrict-prototypes -Wvla -Wwrite-strings \
  -fPIC -fasynchronous-unwind-tables -O2 -g0 -U_FORTIFY_SOURCE -D_FORTIFY_SOURCE=0
done
objects=()
for f in dlls/ntdll/unix/*.o; do
    case "$f" in */msync.o|*/loadorder.o) continue;; esac
    objects+=("$f")
done
nm -gU dlls/ntdll/ntdll.so | awk '{print $3}' | sort -u >arc/ntdll.exports
grep -qx '___wine_main' arc/ntdll.exports
clang -arch x86_64 -m64 -dynamiclib -install_name @rpath/ntdll.so -Wl,-rpath,@loader_path/ \
    -Wl,-dead_strip,-S,-exported_symbols_list,arc/ntdll.exports \
    -o arc/ntdll.so "${objects[@]}" arc/ntdll-msync.o arc/loadorder.o \
    ../../target/x86_64-apple-darwin/release/libarc_ntdll.a \
    -framework IOKit -framework CoreFoundation -framework CoreServices
codesign --force --timestamp=none --sign - arc/ntdll.so
codesign --verify --strict arc/ntdll.so
nm -gU arc/ntdll.so | awk '{print $3}' | sort -u >arc/ntdll.rust-exports
cmp arc/ntdll.exports arc/ntdll.rust-exports
nm arc/ntdll.so | grep -E ' _arc_client_(wait|update)$'
nm arc/ntdll.so | grep ' _arc_order_resolve$'
