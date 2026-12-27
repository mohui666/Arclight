// Audit the raw frames, including slow frames, before comparing any engines.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const [root, repeats, platform='cx', cpuFrames, gpuFrames] = process.argv.slice(2);
const rounds = Number(repeats);
const {median, tidy, changes} = require('./statistics.cjs');
assert(Number.isInteger(rounds) && rounds>0);
assert(['arm','cx','poll'].includes(platform));
const engines = {arm: ['stock','arc'], cx: ['devel','stock','arc'], poll: ['0','4500','10000','arc']}[platform];
const report = {platform, rounds, sha256: fs.readFileSync(path.join(root,'binaries'),'utf8').trim().split('\n'), workloads:{}};
assert.equal(report.sha256.length, {arm:5,cx:2,poll:3}[platform]);
assert(report.sha256.every(x=>/^[0-9a-f]{64}$/.test(x)));
const stats = ['fps','p50','p95','p99','p999','low1','over8','over16','cpuMs','seconds'];
function audit(file) {
  const raw = fs.readFileSync(file,'utf8').split(/\r?\n/);
  const records = raw.filter(x=>x.startsWith('ArcReplay: '));
  const intervals = raw.filter(x=>x.startsWith('Intervals '));
  assert.equal(records.length,1);
  assert.equal(intervals.length,1);
  const data = JSON.parse(records[0].slice(11));
  const [,freq, ...frames] = intervals[0].split(' ').map(Number);
  assert(stats.every(k=>Number.isFinite(data[k]) && data[k]>=0));
  assert.equal(frames.length, data.frames);
  assert(Number.isSafeInteger(freq) && freq>0 && frames.every(x => Number.isSafeInteger(x) && x>=0));
  const ms = frames.map(v => v*1000/freq).sort((a,b)=>a-b);
  const total=ms.reduce((s,x)=>s+x,0);
  const close=(a,b,tol)=>assert(Math.abs(a-b)<tol, `${file}: ${a} != ${b}`);
  close(total/1000, data.seconds, .000001);
  close(1000*ms.length/total, data.fps, .001);
  for (const q of [50,95,99,99.9]) close(ms[Math.ceil(q*ms.length/100)-1], data['p'+String(q).replace('.','')], .0001);
  const slow = ms.slice(-Math.ceil(ms.length/100));
  close(1000*slow.length/slow.reduce((s,x)=>s+x,0), data.low1, .001);
  assert.equal(frames.filter(t=>t*60>freq).length,data.over16);
  assert.equal(frames.filter(t=>t*120>freq).length,data.over8);
  return data;
}
for (const kind of ['cpu','offscreen']) {
  let expected;
  const summary = {};
  const paired = {};
  for (const engine of engines) {
    const runs = [];
    for (let n=1; n<=rounds; ++n) {
      const r = audit(path.join(root,`${n}-${engine}-${kind}.txt`));
      const key = Object.fromEntries(['arch','mode','actors','jobs','frames','width','height','state','geometry','pixels'].map(k=>[k,r[k]]));
      assert.equal(r.mode,kind);
      const requested=kind==='cpu'?cpuFrames:gpuFrames;
      if (requested!==undefined) assert.equal(r.frames,Number(requested));
      assert.equal(r.arch,64);
      for (const name of ['state', 'geometry', 'pixels']) assert(/^[0-9a-f]{8}$/i.test(r[name]));
      if (kind==='cpu') assert(r.width===0 && r.height===0 && r.geometry==='00000000' && r.pixels==='00000000');
      assert(r.actors===4096 && r.jobs===12 && r.state!=='00000000');
      if (kind==='offscreen') {
        assert.equal(r.width,1792);
        assert.equal(r.height,1008);
        assert(r.pixels!=='00000000' && r.geometry!=='00000000');
      }
      expected ??= key;
      assert.deepEqual(key,expected,`Inconsistent repeat or rendering result for ${engine} / ${kind} / ${n}`);
      runs.push(Object.fromEntries(stats.map(k=>[k,r[k]])));
    }
    const values=k=>runs.map(r=>r[k]);
    summary[engine] = { median: Object.fromEntries(stats.map(k=>[k,tidy(median(values(k)))])),
      stalls16: values('over16').reduce((a,b)=>a+b,0),
      stalls8: values('over8').reduce((a,b)=>a+b,0), runs };
  }
  const withinRound = {};
  for (const base of engines.filter(name => name !== 'arc')) {
    const a=summary.arc,b=summary[base];
    withinRound[base]={throughput:changes(a.runs,b.runs,'fps'),
      p99:changes(a.runs,b.runs,'p99'), slowFrameTime:changes(b.runs,a.runs,'low1')};
    paired[base]={fpsPercent:tidy((a.median.fps/b.median.fps-1)*100),
      p99Percent:tidy((a.median.p99/b.median.p99-1)*100),
      meanSlowFramePercent:tidy((b.median.low1/a.median.low1-1)*100),
      speedWins:a.runs.filter((x,i)=>x.fps>b.runs[i].fps).length,
      p99Wins:a.runs.filter((x,i)=>x.p99<b.runs[i].p99).length};
  }
  report.workloads[kind]={job:expected,summary,paired,withinRound};
  console.log(kind,expected);
  console.table(Object.fromEntries(engines.map(e=>[e,summary[e].median])));
  console.table(paired);
}
fs.writeFileSync(path.join(root,'summary.json'), JSON.stringify(report,null,2)+'\n');
