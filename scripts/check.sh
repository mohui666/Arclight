#!/bin/bash
# Local regression suite. No part of this script starts Steam or a library game.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
jobs=${JOBS:-3}
source scripts/flags.sh
scripts/bootstrap.sh
cargo fmt --all --check
cargo clippy --release --locked --offline --target x86_64-pc-windows-gnu -p arc-window -- -D warnings
cargo clippy --release --locked --offline --target aarch64-pc-windows-gnullvm -p arc-window -- -D warnings
cargo clippy --release --locked --offline -j "$jobs" -p arc-server --all-targets --features wine12 -- -D warnings
cargo test --release --locked --offline -j "$jobs" -p arc-server --features wine12
cargo clippy --release --locked --offline -j "$jobs" --workspace --all-targets -- -D warnings
cargo test --release --locked --offline -j "$jobs" --workspace
node --check ui/arc.js
node --test tests/display.test.cjs
scripts/parity.sh
scripts/loadorder.sh --built
scripts/timeouts.sh --built
scripts/multiwait.sh --built
scripts/guard.sh --built
case "${1:-}" in
    "") ;;
    --windows-api) scripts/wincheck.sh ;;
    --arm) scripts/arm-check.sh ;;
    --all) scripts/wincheck.sh; scripts/pixels.sh; scripts/arm-check.sh ;;
    *) echo "usage: scripts/check.sh [--windows-api|--arm|--all]" >&2; exit 2 ;;
esac
