#!/bin/bash
# New, reused and corrupted Windows system images. Never pass an existing
# prefix to this script. Only app runtimes are read from the host machine.
set -euo pipefail
cd "$(dirname "$0")/.."
app="${ARCLIGHT_BIN:-$PWD/target/release/arclight}"
stage=$(mktemp -d "$PWD/.work/blanks.XXXXXX")
trap 'rm -rf "$stage"' EXIT
unset ARCLIGHT_NO_PREFIX_CACHE
export ARCLIGHT_HOME="$stage/home"
export ARCLIGHT_RUNTIME_SOURCE="${ARCLIGHT_RUNTIME_SOURCE:-$HOME/Library/Application Support/Arclight/Runtime}"
export ARCLIGHT_ARM_SOURCE="${ARCLIGHT_ARM_SOURCE:-$HOME/Library/Application Support/Arclight/ARM64/Runtime/MetalSharp-Wine.app}"
if [ "$#" = 0 ]; then set -- cx arm64; fi
init() {
    local start
    start=$(perl -MTime::HiRes=time -e 'print time')
    "$app" "--$host" --init "$1"
    perl -MTime::HiRes=time -e 'printf "%s %s %.3f seconds\n", $ARGV[0],$ARGV[1],time-$ARGV[2]' "$host" "$1" "$start"
}
for host in "$@"; do
    case "$host" in
        cx) data="$ARCLIGHT_HOME" ;;
        arm64) data="$ARCLIGHT_HOME/ARM64" ;;
        *) exit 2 ;;
    esac
    "$app" "--$host" --prepare
    first="$data/Bottles/first"
    second="$data/Bottles/second"
    init first
    images=("$data"/Base-*)
    test "${#images[@]}" = 1 && test -s "${images[0]}/sha256" || { echo "No system image" >&2; exit 1; }
    image="${images[0]}/image"
    test "$(stat -f %Lp "${images[0]}")" = 700
    test ! -e "$image/.arc-graphics"
    echo 'first environment only' >"$first/drive_c/check.txt"
    init second
    grep -q 'verified clean system image' "$data/Logs/second.log"
    test ! -e "$second/drive_c/check.txt"
    test ! -e "$image/drive_c/check.txt"
    test "$(readlink "$second/dosdevices/c:")" = ../drive_c
    test "$(cat "$second/.arc-display")" = 192
    node - "$first" "$second" <<'NODE'
const assert = require('node:assert/strict');
const fs = require('node:fs');
const regs=process.argv.slice(2).map(p=>fs.readFileSync(p+'/system.reg','utf8'));
for (const key of ['MachineGuid', 'MachineId']) {
    const values=regs.map(text=>text.match(new RegExp('^"'+key+'"="([0-9a-f-]{36})"', 'mi'))?.[1]);
    assert.ok(values[0] && values[1] && values[0]!==values[1], 'independent '+key);
}
for (const text of regs) {
    assert(!text.includes('.blank-'), 'unpublished source path persisted');
    for (const service of ['RpcSs','SamSs']) assert(text.includes(String.raw`[System\\ControlSet001\\Services\\${service}]`));
}
NODE
    "$app" "--$host" --pixels second
    echo 'changed copy' >"$second/drive_c/check.txt"
    test "$(cat "$first/drive_c/check.txt")" = 'first environment only'
    # Modify only our disposable image. A digest mismatch must start from
    # Wine, without deleting the first or second environment.
    echo 'untrusted' >"$image/drive_c/unexpected.txt"
    init recovery
    test ! -e "$data/Bottles/recovery/drive_c/unexpected.txt"
    test ! -e "$image/drive_c/unexpected.txt"
    test -f "$data"/InvalidBase-*/image/drive_c/unexpected.txt
    init restored
    grep -q 'verified clean system image' "$data/Logs/restored.log"
    test ! -e "$data/Bottles/restored/drive_c/unexpected.txt"
    ARCLIGHT_NO_PREFIX_CACHE=1 init control
    if grep -q 'verified clean system image' "$data/Logs/control.log"; then exit 1; fi
    printf '{"settings":{"alternate":{"renderer":"dxmt","dpi":144}}}\n' >"$data/library.json"
    init alternate
    grep -q 'verified clean system image' "$data/Logs/alternate.log"
    test "$(cat "$data/Bottles/alternate/.arc-display")" = 144
    test "$(cat "$second/.arc-display")" = 192
    "$app" "--$host" --pixels alternate
    test "$(cat "$second/drive_c/check.txt")" = 'changed copy'
    test "$(cat "$first/drive_c/check.txt")" = 'first environment only'
    echo "$host: separate identities, independent writes and clean recovery passed"
done
