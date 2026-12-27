// Repeat the audit from recorded QPC intervals without Wine or a GPU.
'use strict';
const {test} = require('node:test');
const assert = require('node:assert/strict');
const {spawnSync} = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {engines, check, collect, load, windows, inspect} = require('../scripts/samples.cjs');

test('first and last fifths preserve order and exact 60/120 Hz limits', () => {
  // At 1200 Hz, 10 and 20 ticks fall exactly on the two limits.
  const ticks = [10, 10, 11, 20, 21, 1, 10, 5, 20, 20];
  const sample = windows({ticks, frequency: 1200});
  assert.equal(sample.drift, -50);
  assert.equal(sample.over60, 1);
  assert.equal(sample.over120, 5);
  assert.equal(sample.worstMs, 17.5);
  assert.equal(windows({ticks: ticks.slice().reverse(), frequency: 1200}).drift, 100);
  assert.throws(() => windows({ticks: [1, 1, 1, 1, 0], frequency: 1200}));
});

const cases = [
  ['cx', 6, 1], ['arm', 12, 1], ['poll', 8, 1],
  ['cx', 6, 10], ['arm', 6, 10]
];
for (const [platform, rounds, scale] of cases) {
  test(`audit all ${platform} 0.3.1 CPU and D3D11 intervals at ${scale}x`, t => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'arclight-intervals-'));
    t.after(() => fs.rmSync(root, {recursive: true}));
    const suffix = scale === 1 ? '-031.json' : '-031-long.json';
    const file = path.join(__dirname, '..', 'docs', 'perf', platform + suffix);
    const data = load(file + '.gz');
    const expected = JSON.parse(fs.readFileSync(file, 'utf8'));
    assert.equal(data.platform, platform);
    assert.equal(data.rounds, rounds);
    assert.deepEqual(data.sha256, expected.sha256);
    for (const row of inspect(data)) {
      const reference = expected.workloads[row.mode].summary[row.engine];
      assert.equal(row.over60, reference.stalls16);
      assert.equal(row.over120, reference.stalls8);
      assert(Math.abs(row.rate - reference.median.fps) < 0.001);
    }
    fs.writeFileSync(path.join(root, 'binaries'), data.sha256.join('\n') + '\n');
    const save = (key, {frequency, ticks, report}) => {
      const raw = `Intervals ${frequency} ${ticks.join(' ')}\nArcReplay: ${JSON.stringify(report)}\n`;
      fs.writeFileSync(path.join(root, key + '.txt'), raw);
    };
    for (let n = 1; n <= rounds; n++) {
      for (const engine of engines[platform]) {
        for (const mode of ['cpu', 'offscreen']) {
          const key = `${n}-${engine}-${mode}`;
          const sample = data.samples[key];
          check(sample, mode);
          save(key, sample);
        }
      }
    }
    const audit = () => spawnSync(process.execPath, [
      path.join(__dirname, '..', 'scripts', 'replay.cjs'),
      root, String(rounds), platform, String(12000 * scale), String(2400 * scale)
    ], {encoding: 'utf8'});
    const run = audit();
    assert.equal(run.status, 0, run.stderr);
    assert.deepEqual(JSON.parse(fs.readFileSync(path.join(root, 'summary.json'), 'utf8')), expected);
    assert.deepEqual(collect(root), data);
    // One added second in an otherwise intact sample must fail the audit.
    const key = `1-${engines[platform][0]}-cpu`;
    const sample = data.samples[key];
    sample.ticks[0] += sample.frequency;
    save(key, sample);
    const bad = audit();
    assert.equal(bad.status, 1);
    assert.match(bad.stderr, /AssertionError/);
    assert(bad.stderr.includes(key + '.txt'));
  });
}
