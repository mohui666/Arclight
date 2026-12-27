// Include the exact license texts from the locked Mac and Win32 dependencies.
// This is a conservative inventory that includes build tools and tests.
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const graph = JSON.parse(
  execFileSync(
    'cargo',
    [
      'metadata',
      '--locked',
      '--offline',
      '--filter-platform',
      'aarch64-apple-darwin',
      '--format-version',
      '1',
    ],
    { encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 },
  ),
);
const records = new Map();
const windows = execFileSync('cargo', ['tree', '--locked', '--offline', '--prefix', 'none',
  '--target', 'x86_64-pc-windows-gnu', '-p', 'arc-window', '-f', '{p}|{l}'], { encoding: 'utf8' });
for (const dep of windows.trim().split('\n').slice(1)) {
  const [, name, version, license] = /^([\w.-]+) v([0-9a-z.-]+)\|(.+)$/.exec(dep);
  if (graph.packages.some(p => p.name === name && p.version === version)) continue;
  const source = graph.packages.find(p => p.source?.startsWith('registry+'));
  const manifest_path = path.join(path.dirname(path.dirname(source.manifest_path)), name + '-' + version, 'Cargo.toml');
  graph.packages.push({name, version, source:source.source, manifest_path, authors:[],license});
}
const credits = [
  'Arclight · Rust dependencies',
  'Sources correspond to Cargo.lock. Includes build and test dependencies.',
  '',
];
for (const p of graph.packages.filter((p) => p.source)) {
  const dir = path.dirname(p.manifest_path);
  const paths = fs
    .readdirSync(dir)
    .filter(
      (name) =>
        /^((un)?licen[cs]e|copying|copyright|notice)/i.test(name) &&
        fs.statSync(path.join(dir, name)).isFile(),
    )
    .sort()
    .map((name) => path.join(dir, name));
  if (!paths.length && p.repository === 'https://github.com/madsmtm/objc2') {
    paths.push('engine/objc2-LICENSE.md');
  }
  if (!paths.length) throw new Error(`Missing license for ${p.name}`);
  const refs = paths.map((file) => {
    const text = fs.readFileSync(file, 'utf8').trim();
    if (!records.has(text)) records.set(text, records.size + 1);
    return `[${records.get(text)}]`;
  });
  credits.push(
    `${p.name} ${p.version} · ${p.license} · ${refs.join(' ')}`,
    p.authors.join(', '),
    `https://crates.io/crates/${p.name}/${p.version}`,
    '',
  );
}
for (const [text, n] of records) credits.push(`-------- [${n}] --------`, text, '');
fs.writeFileSync(process.argv[2], credits.join('\n'));
