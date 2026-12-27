#!/bin/bash
# End-to-end check of the bundled Windows probes. All state and graphics DLLs
# are in a disposable app home. Steam and library games are never started.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
app="${ARCLIGHT_BIN:-$root/target/release/arclight}"
mkdir -p .work
stage=$(mktemp -d "$root/.work/pixels.XXXXXX")
trap 'rm -rf "$stage"' EXIT
export ARCLIGHT_HOME="$stage/app"
mkdir -p "$ARCLIGHT_HOME"
if [ -z "${ARCLIGHT_RUNTIME_SOURCE:-}" ] && [ -f "$HOME/Library/Application Support/Arclight/Runtime/arc-version" ]; then
    export ARCLIGHT_RUNTIME_SOURCE="$HOME/Library/Application Support/Arclight/Runtime"
fi
server="$ARCLIGHT_HOME/Runtime/Wine/bin/wineserver"
log="$ARCLIGHT_HOME/Logs/pixels.log"
failed=0
if [ "$#" -eq 0 ]; then set -- dxvk dxmt wine; fi
for backend in "$@"; do
    case "$backend" in dxvk|dxmt|wine) ;; *) echo "Unknown backend: $backend" >&2; exit 2 ;; esac
    for dpi in ${ARCLIGHT_TEST_DPI:-192}; do
        case "$dpi" in 96|120|144|168|192) ;; *) echo "Unknown DPI: $dpi" >&2; exit 2 ;; esac
        printf '{"settings":{"pixels":{"renderer":"%s","dpi":%d}}}\n' "$backend" "$dpi" >"$ARCLIGHT_HOME/library.json"
        report="$stage/$backend-$dpi.json"
        if ! "$app" --cx --pixels pixels >"$report"; then
            cat "$report" >&2
            if [ -f "$log" ]; then LC_ALL=C tail -12 "$log" >&2; fi
            failed=1
        else
            cat "$report"
            node - "$report" "$backend" "$dpi" <<'NODE'
const [path, backend, dpi] = process.argv.slice(2);
const report = require(path);
const assert = require('node:assert/strict');
assert.equal(report.passed, true);
assert.equal(report.renderer, backend);
assert.equal(report.requested, Number(dpi));
assert.deepEqual(report.readings.map(r=>r.arch),[64,32]);
for (const r of report.readings) {
    assert.equal(r.api, backend === 'wine' ? 9 : 11);
    assert.equal(r.dpi, Number(dpi));
    assert.equal(r.width * r.height, r.pixels);
    assert.ok(r.pixels > 0);
    assert.equal(r.mismatch, 0);
}
NODE
        fi
        if [ -x "$server" ]; then WINEPREFIX="$ARCLIGHT_HOME/Bottles/pixels" "$server" -w; fi
    done
done
exit "$failed"
