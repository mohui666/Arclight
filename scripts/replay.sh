#!/bin/bash
# Deterministic Windows game simulation. All prefixes are disposable.
# Prime a process first, rotate the order and save every frame interval.
# With --paired, keep three isolated servers alive and run all three
# measurements of one workload consecutively. Only one client runs at a time.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
app="${ARCLIGHT_BIN:-$root/target/release/arclight}"
arc="$root/.work/cxbuild/arc"
if [ -d "$(dirname "$app")/../Resources" ]; then arc="$(dirname "$app")/../Resources"; fi
rounds=${ROUNDS:-6}
cpu=${CPU_FRAMES:-12000}
gpu=${GPU_FRAMES:-2400}
[[ $rounds =~ ^[1-9][0-9]?$ && $cpu =~ ^[0-9]+$ && $gpu =~ ^[0-9]+$ ]] || exit 2
paired=no
reuse=no
for option in "$@"; do
    case "$option" in
        --paired) paired=yes ;;
        --reuse-test) reuse=yes ;;
        *) echo 'usage: scripts/replay.sh [--paired] [--reuse-test]' >&2; exit 2 ;;
    esac
done
unset WINEPREFIX WINESERVER WINELOADER ARCLIGHT_EVENTS DYLD_FALLBACK_LIBRARY_PATH
scripts/wine-reference.sh
test -x "$app" && test -s "$arc/ArcRun.exe"
mkdir -p .work
sandbox=$(mktemp -d "$root/.work/replay.XXXXXX")
out=$(mktemp -d "$root/.work/results.XXXXXX")
echo "Results: $out"
cleanup() {
    if [ "$paired" = yes ] && declare -F use_engine >/dev/null; then
        for variant in devel stock arc; do
            use_engine "$variant"
            "$WINESERVER" -w || true
        done
    elif [ -x "${WINESERVER:-}" ] && [[ "${WINEPREFIX:-}" = "$sandbox/"* ]]; then
        "$WINESERVER" -w || true
    fi
    rm -rf "$sandbox"
}
trap cleanup EXIT
export ARCLIGHT_HOME="$sandbox/data"
export ARCLIGHT_RUNTIME_SOURCE="${ARCLIGHT_RUNTIME_SOURCE:-$HOME/Library/Application Support/Arclight/Runtime}"
mkdir -p "$ARCLIGHT_HOME"
printf '{"settings":{"replay":{"renderer":"dxvk","dpi":192}}}\n' >"$ARCLIGHT_HOME/library.json"
if [ "$reuse" = yes ] && [ -f .work/engine-harness/Bottles/validation/.arc-ready ]; then
    "$app" --cx --prepare
    cp -cR .work/engine-harness/Bottles/validation "$ARCLIGHT_HOME/Bottles/replay"
fi
"$app" --cx --init replay
wine="$ARCLIGHT_HOME/Runtime/Wine"
whq="$root/.work/whq/Wine Devel.app/Contents/Resources/wine"
unix="$wine/lib/wine/x86_64-unix"
exe="$sandbox/ArcRun.exe"
cp "$arc/ArcRun.exe" "$exe"
cd "$sandbox"
export WINEDEBUG=-all WINEMSYNC=1 MVK_CONFIG_LOG_LEVEL=0 DXVK_LOG_LEVEL=warn
export LC_ALL=zh_CN.UTF-8 LANG=zh_CN.UTF-8
export WINEDLLOVERRIDES='winemenubuilder.exe=d;mscoree=d;mshtml=d'
export WINEPREFIX="$sandbox/devel" WINESERVER="$whq/bin/wineserver" DYLD_FALLBACK_LIBRARY_PATH="$whq/lib"
if [ "$reuse" = yes ] && [ -e "$root/.work/wine-reference/system.reg" ]; then
    cp -cR "$root/.work/wine-reference" "$WINEPREFIX"
else
    "$whq/bin/wine" wineboot.exe -i
    "$whq/bin/wine" reg.exe add 'HKCU\Software\Wine\Mac Driver' /v RetinaMode /t REG_SZ /d Y /f
    "$whq/bin/wine" reg.exe add 'HKCU\Control Panel\Desktop' /v LogPixels /t REG_DWORD /d 192 /f
    "$WINESERVER" -w
fi
export WINEDLLOVERRIDES="d3d11,d3d10core=n,b;dxgi=b;$WINEDLLOVERRIDES"
for variant in stock arc; do cp -cR "$ARCLIGHT_HOME/Bottles/replay" "$sandbox/$variant"; done
for mod in d3d11 d3d10core; do
    source="$ARCLIGHT_HOME/Runtime/DXVK/x64/$mod.dll"
    target="$WINEPREFIX/drive_c/windows/system32/$mod.dll"
    cp "$source" "$target.next"; mv "$target.next" "$target"
    for variant in devel stock arc; do cmp "$source" "$sandbox/$variant/drive_c/windows/system32/$mod.dll"; done
done
shasum -a 256 "$exe" "$ARCLIGHT_HOME/Runtime/DXVK/x64/d3d11.dll" | awk '{print $1}' >"$out/binaries"
cp -cR "$wine" "$sandbox/original"
stock="$sandbox/original"
for name in wine ntdll.so winemac.so wineserver; do
    case "$name" in
        wine) from=loader/wine; to=lib/wine/x86_64-unix/wine ;;
        wineserver) from=server/wineserver; to=bin/wineserver ;;
        ntdll.so) from=dlls/ntdll/ntdll.so; to=lib/wine/x86_64-unix/ntdll.so ;;
        winemac.so) from=dlls/winemac.drv/winemac.so; to=lib/wine/x86_64-unix/winemac.so ;;
    esac
    cp "$root/.work/cxbuild/$from" "$stock/$to.next"; mv "$stock/$to.next" "$stock/$to"
done
while read -r digest file; do
    arch=$(dirname "$file")
    module=$(basename "$file" .dll)
    system=system32
    if [ "$arch" = i386-windows ]; then system=syswow64; fi
    for dest in "$stock/lib/wine/$file" "$sandbox/stock/drive_c/windows/$system/$module.dll"; do
        cp "$root/.work/pebuild/dlls/$module/$arch/$module.dll" "$dest.next"; mv "$dest.next" "$dest"
    done
done <"$root/engine/pe-original.sha256"
for variant in devel stock arc; do mkdir "$sandbox/$variant-cache"; done
use_engine() {
    local runtime entry
    export WINEPREFIX="$sandbox/$1" ARCLIGHT_EVENTS="$sandbox/$1.events"
    export DXVK_LOG_PATH="$sandbox/$1-cache" DXVK_STATE_CACHE_PATH="$sandbox/$1-cache"
    case $1 in
        devel) runtime="$whq"; entry=wine ;;
        stock) runtime="$stock"; entry=wine64 ;;
        arc) runtime="$wine"; entry=wine64 ;;
    esac
    export WINESERVER="$runtime/bin/wineserver" DYLD_FALLBACK_LIBRARY_PATH="$runtime/lib"
    bin="$runtime/bin/$entry"
}
measure() {
    local count="$gpu" log="$out/$n-$variant-$1.txt"
    if [ "$1" = cpu ]; then count="$cpu"; fi
    printf '%s %s %s ' "$n" "$variant" "$1"
    "$bin" "$exe" "$count" "--$1" --samples >"$log"
    grep '^ArcReplay: ' "$log"
}
if [ "$paired" = yes ]; then
    for variant in devel stock arc; do
        use_engine "$variant"
        "$bin" --version
        "$WINESERVER" -p45
        "$bin" "$exe" 240 --offscreen >"$out/0-$variant-warm.txt"
        "$bin" "$exe" 600 --cpu >"$out/0-$variant-cpu.txt"
    done
fi
for ((n=1;n<=rounds;n++)); do
    case $((n%6)) in
        1) order=(devel stock arc) ;;
        2) order=(arc stock devel) ;;
        3) order=(stock arc devel) ;;
        4) order=(devel arc stock) ;;
        5) order=(arc devel stock) ;;
        0) order=(stock devel arc) ;;
    esac
    if [ "$paired" = yes ]; then
        for kind in cpu offscreen; do
            for variant in "${order[@]}"; do
                use_engine "$variant"
                measure "$kind"
            done
        done
        continue
    fi
    for variant in "${order[@]}"; do
        use_engine "$variant"
        "$bin" --version
        "$bin" "$exe" 240 --offscreen >"$out/$n-$variant-warm.txt"
        measure cpu
        measure offscreen
        "$WINESERVER" -w
        if [ "$variant" = arc ]; then test "$(grep -ci $'\t+\t0\tArcRun.exe' "$ARCLIGHT_EVENTS")" -eq 3; fi
    done
done
if [ "$paired" = yes ]; then
    for variant in devel stock arc; do use_engine "$variant"; "$WINESERVER" -w; done
    test "$(grep -ci $'\t+\t0\tArcRun.exe' "$sandbox/arc.events")" -eq "$((rounds*2+2))"
fi
test ! -e "$sandbox/stock.events" && test ! -e "$sandbox/devel.events" || exit 1
cd "$root"
node scripts/replay.cjs "$out" "$rounds" cx "$cpu" "$gpu"
