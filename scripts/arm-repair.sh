#!/bin/bash
# Offline reproduction of an incomplete wineboot. Mutate a disposable
# clone of a freshly created probe prefix, never a Steam prefix.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/arm-test-env.sh
prefix="$base/Bottles/repair"
cp -cR "$base/Bottles/validation" "$prefix"
test "$(cat "$prefix/.arc-ready")" = arm-995-1
printf 'unrelated-data\n' >"$prefix/drive_c/keep.txt"
node - "$prefix/system.reg" <<'NODE'
const fs = require('node:fs');
const assert = require('node:assert/strict');
const file = process.argv[2];
assert(file.includes('/.work/arm-run.') && file.endsWith('/Bottles/repair/system.reg'));
assert(fs.lstatSync(file).isFile());
const data=fs.readFileSync(file,'latin1');
const sections=data.split(/(?=^\[)/m);
const broken=sections.filter(s=>!s.startsWith(String.raw`[System\\ControlSet001\\Services\\RpcSs]`));
assert.equal(sections.length-broken.length,1);
fs.writeFileSync(file+'.test',broken.join(''),'latin1');
fs.renameSync(file+'.test',file);
NODE
"$app" --arm64 --init repair
grep -Fq '[System\\ControlSet001\\Services\\RpcSs]' "$prefix/system.reg"
grep -Fq '[System\\ControlSet001\\Services\\SamSs]' "$prefix/system.reg"
grep -iq 'wineboot.exe' "$base/Logs/repair.events"
test "$(cat "$prefix/drive_c/keep.txt")" = unrelated-data
cp "$base/Logs/repair.events" "$sandbox/events"
"$app" --arm64 --init repair
cmp "$sandbox/events" "$base/Logs/repair.events"
echo 'ARM64: repaired missing RpcSs despite a stale completion marker, retained user file, no second wineboot'
