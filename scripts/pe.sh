#!/bin/bash
# Source from a component build in the project root. This is a Windows PE
# build tree, separate from the 64-bit Darwin Unix component build.
export PATH="$PWD/.work/host/bin:$HOME/.cargo/bin:$PATH"
source scripts/flags.sh
# Binutils strip rewrites the COFF timestamp unless this is set. Use the
# pinned source archive's timestamp to avoid spurious DLL upgrades.
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(stat -f %m .work/cx/dlls/xinput1_3/main.c)}"
for target in x86_64-pc-windows-gnu i686-pc-windows-gnu; do
    if ! rustup target list --installed | grep -qx "$target"; then
        rustup target add "$target"
    fi
done
mkdir -p .work/pebuild
if [ ! -f .work/pebuild/Makefile ]; then
    (
        cd .work/pebuild
        ../cx/configure --host=x86_64-apple-darwin --build=x86_64-apple-darwin \
            --enable-archs=i386,x86_64 --disable-tests --without-x --without-freetype \
            CC="clang -arch x86_64" CFLAGS="-O2 -g0"
    )
fi
grep -Eq '^PE_ARCHS = +i386 x86_64$' .work/pebuild/Makefile
