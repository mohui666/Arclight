# Source from the project root. Keep local usernames, registry paths, and the
# checkout directory out of panic locations in the packaged Rust executables.
# Keep bison functional even after the extracted build sources are removed.
export BISON_PKGDATADIR="$PWD/.work/host/share/bison"
# Explicit flags supplied by the developer take precedence. Rust's encoded
# list also works for a directory name that contains spaces or non-ASCII text.
if [ -z "${CARGO_ENCODED_RUSTFLAGS+x}" ] && [ -z "${RUSTFLAGS+x}" ]; then
    export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"$'\037'"--remap-path-prefix=$PWD=/arclight"
fi
