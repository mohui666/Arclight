#!/bin/bash
# Build a source-only archive by allowlist. Ignore the machine's Steam data,
# downloaded third-party binaries, screenshots, build cache and Git metadata.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p dist .work
stage=$(mktemp -d "$PWD/.work/src-archive.XXXXXX")
trap 'rm -rf "$stage"' EXIT
dest="$stage/Arclight"
mkdir "$dest"
export COPYFILE_DISABLE=1
cp -R .gitattributes .gitignore Cargo.toml Cargo.lock LICENSE README.md deny.toml crates engine scripts tests ui docs "$dest"
(
    cd "$stage"
    zip -q -r -X source.zip Arclight -x '*/.DS_Store' '*.log' '*/.*.swp'
    unzip -tq source.zip
)
mv "$stage/source.zip" dist/Arclight-source.zip
(
    cd dist
    files=(Arclight-source.zip)
    for bundle in Arclight.zip arm64/Arclight.zip; do
        if [ -f "$bundle" ]; then files+=("$bundle"); fi
    done
    shasum -a 256 "${files[@]}" > SHA256SUMS
    shasum -a 256 --check SHA256SUMS
)
