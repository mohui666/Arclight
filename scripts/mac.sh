#!/bin/bash
# Rebuild only the WineCX Mac driver against its own revision of win32u.
# The temporary link copy of win32u is never deployed to a runtime.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PWD/.work/host/bin:$HOME/.cargo/bin:$PATH"
source scripts/flags.sh
export LC_ALL=C
cargo build --release --locked --offline --target x86_64-apple-darwin -p arc-mac
cd .work/cxbuild
mkdir -p arc
make -j"${JOBS:-3}" 'CFLAGS=-O2 -g0 -DSONAME_LIBVULKAN=\"libMoltenVK.dylib\"' dlls/winemac.drv/winemac.so
# Replace the contiguous set of mode list functions. Keep mode changes, window
# presentation and DPI bindings in the upstream driver.
awk '
    /^static CFDictionaryRef create_mode_dict\(/ { print "#include \"mac-modes.h\""; skip=1; begin++ }
    /^void check_retina_status\(/ && skip { skip=0; end++ }
    !skip { print }
    END { if (begin!=1 || end!=1) exit 1 }
' ../cx/dlls/winemac.drv/display.c >arc/mac-display.c
clang -arch x86_64 -std=gnu23 -m64 -c -o arc/mac-display.o arc/mac-display.c \
    -Idlls/winemac.drv -I../cx/dlls/winemac.drv -I../../engine -Iinclude -I../cx/include \
    -D__WINESRC__ -DWINE_UNIX_LIB -Wall -pipe -fcf-protection=none -fvisibility=hidden \
    -fno-stack-protector -fno-strict-aliasing -fPIC -fasynchronous-unwind-tables -O2 -g0
objects=()
for f in dlls/winemac.drv/*.o; do
    case "$f" in */display.o) continue ;; esac
    objects+=("$f")
done
nm -gU dlls/winemac.drv/winemac.so | awk '{print $3}' | sort -u >arc/winemac.exports
grep -qx '_macdrv_functions' arc/winemac.exports
clang -arch x86_64 -m64 -dynamiclib -install_name @rpath/winemac.so -Wl,-rpath,@loader_path/ \
    -Wl,-dead_strip,-S,-exported_symbols_list,arc/winemac.exports \
    -o arc/winemac.so "${objects[@]}" arc/mac-display.o \
    ../../target/x86_64-apple-darwin/release/libarc_mac.a \
    dlls/ntdll/ntdll.so dlls/win32u/win32u.so -framework AppKit -framework Carbon \
    -framework Foundation -framework IOKit -framework Metal -framework OpenGL \
    -framework QuartzCore -framework Security
codesign --force --timestamp=none --sign - arc/winemac.so
codesign --verify --strict arc/winemac.so
nm -gU arc/winemac.so | awk '{print $3}' | sort -u >arc/winemac.rust-exports
cmp arc/winemac.exports arc/winemac.rust-exports
nm arc/winemac.so | grep ' _arc_mac_select$'
