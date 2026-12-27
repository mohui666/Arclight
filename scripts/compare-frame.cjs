// Diagnostic only. Keep the strict checksum requirement in replay.cjs for
// performance tests that share the same renderer implementation.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
function compare(left, right, width, height) {
    assert(Number.isSafeInteger(width) && width > 0 && Number.isSafeInteger(height) && height > 0);
    const end = width * height * 4;
    assert(left.length > end && (left.length - end) % 20 === 0, 'invalid frame or vertex data');
    assert.equal(left.length, right.length, 'different frame or vertex count');
    assert(left.subarray(end).equals(right.subarray(end)), 'different vertex streams');
    const histogram = {};
    let changed = 0;
    for (let i = 0; i < end; i += 4) {
        if (left.readUInt32LE(i) === right.readUInt32LE(i)) continue;
        let delta = 0;
        for (let c = i; c < i + 4; c++) delta = Math.max(delta, Math.abs(left[c] - right[c]));
        histogram[delta] = (histogram[delta] || 0) + 1;
        changed++;
    }
    return {vertices: (left.length - end) / 20, pixels: end / 4, changed, maxChannelDeltaHistogram: histogram};
}
function report(directory) {
    const read = file => fs.readFileSync(path.join(directory, file));
    const frames = [];
    let reference;
    for (const host of ['cx', 'arm64']) {
        let checksum;
        for (const pass of [1, 2]) {
            const r = JSON.parse(read(`${host}-${pass}.json`));
            assert.equal(r.host, host === 'cx' ? 'x86_64' : 'arm64');
            assert.equal(r.renderer, 'dxmt');
            assert.equal(r.mode, 'offscreen');
            assert.equal(r.frames, 360);
            for (const key of ['geometry', 'state', 'pixels']) assert.match(r[key], /^[0-9a-f]{8}$/);
            const run = {width: r.width, height: r.height, geometry: r.geometry, state: r.state};
            if (reference) assert.deepEqual(run, reference);
            else reference = run;
            if (pass === 1) checksum = r.pixels;
            else assert.equal(r.pixels, checksum, 'non-repeatable pixel checksum');
        }
        frames.push(read(`${host}.frame`));
    }
    return {...reference, ...compare(frames[0], frames[1], reference.width, reference.height)};
}
module.exports = {compare, report};
if (require.main === module) console.log(JSON.stringify(report(process.argv[2])));
