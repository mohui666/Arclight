#!/bin/bash
# Build the pinned Unix compatibility components and Windows PE libraries.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
source scripts/flags.sh
jobs="${JOBS:-3}"
export PATH="$root/.work/host/bin:$HOME/.cargo/bin:$PATH"
mkdir -p .work/cxbuild
for tool in clang make rustup cargo shasum perl curl x86_64-w64-mingw32-g++ i686-w64-mingw32-g++ node swiftc; do
    command -v "$tool" >/dev/null || { echo "缺少 $tool" >&2; exit 1; }
done
targets=(x86_64-pc-windows-gnu aarch64-pc-windows-gnullvm)
mac_targets=(--target aarch64-apple-darwin)
if [ "${ARCLIGHT_ARM_ONLY:-0}" != 1 ]; then
    targets+=(x86_64-apple-darwin)
    mac_targets+=(--target x86_64-apple-darwin)
fi
for target in "${targets[@]}"; do
    if ! rustup target list --installed | grep -qx "$target"; then rustup target add "$target"; fi
done
if ! cargo fetch --locked --offline "${mac_targets[@]}" >/dev/null 2>&1; then
    cargo fetch --locked "${mac_targets[@]}"
fi
if ! cargo tree --locked --offline --target x86_64-pc-windows-gnu -p arc-window >/dev/null 2>&1; then
    cargo tree --locked --target x86_64-pc-windows-gnu -p arc-window >/dev/null
fi
if ! cargo tree --locked --offline --target aarch64-pc-windows-gnullvm -p arc-window >/dev/null 2>&1; then
    cargo tree --locked --target aarch64-pc-windows-gnullvm -p arc-window >/dev/null
fi
cd .work
fetch() {
    local digest="$1" path="$2" url="$3"
    if [ ! -f "$path" ]; then
        curl --fail --location --retry 3 --proto '=https' --proto-redir '=https' -o "$path.part" "$url"
        printf '%s  %s\n' "$digest" "$path.part" | shasum -a 256 --check
        mv "$path.part" "$path"
    fi
    printf '%s  %s\n' "$digest" "$path" | shasum -a 256 --check
}
if [ "${ARCLIGHT_ARM_ONLY:-0}" != 1 ]; then
    rev=9f3f6447844add700bc0dde650e4f398fd5f69ab
    fetch a248a69e794b0dcfc86fea82dc5b67070611ca285e5033c9cba1fd4f56fd6a6b winecx.tar.gz \
        "https://codeload.github.com/dappermint/winecx/tar.gz/$rev"
    if [ ! -f cx/configure ]; then
        mkdir -p cx
        tar -xzf winecx.tar.gz --strip-components 1 -C cx
    fi
    grep -Eq '^#define SERVER_PROTOCOL_VERSION +1814$' cx/include/wine/server_protocol.h
fi
arm_rev=dd674e68b19fa02d8c8fdc4d0da47112602b225c
fetch aceb9893d5fe565e87b0c803bf614a865641f48105d8663840b1f7e12a672697 winearm.tar.gz \
    "https://codeload.github.com/metalsharp/MetalSharp-Wine/tar.gz/$arm_rev"
if [ ! -f winearm/configure ]; then
    mkdir -p winearm
    tar -xzf winearm.tar.gz --strip-components 1 -C winearm
fi
grep -Eq '^#define SERVER_PROTOCOL_VERSION +995$' winearm/include/wine/server_protocol.h
if [ ! -x llvm-arm/bin/aarch64-w64-mingw32-clang ]; then
    fetch b4351e7d29b9b0a706802a29e9006b0c617e06608d8d781d521d463c783bf46c arm-llvm.tar.xz \
        https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/llvm-mingw-20261215-ucrt-macos-universal.tar.xz
    mkdir -p llvm-arm
    tar xf arm-llvm.tar.xz --strip-components 1 -C llvm-arm
fi
fetch d72b0728a315ab25ad43123b89baa2ab6fd7c335a43f737213685d29fd2aa4fe sdl2.zip \
    "https://github.com/libsdl-org/SDL/releases/download/release-2.32.10/SDL2-2.32.10-win32-x86.zip"
mkdir -p cxbuild/arc
unzip -p sdl2.zip SDL2.dll >cxbuild/arc/SDL2.dll
unzip -p sdl2.zip README-SDL.txt >cxbuild/arc/README-SDL.txt
if [ ! -x host/bin/bison ]; then
    fetch 9bba0214ccf7f1079c5d59210045227bcf619519840ebfa80cd3849cff5a5bf2 bison.tar.xz \
        https://ftp.gnu.org/gnu/bison/bison-3.8.2.tar.xz
    tar -xf bison.tar.xz
    ( cd bison-3.8.2
      ./configure --prefix="$root/.work/host" --disable-nls
      make -j"$jobs" install )
fi
mkdir -p armbuild
cd armbuild
if [ ! -f Makefile ]; then
    ../winearm/configure --host=aarch64-apple-darwin --build=aarch64-apple-darwin \
      --enable-win64 --disable-tests --without-x --without-freetype \
      CC="clang -arch arm64" CFLAGS="-O2 -g0"
fi
make -j"$jobs" server/wineserver
cd "$root"
scripts/server.sh arm
if [ "${ARCLIGHT_ARM_ONLY:-0}" = 1 ]; then
    scripts/probe.sh
    cargo build -j"$jobs" --release --offline --locked -p arclight --features arm-only
    exit 0
fi
cd .work/cxbuild
if [ ! -f Makefile ]; then
    ../cx/configure --host=x86_64-apple-darwin --build=x86_64-apple-darwin \
      --enable-win64 --disable-tests --without-x --without-freetype \
      CC="clang -arch x86_64" CFLAGS="-O2 -g0"
fi
make -j"$jobs" server/wineserver loader/wine
cd "$root"
scripts/server.sh
scripts/loader.sh
scripts/ntdll.sh
scripts/mac.sh
scripts/xinput.sh
scripts/probe.sh
cargo build -j"$jobs" --release --offline --locked -p arclight
