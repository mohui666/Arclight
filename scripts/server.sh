#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
source scripts/flags.sh
export PATH="$root/.work/host/bin:$HOME/.cargo/bin:$PATH"
cargo build --offline --locked -p arc-server --release --target x86_64-apple-darwin
cd .work/cxbuild
mkdir -p arc
patched=(process fd mach window handle msync thread)
replaced=(atom region unicode user timer)
for name in "${patched[@]}"; do
  patch -s -o - "../cx/server/$name.c" < "../../engine/$name.patch" >"arc/$name.c"
  clang -arch x86_64 -std=gnu23 -O2 -fno-strict-aliasing -Wall -I../../engine -Iserver -I../cx/server -Iinclude -I../cx/include -D__WINESRC__ -DWINE_UNIX_LIB -c "arc/$name.c" -o "arc/$name.o"
done
grep -q arc_process_event arc/process.c
grep -q arc_timeout_wait arc/fd.c
grep -q arc_monitor_for_rect arc/window.c
grep -q arc_nt_inherit arc/handle.c
grep -q arc_waiter_park arc/msync.c
for name in "${replaced[@]}"; do
  clang -arch x86_64 -std=gnu23 -O2 -fno-strict-aliasing -Wall -Werror -Iserver -I../cx/server -Iinclude -I../cx/include -D__WINESRC__ -DWINE_UNIX_LIB '-DBINDIR="/usr/local/bin"' '-DDATADIR="/usr/local/share"' -c "../../engine/$name.c" -o "arc/$name.o"
done
objects=()
for f in server/*.o; do
  for name in "${patched[@]}" "${replaced[@]}"; do
    if [ "$f" = "server/$name.o" ]; then f="arc/$name.o"; break; fi
  done
  objects+=("$f")
done
clang -arch x86_64 -Wl,-dead_strip,-S -o arc/wineserver "${objects[@]}" ../../target/x86_64-apple-darwin/release/libarc_server.a -framework Security -framework CoreFoundation -liconv
codesign --force --sign - arc/wineserver
arc/wineserver --version
