#!/bin/bash
# Optional. Copy only the official client's binaries needed for local driver
# discovery into a fresh bottle. Do not launch steam.exe or copy login data.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p .work
root=$PWD
app="${ARCLIGHT_BIN:-$root/target/release/arclight}"
data="${ARCLIGHT_HOME:-$HOME/Library/Application Support/Arclight}"
rel="drive_c/Program Files (x86)/Steam"
source_dir="${1:-$data/Bottles/steam/$rel}"
probes=(gldriverquery.exe gldriverquery64.exe vulkandriverquery.exe vulkandriverquery64.exe)
for path in steam.exe "${probes[@]/#/bin/}"; do
    if [ ! -f "$source_dir/$path" ] || [ -L "$source_dir/$path" ]; then
        echo "Missing Windows Steam component: $path" >&2
        exit 2
    fi
done
stage=$(mktemp -d "$root/.work/drivers.XXXXXX")
trap 'rm -rf "$stage"' EXIT
export ARCLIGHT_HOME="$stage/app"
if [ -z "${ARCLIGHT_RUNTIME_SOURCE:-}" ] && [ -f "$data/Runtime/arc-version" ]; then
    export ARCLIGHT_RUNTIME_SOURCE="$data/Runtime"
fi
"$app" --cx --init steam
prefix="$ARCLIGHT_HOME/Bottles/steam"
dest="$prefix/$rel"
mkdir -p "$dest/bin"
# The client marker triggers the same SDL2 lookup as an imported installation.
cp "$source_dir/steam.exe" "$dest/steam.exe"
for name in "${probes[@]}"; do cp "$source_dir/bin/$name" "$dest/bin/$name"; done
failed=0
for name in "${probes[@]}"; do
    if "$app" --cx --run steam "$dest/bin/$name"; then
        echo "$name · exit 0"
    else
        echo "$name · failed" >&2
        failed=1
    fi
done
WINEPREFIX="$prefix" "$ARCLIGHT_HOME/Runtime/Wine/bin/wineserver" -w
events="$ARCLIGHT_HOME/Logs/steam.events"
if [ -f "$prefix/drive_c/windows/syswow64/SDL2.dll" ]; then
    echo "SDL2 fallback installed in the 32-bit Windows directory"
fi
if grep -iq $'\tsteam.exe$' "$events"; then
    echo "Unexpected Steam client launch" >&2
    exit 1
fi
exit "$failed"
