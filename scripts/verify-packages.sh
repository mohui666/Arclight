#!/bin/bash
# Check the artifacts as users receive them. Do not provision Wine or start
# any Windows process. The CLI checks run with an empty, disposable app home.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
mkdir -p .work
stage=$(mktemp -d "$root/.work/zip-check.XXXXXX")
trap 'rm -rf "$stage"' EXIT
(cd dist && shasum -a 256 --check SHA256SUMS)
unzip -tq dist/Arclight-source.zip
unzip -q dist/Arclight-source.zip -d "$stage/source"
src="$stage/source/Arclight"
test -x "$src/scripts/package.sh"
if [ -d .git ] || [ -f .git ]; then
    git -c core.quotepath=false ls-files | LC_ALL=C sort >"$stage/tracked"
    (cd "$src" && find . ! -type d | sed 's|^\./||' | LC_ALL=C sort) >"$stage/list"
    diff -u "$stage/tracked" "$stage/list"
    while IFS= read -r f; do cmp "$f" "$src/$f"; done <"$stage/tracked"
fi
# Check that the public sources can reproduce the published summaries on
# their own, without accessing the developer's raw benchmark directories.
(cd "$src" && node --test tests/*.test.cjs)
version=$(sed -nE 's/^version = "([0-9.]+)"$/\1/p' Cargo.toml | head -1)
checked=0
for variant in dual arm64; do
    dist="$root/dist"
    if [ "$variant" = arm64 ]; then dist="$dist/arm64"; fi
    if [ ! -f "$dist/Arclight.zip" ]; then continue; fi
    mkdir "$stage/$variant"
    ditto -x -k "$dist/Arclight.zip" "$stage/$variant"
    bundle="$stage/$variant/Arclight.app"
    codesign --verify --deep --strict "$bundle"
    diff -qr "$dist/Arclight.app" "$bundle"
    test "$(plutil -extract CFBundleShortVersionString raw -o - "$bundle/Contents/Info.plist")" = "$version"
    app="$bundle/Contents/MacOS/Arclight"
    res="$bundle/Contents/Resources"
    test "$(lipo -archs "$app")" = arm64
    test "$(lipo -archs "$res/arm64/bin/wineserver")" = arm64
    export ARCLIGHT_HOME="$stage/empty-$variant"
    test "$("$app" --arm64 --status)" = '{}'
    if [ "$variant" = arm64 ]; then
        test ! -e "$res/wine" && test ! -e "$res/wineserver" || exit 1
        if "$app" --cx --status >"$stage/rejected" 2>&1; then exit 1; fi
        grep -q '仅包含独立 ARM64 引擎' "$stage/rejected"
    else
        test "$(lipo -archs "$res/wineserver")" = x86_64
        test "$("$app" --cx --status)" = '{}'
    fi
    checked=$((checked+1))
    printf '%s %s: contents, signature, architecture and engine selection passed\n' "$variant" "$version"
done
test "$checked" -gt 0
