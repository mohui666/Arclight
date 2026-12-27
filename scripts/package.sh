#!/bin/bash
# Local ad-hoc signed bundle. No user data or third-party runtime is packaged.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# Wine's generated Makefile does not track CFLAGS changes. Drop stale
# Mac driver objects on release builds before linking the Rust display code.
if [ "${ARCLIGHT_ARM_ONLY:-0}" != 1 ] && [ -f .work/cxbuild/Makefile ]; then
    make -C .work/cxbuild dlls/winemac.drv/clean
fi
scripts/bootstrap.sh
mkdir -p dist .work/Arclight.iconset
out="$PWD/dist"
minimum=14.0
if [ "${ARCLIGHT_ARM_ONLY:-0}" = 1 ]; then
    out="$out/arm64"
    minimum=27.0
    mkdir -p "$out"
fi
swift scripts/icon.swift .work/Arclight.iconset
iconutil --convert icns -o .work/Arclight.icns .work/Arclight.iconset
build="$(mktemp -d "$PWD/.work/package.XXXXXX")"
pending=""
cleanup() {
    rm -rf "$build"
    if [ -n "$pending" ]; then rm -rf "$pending"; fi
}
trap cleanup EXIT
app="$build/Arclight.app"
res="$app/Contents/Resources"
mkdir -p "$res" "$app/Contents/MacOS"
cp target/release/arclight "$app/Contents/MacOS/Arclight"
cp .work/cxbuild/arc/{ArcRun.exe,ArcPixel32.exe,ArcPixel64.exe} .work/Arclight.icns LICENSE engine/NOTICE "$res"
cp .work/cxbuild/arc/{SDL2.dll,README-SDL.txt} engine/SDL2-LICENSE.txt "$res"
cp .work/cxbuild/arc/{ArcInput32.exe,ArcInput64.exe,ArcWindowArm.exe} "$res"
cp -R .work/cxbuild/arc/arm64 "$res/"
cp .work/winearm/AUTHORS "$res/arm64/AUTHORS"
cp .work/llvm-arm/LICENSE.TXT "$res/arm64/LLVM-LICENSE.txt"
native=(arm64/bin/wineserver)
if [ "${ARCLIGHT_ARM_ONLY:-0}" != 1 ]; then
    native+=(wine wineserver ntdll.so winemac.so)
    cp .work/cxbuild/arc/{wine,wineserver,ntdll.so,winemac.so,ArcWindow.exe} .work/cx/AUTHORS "$res"
    while read -r digest file; do
        mkdir -p "$res/$(dirname "$file")"
        cp ".work/cxbuild/arc/$file" "$res/$file"
    done < engine/pe-original.sha256
fi
node scripts/notices.cjs "$res/Rust-Dependencies.txt"
ver=$(sed -nE 's/^version = "([0-9.]+)"$/\1/p' Cargo.toml | head -n1)
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "https://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleDevelopmentRegion</key><string>zh_CN</string>
<key>CFBundleIdentifier</key><string>site.mahui.arclight</string>
<key>CFBundleExecutable</key><string>Arclight</string>
<key>CFBundleDisplayName</key><string>弧光 Arclight</string>
<key>CFBundleName</key><string>Arclight</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>Arclight.icns</string>
<key>CFBundleShortVersionString</key><string>$ver</string>
<key>CFBundleVersion</key><string>$ver</string>
<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
<key>LSApplicationCategoryType</key><string>public.app-category.games</string>
<key>LSMinimumSystemVersion</key><string>$minimum</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSPrincipalClass</key><string>NSApplication</string>
<key>NSHumanReadableCopyright</key><string>Arclight · LGPL-2.1-or-later</string>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
test "$(lipo -archs "$app/Contents/MacOS/Arclight")" = arm64
for file in "${native[@]}"; do
    expected=x86_64
    if [ "$file" = arm64/bin/wineserver ]; then expected=arm64; fi
    test "$(lipo -archs "$res/$file")" = "$expected" || { echo "Wrong architecture: $file" >&2; exit 1; }
    codesign --verify --strict "$res/$file"
done
if [ "${ARCLIGHT_ARM_ONLY:-0}" = 1 ]; then
    # Check the complete bundle, including any newly added plug-ins. x86/x64
    # Windows PE probes are expected. Only the Mac side must be ARM-only.
    find "$app" -type f -exec file -b {} + >"$build/kinds"
    test "$(grep -c 'Mach-O' "$build/kinds")" = 2 || { echo "Unexpected native ARM bundle contents" >&2; exit 1; }
fi
codesign --force --timestamp=none --sign - "$app"
codesign --verify --deep --strict --verbose=2 "$app"
swiftc scripts/publish.swift -o "$build/publish"
"$build/publish" "$app" "$out/Arclight.app"
ditto -c -k --keepParent --norsrc "$out/Arclight.app" "$build/Arclight.zip"
unzip -tq "$build/Arclight.zip"
mv "$build/Arclight.zip" "$out/Arclight.zip"
if [ "${1:-}" = "--install" ]; then
    mkdir -p "$HOME/Applications"
    dest="$HOME/Applications/Arclight.app"
    if [ -e "$dest" ]; then
        id=$(plutil -extract CFBundleIdentifier raw -o - "$dest/Contents/Info.plist")
        [ "$id" = "site.mahui.arclight" ] || { echo "已有同名应用，保留原文件" >&2; exit 1; }
        if pgrep -f "^$dest/Contents/MacOS/Arclight$" >/dev/null; then
            echo "请先退出正在运行的弧光" >&2
            exit 1
        fi
    fi
    pending="$(mktemp -d "$HOME/Applications/.arclight.XXXXXX")"
    ditto "$out/Arclight.app" "$pending/Arclight.app"
    codesign --verify --deep --strict "$pending/Arclight.app"
    "$build/publish" "$pending/Arclight.app" "$dest"
    codesign --verify --deep --strict "$dest"
    echo "$dest"
fi
