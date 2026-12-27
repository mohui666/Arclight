#!/bin/bash
# Use the same PE programs, client libraries and clean prefix for each engine.
# Never point a stock server at a user's Steam bottle.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
root=$PWD
source scripts/flags.sh
app="${ARCLIGHT_BIN:-$root/target/release/arclight}"
resources="$root/.work/cxbuild/arc"
if [ -d "$(dirname "$app")/../Resources" ]; then resources="$(dirname "$app")/../Resources"; fi
sandbox=$(mktemp -d "$root/.work/wincheck.XXXXXX")
cleanup() {
    if [ -x "${WINESERVER:-}" ] && [[ "${WINEPREFIX:-}" = "$sandbox/"* ]]; then "$WINESERVER" -w || true; fi
    rm -rf "$sandbox"
}
trap cleanup EXIT
cp "$resources/ArcWindow.exe" "$sandbox/"
export ARCLIGHT_HOME="$sandbox/app"
if [ -z "${ARCLIGHT_RUNTIME_SOURCE:-}" ] && [ -f "$HOME/Library/Application Support/Arclight/Runtime/arc-version" ]; then
    export ARCLIGHT_RUNTIME_SOURCE="$HOME/Library/Application Support/Arclight/Runtime"
fi
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" tests/window.c -o "$sandbox/window-$arch.exe" -municode -O2 -Wall -Wextra -Werror -luser32
    "$arch-w64-mingw32-gcc" tests/winprobe.c -o "$sandbox/$arch.exe" -O2 -Wall -Wextra -Werror -lgdi32 -luser32
    "$arch-w64-mingw32-gcc" tests/glyphs.c -o "$sandbox/glyph-$arch.exe" -O2 -Wall -Wextra -Werror -lgdi32
    "$arch-w64-mingw32-gcc" tests/dpi.c -o "$sandbox/dpi-$arch.exe" -O2 -Wall -Wextra -Werror -luser32
    "$arch-w64-mingw32-gcc" tests/nt_handles.c -o "$sandbox/nt-$arch.exe" -O2 -Wall -Wextra -Werror
    "$arch-w64-mingw32-gcc" tests/sync.c -o "$sandbox/sync-$arch.exe" -O2 -Wall -Wextra -Werror
    "$arch-w64-mingw32-gcc" tests/timer.c -o "$sandbox/timer-$arch.exe" -O2 -Wall -Wextra -Werror -lntdll
    "$arch-w64-mingw32-gcc" tests/xinput.c -o "$sandbox/input-$arch.exe" -O2 -Wall -Wextra -Werror
done
(cd .work/cxbuild && make -j2 loader/wine)
if [ "${1:-}" = --reuse-test ] && [ -f .work/engine-harness/Bottles/validation/.arc-ready ]; then
    "$app" --cx --prepare
    cp -cR .work/engine-harness/Bottles/validation "$ARCLIGHT_HOME/Bottles/validation"
else
    "$app" --cx --init validation
fi
wine="$ARCLIGHT_HOME/Runtime/Wine"
loader="$wine/lib/wine/x86_64-unix/wine"
cp -c "$loader" "$sandbox/arc-loader"
ntdll="$wine/lib/wine/x86_64-unix/ntdll.so"
cp -c "$ntdll" "$sandbox/arc-ntdll.so"
mac="$wine/lib/wine/x86_64-unix/winemac.so"
cp -c "$mac" "$sandbox/arc-winemac.so"
while read -r digest file; do
    mkdir -p "$sandbox/$(dirname "$file")"
    cp -c "$wine/lib/wine/$file" "$sandbox/$file"
done <engine/pe-original.sha256
cp -c "$wine/bin/wineserver" "$sandbox/arc-server"
export DYLD_FALLBACK_LIBRARY_PATH="$wine/lib"
export LANG=zh_CN.UTF-8 LC_ALL=zh_CN.UTF-8 WINEMSYNC=1 WINEDEBUG=-all MVK_CONFIG_LOG_LEVEL=0
export WINEDLLOVERRIDES="winemenubuilder.exe=d;mscoree=d;mshtml=d"
options=()
if [ -r "$HOME/Library/Fonts/msyh.ttc" ]; then options+=(check); fi
for variant in upstream arclight; do
    timer_mode=--rust
    if [ "$variant" = upstream ]; then timer_mode=--reference; fi
    export WINEPREFIX="$sandbox/$variant"
    cp -cR "$ARCLIGHT_HOME/Bottles/validation" "$WINEPREFIX"
    export WINESERVER="$wine/bin/wineserver"
    # WineCX tries bin_dir before the WINESERVER fallback. Swap only the
    # disposable installation and confirm the event stream after each run.
    source_server="$sandbox/arc-server"
    source_loader="$sandbox/arc-loader"
    source_ntdll="$sandbox/arc-ntdll.so"
    source_mac="$sandbox/arc-winemac.so"
    if [ "$variant" = upstream ]; then
        source_server="$root/.work/cxbuild/server/wineserver"
        source_loader="$root/.work/cxbuild/loader/wine"
        source_ntdll="$root/.work/cxbuild/dlls/ntdll/ntdll.so"
        source_mac="$root/.work/cxbuild/dlls/winemac.drv/winemac.so"
    fi
    cp "$source_ntdll" "$ntdll.test"
    mv "$ntdll.test" "$ntdll"
    cmp "$source_ntdll" "$ntdll"
    cp "$source_mac" "$mac.test"
    mv "$mac.test" "$mac"
    cmp "$source_mac" "$mac"
    while read -r digest file; do
        arch=$(dirname "$file")
        module=$(basename "$file" .dll)
        system=system32
        if [ "$arch" = i386-windows ]; then system=syswow64; fi
        pe="$sandbox/$file"
        if [ "$variant" = upstream ]; then pe="$root/.work/pebuild/dlls/$module/$arch/$module.dll"; fi
        for dest in "$wine/lib/wine/$file" "$WINEPREFIX/drive_c/windows/$system/$module.dll"; do
            cp "$pe" "$dest.test"
            mv "$dest.test" "$dest"
            cmp "$pe" "$dest"
        done
    done <engine/pe-original.sha256
    cp "$source_loader" "$loader.test"
    mv "$loader.test" "$loader"
    cmp "$source_loader" "$loader"
    ARCLIGHT_LOADER_TRACE=1 "$wine/bin/wine64" --version 2>"$sandbox/$variant-loader.log" | grep -Fx wine-11.19
    if [ "$variant" = arclight ]; then
        grep -Fx 'Arclight Rust loader: low=0x1000..0x200000000 ntdll=ready' "$sandbox/$variant-loader.log"
    else
        ! grep -q 'Arclight Rust loader:' "$sandbox/$variant-loader.log" || exit 1
    fi
    cp "$source_server" "$WINESERVER.test"
    mv "$WINESERVER.test" "$WINESERVER"
    cmp "$source_server" "$WINESERVER"
    echo "Testing $variant"
    export ARCLIGHT_EVENTS="$sandbox/$variant.events"
    for arch in x86_64 i686; do
        "$wine/bin/wine64" "$sandbox/$arch.exe" ${options[@]+"${options[@]}"} >"$sandbox/$variant-$arch.log"
        grep -Fq 'DPI = 192' "$sandbox/$variant-$arch.log"
        grep -Fq 'Win32 checks: 0 failures' "$sandbox/$variant-$arch.log"
        grep -E '^Windows|^Win32' "$sandbox/$variant-$arch.log"
        if [ -r "/System/Library/Fonts/Supplemental/Arial Unicode.ttf" ]; then
            "$wine/bin/wine64" "$sandbox/glyph-$arch.exe" check | grep '^Arial'
        fi
        "$wine/bin/wine64" "$sandbox/nt-$arch.exe" | tee -a "$sandbox/$variant-$arch.log"
        "$wine/bin/wine64" "$sandbox/sync-$arch.exe" | tee -a "$sandbox/$variant-$arch.log"
        "$wine/bin/wine64" "$sandbox/timer-$arch.exe" "$timer_mode" | tee -a "$sandbox/$variant-$arch.log"
        "$wine/bin/wine64" "$sandbox/input-$arch.exe" | tee -a "$sandbox/$variant-$arch.log"
        # The PE helper lives beside the test executable. Both resolve it
        # against the same explicit drive mapping, independent of the host cwd.
        "$wine/bin/wine64" "$sandbox/window-$arch.exe" "Z:${sandbox//\//\\}\\ArcWindow.exe" | tee -a "$sandbox/$variant-$arch.log"
        # Query an HWND in another process, in both directions. The pinned
        # original version uses unsigned quotients on negative coordinates.
        for direction in forward reverse; do
            args=()
            if [ "$direction" = reverse ]; then args+=(inverse); fi
            status=0
            "$wine/bin/wine64" "$sandbox/dpi-$arch.exe" ${args[@]+"${args[@]}"} || status=$?
            if [ "$status" -ne 0 ] && { [ "$variant" != upstream ] || [ "$status" -ne 1 ]; }; then
                echo "Unexpected DPI result: $variant $arch $direction ($status)" >&2
                exit 1
            fi
        done
        if [ "$variant" = arclight ]; then
            # The test server has a unique inode in this temporary tree.
            # Never signal another server, including the real Steam prefix.
            live=$(/usr/sbin/lsof -t -d txt -a "$WINESERVER" | sort -u)
            [[ "$live" =~ ^[0-9]+$ ]] || { echo "Ambiguous test PID" >&2; exit 1; }
            if [ "$arch" = x86_64 ]; then
                owned="$live"
                /bin/kill -CHLD "$owned"
            else
                test "$owned" = "$live"
                echo 'Mac server survived a stray child notification and the full x86 probe'
            fi
        fi
    done
    "$WINESERVER" -w
    echo "Testing $variant with MSync off"
    args=()
    if [ "$variant" = upstream ]; then args+=(--reference-early-signal); fi
    for arch in x86_64 i686; do WINEMSYNC=0 "$wine/bin/wine64" "$sandbox/sync-$arch.exe" ${args[@]+"${args[@]}"}; done
    for arch in x86_64 i686; do WINEMSYNC=0 "$wine/bin/wine64" "$sandbox/timer-$arch.exe" "$timer_mode"; done
    WINEMSYNC=0 "$WINESERVER" -w
done
test ! -e "$sandbox/upstream.events" || { echo 'Unexpected Rust events on the reference build'; exit 1; }
test -s "$sandbox/arclight.events" || { echo 'No Rust server events were recorded'; exit 1; }
for arch in x86_64 i686; do
    cmp "$sandbox/upstream-$arch.log" "$sandbox/arclight-$arch.log"
done
echo 'Win32 x86 + x64 · reference vs Rust loader + ntdll + Mac driver + server passed, including NT handles and signed DPI'
