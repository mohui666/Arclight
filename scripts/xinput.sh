#!/bin/bash
# Build the Wine builtin DLLs, preserving the .spec and version resources.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/pe.sh
root=$PWD
cd .work/pebuild
modules=(xinput1_1 xinput1_2 xinput1_3 xinput1_4 xinputuap)
goals=()
for name in "${modules[@]}"; do goals+=("dlls/$name/all"); done
make -j"${JOBS:-3}" "${goals[@]}"
mkdir -p arc
patch -s -o - ../cx/dlls/xinput1_3/main.c <../../engine/xinput.patch >arc/pad.c
grep -q arc_pad_key arc/pad.c
for cpu in i686 x86_64; do
    trip="$cpu-w64-mingw32"
    if [ "$cpu" = i686 ]; then
        arch=i386-windows
        ccflags=(-msse2 -mpreferred-stack-boundary=2 -fno-omit-frame-pointer)
        ldflags=(-Wl,--disable-stdcall-fixup)
    else
        arch=x86_64-windows
        ccflags=(-mcx16 -mcmodel=small)
        ldflags=()
    fi
    dest="../cxbuild/arc/$arch"
    mkdir -p "$dest"
    # Emit a freestanding object. The Wine CRT provides i686 64-bit division.
    rustc --crate-type=lib -Cpanic=abort -Copt-level=3 --edition 2024 \
        --target "$cpu-pc-windows-gnu" --crate-name arc_xinput --emit=obj \
        --remap-path-prefix="$root=/arclight" -o "arc/$arch-input.o" ../../crates/xinput/src/lib.rs
    "$trip-gcc" -c -o "arc/$arch-pad.o" arc/pad.c -I../../engine -Idlls/xinput1_3 \
        -I../cx/dlls/xinput1_3 -Iinclude -I../cx/include -I../cx/include/msvcrt \
        -D_UCRT -D__WINESRC__ -D__WINE_PE_BUILD -Wall -Werror -Wno-packed-not-aligned \
        -fno-strict-aliasing -ffunction-sections -mlong-double-64 -O2 "${ccflags[@]}"
    for name in "${modules[@]}"; do
        lib="$dest/$name.dll"
        tools/winegcc/winegcc -o "$lib" --wine-objdir . --cc-cmd="$trip-gcc" -b "$trip" \
            -Wl,--wine-builtin -shared "../cx/dlls/$name/$name.spec" \
            "arc/$arch-pad.o" "arc/$arch-input.o" "dlls/$name/version.res" \
            "dlls/hid/$arch/libhid.a" "dlls/setupapi/$arch/libsetupapi.a" \
            "dlls/advapi32/$arch/libadvapi32.a" "dlls/user32/$arch/libuser32.a" \
            "libs/winecrt0/$arch/libwinecrt0.a" "libs/compiler-rt/$arch/libcompiler-rt.a" \
            "dlls/ucrtbase/$arch/libucrtbase.a" "dlls/kernel32/$arch/libkernel32.a" \
            "dlls/ntdll/$arch/libntdll.a" ${ldflags[@]+"${ldflags[@]}"} -Wl,--no-insert-timestamp
        "$trip-nm" "$lib" | grep -E ' [Tt] _?arc_pad_key$' >/dev/null
        "$trip-strip" --strip-unneeded "$lib"
        "$trip-objdump" -p "$lib" | grep -E 'DLL Name:|\+base\[.*\]  [0-9a-f]+ (DllMain|XInput)' >"arc/$arch-$name.exports"
        "$trip-objdump" -p "dlls/$name/$arch/$name.dll" | grep -E 'DLL Name:|\+base\[.*\]  [0-9a-f]+ (DllMain|XInput)' >"arc/$arch-$name.original"
        grep -q XInputGetState "arc/$arch-$name.exports"
        cmp "arc/$arch-$name.original" "arc/$arch-$name.exports"
        echo "$arch $name.dll"
    done
done
