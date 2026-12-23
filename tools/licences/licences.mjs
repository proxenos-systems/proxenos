// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Third-party licence texts for every outside-distributed artifact
// (owed/release-readiness/t13/59; ruling rr-licence-texts-34).
//
//   node tools/licences/licences.mjs generate --artifact <name> --out <file> [--js-packages <file>] [--crates <file>]
//   node tools/licences/licences.mjs check [--js-packages <file>]
//
// The Rust side is cargo-about (pinned: CARGO_ABOUT_VERSION) over each
// artifact's manifests, configured by the repository's about.toml. It runs
// with --fail, so a crate whose licence cargo-about cannot determine, or
// that has no accepted licence, fails the build. about.toml's `clarify`
// entries point cargo-about at a crate's own licence file where it would
// otherwise ship a generic text. A clarification whose pinned file has
// changed is skipped with a warning (annotated in CI) and never fails the
// build. The npm side ships the root licence files of each package the
// app's Vite build bundled, and fails on a `license` string naming a licence
// outside the accepted list. `check` generates every artifact and writes
// nothing, and fails when a runtime dependency in app/package.json is missing
// from the bundled list.

import { execFileSync, spawnSync } from 'node:child_process';
import { appendFileSync, existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const CARGO_ABOUT_VERSION = '0.9.3';
const CRATES_IO = 'registry+https://github.com/rust-lang/crates.io-index';
const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, '..', '..');

// What each artifact links, from its build script: one cargo-about run per
// (manifest, features, target), for the artifact's target unless the entry
// names its own. A bundle's `binaries` go on the "Covers:" line, which
// package-proxd-bundle.sh checks each --binary against.
//
// Every proxd carries guest images (crates/proxenos-sandbox/build.rs), and each
// guest holds proxenos-agent-entrypoint, built static against musl by
// assets/*/build.sh: its crates ship too.
const AGENT_X86 = ['crates/proxenos-agent-entrypoint', null, 'x86_64-unknown-linux-musl'];
const AGENT_ARM = ['crates/proxenos-agent-entrypoint', null, 'aarch64-unknown-linux-musl'];
export const ARTIFACTS = {
  // scripts/package-proxd-bundle.sh --os linux (ci.yml proxd-artifact-linux).
  'proxd-linux': {
    target: 'x86_64-unknown-linux-gnu',
    binaries: ['proxd', 'proxenos-test-client', 'proxenos-ssh', 'proxenos-factor'],
    rust: ['crates/proxenos-daemon', 'crates/proxenos-test-client', 'crates/proxenos-ssh', 'crates/proxenos-factor', AGENT_X86],
  },
  // --os macos; proxenos-approval links macos/proxenos-factor-ffi's own lock.
  'proxd-macos': {
    target: 'aarch64-apple-darwin',
    binaries: ['proxd', 'proxenos-test-client', 'proxenos-ssh', 'proxenos-approval'],
    rust: ['crates/proxenos-daemon', 'crates/proxenos-test-client', 'crates/proxenos-ssh', 'macos/proxenos-factor-ffi', AGENT_ARM],
  },
  // --os windows. Not distributed outside the PBC in the beta; it carries the file anyway.
  'proxd-windows': {
    target: 'x86_64-pc-windows-msvc',
    binaries: ['proxd', 'proxenos-test-client', 'proxenos-ssh', 'proxenos-hcs-helper'],
    rust: ['crates/proxenos-daemon', 'crates/proxenos-test-client', 'crates/proxenos-ssh', 'crates/proxenos-hcs-helper', AGENT_X86],
  },
  // scripts/build-app-appimage-linux.sh.
  appimage: {
    target: 'x86_64-unknown-linux-gnu',
    js: true,
    rust: ['crates/proxenos-daemon', 'crates/proxenos-factor', ['app/src-tauri', 'desktop'], AGENT_X86],
  },
  // scripts/build-app-dmg-macos.sh (proxd and proxenos-approval inside the app).
  dmg: {
    target: 'aarch64-apple-darwin',
    js: true,
    rust: ['crates/proxenos-daemon', ['app/src-tauri', 'desktop'], 'macos/proxenos-factor-ffi', AGENT_ARM],
  },
  // LLM Root links ios/mesh-cert-ffi (ios/mesh-cert-ffi/build-ios.sh).
  root: { target: 'aarch64-apple-ios', rust: ['ios/mesh-cert-ffi'] },
};

// about.toml's accepted ids. A bundled npm package's `license` string passes
// when every licence it names is one of them, however it is joined or bracketed.
const ACCEPTED = [...(/^accepted\s*=\s*\[([^\]]*)\]/m.exec(readFileSync(join(ROOT, 'about.toml'), 'utf8'))?.[1] ?? '')
  .matchAll(/"([^"]+)"/g)].map((m) => m[1]);
export function npmAccepted(license) {
  const ids = String(license ?? '').replace(/[()]/g, ' ').trim().split(/\s+(?:OR|AND)\s+/).map((id) => id.trim().replace(/\s+WITH\s+/, ' WITH '));
  return ids.every((id) => ACCEPTED.includes(id));
}

const norm = (t) => t.replace(/\s+/g, ' ').trim();
const fetched = new Set();
const runs = new Map();
// Clarifications cargo-about skipped (crate → why): that crate ships what
// cargo-about finds unaided, often a generic text. Listed in CI's job summary,
// which the release checklist reads at a tag; never a failure (rr-licence-texts-34).
const lapsed = new Map();

function reportLapsed() {
  if (!lapsed.size || !process.env.GITHUB_STEP_SUMMARY) return;
  const rows = [...lapsed].sort().map(([k, why]) => `| ${k} | ${why.replace(/\|/g, '\\|')} |`);
  appendFileSync(process.env.GITHUB_STEP_SUMMARY, ['', '### Lapsed licence clarifications', '',
    'about.toml pins these crates\' own licence files, but the files no longer match: each shipped what cargo-about found unaided, often a generic text. Re-pin or drop the entry (tools/licences/README.md).', '',
    '| crate | why |', '|---|---|', ...rows, ''].join('\n'));
}

function cargoAbout(bin, manifest, target, features) {
  // Offline, the texts depend only on Cargo.lock and the pinned binary;
  // `cargo fetch --locked` fills the registry first, once per lock.
  let lock = dirname(manifest);
  while (!existsSync(join(lock, 'Cargo.lock')) && dirname(lock) !== lock) lock = dirname(lock);
  if (process.env.PROXENOS_LICENCES_OFFLINE !== '1' && !fetched.has(lock)) {
    execFileSync('cargo', ['fetch', '--locked', '--manifest-path', manifest], { stdio: ['ignore', 'inherit', 'inherit'] });
    fetched.add(lock);
  }
  const args = ['generate', '--format', 'json', '--locked', '--offline', '--fail', '-c', join(ROOT, 'about.toml'), '-m', manifest, '--target', target];
  if (features) args.push('--features', features);
  const key = args.join('\0');
  if (!runs.has(key)) {
    const r = spawnSync(bin, args, { encoding: 'utf8', maxBuffer: 1 << 30 });
    // A log line is one block, a config diagnostic runs to the next blank line.
    // about.toml serves every artifact, so a clarified crate missing from this
    // graph is expected: drop that diagnostic, forward everything else.
    const blocks = [];
    let cur = null;
    for (const line of r.stderr.replace(/\x1b\[[0-9;]*m/g, '').split('\n')) {
      if (/^\d{4}-\d\d-\d\dT/.test(line)) { blocks.push(line); cur = null; }
      else if (!line.trim()) cur = null;
      else if (cur === null) { blocks.push(line); cur = blocks.length - 1; }
      else blocks[cur] += `\n${line}`;
    }
    for (const b of blocks.filter((x) => !/config found for a crate not present in the graph/.test(x))) {
      console.error(b);
      if (process.env.GITHUB_ACTIONS && /WARN|warning/.test(b)) console.log(`::warning title=licences::${b.split('\n')[0]}`);
      const m = /clarification for crate (\S+) (\S+): (.*)/.exec(b);
      if (m) lapsed.set(`${m[1]} ${m[2]}`, m[3]);
    }
    if (r.status !== 0) throw new Error(`cargo-about failed on ${manifest} (${target}${features ? `, ${features}` : ''}): exit ${r.status ?? r.signal}`);
    runs.set(key, JSON.parse(r.stdout));
  }
  return runs.get(key);
}

function npmPackages(listFile) {
  const dirs = JSON.parse(readFileSync(listFile, 'utf8'));
  // A list without svelte (whose runtime every build bundles) means the Vite hook measured nothing.
  if (!Array.isArray(dirs) || !dirs.some((d) => /[\\/]node_modules[\\/]svelte$/.test(d))) {
    throw new Error(`${listFile} lists no svelte package: the app's Vite build hook (app/vite.config.ts) measured nothing`);
  }
  return dirs.map((dir) => {
    const pj = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
    const label = `${pj.name} ${pj.version} (npm)`;
    if (!npmAccepted(pj.license)) throw new Error(`${label}: license ${JSON.stringify(pj.license)} names a licence that is not on about.toml's accepted list`);
    const files = readdirSync(dir).filter((f) => /^(licen[cs]e|copying)/i.test(f) && !/\.spdx$/i.test(f)).sort();
    const texts = files.map((f) => ({ id: pj.license, text: readFileSync(join(dir, f), 'utf8') }));
    // The Tauri plugins publish only LICENSE.spdx; Apache-2.0's text names no holder.
    if (!texts.length && /\bApache-2\.0\b/.test(pj.license)) texts.push({ id: 'Apache-2.0', text: readFileSync(join(HERE, 'canonical', 'Apache-2.0.txt'), 'utf8') });
    if (!texts.length) throw new Error(`${label}: no licence file at the package root`);
    return { label, texts };
  });
}

export function collect(name, opts) {
  const a = ARTIFACTS[name];
  if (!a) throw new Error(`unknown artifact ${name}; known: ${Object.keys(ARTIFACTS).join(', ')}`);
  const groups = new Map();
  const sources = new Set();
  const crates = new Set();
  const add = (id, text, label) => {
    const k = `${id}\0${norm(text)}`;
    if (!groups.has(k)) groups.set(k, { id, text: text.replace(/\r\n/g, '\n').trimEnd(), users: new Set() });
    groups.get(k).users.add(label);
  };
  for (const r of a.rust) {
    const [dir, features, target] = Array.isArray(r) ? r : [r];
    const json = cargoAbout(opts.bin, join(ROOT, dir, 'Cargo.toml'), target ?? a.target, features);
    for (const l of json.licenses) {
      for (const u of l.used_by) {
        add(l.id, l.text, `${u.crate.name} ${u.crate.version}`);
        // MPL-2.0 section 3.2(a): say where the source is.
        if (l.id.startsWith('MPL-')) {
          if (u.crate.source !== CRATES_IO) throw new Error(`${u.crate.name} ${u.crate.version} ships under ${l.id} and is not from crates.io: say where its source is`);
          sources.add(`Source for ${u.crate.name} ${u.crate.version}: https://crates.io/crates/${u.crate.name}/${u.crate.version}`);
          crates.add(`${JSON.stringify({ crate: u.crate.name, version: u.crate.version })}\n`);
        }
      }
    }
  }
  if (a.js) {
    if (!opts.jsPackages) throw new Error(`${name} bundles the app's frontend: pass --js-packages (app/vite.config.ts writes it)`);
    for (const p of npmPackages(opts.jsPackages)) for (const t of p.texts) add(t.id, t.text, p.label);
  }
  return { groups, sources, crates };
}

export function render(name, { groups, sources }, binaries = []) {
  const rule = '='.repeat(80);
  const lines = [
    `Third-party licenses: ${name}`,
    '',
    'This artifact contains the third-party software listed below, each under the',
    'license whose text follows its name. See NOTICE for the attributions that',
    'accompany these texts. Generated by tools/licences/licences.mjs (cargo-about',
    `${CARGO_ABOUT_VERSION}).`,
  ];
  if (binaries.length) lines.push('', `Covers: ${binaries.join(' ')}`);
  const sorted = [...groups.values()].map((g) => ({ ...g, users: [...g.users].sort() }))
    .sort((x, y) => x.id.localeCompare(y.id) || x.users[0].localeCompare(y.users[0]));
  for (const g of sorted) lines.push('', rule, `${g.id}, used by:`, ...g.users.map((u) => `  ${u}`), rule, '', g.text);
  if (sources.size) lines.push('', rule, 'Source locations', rule, '', ...[...sources].sort());
  return `${lines.join('\n')}\n`;
}

function main() {
  const [cmd, ...argv] = process.argv.slice(2);
  const opts = { bin: process.env.CARGO_ABOUT ?? 'cargo-about' };
  while (argv.length) {
    const arg = argv.shift();
    if (arg === '--artifact') opts.artifact = argv.shift();
    else if (arg === '--out') opts.out = argv.shift();
    else if (arg === '--crates') opts.crates = argv.shift();
    else if (arg === '--js-packages') opts.jsPackages = resolve(argv.shift());
    else throw new Error(`unknown argument ${arg}`);
  }
  const v = execFileSync(opts.bin, ['--version'], { encoding: 'utf8' }).trim();
  if (v !== `cargo-about ${CARGO_ABOUT_VERSION}`) throw new Error(`${opts.bin} is "${v}"; pinned to cargo-about ${CARGO_ABOUT_VERSION} (cargo install --locked cargo-about --version ${CARGO_ABOUT_VERSION} --features cli)`);
  if (cmd === 'generate') {
    if (!opts.artifact || !opts.out) throw new Error('generate takes --artifact and --out');
    const found = collect(opts.artifact, opts);
    writeFileSync(opts.out, render(opts.artifact, found, ARTIFACTS[opts.artifact].binaries));
    // The crates whose source we publish, for source-archive.sh.
    if (opts.crates) writeFileSync(opts.crates, [...found.crates].sort().join(''));
    console.error(`licences: wrote ${opts.out}`);
  } else if (cmd === 'check') {
    if (opts.jsPackages) {
      // CI checks the full build (VITE_PROXENOS_CRITIC=1), which bundles every
      // runtime dependency. One missing from its list (a font- or CSS-only
      // package the Vite hook misses) would ship without its texts.
      const bundled = new Set(JSON.parse(readFileSync(opts.jsPackages, 'utf8')).map((d) => JSON.parse(readFileSync(join(d, 'package.json'), 'utf8')).name));
      const missing = Object.keys(JSON.parse(readFileSync(join(ROOT, 'app', 'package.json'), 'utf8')).dependencies ?? {}).filter((d) => !bundled.has(d));
      if (missing.length) throw new Error(`app/package.json depends on ${missing.join(', ')}, which ${opts.jsPackages} does not list: its files would ship without its texts (check runs on the VITE_PROXENOS_CRITIC=1 build)`);
    }
    const names = Object.keys(ARTIFACTS).filter((n) => !ARTIFACTS[n].js || opts.jsPackages);
    for (const n of names) render(n, collect(n, opts), ARTIFACTS[n].binaries);
    console.error(`licences: OK (${names.join(', ')})`);
  } else {
    throw new Error(`usage: licences.mjs generate --artifact <name> --out <file> [--js-packages <file>] [--crates <file>] | check [--js-packages <file>]`);
  }
  reportLapsed();
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { main(); } catch (e) { console.error(`licences: ${e.message}`); process.exit(1); }
}
