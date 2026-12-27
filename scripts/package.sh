#!/bin/bash
# Local ad-hoc signed bundle. No user data or third-party runtime is packaged.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
scripts/bootstrap.sh
mkdir -p dist .work/Arclight.iconset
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
cp .work/cxbuild/arc/{ArcRun.exe,ArcPixel32.exe,ArcPixel64.exe,wine,wineserver,ntdll.so} .work/Arclight.icns LICENSE engine/NOTICE .work/cx/AUTHORS "$res"
cp .work/cxbuild/arc/{SDL2.dll,README-SDL.txt} engine/SDL2-LICENSE.txt "$res"
cp .work/cxbuild/arc/{ArcInput32.exe,ArcInput64.exe,ArcWindow.exe} "$res"
while read -r digest file; do
    mkdir -p "$res/$(dirname "$file")"
    cp ".work/cxbuild/arc/$file" "$res/$file"
done < engine/pe-original.sha256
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
<key>LSMinimumSystemVersion</key><string>14.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSPrincipalClass</key><string>NSApplication</string>
<key>NSHumanReadableCopyright</key><string>Arclight · LGPL-2.1-or-later</string>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
for file in wine wineserver ntdll.so; do codesign --verify --strict "$res/$file"; done
codesign --force --timestamp=none --sign - "$app"
codesign --verify --deep --strict --verbose=2 "$app"
swiftc scripts/publish.swift -o "$build/publish"
"$build/publish" "$app" "$PWD/dist/Arclight.app"
ditto -c -k --keepParent --norsrc dist/Arclight.app "$build/Arclight.zip"
unzip -tq "$build/Arclight.zip"
mv "$build/Arclight.zip" dist/Arclight.zip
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
    ditto dist/Arclight.app "$pending/Arclight.app"
    codesign --verify --deep --strict "$pending/Arclight.app"
    "$build/publish" "$pending/Arclight.app" "$dest"
    codesign --verify --deep --strict "$dest"
    echo "$dest"
fi
