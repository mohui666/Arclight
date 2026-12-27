// Export only the measured guest counters and their metadata. Omit warmups,
// shell logs, executable paths, local settings and system information.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const zlib = require('node:zlib');
const {median, tidy} = require('./statistics.cjs');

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

function load(file) {
  const data = JSON.parse(zlib.gunzipSync(fs.readFileSync(file), {maxOutputLength: 24 * 1024 * 1024}));
  assert(typeof data.platform === 'string' && Object.hasOwn(engines, data.platform));
  assert(Number.isInteger(data.rounds) && data.rounds >= 1 && data.rounds <= 99);
  return data;
}

// Compare equally sized parts of the same run, always in execution order.
// With equal sample counts the throughput ratio is first time / last time.
function windows({ticks, frequency}) {
  const size = Math.floor(ticks.length / 5);
  assert(size > 0);
  let first = 0, last = 0, total = 0, worst = 0, over60 = 0, over120 = 0;
  for (let i = 0; i < ticks.length; i++) {
    const t = ticks[i];
    if (i < size) first += t;
    if (i >= ticks.length - size) last += t;
    total += t;
    if (t > worst) worst = t;
    if (t * 60 > frequency) over60++;
    if (t * 120 > frequency) over120++;
  }
  assert(first > 0 && last > 0 && Number.isSafeInteger(total));
  return {rate: ticks.length * frequency / total, seconds: total / frequency,
    drift: (first / last - 1) * 100, worstMs: 1000 * worst / frequency, over60, over120};
}

function inspect({platform, rounds, samples}) {
  const rows = [];
  for (const mode of ['cpu', 'offscreen']) {
    for (const engine of engines[platform]) {
      const runs = [];
      for (let n = 1; n <= rounds; n++) {
        const sample = samples[`${n}-${engine}-${mode}`];
        check(sample, mode);
        runs.push(windows(sample));
      }
      const values = key => runs.map(r => r[key]);
      const sum = key => values(key).reduce((a, b) => a + b, 0);
      rows.push({engine, mode, rounds, rate: tidy(median(values('rate'))),
        seconds: tidy(sum('seconds')), changePct: tidy(median(values('drift'))),
        worstMs: tidy(Math.max(...values('worstMs'))), over60: sum('over60'), over120: sum('over120')});
    }
  }
  return rows;
}

module.exports = {engines, check, collect, load, windows, inspect};

if (require.main === module) {
  const [root, dest] = process.argv.slice(2);
  assert(root && dest, 'node scripts/samples.cjs RESULTS_DIR NEW_FILE.json.gz | --inspect FILE.json.gz');
  if (root === '--inspect') {
    console.table(inspect(load(dest)));
  } else {
    const json = JSON.stringify(collect(root)) + '\n';
    fs.writeFileSync(dest, zlib.gzipSync(json, {level: 9}), {flag: 'wx'});
  }
}
