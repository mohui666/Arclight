#!/bin/bash
# Compare short wait policies on a single client build, keeping Wine and the
# D3D11 backend fixed. The four-position order balances immediate predecessors.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
app="${ARCLIGHT_BIN:-$root/target/release/arclight}"
res="$root/.work/cxbuild/arc"
if [ -d "$(dirname "$app")/../Resources" ]; then res="$(dirname "$app")/../Resources"; fi
sandbox=$(mktemp -d "$root/.work/poll.XXXXXX")
out=$(mktemp -d "$root/.work/poll-results.XXXXXX")
echo "Results: $out"
unset WINEPREFIX WINESERVER WINELOADER ARCLIGHT_EVENTS DYLD_FALLBACK_LIBRARY_PATH ARCLIGHT_POLL_NS
cleanup() {
    if [ -x "${WINESERVER:-}" ] && [[ "${WINEPREFIX:-}" = "$sandbox/"* ]]; then "$WINESERVER" -w || true; fi
    rm -rf "$sandbox"
}
trap cleanup EXIT
export ARCLIGHT_HOME="$sandbox/data"
export ARCLIGHT_RUNTIME_SOURCE="${ARCLIGHT_RUNTIME_SOURCE:-$HOME/Library/Application Support/Arclight/Runtime}"
mkdir -p "$ARCLIGHT_HOME"
printf '{"settings":{"replay":{"renderer":"dxvk","dpi":192}}}\n' >"$ARCLIGHT_HOME/library.json"
if [ "${1:-}" = --reuse-test ] && [ -f .work/engine-harness/Bottles/validation/.arc-ready ]; then
    "$app" --cx --prepare
    cp -cR .work/engine-harness/Bottles/validation "$ARCLIGHT_HOME/Bottles/replay"
fi
"$app" --cx --init replay
wine="$ARCLIGHT_HOME/Runtime/Wine"
exe="$sandbox/ArcRun.exe"
cp "$res/ArcRun.exe" "$exe"
cmp "$res/ntdll.so" "$wine/lib/wine/x86_64-unix/ntdll.so"
shasum -a 256 "$exe" "$ARCLIGHT_HOME/Runtime/DXVK/x64/d3d11.dll" "$res/ntdll.so" | awk '{print $1}' >"$out/binaries"
cd "$sandbox"
export WINEDEBUG=-all WINEMSYNC=1 MVK_CONFIG_LOG_LEVEL=0 DXVK_LOG_LEVEL=warn
export LC_ALL=zh_CN.UTF-8 LANG=zh_CN.UTF-8
export WINEDLLOVERRIDES='d3d11,d3d10core=n,b;dxgi=b;winemenubuilder.exe=d;mscoree=d;mshtml=d'
export WINEPREFIX="$sandbox/trial" ARCLIGHT_EVENTS="$sandbox/trial.events"
cp -cR "$ARCLIGHT_HOME/Bottles/replay" "$WINEPREFIX"
export WINESERVER="$wine/bin/wineserver" DYLD_FALLBACK_LIBRARY_PATH="$wine/lib"
export DXVK_LOG_PATH="$sandbox" DXVK_STATE_CACHE_PATH="$sandbox"
bin="$wine/bin/wine64"
"$WINESERVER" -p10
"$bin" "$exe" 240 --offscreen >"$out/warm.txt"
"$bin" "$exe" 600 --cpu >"$out/warm-cpu.txt"
values=(0 4500 10000 arc)
for n in 1 2 3 4 5 6 7 8; do
    for kind in cpu offscreen; do
        count=12000
        if [ "$kind" = offscreen ]; then count=2400; fi
        for index in 0 1 3 2; do
            name=${values[((index+n-1)%4)]}
            echo "$n $name $kind"
            (
                if [ "$name" != arc ]; then export ARCLIGHT_POLL_NS="$name"; fi
                "$bin" "$exe" "$count" "--$kind" --samples
            ) >"$out/$n-$name-$kind.txt"
        done
    done
done
"$WINESERVER" -w
test "$(grep -ci $'\t+\t0\tArcRun.exe' "$ARCLIGHT_EVENTS")" -eq 66
node "$root/scripts/replay.cjs" "$out" 8 poll 12000 2400
