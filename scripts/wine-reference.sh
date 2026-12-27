#!/bin/bash
# Optional independent macOS Wine baseline, never installed system-wide.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p .work
cd .work
file=wine-devel.tar.xz
if [ ! -f "$file" ]; then
    curl --proto '=https' --proto-redir '=https' -fsSL --retry 3 --max-time 900 \
        -o "$file.part" https://github.com/Gcenx/macOS_Wine_builds/releases/download/11.23/wine-devel-11.23-macos-x64.tar.xz
    mv "$file.part" "$file"
fi
echo "65b8b5c9a3efce2c9048e3f1210d2e16800266fd641b4ed608a74332fad23a40  $file" | shasum -a 256 -c
mkdir -p whq
if [ ! -x "whq/Wine Devel.app/Contents/Resources/wine/bin/wine" ]; then tar -xf "$file" -C whq; fi
"whq/Wine Devel.app/Contents/Resources/wine/bin/wine" --version | grep -Fx wine-11.23
