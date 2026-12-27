#!/bin/bash
# Link a freestanding Darwin x86_64 image. A PIE would slide the PE window.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
source scripts/flags.sh
target=x86_64-apple-darwin
out=.work/cxbuild/arc/wine
mkdir -p .work/cxbuild/arc
cargo build --locked --offline --release --target "$target" -p arc-loader
plutil -lint engine/loader.plist
clang -arch x86_64 -m64 -o "$out" "target/$target/release/libarc_loader.a" \
  -Wl,-segalign,0x1000,-pagezero_size,0x1000,-sectcreate,__TEXT,__info_plist,engine/loader.plist \
  -Wl,-no_pie,-image_base,0x200000000,-no_huge,-no_fixup_chains,-segaddr,WINE_RESERVE,0x1000 \
  -Wl,-dead_strip,-S,-exported_symbol,_wine_main_preload_info
codesign --force --timestamp=none --sign - "$out"
codesign --verify --strict "$out"
nm -gU "$out" | grep ' _wine_main_preload_info$'
otool -l "$out" | awk '/segname/ {s=$2} /vmaddr/ && s=="WINE_RESERVE" {ok=($2=="0x0000000000001000")} /vmsize/ && ok && s=="WINE_RESERVE" {size=($2=="0x00000001fffff000")} END{exit !size}'
