#!/bin/bash
# A/B with the same signed Wine client, FEX, graphics stack, two fresh clones
# and a fixed PE. Only the native wineserver changes. Alternate AB/BA.
set -euo pipefail
cd "$(dirname "$0")/.."
rounds=${ROUNDS:-6}
cpu=${CPU_FRAMES:-12000}
gpu=${GPU_FRAMES:-2400}
[[ $rounds =~ ^[1-9][0-9]?$ && $cpu =~ ^[0-9]+$ && $gpu =~ ^[0-9]+$ ]] || exit 2
source scripts/arm-test-env.sh
out=$(mktemp -d "$root/.work/arm-results.XXXXXX")
echo "Results: $out"
exe="$sandbox/ArcRun.exe"
cp "$resources/ArcRun.exe" "$exe"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -Wl,--no-insert-timestamp \
    tests/dispatch.c -o "$sandbox/Dispatch.exe"
shasum -a 256 "$exe" "$bin" "$bundle/lib/wine/aarch64-windows/libarm64ecfex.dll" "$reference" "$rust" | awk '{print $1}' >"$out/binaries"
cd "$sandbox"
for ((n=1;n<=rounds;n++)); do
    if (( n % 2 )); then order=(stock arc); else order=(arc stock); fi
    for variant in "${order[@]}"; do
        echo "$n $variant"
        start_server "$variant"
        run_pe "$exe" 240 --offscreen >"$out/$n-$variant-warm.txt"
        for kind in cpu offscreen; do
            count="$gpu"
            if [ "$kind" = cpu ]; then count="$cpu"; fi
            log="$out/$n-$variant-$kind.txt"
            run_pe "$exe" "$count" "--$kind" --samples >"$log"
            grep '^ArcReplay: ' "$log"
        done
        run_pe "$sandbox/Dispatch.exe" | tee "$out/$n-$variant-dispatch.txt"
        finish_server "$variant" 'Dispatch.exe'
        if [ "$variant" = arc ]; then
            test "$(grep -ci $'\t+\t0\tArcRun.exe' "$ARCLIGHT_EVENTS")" -eq 3
        fi
    done
done
cd "$root"
node scripts/replay.cjs "$out" "$rounds" arm "$cpu" "$gpu"
node scripts/dispatch.cjs "$out" "$rounds"
