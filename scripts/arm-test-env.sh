# Sourced by the two ARM64 tests. The signed engine stays read-only.
root=$PWD
app="${ARCLIGHT_BIN:-$root/target/release/arclight}"
resources="$root/.work/cxbuild/arc"
if [ -d "$(dirname "$app")/../Resources" ]; then resources="$(dirname "$app")/../Resources"; fi
source_bundle="${ARCLIGHT_ARM_SOURCE:-$HOME/Library/Application Support/Arclight/ARM64/Runtime/MetalSharp-Wine.app}"
if [ ! -d "$source_bundle" ]; then
    echo 'Install the independent runtime first with arclight --arm64 --download-runtime' >&2
    exit 2
fi
export ARCLIGHT_ARM_SOURCE="$source_bundle"
sandbox=$(mktemp -d "$root/.work/arm-run.XXXXXX")
cleanup() {
    if [ -x "${WINESERVER:-}" ] && [[ "${WINEPREFIX:-}" = "$sandbox/"* ]]; then "$WINESERVER" -w || true; fi
    rm -rf "$sandbox"
}
trap cleanup EXIT
export ARCLIGHT_HOME="$sandbox/data"
export LC_ALL=zh_CN.UTF-8 LANG=zh_CN.UTF-8
unset WINEPREFIX WINESERVER WINELOADER WINEDLLOVERRIDES ARCLIGHT_EVENTS DYLD_FALLBACK_LIBRARY_PATH
"$app" --arm64 --init validation
base="$ARCLIGHT_HOME/ARM64"
bundle="$base/Runtime/MetalSharp-Wine.app/Contents"
bin="$bundle/MacOS/wine"
reference="$bundle/MacOS/wineserver"
rust="$resources/arm64/bin/wineserver"
"$app" --arm64 --engine-info >"$sandbox/info.json"
node -e 'const i=require(process.argv[1]); if (!i.current || i.protocol!==995 || i.host!=="arm64" || i.rosettaRequired) process.exit(1)' "$sandbox/info.json"
grep -q "reg.exe" "$base/Logs/validation.events"
export WINEDEBUG=-all WINEMSYNC=1 GRAPHICS_BACKEND=dxmt MVK_CONFIG_LOG_LEVEL=0 DXVK_LOG_LEVEL=warn
export WINEDLLOVERRIDES='winemenubuilder.exe=d;mscoree=d;mshtml=d'
for variant in stock arc; do
    cp -cR "$base/Bottles/validation" "$sandbox/$variant"
done
select_server() {
    local variant=$1
    export WINEPREFIX="$sandbox/$variant"
    export ARCLIGHT_EVENTS="$sandbox/$variant-$WINEMSYNC.events"
    export WINESERVER="$rust"
    if [ "$variant" = stock ]; then export WINESERVER="$reference"; fi
}
start_server() {
    select_server "$1"
    /usr/bin/arch -arm64 "$WINESERVER" "-p${2:-2}"
}
run_pe() {
    /usr/bin/arch -arm64 "$bin" "$@" 2>>"$sandbox/wine.log" || {
        tail -n 10 "$sandbox/wine.log" >&2
        return 1
    }
}
finish_server() {
    "$WINESERVER" -w
    if [ "$1" = arc ]; then
        test -s "$ARCLIGHT_EVENTS"
        if [ -n "${2:-}" ]; then grep -qi "$2" "$ARCLIGHT_EVENTS"; fi
    else
        test ! -e "$ARCLIGHT_EVENTS"
    fi
}
