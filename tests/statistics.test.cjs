const {test} = require('node:test');
const assert = require('node:assert/strict');
const {changes,median} = require('../scripts/statistics.cjs');

test('per-round comparison resists one unusual sample, retains all observations',()=>{
  const arc = [110,33,22,5,33].map(fps=>({fps}));
  const base = [100,30,20,100,30].map(fps=>({fps}));
  const delta=changes(arc,base,'fps');
  assert.deepEqual(delta.rounds,[10,10,10,-95,10]);
  assert.equal(delta.medianPercent,10);
  assert.equal(delta.madPoints,0);
  assert.equal(median([5,1,3,8]),4);
  assert.deepEqual(changes([{t:1},{t:4}],[{t:2},{t:2}],'t'),
    {medianPercent:25,madPoints:75,rounds:[-50,100]});
});
test('invalid and unpaired observations must not silently disappear',()=>{
  assert.throws(()=>median([]));
  assert.throws(()=>changes([{a:1}],[],'a'));
  for (const v of [0,NaN,undefined,Infinity,-10]) {
    assert.throws(()=>changes([{a:1}],[{a:v}],'a'));
    assert.throws(()=>changes([{a:v}],[{a:1}],'a'));
  }
});
