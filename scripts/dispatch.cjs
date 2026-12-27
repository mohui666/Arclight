// Recheck completion counts and event order before comparing latencies.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const [root, n] = process.argv.slice(2);
const rounds = Number(n);
assert(Number.isInteger(rounds) && rounds > 0);
const {median, changes} = require('./statistics.cjs');
const report = {rounds, queues:16, jobs:4000, warmup:300, pools:{}};
for (const count of [4, 16, 64]) {
  let expected = 0;
  for (let i=0; i<report.jobs+report.warmup; i++) expected = (Math.imul(expected,31)+(37*i+3)%count) >>> 0;
  const digest = expected.toString(16).padStart(8,'0');
  const pool = report.pools[count] = {digest};
  for (const side of ['stock','arc']) {
    const runs=[];
    for(let i=1;i<=rounds;i++) {
      const text=fs.readFileSync(path.join(root,`${i}-${side}-dispatch.txt`),'utf8');
      const lines=text.split(/\r?\n/).filter(l=>l.startsWith(`Dispatch: workers=${count} `));
      assert.equal(lines.length,1);
      const fields=Object.fromEntries(lines[0].slice(10).trim().split(' ').map(f=>f.split('=')));
      assert.equal(fields.digest,digest);
      assert.equal(Number(fields.jobs),report.jobs);
      const sample={mean_us:+fields.mean_us,median_us:+fields.median_us,p99_us:+fields.p99_us};
      assert(Object.values(sample).every(t=>Number.isFinite(t) && t>0));
      assert(sample.p99_us>=sample.median_us);
      runs.push(sample);
    }
    const medians=Object.fromEntries(Object.keys(runs[0]).map(k=>[k,median(runs.map(x=>x[k]))]));
    pool[side]={medians,runs};
  }
  pool.change=Object.fromEntries(Object.keys(pool.arc.medians).map(k=>[k,{
    percent:+((pool.arc.medians[k]/pool.stock.medians[k]-1)*100).toFixed(2),
    wins:pool.arc.runs.filter((x,i)=>x[k]<pool.stock.runs[i][k]).length
  }]));
  pool.withinRound=Object.fromEntries(Object.keys(pool.arc.medians).map(k=>[k,
    changes(pool.arc.runs,pool.stock.runs,k)]));
  console.log(count,JSON.stringify(pool.change));
}
fs.writeFileSync(path.join(root,'dispatch.json'),JSON.stringify(report,null,2)+'\n');
