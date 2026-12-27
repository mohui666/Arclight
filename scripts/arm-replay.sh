#!/bin/bash
# A/B with the same signed Wine client, FEX, graphics stack, two fresh clones
# and a fixed PE. Only the native wineserver changes. Alternate AB/BA.
# --paired uses two idle, isolated servers and consecutive measurements
# of each workload to reduce host drift. No two workloads run together.
set -euo pipefail
cd "$(dirname "$0")/.."
rounds=${ROUNDS:-6}
cpu=${CPU_FRAMES:-12000}
gpu=${GPU_FRAMES:-2400}
[[ $rounds =~ ^[1-9][0-9]?$ && $cpu =~ ^[0-9]+$ && $gpu =~ ^[0-9]+$ ]] || exit 2
paired=no
case "${1:-}" in
    --paired) paired=yes ;;
    "") ;;
    *) echo 'usage: scripts/arm-replay.sh [--paired]' >&2; exit 2 ;;
esac
source scripts/arm-test-env.sh
out=$(mktemp -d "$root/.work/arm-results.XXXXXX")
echo "Results: $out"
exe="$sandbox/ArcRun.exe"
cp "$resources/ArcRun.exe" "$exe"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -Wl,--no-insert-timestamp \
    tests/dispatch.c -o "$sandbox/Dispatch.exe"
shasum -a 256 "$exe" "$bin" "$bundle/lib/wine/aarch64-windows/libarm64ecfex.dll" "$reference" "$rust" | awk '{print $1}' >"$out/binaries"
cd "$sandbox"
measure() {
    local kind=$1 count=$gpu log="$out/$n-$variant-$1.txt"
    printf '%s %s %s ' "$n" "$variant" "$kind"
    if [ "$kind" = dispatch ]; then
        run_pe "$sandbox/Dispatch.exe" | tee "$log"
    else
        if [ "$kind" = cpu ]; then count="$cpu"; fi
        run_pe "$exe" "$count" "--$kind" --samples >"$log"
        grep '^ArcReplay: ' "$log"
    fi
}
if [ "$paired" = yes ]; then
    for variant in stock arc; do
        start_server "$variant" 30
        run_pe "$exe" 240 --offscreen >"$out/0-$variant-warm.txt"
        run_pe "$exe" 600 --cpu >"$out/0-$variant-cpu.txt"
    done
fi
for ((n=1;n<=rounds;n++)); do
    if (( n % 2 )); then order=(stock arc); else order=(arc stock); fi
    if [ "$paired" = yes ]; then
        for kind in cpu offscreen dispatch; do
            for variant in "${order[@]}"; do
                select_server "$variant"
                measure "$kind"
            done
        done
        continue
    fi
    for variant in "${order[@]}"; do
        echo "$n $variant"
        start_server "$variant"
        run_pe "$exe" 240 --offscreen >"$out/$n-$variant-warm.txt"
        for kind in cpu offscreen dispatch; do measure "$kind"; done
        finish_server "$variant" 'Dispatch.exe'
        if [ "$variant" = arc ]; then
            test "$(grep -ci $'\t+\t0\tArcRun.exe' "$ARCLIGHT_EVENTS")" -eq 3
        fi
    done
done
if [ "$paired" = yes ]; then
    for variant in stock arc; do
        select_server "$variant"
        finish_server "$variant" 'Dispatch.exe'
    done
    # Reject runs in which the Arclight server expired and the loader
    # silently fell back to a new upstream server between samples.
    test "$(grep -ci $'\t+\t0\tArcRun.exe' "$ARCLIGHT_EVENTS")" -eq "$((rounds*2+2))"
    test "$(grep -ci $'\t+\t0\tDispatch.exe' "$ARCLIGHT_EVENTS")" -eq "$rounds"
fi
cd "$root"
node scripts/replay.cjs "$out" "$rounds" arm "$cpu" "$gpu"
node scripts/dispatch.cjs "$out" "$rounds"
