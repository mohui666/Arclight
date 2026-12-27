const { test } = require('node:test');
const assert = require('node:assert/strict');
const display = require('../ui/display.js');
test('live Unity sizes preserve aspect and fit the current work area', () => {
  const view = {width:960,height:540,dpi:192,work:[2940,1716],resize:true};
  const sizes = display.windowSizes(view);
  assert.equal(Object.keys(sizes)[0], '2560x1440');
  assert.equal(sizes['960x540'], '960 × 540');
  assert.equal(display.windowSizes({...view,width:800,height:600})['1920x1440'], '1920 × 1440');
  assert.deepEqual(display.windowSizes({...view,resize:false}), {});
  assert.equal(display.windowSizes({...view,work:[1920,1080]})['1920x1080'], undefined);
});
test('Retina dimensions use the active display, with a window margin', () => {
  const modes = display.choices(1470, 956, 2);
  assert.equal(modes['2940x1912x1'], '全屏 · 2940 × 1912');
  assert.equal(modes['1920x1080x0'], '窗口 · 1920 × 1080');
  const standard = display.choices(1470, 956, 1);
  assert.equal(standard['1470x956x1'], '全屏 · 1470 × 956');
  assert.equal(standard['1920x1080x0'], undefined);
});
test('changing presets preserves arguments, spaces and order', () => {
  const args = '-logFile\nC:\\Games\\Arc Run\\read me.log\n-language\nschinese';
  const list = display.change(args, '2940x1912x1');
  assert.equal(display.parse(list).mode, '2940x1912x1');
  const next = display.change(list, '1920x1080x0');
  assert.equal(display.parse(next).mode, '1920x1080x0');
  assert.equal(display.change(next, 'auto'), args);
  assert.equal(display.change(next, 'invalid'), next);
  assert.equal(display.change(next, '1920x1080x0'), next);
});
test('manually edited flags do not destroy unrelated parameters', () => {
  const args = '-screen-width\n-foo\n-other\n123';
  assert.equal(display.change(args, 'auto'), args);
  assert.equal(display.parse('-screen-fullscreen\n0').mode, 'custom');
  assert.equal(
    display.parse('-SCREEN-width\n640\n-screen-height\n480\n-screen-fullscreen\n0').mode,
    '640x480x0',
  );
});
test('diagnostics distinguish pixel errors, stale DPI and different displays', () => {
  const read = { width: 2940, height: 1912, dpi: 192, mismatch: 0 };
  const report = { readings: [read, { ...read }], requested: 192, passed: true };
  assert.match(display.advice(report, 2940, 1912), /尺寸一致/);
  assert.match(display.advice(report, 3840, 2160), /3840 × 2160/);
  report.passed = false;
  report.readings[1].dpi = 96;
  assert.match(display.advice(report, 2940, 1912), /缩放与设置不符/);
  report.readings[1].mismatch = 1;
  assert.match(display.advice(report, 2940, 1912), /图案有差异/);
  const low = { width: 1470, height: 956, dpi: 96, mismatch: 0 };
  const standard = { readings: [low, low], requested: 96, passed: true };
  assert.match(display.advice(standard, 2940, 1912), /Retina 200%/);
});
