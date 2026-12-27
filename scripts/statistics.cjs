'use strict';
const assert = require('node:assert/strict');

function median(xs) {
  assert(xs.length > 0 && xs.every(Number.isFinite));
  const sorted = [...xs].sort((a,b) => a-b);
  return (sorted[Math.floor((xs.length-1)/2)] + sorted[Math.floor(xs.length/2)]) / 2;
}

const tidy = x => Math.round(x * 10000) / 10000;

// A ratio of medians is not the median of the paired changes. Preserve both,
// and include the spread so drift between consecutive runs remains visible.
function changes(a, b, metric) {
  assert.equal(a.length, b.length);
  const values = a.map((r,i) => {
    const x = r[metric], y = b[i][metric];
    assert(Number.isFinite(x) && x > 0 && Number.isFinite(y) && y > 0);
    return (x/y - 1) * 100;
  });
  const middle = median(values);
  return { medianPercent:tidy(middle),
    madPoints:tidy(median(values.map(x => Math.abs(x-middle)))),
    rounds:values.map(tidy) };
}

module.exports = { median, tidy, changes };
