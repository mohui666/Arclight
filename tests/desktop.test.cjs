// Exercise the same embedded JS and request/reply protocol as the Mac window.
const {test} = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const source = fs.readFileSync(require.resolve('../ui/arc.js'), 'utf8');

async function client({arm=false, os=27, onlyArm=false, ready=true}={}) {
  const elements = {};
  function element(key) {
    if (key.includes(' ')) return null;
    return elements[key] ??= {
      addEventListener(){}, classList:{toggle(){}}, dataset:{}, value:'', innerHTML:'', scrollTop:0,
      showModal(){ this.open=true; }, close(){ this.open=false; }
    };
  }
  const conf = {renderer:'dxmt',msync:true,dpi:192};
  const state = {arm,os,onlyArm,ready,games:[],db:{games:{},favorites:[],recent:[]},
    settings:{graphics:conf,steam:conf},version:'0.3.0'};
  const data = {snapshot:state,status:{}};
  const messages = [];
  const window = {ipc:{postMessage(text) {
    const req = JSON.parse(text);
    messages.push(req);
    if (req.op === 'switchEngine') state.arm=req.id==='arm';
    const response = structuredClone(data[req.op] ?? true);
    queueMicrotask(()=>window.reply({seq:req.seq,data:response}));
  }}};
  const ctx = vm.createContext({window, document:{querySelector:element,querySelectorAll:()=>[],addEventListener(){}},
    IntersectionObserver:class { disconnect(){} },clearTimeout(){},setTimeout(){},setInterval(){}});
  vm.runInContext(source,ctx);
  await new Promise(resolve=>setImmediate(resolve));
  assert.notEqual(element('#toast').className,'show bad',element('#toast').textContent);
  const click = (op,id='') => ctx.click(op,id);
  await click('nav','box');
  return {element,click,data,messages,window,ctx};
}
test('desktop switches isolated engines and discards old art and selections', async()=>{
  const {element,click,messages,ctx} = await client();
  assert.match(element('#page').innerHTML,/WineCX 11\.19/);
  vm.runInContext("cache.set('test',42);current='steam-11'",ctx);
  element('#query').value='old';
  await click('switchEngine','arm');
  assert.equal(messages.filter(r=>r.op==='switchEngine').length,1);
  assert.equal(vm.runInContext('cache.size',ctx),0);
  assert.equal(element('#query').value,'');
  assert.match(element('#page').innerHTML,/Wine 12 · ARM64/);
  assert.match(element('#side').innerHTML,/ARM64 · FEX/);
  assert.match(element('#page').innerHTML,/模拟回放/);
  await click('switchEngine','cx');
  assert.match(element('#side').innerHTML,/WineCX/);
});
test('running games keep their environment',async()=>{
  const {window,messages,click,element} = await client();
  window.reply({seq:0,data:{events:{steam:{processes:[['game.exe',1]]}}}});
  await click('switchEngine','arm');
  assert.equal(messages.filter(r=>r.op==='switchEngine').length,0);
  assert.match(element('#toast').textContent,/退出/);
});
test('ARM-only and macOS 28 never offer WineCX or its download',async()=>{
  for(const args of [{onlyArm:true},{os:28}]) {
    const {element,click} = await client({...args,arm:true,ready:false});
    const box=element('#page').innerHTML;
    assert.doesNotMatch(box,/switchEngine|需要 Rosetta|WineCX/);
    assert.match(box,/1\.63 GB/);
    await click('downloadRuntime');
    assert.match(element('#modal').innerHTML,/MetalSharp Wine 17\.0/);
  }
});
test('replay displays measured throughput and tail latency separately', async()=>{
  const {element,click,data} = await client({arm:true});
  const s={fps:850.4,p50:1.1,p99:1.871,frames:2400,over16:3,renderer:'dxmt'};
  data.replay={cpu:{...s,fps:5000},gpu:s};
  await click('replay','graphics');
  const dialog=element('#modal').innerHTML;
  assert.match(dialog,/850\.4 离屏帧\/秒/);
  assert.match(dialog,/P99 1\.871 ms/);
  assert.match(dialog,/3 帧/);
  assert.match(dialog,/步\/秒/);
  assert.doesNotMatch(dialog,/undefined|NaN/);
});
test('ARM engine diagnostics separate signed components from FEX and Rust',async()=>{
  const {element,click,data}=await client({arm:true});
  const names=['Arclight Server · ARM64','l_intl.nls','wine','wineserver','ntdll.so','winemac.so','wine-host','libarm64ecfex.dll','libwow64fex.dll','ArcWindowArm.exe'];
  data.engineInfo={host:'arm64',current:true,app:'0.3.0',components:names.map(name=>({name,matches:true}))};
  await click('engineInfo');
  const html=element('#modal').innerHTML;
  for(const phrase of ['原生服务端','5 / 5','FEX 指令翻译','窗口控制','ARM64 已就绪']) assert(html.includes(phrase));
  assert.doesNotMatch(html,/WineCX|XInput/);
});
test('Steam font repair is offered only for an identified, idle, managed copy', async()=>{
  const {click,data,ctx,element,messages,window} = await client({arm:true});
  Object.assign(data.snapshot,{client:true,steamFont:false});
  data.snapshot.db.steam_roots=[];
  await click('refresh');
  await click('nav','steam');
  const html=()=>element('#page').innerHTML;
  assert.match(html(),/修复中文方框/);
  await click('fontCjk','steam');
  assert.equal(messages.filter(m=>m.op==='fontCjk').length,1);
  assert.ok(!messages.some(m=>m.op==='steam'));
  data.snapshot.steamFont=true;
  await click('refresh');
  assert.match(html(),/恢复原字体/);
  window.reply({seq:0,data:{events:{steam:{steam:true,processes:[['steam.exe',1]]}}}});
  vm.runInContext('render()',ctx);
  assert.doesNotMatch(html(),/恢复原字体|修复中文方框/);
  window.reply({seq:0,data:{events:{}}});
  data.snapshot.steamFont=null;
  await click('refresh');
  assert.doesNotMatch(html(),/恢复原字体|修复中文方框/);
});
