'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {compare} = require('../scripts/compare-frame.cjs');

test('frame comparison counts changed pixels once and keeps the maximum unsigned channel delta', () => {
    const a = Buffer.alloc(2 * 2 * 4 + 20);
    const b = Buffer.from(a);
    a[0] = 255;
    b[1] = 30;
    b[11] = a[13] = 7;
    assert.deepEqual(compare(a, b, 2, 2), {
        vertices: 1, pixels: 4, changed: 3, maxChannelDeltaHistogram: {7: 2, 255: 1}
    });
    assert.equal(compare(a, a, 2, 2).changed, 0);
});

test('frame comparison rejects incomplete data and a single changed vertex bit', () => {
    const a = Buffer.alloc(4 + 20);
    const b = Buffer.from(a);
    b[23] = 1;
    assert.throws(() => compare(a, b, 1, 1), /vertex streams/);
    assert.throws(() => compare(a, b.subarray(1), 1, 1), /vertex count/);
    assert.throws(() => compare(a, a, 2, 1), /invalid frame/);
    assert.throws(() => compare(a, a, -1, 1));
});
