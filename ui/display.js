// Only touch Unity's three numeric screen switches. Other arguments, including
// quoted paths and language flags, remain on their original separate lines.
const DisplayModes = (() => {
  const keys = ['-screen-width', '-screen-height', '-screen-fullscreen'];
  function parse(text) {
    const raw = text.split(/\r?\n/);
    const rest = [],
      values = {};
    for (let i = 0; i < raw.length; i++) {
      const key = raw[i].trim().toLowerCase();
      if (keys.includes(key) && /^\d+$/.test(raw[i + 1]?.trim() || '')) {
        values[key] = Number(raw[++i]);
      } else if (raw[i].trim().length) {
        rest.push(raw[i]);
      }
    }
    const [w, h, f] = keys.map((k) => values[k]);
    const mode =
      Object.keys(values).length === 0
        ? 'auto'
        : w && h && (f === 0 || f === 1)
          ? [w, h, f].join('x')
          : 'custom';
    return { mode, rest };
  }
  function change(text, mode) {
    if (mode === 'custom') return text;
    const { rest } = parse(text);
    if (mode === 'auto') return rest.join('\n');
    const spec = /^(\d{3,5})x(\d{3,5})x([01])$/.exec(mode);
    if (!spec) return text;
    keys.forEach((k, i) => rest.push(k, spec[i + 1]));
    return rest.join('\n');
  }
  function choices(width, height, scale) {
    const w = Math.round(width * scale),
      h = Math.round(height * scale);
    const modes = { auto: '跟随游戏' };
    modes[[w, h, 1].join('x')] = `全屏 · ${w} × ${h}`;
    const preset = [
      [2560, 1440],
      [2304, 1296],
      [1920, 1080],
      [1600, 900],
      [1280, 720],
      [1024, 576],
    ];
    for (const [x, y] of preset)
      if (x < w && y + 64 * scale < h) {
        modes[[x, y, 0].join('x')] = `窗口 · ${x} × ${y}`;
      }
    return modes;
  }
  function advice(report, width, height) {
    const { readings, requested } = report;
    if (readings.some((r) => r.mismatch > 0)) return '单像素图案有差异，请切换图形后端再测。';
    if (readings.some((r) => r.dpi !== requested))
      return '实际缩放与设置不符。请退出环境中的程序，重新保存缩放后再测。';
    if (!report.passed) return '32 位和 64 位的桌面尺寸不一致，请检查显示器设置。';
    const { width: w, height: h } = readings[0];
    if (w === width && h === height) return 'Windows 桌面与弧光所在屏幕的像素尺寸一致。';
    if (requested === 96 && w < width && h < height)
      return '当前使用标准分辨率。想让文字更清晰，可将画面与缩放调至 Retina 200%。';
    return `弧光所在屏幕为 ${width} × ${height}。使用多台显示器时，请核对 Windows 主屏幕。`;
  }
  function windowSizes(view) {
    if (!view.resize) return {};
    const [workW, workH] = view.work;
    const scale = view.dpi / 96;
    const results = {};
    const ratio = view.width / view.height;
    const add = (x, y) => {
      if (x >= 640 && y >= 360 && x + 24 * scale <= workW && y + 56 * scale <= workH)
        results[`${x}x${y}`] = `${x} × ${y}`;
    };
    for (const width of [3840, 3200, 2560, 2304, 1920, 1600, 1280, 1024, 960]) {
      add(width, 2 * Math.round(width / (2 * ratio)));
    }
    add(view.width, view.height);
    return results;
  }
  return { parse, change, choices, advice, windowSizes };
})();
if (typeof module !== 'undefined') module.exports = DisplayModes;
