#!/bin/bash
# Build against each engine's own headers, generated request table and objects.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
source scripts/flags.sh
export PATH="$root/.work/host/bin:$HOME/.cargo/bin:$PATH"
patched=(process fd mach window handle thread msync)
replaced=(atom region unicode user timer)
case "${1:-cx}" in
  cx)
    arch=x86_64 target=x86_64-apple-darwin src=cx build=cxbuild features=""
    ;;
  arm)
    arch=arm64 target=aarch64-apple-darwin src=winearm build=armbuild features=wine12
    ;;
  *) echo 'usage: server.sh [cx|arm]' >&2; exit 2 ;;
esac
cargo build --offline --locked -p arc-server --release --target "$target" --features "$features"
cd ".work/$build"
mkdir -p arc
cc=(clang -arch "$arch" -std=gnu23 -O2 -fno-strict-aliasing -Wall -Iserver "-I../$src/server" -Iinclude "-I../$src/include" -D__WINESRC__ -DWINE_UNIX_LIB)
if [ "$arch" = arm64 ]; then
  cc+=(-DARC_WINE_ARM=1)
  mkdir -p share/wine/nls
  cp ../winearm/nls/l_intl.nls share/wine/nls/
fi
for name in "${patched[@]}"; do
  change="../../engine/$name.patch"
  if [ "$arch" = arm64 ] && [ -f "../../engine/arm/$name.patch" ]; then change="../../engine/arm/$name.patch"; fi
  patch -f -s -o - "../$src/server/$name.c" < "$change" >"arc/$name.c"
  if [ "$arch" = x86_64 ] && [ "$name" = fd ]; then
    # Wine 12 already uses nonblocking opens. Only CX needs the FIFO watchdog.
    mv arc/fd.c arc/fd-common.c
    patch -f -s -o - arc/fd-common.c < ../../engine/fd-cx.patch >arc/fd.c
  fi
  "${cc[@]}" -I../../engine -c "arc/$name.c" -o "arc/$name.o"
done
grep -q arc_process_event arc/process.c
grep -q arc_timeout_wait arc/fd.c
grep -q arc_monitor_for_rect arc/window.c
grep -q arc_nt_inherit arc/handle.c
grep -q arc_wait_check arc/thread.c
if [ "$arch" = x86_64 ]; then
  grep -q arc_waiter_park arc/msync.c
  grep -q arc_open arc/fd.c
else
  grep -q arc_multi_add arc/msync.c
fi
for name in "${replaced[@]}"; do
  "${cc[@]}" -Werror '-DBINDIR="/usr/local/bin"' '-DDATADIR="/usr/local/share"' -c "../../engine/$name.c" -o "arc/$name.o"
done
objects=()
for f in server/*.o; do
  for name in "${patched[@]}" "${replaced[@]}"; do
    if [ "$f" = "server/$name.o" ]; then f="arc/$name.o"; break; fi
  done
  objects+=("$f")
done
clang -arch "$arch" -Wl,-dead_strip,-S -o arc/wineserver "${objects[@]}" "../../target/$target/release/libarc_server.a" -framework Security -framework CoreFoundation -liconv
codesign --force --sign - arc/wineserver
arc/wineserver --version
if [ "$arch" = arm64 ]; then
  dest=../cxbuild/arc/arm64
  mkdir -p "$dest/bin" "$dest/share/wine/nls"
  cp share/wine/nls/l_intl.nls "$dest/share/wine/nls/"
  cp arc/wineserver "$dest/bin/wineserver.new"
  mv "$dest/bin/wineserver.new" "$dest/bin/wineserver"
fi
