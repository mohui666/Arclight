#!/bin/bash
# Inspect the same D3D11 frame through both DXMT implementations. The capture
# build and the two probe prefixes live together in a temporary directory.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
app="${ARCLIGHT_BIN:-$root/target/release/arclight}"
resources="$root/.work/cxbuild/arc"
if [ -d "$(dirname "$app")/../Resources" ]; then resources="$(dirname "$app")/../Resources"; fi
test -x "$app" && test -x "$resources/winemac.so" && test -x "$resources/arm64/bin/wineserver"
stage=$(mktemp -d "$root/.work/readback.XXXXXX")
trap 'rm -rf "$stage"' EXIT
export ARCLIGHT_HOME="$stage/data"
export ARCLIGHT_ARM_SOURCE="${ARCLIGHT_ARM_SOURCE:-$HOME/Library/Application Support/Arclight/ARM64/Runtime/MetalSharp-Wine.app}"
export ARCLIGHT_RUNTIME_SOURCE="${ARCLIGHT_RUNTIME_SOURCE:-$HOME/Library/Application Support/Arclight/Runtime}"
mkdir -p "$stage/bin"
cp "$app" "$stage/bin/probe"
cp -cR "$resources" "$stage/Resources"
exe="$stage/Resources/ArcRun.exe"
x86_64-w64-mingw32-g++ tests/arc_run.cpp .work/cxbuild/arc/replay.o \
    -DARC_TEST_CAPTURE -o "$exe" -std=c++17 -O2 -Wall -Wextra -Werror \
    -static -mwindows -s -Wl,--no-insert-timestamp -ld3d11 -ldxgi -ld3dcompiler -luuid -lxinput1_4
for host in cx arm64; do
    for pass in 1 2; do
        "$stage/bin/probe" "--$host" --replay offscreen 360 >"$stage/$host-$pass.json"
        if [ "$pass" = 1 ]; then
            mv "$exe.frame" "$stage/$host.frame"
        else
            cmp "$stage/$host.frame" "$exe.frame"
            rm "$exe.frame"
        fi
    done
done
node scripts/compare-frame.cjs "$stage"
