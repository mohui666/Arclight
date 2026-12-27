#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [ "${1:-}" != "--built" ]; then scripts/server.sh; fi
cd .work/cxbuild
# Compile the actual scheduling functions from each source. The other parts
# of fd.c depend on a full running server and aren't involved in this test.
for version in stock rust; do
    source=../cx/server/fd.c
    if [ "$version" = rust ]; then source=arc/fd.c; fi
    sed -n -e '/^struct timeout_user$/,/^static const timeout_t user_shared_data_timeout =/p' \
        -e '/^struct timeout_user \*add_timeout_user(/,/^\/\* return a text description/p' \
        -e '/^static int get_next_timeout( struct timespec \*ts )$/,/^}/p' "$source" >arc/timeout-impl.h
    clang -arch x86_64 -std=gnu23 -O2 -Wall -Werror -Iarc -Iserver -I../cx/server -Iinclude -I../cx/include \
        -D__WINESRC__ -DWINE_UNIX_LIB "-DCHECK_$version" -c ../../tests/timeouts.c -o "arc/$version-timeouts.o"
done
clang -arch x86_64 -o arc/stock-timeouts arc/stock-timeouts.o
clang -arch x86_64 -Wl,-dead_strip -o arc/rust-timeouts arc/rust-timeouts.o \
    ../../target/x86_64-apple-darwin/release/libarc_server.a -framework Security -framework CoreFoundation -liconv
arc/stock-timeouts >arc/stock-timeouts.bin
arc/rust-timeouts >arc/rust-timeouts.bin
cmp arc/stock-timeouts.bin arc/rust-timeouts.bin
echo '50,000 timeout operations · identical order, delay and timespec'
rm -f arc/{stock,rust}-timeouts.bin
if [[ " $* " == *" --bench "* ]]; then
    printf "implementation\tcount\truns\tcallbacks\tseconds\n"
    for pair in "16 50000" "128 4000" "1024 200" "8192 5"; do
        for i in 1 2 3 4 5; do
            for version in stock rust; do
                printf "%s\t" "$version"
                "arc/$version-timeouts" $pair
            done
        done
    done
fi
