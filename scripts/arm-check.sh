#!/bin/bash
# Exercise both guest widths under FEX and the native ARM64 PE window helper.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/arm-test-env.sh
cp "$resources/ArcWindowArm.exe" "$sandbox/"
for arch in x86_64 i686; do
    cc=("$arch-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror)
    "${cc[@]}" tests/window.c -o "$sandbox/window-$arch.exe" -municode -luser32
    "${cc[@]}" tests/winprobe.c -o "$sandbox/$arch.exe" -lgdi32 -luser32
    "${cc[@]}" tests/glyphs.c -o "$sandbox/glyph-$arch.exe" -lgdi32
    "${cc[@]}" tests/dpi.c -o "$sandbox/dpi-$arch.exe" -luser32
    "${cc[@]}" tests/nt_handles.c -o "$sandbox/nt-$arch.exe"
    "${cc[@]}" tests/sync.c -o "$sandbox/sync-$arch.exe"
    "${cc[@]}" tests/timer.c -o "$sandbox/timer-$arch.exe" -lntdll
done
for variant in stock arc; do
    for m in 1 0; do
        echo "ARM64 $variant · WINEMSYNC=$m"
        export WINEMSYNC=$m
        start_server "$variant"
        for arch in x86_64 i686; do
            if [ "$variant" = stock ]; then
                run_pe "$sandbox/sync-$arch.exe" --reference-early-signal
                run_pe "$sandbox/timer-$arch.exe" --reference
            else
                run_pe "$sandbox/sync-$arch.exe"
                run_pe "$sandbox/timer-$arch.exe"
            fi
            run_pe "$sandbox/nt-$arch.exe"
            if [ "$m" = 1 ]; then
                run_pe "$sandbox/$arch.exe" | tee "$sandbox/$variant-$arch.log"
                if [ -r "/System/Library/Fonts/Supplemental/Arial Unicode.ttf" ]; then
                    run_pe "$sandbox/glyph-$arch.exe" check | grep '^Arial'
                fi
                if [ "$variant" = arc ]; then
                    run_pe "$sandbox/dpi-$arch.exe"
                    run_pe "$sandbox/dpi-$arch.exe" inverse
                    run_pe "$sandbox/window-$arch.exe" "Z:${sandbox//\//\\}\\ArcWindowArm.exe"
                fi
            fi
        done
        finish_server "$variant" 'timer-i686.exe'
    done
done
for arch in x86_64 i686; do cmp "$sandbox/stock-$arch.log" "$sandbox/arc-$arch.log"; done
"$app" --arm64 --pixels validation
echo 'ARM64 Rust server, FEX x86/x64, native PE window control and pixel readback passed'
