#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p .work/cxbuild/arc
export PATH="$HOME/.cargo/bin:$PATH"
source scripts/flags.sh
(
    export PATH="$PWD/.work/llvm-arm/bin:$PATH"
    export CARGO_TARGET_AARCH64_PC_WINDOWS_GNULLVM_LINKER="$PWD/.work/llvm-arm/bin/aarch64-w64-mingw32-clang"
    cargo rustc --offline --locked --release -p arc-window --target aarch64-pc-windows-gnullvm -- \
        -L native="$PWD/.work/llvm-arm/aarch64-w64-mingw32/lib" -l static=unwind \
        -C link-arg=-Wl,--no-insert-timestamp -C strip=symbols
    cp target/aarch64-pc-windows-gnullvm/release/arc-window.exe .work/cxbuild/arc/ArcWindowArm.exe
    llvm-objdump -p .work/cxbuild/arc/ArcWindowArm.exe >.work/arm-imports
    if grep -qi libunwind.dll .work/arm-imports; then echo "Unexpected dynamic ARM unwind runtime" >&2; exit 1; fi
)
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
cargo rustc --offline --locked --release -p arc-window --target x86_64-pc-windows-gnu -- \
    -C link-arg=-Wl,--no-insert-timestamp -C strip=symbols
cp target/x86_64-pc-windows-gnu/release/arc-window.exe .work/cxbuild/arc/ArcWindow.exe
common=(-std=c++17 -O2 -Wall -Wextra -Werror -static -mwindows -s -Wl,--no-insert-timestamp -ld3d11 -ldxgi -ld3dcompiler -luuid)
rustc --crate-type=lib -Cpanic=abort -Copt-level=3 --edition 2024 \
    --target x86_64-pc-windows-gnu --crate-name arc_replay --emit=obj \
    --remap-path-prefix="$PWD=/arclight" -o .work/cxbuild/arc/replay.o crates/replay/src/lib.rs
x86_64-w64-mingw32-g++ tests/arc_run.cpp .work/cxbuild/arc/replay.o \
    -o .work/cxbuild/arc/ArcRun.exe "${common[@]}" -lxinput1_4
for bits in 64 32; do
    arch=x86_64
    if [ "$bits" = 32 ]; then arch=i686; fi
    "$arch-w64-mingw32-gcc" tests/controllers.c -o ".work/cxbuild/arc/ArcInput$bits.exe" \
        -O2 -Wall -Wextra -Werror -mwindows -s -Wl,--no-insert-timestamp
    "$arch-w64-mingw32-g++" tests/pixels.cpp tests/pixels9.cpp -o ".work/cxbuild/arc/ArcPixel$bits.exe" \
        "${common[@]}" -ld3d9
done
