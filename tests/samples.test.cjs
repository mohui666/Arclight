// Repeat the audit from recorded QPC intervals without Wine or a GPU.
'use strict';
const {test} = require('node:test');
const assert = require('node:assert/strict');
const {spawnSync} = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const zlib = require('node:zlib');
const {engines, check, collect} = require('../scripts/samples.cjs');

for (const [platform, rounds] of Object.entries({cx: 6, arm: 12, poll: 8})) {
  test(`audit all ${platform} 0.3.1 CPU and D3D11 intervals`, t => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'arclight-intervals-'));
    t.after(() => fs.rmSync(root, {recursive: true}));
    const file = path.join(__dirname, '..', 'docs', 'perf', platform + '-031.json');
    const archive = fs.readFileSync(file + '.gz');
    const data = JSON.parse(zlib.gunzipSync(archive, {maxOutputLength: 4 * 1024 * 1024}));
    const expected = JSON.parse(fs.readFileSync(file, 'utf8'));
    assert.equal(data.platform, platform);
    assert.equal(data.rounds, rounds);
    assert.deepEqual(data.sha256, expected.sha256);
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
      root, String(rounds), platform, '12000', '2400'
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
