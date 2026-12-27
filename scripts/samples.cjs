// Export only the measured guest counters and their metadata. Omit warmups,
// shell logs, executable paths, local settings and system information.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const zlib = require('node:zlib');

const engines = {
  cx: ['devel', 'stock', 'arc'],
  arm: ['stock', 'arc'],
  poll: ['0', '4500', '10000', 'arc']
};
const numbers = [
  'arch', 'actors', 'jobs', 'frames', 'width', 'height', 'seconds', 'cpuMs',
  'fps', 'p50', 'p95', 'p99', 'p999', 'low1', 'over8', 'over16'
];

function check(sample, mode) {
  assert.deepEqual(Object.keys(sample).sort(), ['frequency', 'report', 'ticks']);
  const {report, frequency, ticks} = sample;
  const digests = ['state', 'geometry', 'pixels'];
  assert.deepEqual(Object.keys(report).sort(), ['mode', ...numbers, ...digests].sort());
  assert.equal(report.mode, mode);
  for (const key of numbers) assert(Number.isFinite(report[key]) && report[key] >= 0);
  for (const key of digests) {
    assert.equal(typeof report[key], 'string');
    assert.match(report[key], /^[a-f0-9]{8}$/);
  }
  assert(Number.isSafeInteger(frequency) && frequency > 0);
  assert(Array.isArray(ticks) && ticks.length === report.frames && ticks.length > 0);
  assert(ticks.every(t => Number.isSafeInteger(t) && t >= 0));
}

function collect(root) {
  const read = file => fs.readFileSync(path.join(root, file), 'utf8');
  const {platform, rounds} = JSON.parse(read('summary.json'));
  assert(typeof platform === 'string' && Object.hasOwn(engines, platform));
  assert(Number.isInteger(rounds) && rounds >= 1 && rounds <= 99);
  const sha256 = read('binaries').trim().split(/\s+/);
  assert.equal(sha256.length, {cx: 2, arm: 5, poll: 3}[platform]);
  for (const digest of sha256) assert.match(digest, /^[a-f0-9]{64}$/);
  const samples = {};
  for (let n = 1; n <= rounds; n++) {
    for (const engine of engines[platform]) {
      for (const mode of ['cpu', 'offscreen']) {
        const key = `${n}-${engine}-${mode}`;
        const lines = read(key + '.txt').split(/\r?\n/);
        const results = lines.filter(s => s.startsWith('ArcReplay: '));
        const counters = lines.filter(s => s.startsWith('Intervals '));
        assert.equal(results.length, 1);
        assert.equal(counters.length, 1);
        const report = JSON.parse(results[0].slice(11));
        const [frequency, ...ticks] = counters[0].slice(10).split(' ').map(Number);
        check({report, frequency, ticks}, mode);
        samples[key] = {report, frequency, ticks};
      }
    }
  }
  return {platform, rounds, sha256, samples};
}
module.exports = {engines, check, collect};

if (require.main === module) {
  const [root, dest] = process.argv.slice(2);
  assert(root && dest, 'node scripts/samples.cjs RESULTS_DIR NEW_FILE.json.gz');
  const json = JSON.stringify(collect(root)) + '\n';
  fs.writeFileSync(dest, zlib.gzipSync(json, {level: 9}), {flag: 'wx'});
}
