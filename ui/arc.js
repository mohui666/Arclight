'use strict';
const $ = (q) => document.querySelector(q);
const esc = (v) =>
  String(v ?? '').replace(
    /[&<>"']/g,
    (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c],
  );
const ico = (s, c = '') => `<svg class="ic ${c}" aria-hidden="true"><use href="#${s}"/></svg>`;
const btn = (op, id, text, icon = '', cls = '', title = '') =>
  `<button type="button" class="${cls}" data-do="${op}" data-id="${esc(id)}" title="${esc(title || text)}" aria-label="${esc(title || text)}">${icon ? ico(icon) : ''}${esc(text)}</button>`;
const square = (op, id, icon, title, cls = '') => btn(op, id, '', icon, 'square ' + cls, title);
const fmt = (n) => (n > 0 ? (n / 1073741824).toFixed(1) + ' GB' : '');
const names = { library: '游戏库', heart: '我的收藏', steam: 'Windows Steam', box: '运行环境' };
const renderers = { dxvk: 'DXVK', dxmt: 'DXMT', wine: 'WineD3D' };
const engineName = () => S.arm ? 'ARM64 · FEX' : 'WineCX 11.19 · Rust';
let S,
  live = {},
  tab = 'library',
  current = '',
  seq = 0,
  busy = false,
  sort = 'default',
  layout = 'grid',
  nt,
  checking = false;
const waiting = new Map(),
  cache = new Map();
function rpc(op, id = '', value = null) {
  return new Promise((resolve, reject) => {
    const key = ++seq;
    waiting.set(key, { resolve, reject });
    window.ipc.postMessage(JSON.stringify({ seq: key, op, id, value }));
  });
}
window.reply = (m) => {
  if (!m.seq) {
    if (m.data?.windowApplied) {
      notify('已应用窗口大小　' + m.data.windowApplied);
      return;
    }
    if (m.data?.events) {
      if (!S) return;
      const next = m.data.events;
      if (live.graphics && !next.graphics) {
        refresh().catch(report);
      } else if (JSON.stringify(next) !== JSON.stringify(live)) {
        const previous = visibleState();
        live = next;
        if (tab !== 'box' && previous === visibleState()) return;
        if (!$('#modal').open) render();
        else {
          sidebar();
          syncConfigLock();
        }
      }
      return;
    }
    if (m.data?.stage) {
      notify(m.data.stage, 'loading');
      return;
    }
    if (m.error) notify(m.error, 'bad');
    else {
      if (m.data === 'childExit') $('#toast').className = '';
      refresh().catch(report);
    }
    return;
  }
  const cb = waiting.get(m.seq);
  waiting.delete(m.seq);
  if (cb) m.error ? cb.reject(new Error(m.error)) : cb.resolve(m.data);
};
function notify(text, type = '') {
  const box = $('#toast');
  clearTimeout(nt);
  box.textContent = text;
  box.className = 'show ' + type;
  if (type !== 'loading') nt = setTimeout(() => (box.className = ''), type === 'bad' ? 6200 : 3200);
}
const report = (e) => notify(e.message || String(e), 'bad');
async function act(op, id, value, label, done) {
  if (busy) return;
  busy = true;
  notify(label, 'loading');
  try {
    const result = await rpc(op, id, value);
    if (result === null) {
      $('#toast').className = '';
      return;
    }
    if (['cover', 'resetCover', 'addSource', 'forgetSource'].includes(op)) cache.clear();
    if (op === 'switchEngine') {
      cache.clear();
      live = {};
      current = '';
      tab = 'box';
      $('#query').value = '';
      $('#page').scrollTop = 0;
    }
    if (op === 'add' || op === 'locate') {
      current = result;
      tab = 'library';
      $('#query').value = '';
    }
    if (op === 'install' || op === 'setup') tab = 'box';
    await refresh();
    notify(done);
    return result;
  } finally {
    busy = false;
  }
}
async function refresh() {
  S = await rpc('snapshot');
  renderers.dxmt = S.arm ? 'DXMT · Mullion' : 'DXMT';
  live = await rpc('status');
  render();
  syncConfigLock();
}
function getArt(id, kind) {
  const key = id + ':' + kind;
  if (!cache.has(key)) {
    if (cache.size > 96) cache.delete(cache.keys().next().value);
    cache.set(key, rpc('art', id, kind));
  }
  return cache.get(key);
}
let io;
function fillArt() {
  io?.disconnect();
  io = new IntersectionObserver(
    (entries) =>
      entries.forEach(async (entry) => {
        if (!entry.isIntersecting) return;
        const img = entry.target;
        io.unobserve(img);
        const { art, id } = img.dataset;
        try {
          const url = await getArt(id, art);
          if (!url || !img.isConnected) return;
          img.onload = () => {
            if (art === 'logo') {
              const name = img.parentElement?.querySelector('h2,strong');
              if (name) name.style.visibility = 'hidden';
            }
          };
          img.onerror = () => img.removeAttribute('src');
          img.src = url;
        } catch (e) {
          console.warn(e.message);
        }
      }),
    { rootMargin: '200px' },
  );
  document.querySelectorAll('img[data-art]').forEach((img) => io.observe(img));
}
const game = (id) => S.games.find((g) => g.id === id);
const prefix = (g) => (g.appid ? 'steam' : S.db.games[g.id].bottle);
const favorite = (g) => S.db.favorites.includes(g.id);
const active = (id) => !!live[id];
const titleFor = (id) =>
  id === 'steam'
    ? 'Windows Steam'
    : id === 'graphics'
      ? 'Arc Run · 图形测试'
      : Object.values(S.db.games).find((g) => g.bottle === id)?.title || '安装环境 ' + id.slice(-5);
const session = (g) =>
  g?.exe && live[prefix(g)]?.processes.find(([exe]) => g.exe.split('/').pop().toLowerCase() === exe);
const playing = (g) => !!session(g);
const launching = (g) => (live.steam?.launch?.id === g.id ? live.steam.launch.phase : '');
function visibleState() {
  return JSON.stringify([Object.keys(live), live.steam?.steam, live.steam?.helper,
    live.steam?.launch, S.games.map(session)]);
}
const statusText = (g) =>
  playing(g)
    ? '游戏运行中'
    : launching(g) || (g.imported ? (g.appid ? 'Steam' : '本地游戏') : g.appid ? '待导入' : '文件缺失');
const heart = (g, cls = '') =>
  square(
    'favorite',
    g.id,
    'heart',
    favorite(g) ? '取消收藏' : '加入收藏',
    cls + (favorite(g) ? ' active-heart' : ''),
  );
const titleImg = (g, cls = '') => `<img alt="" class="${cls}" data-art="logo" data-id="${esc(g.id)}">`;
const logo = (g) => `<h2>${esc(g.title)}</h2>${titleImg(g)}`;
const art = (g, cls) => `<img alt="" class="${cls}" data-art="hero" data-id="${esc(g.id)}">`;
function sidebar() {
  $('#nav').innerHTML =
    Object.entries(names)
      .map(
        ([key, t]) =>
          `<button data-do="nav" data-id="${key}" class="${tab === key ? 'on' : ''}">${ico(key)}${key === 'steam' ? 'Steam' : t}${key === 'heart' ? `<small>${S.db.favorites.length || ''}</small>` : key === 'steam' && live.steam?.steam ? '<i class="dot live"></i>' : ''}</button>`,
      )
      .join('') +
    (S.db.recent.some(game)
      ? '<h3>最近启动</h3>' +
        S.db.recent
          .map(game)
          .filter(Boolean)
          .slice(0, 5)
          .map(
            (g) =>
              `<button class="mini" data-do="select" data-id="${g.id}" title="${esc(g.title)}">${ico(g.appid ? 'steam' : 'game')}<span>${esc(g.title)}</span></button>`,
          )
          .join('')
      : '');
  $('#side').innerHTML =
    `<button class="state" data-do="nav" data-id="box"><i class="dot ${S.ready ? 'live' : ''}"></i><span>${Object.keys(live).length ? Object.keys(live).length + ' 个环境运行中' : S.ready ? '引擎就绪' : '首次启动时配置'}<small>${engineName()}</small></span></button>` +
    btn('about', '', '关于弧光', 'info');
}
function games() {
  const query = $('#query').value.trim().toLowerCase();
  let arr = S.games.filter(
    (g) =>
      (tab !== 'heart' || favorite(g)) &&
      (g.title.toLowerCase().includes(query) || String(g.appid || '').includes(query)),
  );
  if (sort === 'name') arr.sort((a, b) => a.title.localeCompare(b.title, 'zh'));
  if (sort === 'size') arr.sort((a, b) => b.size - a.size);
  if (sort === 'recent') {
    const rank = (g) => (S.db.recent.includes(g.id) ? S.db.recent.indexOf(g.id) : 999);
    arr.sort((a, b) => rank(a) - rank(b));
  }
  return arr;
}
function hero(g, arr) {
  const settings = S.settings[prefix(g)];
  const meta = [
    g.appid ? 'Steam' : 'Windows',
    g.arch,
    renderers[settings.renderer],
    settings.dpi > 96 ? 'Retina' : '',
    fmt(g.size),
  ].filter(Boolean);
  return `<section class="hero" aria-label="${esc(g.title)}">${art(g, 'backdrop')}<div class="shade"></div><div class="heroBody">
 <div class="logoBox">${logo(g)}</div>
 <div class="meta">${ico(g.appid ? 'steam' : 'game')}${meta.map(esc).join('<i></i>')}</div>
 <div class="heroActions">${playing(g) ? btn('details', g.id, '运行中', 'bolt', 'primary') : launching(g) ? btn('steam', '', launching(g), 'steam', 'primary') : g.imported ? btn('play', g.id, '开始游戏', 'play', 'primary') : g.appid ? btn('import', g.id, '导入游戏', 'plus', 'primary') : btn('details', g.id, '管理游戏', 'settings', 'primary')}${heart(g)}${square('details', g.id, 'settings', '游戏设置')}</div></div>
 ${arr.length < 2 ? '' : `<div class="pager">${arr.length <= 9 ? '<b>' + arr.map((a) => `<i class="${g === a ? 'selected' : ''}"></i>`).join('') + '</b>' : ''}${square('prev', '', 'arrow', '上一款', 'flip')}${square('next', '', 'arrow', '下一款')}</div>`}</section>`;
}
function cards(arr) {
  return `<div class="cards ${layout}">${arr
    .map(
      (g) => `<article class="card ${current === g.id ? 'selected' : ''}">
 <button class="art" data-do="select" data-id="${g.id}" aria-label="选择 ${esc(g.title)}" title="${esc(g.title)}">${art(g, 'artbg')}<div class="shade"></div><strong>${esc(g.title)}</strong>${titleImg(g, 'miniLogo')}</button>
 <div class="cardTitle"><span data-do="details" data-id="${g.id}">${esc(g.title)}</span>${square('details', g.id, 'settings', '游戏设置', 'clear')}</div>
 <div class="desc ${playing(g) ? 'running' : ''}">${ico(g.appid ? 'steam' : 'game')}${esc(statusText(g))} · ${esc(g.size ? fmt(g.size) : g.arch)}</div>${heart(g, 'quick')}</article>`,
    )
    .join('')}</div>`;
}
function libraryPage() {
  const arr = games();
  if (!arr.length) {
    const search = !!$('#query').value,
      fav = tab === 'heart';
    return `<div class="empty">${ico(search ? 'search' : fav ? 'heart' : 'game')}<h2>${search ? '没有找到游戏' : fav ? '还没有收藏' : '把 Windows 游戏带到 Mac'}</h2><p class="muted">${search ? '换一个名称或 AppID 试试。' : fav ? '点按游戏旁的爱心，即可在这里快速访问。' : '拖入 EXE，或打开 Windows 版 Steam 下载游戏。'}</p><div class="actions">${search ? btn('clear', '', '清除搜索') : fav ? btn('nav', 'library', '回到游戏库') : btn('add', '', '添加游戏', 'plus', 'primary') + btn('nav', 'steam', 'Windows Steam', 'steam')}</div></div>`;
  }
  const g = arr.find((a) => a.id === current) || arr.find((a) => a.id === S.db.recent[0]) || arr[0];
  current = g.id;
  return (
    hero(g, arr) +
    `<div class="section"><h2>${$('#query').value ? '搜索结果' : tab === 'heart' ? '收藏的游戏' : '全部游戏'}</h2><small>${arr.length}</small><div class="spacer"></div><select id="sort" aria-label="游戏排序">${options({ default: '默认排序', recent: '最近启动', name: '游戏名称', size: '安装大小' }, sort)}</select><div class="toggles">${square('grid', '', 'grid', '网格', layout === 'grid' ? 'on' : '')}${square('list', '', 'list', '列表', layout === 'list' ? 'on' : '')}</div></div>` +
    cards(arr)
  );
}
function options(obj, selected) {
  return Object.entries(obj)
    .map(([v, t]) => `<option value="${v}" ${String(selected) === v ? 'selected' : ''}>${esc(t)}</option>`)
    .join('');
}
const row = (title, sub, controls) =>
  `<div class="row"><div><h3>${esc(title)}</h3><p>${esc(sub)}</p></div>${controls}</div>`;
const heading = (t) => `<div class="section"><h2>${esc(t)}</h2></div>`;
function steamRow(g) {
  const running = playing(g);
  const pending = launching(g);
  const state = running ? '游戏运行中' : pending || (g.imported ? '已导入' : '来自本机');
  const primary = running
    ? btn('details', g.id, '运行中', 'bolt', 'primary')
    : pending
      ? btn('steam', '', '查看 Steam', 'steam')
      : g.imported
        ? btn('play', g.id, '启动', 'play')
        : btn('import', g.id, '导入', 'plus');
  return row(g.title, `AppID ${g.appid}  ·  ${fmt(g.size)}  ·  ${state}`,
    primary + square('details', g.id, 'settings', '详情'));
}
function steamPage() {
  const list = S.games.filter((g) => g.appid),
    pending = list.filter((g) => !g.imported);
  const active = live.steam?.steam;
  const line = active
    ? live.steam.helper
      ? '客户端与网页进程运行中'
      : '正在启动或更新'
    : S.client
      ? '已安装 · 启动后在 Windows 客户端登录'
      : '安装客户端后可下载游戏，或从本机的 Whisky 瓶导入。';
  return `<div class="panel steamPanel">${ico('steam', 'water')}<h2>Steam <span class="tag">Windows</span></h2><p>${line}</p><p>${esc(renderers[S.settings.steam.renderer])} · ${S.settings.steam.dpi > 96 ? 'Retina · ' : ''}${Math.round((S.settings.steam.dpi / 96) * 100)}% 缩放</p><div class="actions">${S.client ? btn('steam', '', '打开 Steam', 'steam', 'primary') + (active ? btn('quitSteam', '', '退出客户端') : '') + btn('config', 'steam', '环境设置', 'settings') : (S.found ? btn('client', '', '从本机导入', 'plus', 'primary') : '') + btn('official', '', '下载 SteamSetup.exe', 'down') + btn('setup', '', '运行安装程序', 'play')}</div></div>
 <div class="section"><h2>Windows 游戏</h2><small>${list.length}</small><div class="spacer"></div>${pending.length && S.client ? btn('importAll', '', '全部导入', 'plus') : ''}</div>
 <div class="panel">${list.map(steamRow).join('') || '<p>在 Windows Steam 安装游戏后，点击上方刷新按钮重新扫描。</p>'}</div>
 <div class="panel">${row('外部游戏库', '选择包含 steamapps 的 Windows 游戏库，支持外接磁盘。', btn('addSource', '', '添加目录', 'plus'))}
 ${S.db.steam_roots.map((root) => row(root.split('/').pop(), root, btn('forgetSource', root, '移出列表'))).join('')}
 ${row('导入与存档', '导入使用独立副本。账号信息保留在原环境，云存档由 Steam 管理。', btn('openC', 'steam', '打开 C 盘', 'fold'))}
 ${S.client && !active && typeof S.steamFont === 'boolean' ? row('中文对话框', S.steamFont ? '旧版窗口使用 Arial Unicode MS。客户端更新后可能需要重新设置。' : '中文显示成方框时，可更换弧光副本的旧版窗口字体。', S.steamFont ? btn('fontRestore', 'steam', '恢复原字体') : btn('fontCjk', 'steam', '修复中文方框')) : ''}
 ${S.client && !active ? row('客户端服务', '遇到 Windows Steam 服务错误时，可在此重新安装服务。', btn('repairService', 'steam', '修复服务', 'settings')) : ''}</div>`;
}
function graphics(id, s) {
  const state = live[id],
    b = S.probe;
  const summary = b
    ? `上次测试 · ${b.backend}　${b.fps.toFixed(1)} FPS　${b.frames} 帧 / ${b.seconds.toFixed(2)} 秒`
    : '自动测试会提交 900 帧，开启垂直同步。';
  return `<div class="panel probePanel"><div class="row"><div><h2>Arc Run <span class="tag">D3D11</span></h2>
 <p>${esc(renderers[s.renderer])} · 1792 × 1008 · Windows x64</p></div>${btn('config', id, '设置', 'settings')}</div>
 <p class="probeResult">${esc(summary)}</p>
 <p>A / D、方向键或左摇杆移动。空格或 Start 暂停，R 或 Y 重来，Esc 退出。</p>
 <div class="actions">${state ? '<span class="tag"><i class="dot live"></i>测试环境运行中</span>' + btn('stop', id, '强制停止', '', 'danger') : btn('probe', id, '试玩', 'play', 'primary') + btn('replay', id, '模拟回放', 'bolt') + btn('benchmark', id, '屏幕帧率') + btn('controllers', id, '检测手柄', 'game')}${btn('log', id, '日志', 'list')}</div></div>`;
}
function enginePicker() {
  const toggle = (arm, label) => `<button aria-pressed="${arm === S.arm}" ${arm === S.arm ? 'disabled' : ''} data-do="switchEngine" data-id="${arm ? 'arm':'cx'}">${label}</button>`;
  const switcher = S.os === 27 && !S.onlyArm
    ? `<div class="engineChoice" role="group" aria-label="选择运行引擎">${toggle(false, 'WineCX')}${toggle(true, 'ARM64 · FEX')}</div>`
    : btn('engineInfo', '', '检查组件', 'grid');
  const sub = S.arm ? '原生 Rust 服务端 · FEX 运行 x86 和 x64 程序' : 'Rust 加载器与服务端 · 需要 Rosetta';
  return `<div class="panel hostPanel">${row(S.arm ? 'Wine 12 · ARM64' : 'WineCX 11.19', sub, switcher)}
    ${S.os === 27 && !S.onlyArm ? '<p class="engineHint">两个引擎分别保存游戏、设置和 Steam 登录状态。切换后保留原环境。</p>' : ''}</div>`;
}
function boxes() {
  return (
    enginePicker() +
    Object.entries(S.settings)
      .filter(([id]) => id !== 'graphics')
      .map(([id, s]) => {
        const state = live[id];
        const text = [
          renderers[s.renderer],
          s.msync ? 'MSync' : '标准同步',
          s.dpi > 96 ? 'Retina ' + Math.round((s.dpi / 96) * 100) + '%' : '标准分辨率',
          s.hud ? 'Metal HUD' : '',
        ]
          .filter(Boolean)
          .join(' · ');
        return `<div class="panel"><div class="row"><div><h2>${esc(titleFor(id))}</h2><p>${text}</p></div><span class="tag"><i class="dot ${state ? 'live' : ''}"></i>${state ? '运行中' : '空闲'}</span>${btn('config', id, '设置', 'settings')}</div>
   <div class="actions">${btn('openC', id, 'C 盘', 'fold')}${btn('run', id, '运行 EXE', 'play')}${btn('locate', id, '添加快捷方式', 'plus')}${btn('winecfg', id, 'Wine 配置')}${btn('tools', id, '更多') + (state ? btn('stop', id, '强制停止', '', 'danger') : '')}</div>
   ${state ? `<p style="margin-top:15px">${esc([...new Set(state.processes.map((x) => x[0]).filter((n) => !['explorer.exe', 'lsass.exe', 'wineboot.exe', 'services.exe', 'plugplay.exe', 'svchost.exe', 'winedevice.exe', 'rpcss.exe', 'conhost.exe'].includes(n)))].slice(0, 6).join(' · ') || '环境正在初始化或退出')}</p>` : ''}</div>`;
      })
      .join('') +
    graphics('graphics', S.settings.graphics) +
    `<div class="panel">${row('运行库与日志', '各环境拥有独立的 C 盘和注册表。Windows 程序仍能访问 Mac 文件。', btn('engineInfo', '', '检查组件', 'grid') + btn('root', 'steam', '数据目录', 'fold') + btn('logs', 'steam', '日志', 'list'))}</div>`
  );
}
function render() {
  if (!S) return;
  const p = $('#page'),
    y = p.scrollTop;
  $('#title').textContent = names[tab];
  sidebar();
  const setup = S.ready
    ? ''
    : `<div class="panel enginePanel"><div class="row"><div><h3>准备 ${S.arm ? 'ARM64' : 'Windows'} 运行库</h3><p>${S.localRuntime ? '可从本机复制，或下载经过校验的版本。' : S.arm ? 'MetalSharp Wine 17.0 · 约 1.63 GB · 不依赖 Rosetta' : 'WineCX 11.19 · 约 480 MB · 需要 Rosetta'}</p></div>${S.localRuntime ? btn('prepare', '', '使用本机副本', 'box', 'primary') : ''}${btn('downloadRuntime', '', '下载运行库', 'down', S.localRuntime ? '' : 'primary')}</div></div>`;
  p.innerHTML = setup + (tab === 'steam' ? steamPage() : tab === 'box' ? boxes() : libraryPage());
  p.scrollTop = y;
  fillArt();
}
function dialog(title, body) {
  const m = $('#modal');
  delete m.dataset.game;
  m.innerHTML = square('dismiss', '', 'close', '关闭', 'clear close') + `<h2>${esc(title)}</h2>` + body;
  if (!m.open) m.showModal();
}
const action = (op, text, sub, icon, id = '') =>
  `<button class="wide" data-do="${op}" data-id="${esc(id)}">${ico(icon)}<span><b>${esc(text)}</b><small>${esc(sub)}</small></span></button>`;
function resolution(g) {
  if (!g.unity) return '';
  const scale = S.settings[prefix(g)].dpi > 96 ? window.devicePixelRatio : 1;
  const choices = DisplayModes.choices(screen.width, screen.height, scale);
  const { mode } = DisplayModes.parse((S.db.args[g.id] || []).join('\n'));
  if (!(mode in choices)) choices.custom = '自定义参数';
  return row(
    '游戏分辨率',
    g.appid ? 'Unity · Steam 可能要求确认参数' : 'Unity · 下次启动时应用',
    `<select id="resolution" aria-label="游戏分辨率">${options(choices, mode in choices ? mode : 'custom')}</select>`,
  );
}
function windowRow(g) {
  const saved = S.db.windows[g.id];
  if (!playing(g) && !saved) return '';
  const hint = saved ? '每次启动 · ' + saved.join(' × ') : '读取实际像素和屏幕尺寸';
  return row('游戏窗口', hint,
    (saved ? btn('resetWindow', g.id, '取消自动调整') : '') +
    (playing(g) ? btn('viewport', g.id, '实时画面', 'grid') : ''));
}
function showViewport(g, view, changed) {
  const sizes = DisplayModes.windowSizes(view);
  const id = g.id;
  const saved = S.db.windows[id];
  const fit = Object.keys(sizes);
  const choice = saved?.join('x');
  const selected = changed ? view.width + 'x' + view.height : choice in sizes ? choice : fit[0];
  const hint = fit.length
    ? '在当前屏幕居中，保留原窗口比例。游戏可能另设内部渲染比例。'
    : '当前只读取窗口大小。全屏、最大化或其他引擎的游戏请在游戏内调整。';
  dialog('实时画面', `<p>${esc(g.title)}</p>
    <div class="pixelResult"><strong>${view.width} × ${view.height}</strong><span>${changed ? '已核对新尺寸' : '游戏窗口内容区'}　·　${view.dpi} DPI</span></div>
    ${row('Windows 桌面', '当前显示器', '<span>' + view.screen.join(' × ') + '</span>')}
    ${fit.length ? row('调整到', 'Unity 窗口模式', `<select id="liveSize" aria-label="窗口大小">${options(sizes, selected)}</select>`) : ''}
    ${saved ? row('下次启动', saved.join(' × '), btn('resetWindow', id, '取消自动调整')) : ''}
    <p class="pixelHint">${hint}</p>
    <div class="actions">${btn('details',id,'返回')}${btn('viewport',id,'刷新','reload')}${fit.length ? btn('resize',id,'仅本次') + btn('rememberWindow',id,'应用并记住','','primary') : btn('dismiss','','完成','','primary')}</div>`);
}
function details(g) {
  const id = g.id,
    env = prefix(g);
  dialog(
    g.title,
    `<p>${g.appid ? 'Steam · AppID ' + g.appid : '本地游戏'} · ${esc(g.arch)} · ${esc(renderers[S.settings[env].renderer])}</p>
 <p class="path">${esc(g.exe || g.dir)}</p><div class="actions">${btn('folder', id, '游戏目录', 'fold') + btn('config', env, '环境设置', 'settings') + btn('cover', id, '更换封面') + btn('resetCover', id, '还原封面')}</div>
 ${windowRow(g)}${heading('启动参数')}${resolution(g)}<p>每行一个参数，含空格的路径无需加引号。</p><textarea spellcheck="false" id="args" aria-label="启动参数" placeholder="-windowed">${esc((S.db.args[id] || []).join('\n'))}</textarea>
 <div class="actions">${!g.appid && !playing(g) ? btn('remove', id, '移出游戏库', '', 'danger') : ''}${btn('options', id, '保存参数')}${playing(g) ? btn('closeGame', id, '退出游戏', 'close') : btn(g.imported ? 'play' : 'import', id, g.appid && g.imported ? '通过 Steam 启动' : g.imported ? '开始游戏' : '导入', 'play', 'primary')}</div>`,
  );
  $('#modal').dataset.game = id;
}
function config(id) {
  const s = S.settings[id];
  const backends = { ...renderers, wine: 'WineD3D · 旧游戏' };
  if (id === 'graphics' && s.renderer !== 'wine') delete backends.wine;
  const check = (k, t, d) =>
    row(t, d, `<input aria-label="${esc(t)}" type="checkbox" id="${k}" ${s[k] ? 'checked' : ''}>`);
  dialog(
    titleFor(id),
    `<p id="configStatus"></p>
 ${row('图形后端', '', `<select id="renderer" aria-label="图形后端">${options(backends, s.renderer)}</select>`)}
 ${row('画面与缩放', 'Retina 使用高分辨率渲染', `<select id="dpi" aria-label="缩放">${options({ 192: 'Retina · 200%', 168: 'Retina · 175%', 144: 'Retina · 150%', 120: 'Retina · 125%', 96: '标准 · 100%' }, s.dpi)}</select>`)}
 ${check('msync', 'MSync', '使用 macOS 的线程同步机制')}
 ${check('hud', 'Metal HUD', '在支持的游戏中显示性能数据')}
 ${check('diagnostics', '详细日志', '记录 DLL 加载，仅排查问题时开启')}
 <div class="actions">${btn('log', id, '查看日志', 'list')}${btn('pixels', id, '检测清晰度', 'grid')}${btn('save', id, '保存设置', '', 'primary')}</div>`,
  );
  updateConfig(id);
  syncConfigLock();
}
function syncConfigLock() {
  const check = $('#modal [data-do="pixels"]');
  if (!$('#modal').open || !check) return;
  const running = active(check.dataset.id);
  $('#configStatus').textContent = running
    ? '环境正在运行，退出其中的程序后即可修改设置。'
    : '同一环境内的程序共用这些设置，下次启动时生效。';
  $('#modal')
    .querySelectorAll('input,select,[data-do="save"],[data-do="pixels"]')
    .forEach((el) => (el.disabled = running));
}
function configFields() {
  const fields = { renderer: $('#renderer').value, dpi: Number($('#dpi').value) };
  for (const key of ['msync', 'hud', 'diagnostics']) fields[key] = $('#' + key).checked;
  return fields;
}
function configChanged(id, fields) {
  return Object.keys(fields).some((k) => fields[k] !== S.settings[id][k]);
}
function updateConfig(id) {
  const fields = configFields();
  $('#renderer').closest('.row').querySelector('p').textContent =
    fields.renderer === 'wine'
      ? '用于 D3D9，D3D11 请选 DXVK 或 DXMT'
      : id === 'steam'
        ? S.arm ? 'ARM64 推荐 DXMT' : 'Steam 推荐 DXVK'
        : 'D3D11 游戏可试用 DXMT';
  const action = $('#modal [data-do="pixels"]');
  const label = configChanged(id, fields) ? '保存并检测' : '检测清晰度';
  action.title = label;
  action.setAttribute('aria-label', label);
  action.lastChild.textContent = label;
}
function showPixels(id, result) {
  const r = result.readings[0];
  const width = Math.round(screen.width * window.devicePixelRatio);
  const height = Math.round(screen.height * window.devicePixelRatio);
  const hint = DisplayModes.advice(result, width, height);
  const rows = result.readings
    .map((sample) =>
      row(
        `Windows ${sample.arch} 位`,
        `${sample.width} × ${sample.height}  ·  ${sample.dpi} DPI`,
        sample.mismatch
          ? `<span class="danger">${sample.mismatch.toLocaleString()} 个像素有差异</span>`
          : `<span class="running">${sample.pixels.toLocaleString()} 个像素全部一致</span>`,
      ),
    )
    .join('');
  dialog(
    '清晰度检测',
    `<p>${esc(titleFor(id))}　·　${esc(renderers[result.renderer])}　·　D3D${r.api}</p>
    <div class="pixelResult"><strong>${r.width} × ${r.height}</strong><span>Windows 桌面　·　${Math.round((r.dpi / 96) * 100)}%</span></div>
    ${rows}
    <p class="pixelHint">${esc(hint)}</p>
    <p>检测使用单像素离屏图案。游戏内的分辨率与渲染比例需单独确认。</p>
    <div class="actions">${btn('config', id, '返回设置', 'settings')}${btn('dismiss', '', '完成', '', 'primary')}</div>`,
  );
}
function confirmBox(title, body, op, id, label, danger = false) {
  dialog(
    title,
    `<p>${esc(body)}</p><div class="actions">${btn('dismiss', '', '取消')}${btn('confirm-' + op, id, label, '', danger ? 'danger' : 'primary')}</div>`,
  );
}

async function click(op, id) {
  const m = $('#modal'),
    g = game(id);
  if (op === 'dismiss') {
    m.close();
    return;
  }
  if (op === 'config') {
    config(id);
    return;
  }
  if (op === 'details') {
    if (g) details(g);
    return;
  }
  if (op === 'resetWindow') {
    m.close();
    return act(op, id, null, '正在取消…', '下次启动将沿用游戏自己的窗口大小。');
  }
  if (['viewport', 'resize', 'rememberWindow'].includes(op)) {
    if (busy) return;
    const started = session(g)?.[1];
    const size = op === 'viewport' ? null : $('#liveSize').value.split('x').map(Number);
    const remember = op === 'rememberWindow';
    m.close();
    if (!started) return notify('游戏已经退出。');
    busy = true;
    notify(size ? '正在调整并核对窗口…' : '正在读取窗口尺寸…', 'loading');
    try {
      const view = await rpc('viewport', id, {started, size, remember});
      await refresh();
      $('#toast').className = '';
      if (started === session(g)?.[1]) showViewport(g, view, !!size);
    } finally { busy = false; }
    return;
  }
  if (op === 'switchEngine') {
    if (Object.keys(live).length) return notify('请先退出正在运行的 Windows 程序。');
    return act(op, id, null, '正在切换运行环境…', id === 'arm' ? '已切换到 ARM64 · FEX' : '已切换到 WineCX');
  }
  if (op === 'engineInfo' || op === 'controllers' || op === 'replay') {
    if (busy) return;
    m.close();
    busy = true;
    notify(op === 'replay' ? '正在回放 4,096 个角色的模拟和离屏画面…' : op === 'engineInfo' ? '正在核对运行库组件…' : '正在读取 Windows 手柄接口…', 'loading');
    try {
      const data = await rpc(op, id);
      $('#toast').className = '';
      if (op === 'engineInfo') engineInfo(data);
      else if (op === 'replay') replayReport(data);
      else controllers(id, data);
    } finally {
      busy = false;
      await refresh();
    }
    return;
  }
  if (op === 'pixels') {
    if (busy) return;
    const fields = configFields();
    m.close();
    busy = true;
    notify('正在检测 64 位和 32 位 Windows 画面…', 'loading');
    try {
      if (configChanged(id, fields)) await rpc('settings', id, fields);
      const result = await rpc('pixels', id);
      $('#toast').className = '';
      showPixels(id, result);
    } finally {
      busy = false;
      await refresh();
    }
    return;
  }
  if (op === 'save') {
    const fields = configFields();
    m.close();
    return act('settings', id, fields, '正在保存', '设置已保存，下一次启动时应用');
  }
  if (op === 'options') {
    const args = $('#args').value;
    m.close();
    return act(op, id, args, '正在保存', '启动参数已保存');
  }
  if (op === 'add') {
    dialog(
      '添加游戏',
      action('addExe', '添加本地 EXE', '保留原位置，为游戏建立独立环境', 'game') +
        action('install', '运行安装程序', '安装完成后在运行环境中添加快捷方式', 'box') +
        action('nav', 'Windows Steam', '打开客户端或导入本地游戏', 'steam', 'steam') +
        '<p style="margin-top:14px">也可以直接将 .exe 拖入主窗口。</p>',
    );
    return;
  }
  if (op === 'tools') {
    dialog(
      '环境工具',
      action('saveDir', '用户目录', '存档与应用数据', 'fold', id) +
        action('controllers', '检测手柄', '检查 32 位与 64 位 XInput 接口', 'game', id) +
        action('log', '运行日志', '查看最近一次运行记录', 'list', id) +
        action('regedit', '注册表编辑器', '打开当前环境的 regedit', 'settings', id) +
        action('control', '控制面板', '管理 Windows 组件', 'box', id),
    );
    return;
  }
  if (op === 'about') {
    dialog(
      'Arclight  ·  弧光',
      `<p>版本 ${esc(S.version)} · Apple Silicon</p><br><p>${S.arm ? 'Wine 12.0-rc1 · 原生 Rust 服务端与 FEX 指令翻译' : 'WineCX 11.19 · Rust 加载器、线程同步与手柄输入'}<br>DXMT / DXVK / WineD3D · Retina · MSync</p><br><p>快捷键　⌘ K 搜索　⌘ O 添加　⌘ R 刷新<br>游戏库中用 ← → 切换，回车启动。</p><br><p class="path">${esc(S.root)}</p><div class="actions">${btn('engineInfo', '', '检查组件', 'grid') + btn('root', 'steam', '打开数据目录', 'fold')}</div>`,
    );
    return;
  }
  if (op === 'stop')
    return confirmBox(
      '强制停止这个环境？',
      '将结束这个环境中的全部 Windows 进程，尚未保存的进度会丢失。',
      op,
      id,
      '强制停止',
      true,
    );
  if (op === 'remove')
    return confirmBox('移出游戏库？', '保留游戏文件、运行环境和存档。', op, id, '移出', true);
  if (op === 'closeGame') {
    const start = session(g)?.[1];
    if (!start) return notify('游戏已经退出。');
    confirmBox(
      `退出《${g.title}》？`,
      '请先保存游戏进度。弧光会请求游戏正常关闭，并保留同一环境中的其他程序。',
      op,
      id,
      '请求退出',
    );
    m.dataset.start = start;
    return;
  }
  if (op === 'confirm-closeGame') {
    const start = Number(m.dataset.start);
    m.close();
    return act('closeGame', id, start, '正在通知游戏…', '已发送退出请求，请留意游戏内的确认窗口。');
  }
  if (op === 'forgetSource')
    return confirmBox(
      '移出外部游戏库？',
      '停止扫描这个目录，保留原文件和已经导入的游戏。',
      op,
      id,
      '移出列表',
    );
  if ((op === 'import' || op === 'importAll') && !S.client) {
    m.close();
    tab = 'steam';
    $('#page').scrollTop = 0;
    render();
    notify('请先导入或安装 Windows Steam，然后导入游戏。');
    return;
  }
  if (['import', 'importAll', 'client'].includes(op))
    return confirmBox(
      '导入独立副本',
      op === 'client'
        ? `复制 Windows 客户端文件，首次启动时需重新登录。来源为 ${S.source}`
        : '使用本机游戏文件建立副本，保留原目录。Steam 可能需要验证或更新文件。',
      op,
      id,
      '开始导入',
    );
  if (op === 'quitSteam')
    return confirmBox(
      '退出 Windows Steam？',
      '请先保存游戏进度，Steam 会收到正常退出请求。',
      op,
      id,
      '退出 Steam',
    );
  if (op === 'downloadRuntime')
    return confirmBox(
      '下载 Windows 运行库？',
      S.arm ? '从 GitHub 下载 MetalSharp Wine 17.0，约 1.63 GB。校验 SHA-256 和开发者签名后安装。此引擎使用单独的游戏库。' : '从 GitHub 的 frankea/Whisky 项目下载指定的 4.8.6 运行库，约 480 MB。校验通过后安装到弧光的独立目录。',
      op,
      id,
      '下载并安装',
    );
  if (
    op === 'play' &&
    m.open &&
    m.dataset.game === id &&
    $('#args') &&
    $('#args').value !== (S.db.args[id] || []).join('\n')
  )
    await rpc('options', id, $('#args').value);
  m.close();
  if (op.startsWith('confirm-')) op = op.slice(8);
  if (op === 'nav' || op === 'clear') {
    if (op === 'nav') tab = id;
    $('#query').value = '';
    $('#page').scrollTop = 0;
    render();
    return;
  }
  if (op === 'grid' || op === 'list') {
    layout = op;
    render();
    return;
  }
  if (op === 'select' || op === 'next' || op === 'prev') {
    if (op === 'select') {
      if (tab !== 'library' || !games().includes(g)) {
        $('#query').value = '';
        tab = 'library';
      }
      current = id;
    } else {
      const a = games(),
        k = a.findIndex((g) => g.id === current);
      if (!a.length) return;
      current = a[(k + (op === 'next' ? 1 : -1) + a.length) % a.length].id;
    }
    $('#page').scrollTop = 0;
    render();
    return;
  }
  if (op === 'refresh') {
    cache.clear();
    await refresh();
    notify('已重新扫描游戏库');
    return;
  }
  if (op === 'favorite') {
    await rpc(op, id);
    await refresh();
    return;
  }
  const dest = { folder: 'game', openC: 'c', logs: 'logs', saveDir: 'save', root: 'root', log: 'log' }[op];
  if (dest) {
    await rpc('reveal', id, dest);
    return;
  }
  if (op === 'official') {
    await rpc(op);
    return;
  }
  if (op === 'play' && playing(g)) {
    notify('游戏已经在运行');
    return;
  }
  if (op === 'play' && launching(g)) {
    notify(launching(g));
    return;
  }
  if (op === 'play' && g.appid && !S.client) {
    tab = 'steam';
    render();
    return;
  }
  if (op === 'import' && (!S.client || !g.appid)) {
    tab = g.appid ? 'steam' : 'box';
    render();
    return;
  }
  if (op === 'addExe') op = 'add';
  const label = {
    prepare: ['正在配置独立运行库…', '弧光运行库已就绪。'],
    downloadRuntime: ['正在连接 GitHub…', '运行库已通过校验并安装。'],
    probe: ['启动 Arc Run…', '使用 A / D 或左摇杆移动，Esc 退出。'],
    benchmark: ['正在准备图形测试…', '自动测试结束后在运行环境查看结果。'],
    repairService: ['正在修复 Windows 服务…', '已安装并检查 Steam 客户端服务。'],
    fontCjk: ['正在核对客户端样式…', '旧版对话框已改用 Arial Unicode MS。'],
    fontRestore: ['正在核对客户端样式…', '已恢复原版对话框字体。'],
    install: ['正在准备独立环境，首次启动约需一分钟…', '已启动安装程序。完成后选择「添加快捷方式」。'],
    setup: ['正在准备 Steam 环境…', '安装后刷新即可识别客户端。'],
    client: ['正在配置 Steam 独立副本…', 'Windows Steam 已导入。'],
    import: ['正在复制游戏文件…', '游戏已导入。'],
    importAll: ['正在复制游戏文件…', '导入完成。'],
    steam: ['正在启动 Windows Steam…', '已请求打开 Steam，首次载入可能需要一分钟。'],
    quitSteam: ['正在通知 Steam 退出…', '已发送退出请求。'],
    play: [
      '正在准备游戏，初次创建环境可能需要一分钟…',
      g?.appid ? '已交给 Windows Steam，启动进度见游戏库。' : '已启动 Windows 程序。',
    ],
    stop: ['正在停止环境…', '已发送停止请求。'],
    cover: ['正在保存封面…', '已更换封面。'],
    resetCover: ['正在还原封面…', '已还原封面。'],
    add: ['正在读取 EXE…', '已添加到游戏库。'],
    addSource: ['正在扫描游戏库…', '已扫描外部游戏库。'],
    forgetSource: ['正在更新…', '已移出列表，保留游戏文件。'],
    locate: ['正在添加…', '已添加快捷方式。'],
    remove: ['正在移出…', '已移出游戏库。'],
  }[op] || ['正在准备 Windows 环境…', '已启动。'];
  await act(op, id, op === 'locate' ? S.root + '/Bottles/' + id + '/drive_c' : null, ...label);
}
document.addEventListener('click', (e) => {
  const control = e.target.closest('[data-do]');
  if (!control) return;
  click(control.dataset.do, control.dataset.id || '').catch(report);
});
document.addEventListener('mousedown', (e) => {
  if (e.button === 0 && e.target.matches('.drag,header,aside,.brand,.spacer,nav'))
    window.ipc.postMessage('{"op":"drag","seq":0}');
});
$('#query').addEventListener('input', () => {
  if (tab === 'box' || tab === 'steam') tab = 'library';
  render();
});
document.addEventListener('change', (e) => {
  const pixels = $('#modal [data-do="pixels"]');
  if (pixels && e.target.closest('#modal')) updateConfig(pixels.dataset.id);
  if (e.target.id === 'sort') {
    sort = e.target.value;
    render();
  }
  if (e.target.id === 'resolution') $('#args').value = DisplayModes.change($('#args').value, e.target.value);
});
document.addEventListener('input', (e) => {
  if (e.target.id === 'args' && $('#resolution')) {
    const select = $('#resolution'),
      mode = DisplayModes.parse(e.target.value).mode;
    if (!Array.from(select.options).some((o) => o.value === mode)) {
      if (!select.querySelector('[value="custom"]')) select.add(new Option('自定义参数', 'custom'));
      select.value = 'custom';
    } else select.value = mode;
  }
});
document.addEventListener('keydown', (e) => {
  if ($('#modal').open || !S) return;
  const key = e.key.toLowerCase();
  if (e.metaKey && ['k', 'f', 'o', 'r'].includes(key)) {
    e.preventDefault();
    if (key === 'k' || key === 'f') $('#query').select();
    else click(key === 'o' ? 'add' : 'refresh', '').catch(report);
    return;
  }
  if (key === 'escape') {
    $('#query').value = '';
    $('#query').blur();
    render();
    return;
  }
  if (tab !== 'library' && tab !== 'heart') return;
  if (key === 'enter' && games().length && !['BUTTON', 'SELECT'].includes(e.target.tagName)) {
    const selected = game(current);
    const op = !selected.imported ? (selected.appid ? 'import' : 'details') : 'play';
    click(op, current).catch(report);
    return;
  }
  if (e.target.tagName === 'INPUT' || e.target.tagName === 'SELECT') return;
  if (key === 'arrowleft' || key === 'arrowright')
    click(key === 'arrowleft' ? 'prev' : 'next', '').catch(report);
});
document.addEventListener('visibilitychange', () => {
  if (!document.hidden && S && !busy) refresh().catch(report);
});
setInterval(async () => {
  if (!S || busy || checking || document.hidden) return;
  checking = true;
  try {
    if (live.steam && !$('#modal').open) {
      const updated = await rpc('snapshot');
      if (JSON.stringify(updated.games) !== JSON.stringify(S.games) || updated.client !== S.client) {
        S = updated;
        render();
      }
    }
  } catch (e) {
    report(e);
  } finally {
    checking = false;
  }
}, 15000);
refresh().catch(report);

function controllers(id, readings) {
  const masks = readings.flatMap((r) => [r.modern, r.legacy]);
  const missing = masks.includes(null);
  const ids = (mask) => [1, 2, 3, 4].filter((n) => mask & (1 << (n - 1)));
  const connected = ids(masks.reduce((mask, n) => mask | (n || 0), 0));
  const desc = (mask) =>
    mask === null
      ? '<span class="danger">接口不可用</span>'
      : mask ? '<span class="running">玩家 ' + ids(mask).join('、') + '</span>' : '<span class="tag">未连接</span>';
  const rows = readings.map((r) =>
    row('Windows ' + r.arch + ' 位', 'XInput 1.4', desc(r.modern)) +
    row('Windows ' + r.arch + ' 位', 'XInput 1.3', desc(r.legacy))
  ).join('');
  const hint = missing ? '部分接口无法读取，请在运行环境中检查组件及运行日志。'
    : connected.length ? '这是当前环境的检测结果。个别游戏可能使用 Steam 输入或其他控制器接口。'
    : '请先在 Mac 上连接手柄，再次检测。使用 Steam 输入的游戏还需检查 Steam 内的控制器设置。';
  dialog('手柄检测', `<p>${esc(titleFor(id))} · Windows XInput</p>
    <div class="pixelResult"><strong>${connected.length ? '检测到 ' + connected.length + ' 个手柄' : missing ? '检测未完成' : '未检测到手柄'}</strong><span>${missing ? '部分接口读取失败' : '已读取 32 位和 64 位接口'}</span></div>
    ${rows}<p class="pixelHint">${hint}</p>
    <div class="actions">${btn('controllers', id, '再次检测', 'game')}${btn('dismiss', '', '完成', '', 'primary')}</div>`);
}
function replayReport({cpu, gpu}) {
  const rate = (r) => r.fps.toLocaleString('zh-CN', {maximumFractionDigits:1});
  const timing = (r) => `中位 ${r.p50.toFixed(3)} ms　P99 ${r.p99.toFixed(3)} ms`;
  dialog('模拟回放', `<p>${engineName()} · ${esc(renderers[gpu.renderer])} · 1792 × 1008</p>
    <div class="pixelResult"><strong>${rate(gpu)} 离屏帧/秒</strong><span>4,096 个角色 · 每帧 12 个工作任务</span></div>
    ${row('CPU 模拟', timing(cpu), `<b>${rate(cpu)} 步/秒</b>`)}
    ${row('D3D11 离屏绘制', timing(gpu), `<b>${gpu.frames} 帧</b>`)}
    ${row('超过 16.67 ms', '离屏回放中的慢帧', `<b>${gpu.over16} 帧</b>`)}
    <p class="pixelHint">离屏测试每帧等待 GPU 完成，不受屏幕刷新率限制。实际游戏帧率取决于游戏负载和显示设置。</p>
    <div class="actions">${btn('dismiss', '', '完成', '', 'primary')}</div>`);
}
function engineInfo(info) {
  const parts = info.components;
  if (info.host === 'arm64') {
    const group = (name, sub, files) => {
      const n = files.filter(f => parts.some(p => p.name === f && p.matches)).length;
      return row(name, sub, `<span class="${n === files.length ? 'running' : 'tag'}">${n} / ${files.length}</span>`);
    };
    return dialog('引擎组件', `<p>弧光 ${esc(info.app)} · MetalSharp Wine 17.0</p>
      <div class="pixelResult"><strong>${info.current ? 'ARM64 已就绪' : '运行库待检查'}</strong><span>Wine 12.0-rc1 · 不依赖 Rosetta</span></div>
      ${group('原生服务端', 'Rust · 协议 995 · Unicode 表', ['Arclight Server · ARM64','l_intl.nls'])}
      ${group('宿主组件', '原版签名包 · 加载器、驱动与 NT 运行库', ['wine','wineserver','ntdll.so','winemac.so','wine-host'])}
      ${group('FEX 指令翻译', 'Windows x64 与 x86 · SHA-256', ['libarm64ecfex.dll','libwow64fex.dll'])}
      ${group('窗口控制', 'Rust · Windows ARM64', ['ArcWindowArm.exe'])}
      <p class="pixelHint">${info.current ? '已验证外部运行库的开发者签名和版本。弧光服务端独立运行。' : '请检查 ARM64 运行库和应用组件。'}</p>
      <div class="actions">${btn('dismiss','','完成','','primary')}</div>`);
  }
  const groups = [
    ['加载器', 'macOS · Windows 进程入口', 'wine'],
    ['NT 运行库', 'ntdll.so · 线程同步与等待', 'ntdll.so'],
    ['显示驱动', 'winemac.so · Retina 分辨率选择', 'winemac.so'],
    ['服务端', 'wineserver · 协议 ' + info.protocol, 'wineserver'],
    ['手柄输入', 'XInput · 32 位及 64 位', '.dll'],
  ];
  const rows = groups.map(([label, description, name]) => {
    const group = parts.filter((p) => p.name === name || (name === '.dll' && p.name.endsWith(name)));
    const matches = group.filter((p) => p.matches).length;
    const ok = matches === group.length && group.length > 0;
    return row(label, description, `<span class="${ok ? 'running' : 'tag'}">${matches} / ${group.length} 一致</span>`);
  }).join('');
  const heading = info.current ? '组件一致' : info.installed ? '有更新待应用' : '运行库未就绪';
  const hint = info.current ? '运行库中的文件与应用包一致。此检查不包含游戏目录或单独安装的模组。'
    : info.installed ? '请先退出所有 Windows 程序。下次启动游戏时，弧光会更新运行库。' : '请先在运行环境中配置 WineCX。';
  dialog('引擎组件', `<p>弧光 ${esc(info.app)} · WineCX ${esc(info.wine)}</p>
    <div class="pixelResult"><strong>${heading}</strong><span>SHA-256 · 已核对 ${parts.length} 个文件</span></div>
    ${rows}<p class="pixelHint">${hint}</p>
    <div class="actions">${info.installed && !info.current ? btn('prepare', '', '应用更新', 'box') : ''}${btn('dismiss', '', '完成', '', 'primary')}</div>`);
}
