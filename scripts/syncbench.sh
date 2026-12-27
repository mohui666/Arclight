#!/bin/bash
# Compare server memory and Win32 synchronization with the same local fixtures.
# Only temporary prefixes created for these tests are launched.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
export PATH="$HOME/.cargo/bin:$PATH"
app="${ARCLIGHT_BIN:-$root/target/release/arclight}"
sandbox=$(mktemp -d "$root/.work/syncbench.XXXXXX")
export ARCLIGHT_HOME="$sandbox/app" WINEDEBUG=-all WINEMSYNC=1 LANG=zh_CN.UTF-8 LC_ALL=zh_CN.UTF-8
export WINEDLLOVERRIDES="winemenubuilder.exe=d;mscoree=d;mshtml=d"
server_job=
cleanup() {
    if [ -n "$server_job" ]; then
        if [ -x "$WINESERVER" ]; then "$WINESERVER" -k || true; fi
        wait "$server_job" || true
    fi
    rm -rf "$sandbox"
}
trap cleanup EXIT
if [ -z "${ARCLIGHT_RUNTIME_SOURCE:-}" ] && [ -f "$HOME/Library/Application Support/Arclight/Runtime/arc-version" ]; then
    export ARCLIGHT_RUNTIME_SOURCE="$HOME/Library/Application Support/Arclight/Runtime"
fi
(cd .work/cxbuild && make -j2 loader/wine server/wineserver dlls/ntdll/ntdll.so)
if [ "${1:-}" = --reuse-test ] && [ -f .work/engine-harness/Bottles/validation/.arc-ready ]; then
    "$app" --cx --prepare
    cp -cR .work/engine-harness/Bottles/validation "$ARCLIGHT_HOME/Bottles/validation"
else
    "$app" --cx --init validation
fi
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror tests/sync.c -o "$sandbox/waits.exe"
wine="$ARCLIGHT_HOME/Runtime/Wine"
unix="$wine/lib/wine/x86_64-unix"
export DYLD_FALLBACK_LIBRARY_PATH="$wine/lib"
export WINESERVER="$wine/bin/wineserver"
for file in "$WINESERVER" "$unix/wine" "$unix/ntdll.so" "$unix/winemac.so"; do cp -c "$file" "$sandbox/$(basename "$file")"; done
for round in 1 2 3; do
    variants=(upstream arclight)
    if [ "$round" -eq 2 ]; then variants=(arclight upstream); fi
    for variant in "${variants[@]}"; do
        folder="$sandbox/$variant-$round"
        mkdir -p "$folder"
        export WINEPREFIX="$folder/prefix"
        cp -cR "$ARCLIGHT_HOME/Bottles/validation" "$WINEPREFIX"
        if [ "$variant" = upstream ]; then
            cp .work/cxbuild/server/wineserver "$WINESERVER.next"
            cp .work/cxbuild/loader/wine "$unix/wine.next"
            cp .work/cxbuild/dlls/ntdll/ntdll.so "$unix/ntdll.so.next"
            cp .work/cxbuild/dlls/winemac.drv/winemac.so "$unix/winemac.so.next"
        else
            cp "$sandbox/wineserver" "$WINESERVER.next"
            cp "$sandbox/wine" "$unix/wine.next"
            cp "$sandbox/ntdll.so" "$unix/ntdll.so.next"
            cp "$sandbox/winemac.so" "$unix/winemac.so.next"
        fi
        for file in "$WINESERVER" "$unix/wine" "$unix/ntdll.so" "$unix/winemac.so"; do mv "$file.next" "$file"; done
        /usr/bin/time -l "$WINESERVER" -f -p2 >"$folder/server" 2>&1 &
        server_job=$!
        for ((i=0;i<150;i++)); do
            if grep -q 'msync: up and running' "$folder/server"; then break; fi
            if ! kill -0 "$server_job" 2>/dev/null; then cat "$folder/server"; exit 1; fi
            sleep 0.05
        done
        grep -q 'msync: up and running' "$folder/server" || { cat "$folder/server"; exit 1; }
        for iteration in 0 1 2 3; do
            "$wine/bin/wine64" "$sandbox/waits.exe" measure >"$folder/$iteration"
            grep -q '0 failures' "$folder/$iteration"
            if [ "$iteration" != 0 ]; then
                awk -v v="$variant" -v n="$round" '$1 == "us" {print v,n,"us",$2,$3}' "$folder/$iteration"
            fi
        done
        wait "$server_job"
        server_job=
        awk -v v="$variant" -v n="$round" '/maximum resident set size/{print v,n,"rss",$1}
              /peak memory footprint/{print v,n,"footprint",$1}' "$folder/server"
    done
done
