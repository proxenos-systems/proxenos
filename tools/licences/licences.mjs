// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Third-party licence texts for every outside-distributed artifact
// (owed/release-readiness/t13/59; rulings rr-licence-texts-1, -6, -7).
//
//   node tools/licences/licences.mjs generate --artifact <name> --out <file>
//        [--js-packages <file>]
//   node tools/licences/licences.mjs check [--artifact <name>]...
//        [--js-packages <file>]
//
// cargo-about (pinned: CARGO_ABOUT_VERSION) matches each Rust crate's licence
// files to the licence it was chosen under. Some cases it passes silently, and
// this wrapper fails the build on them. Each finding is one of:
//
//   canonical-text      a text the tool supplies (none of the package's own
//                       files, and not checked in) for a licence other than
//                       Apache-2.0 or MPL-2.0. Not waivable: ship the package's
//                       file, or check in its upstream text (rr-licence-texts-31).
//                       Apache-2.0's and MPL-2.0's texts name no copyright
//                       holder, so the generic text is complete; cargo-about
//                       misses the APPENDIX-less LICENSE-APACHE most crates ship
//                       (rr-licence-texts-6). The tool does not judge the
//                       content of a package's own licence files: they ship as
//                       the package carries them (rr-licence-texts-31).
//   undeclared-licence  a file named for a licence outside the crate's
//                       metadata expression, e.g. iroh 1.4.1's LICENSE-BSD3
//                       beside "MIT OR Apache-2.0".
//   unshipped-file      a licence file whose text this artifact doesn't
//                       carry, unless it is the unchosen half of an OR
//                       (LICENSE-MIT when Apache-2.0 was picked). This catches
//                       component-named files like crossbeam-channel's
//                       LICENSE-THIRD-PARTY.
//   notice-not-carried  a NOTICE file (Apache-2.0 section 4(d)); cargo-about
//                       never emits one.
//   no-text             nothing at all to ship for a package, or an AND
//                       conjunct of its expression with no text: none of its
//                       OR group's ids ships and no reviewed file `replaces`
//                       one (rr-licence-texts-22).
//   feature-on          an exception whose `features_off` names a cargo feature
//                       that this artifact's build turns on. A waiver for
//                       vendored sources that only that feature compiles holds
//                       only while it is off (rr-licence-texts-8).
//   unsupported-expression  an expression with an AND inside an OR group, or
//                       AND and OR side by side without parentheses: the
//                       tool's reader can't tell which texts it requires
//                       (rr-licence-texts-14).
//   no-source-location  a package shipped under MPL-2.0 whose source has no
//                       known public location. Each MPL-2.0 package's licence
//                       file entry is followed by a "Source for" line naming
//                       its registry page at the exact version
//                       (rr-licence-texts-9).
//   foreign-terms       a COPYRIGHT file (each ships as a notice) that names a
//                       licence outside the expression, or grants terms
//                       naming none on MENTIONS' list (rr-licence-texts-17).
//   copyright-unclassified  a file at a package's root named like a COPYRIGHT
//                       notice that the tool does not read (Copyright.html):
//                       it fails closed instead of being skipped.
//   copyright-unread    a COPYRIGHT file whose sha256 isn't listed under
//                       `copyright_reviewed`: nobody has read these bytes.
//   unbundled-dependency  a runtime dependency in app/package.json that the
//                       Vite build's bundled list doesn't hold and
//                       `npm_not_bundled` doesn't name (rr-licence-texts-18).
//   exception           an entry whose pinned bytes changed, whose version
//                       tie broke, or that has gone stale.
//
// A finding clears only through tools/licences/exceptions.json (its schema,
// and the maintainers' rule for who may add an entry: tools/licences/README.md).
// An entry is keyed by package name (`npm:<name>` for npm), and an exact
// `name@version` key overrides it. `ship` adds a file the package ships,
// `texts` a checked-in text; both replace the text cargo-about chose for that
// id. `waive` clears one finding by its rule AND its subject (a file, a licence
// id, or `*`), never a whole rule. Every file an entry ships or waives is
// sha256-pinned, so the entry survives a version bump while those bytes are
// unchanged and fails once they change. A `texts` entry is the one kind tied
// to an exact `version`: it records upstream text for that release. Each
// failure prints the entry to review and paste (rr-licence-texts-8).
// Accepted residual
// (rr-licence-texts-1): extra licence text inside a generically named file
// that IS shipped is not seen.
//
// The npm side (rr-licence-texts-7) reads the package directories the app's
// Vite build actually bundled (`--js-packages`, written by the inline plugin
// in app/vite.config.ts) and applies the same rules to each package's own
// files.

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

export const CARGO_ABOUT_VERSION = '0.9.3';
const CRATES_IO = 'registry+https://github.com/rust-lang/crates.io-index';

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, '..', '..');

// What each artifact links, from its build script. A Rust entry is one
// cargo-about run: the binary crate's manifest, its features and the target the
// artifact is built for. A bundle's `binaries` are the executables its texts
// cover: the generated file names them on its "Covers:" line, and
// package-proxd-bundle.sh refuses a --binary that line doesn't name, so a
// binary added to a bundle without an entry here fails at packaging instead
// of shipping without its texts.
export const ARTIFACTS = {
  // scripts/package-proxd-bundle.sh --os linux (ci.yml proxd-artifact-linux).
  'proxd-linux': {
    target: 'x86_64-unknown-linux-gnu',
    binaries: ['proxd', 'proxenos-test-client', 'proxenos-ssh', 'proxenos-factor'],
    rust: [
      { manifest: 'crates/proxenos-daemon/Cargo.toml' },
      { manifest: 'crates/proxenos-test-client/Cargo.toml' },
      { manifest: 'crates/proxenos-ssh/Cargo.toml' },
      { manifest: 'crates/proxenos-factor/Cargo.toml' },
    ],
  },
  // --os macos; proxenos-approval links macos/proxenos-factor-ffi's own lock.
  'proxd-macos': {
    target: 'aarch64-apple-darwin',
    binaries: ['proxd', 'proxenos-test-client', 'proxenos-ssh', 'proxenos-approval'],
    rust: [
      { manifest: 'crates/proxenos-daemon/Cargo.toml' },
      { manifest: 'crates/proxenos-test-client/Cargo.toml' },
      { manifest: 'crates/proxenos-ssh/Cargo.toml' },
      { manifest: 'macos/proxenos-factor-ffi/Cargo.toml' },
    ],
  },
  // --os windows. Not distributed outside the PBC in the beta; it carries the
  // file anyway (rr-licence-texts-1's plan).
  'proxd-windows': {
    target: 'x86_64-pc-windows-msvc',
    binaries: ['proxd', 'proxenos-test-client', 'proxenos-ssh', 'proxenos-hcs-helper'],
    rust: [
      { manifest: 'crates/proxenos-daemon/Cargo.toml' },
      { manifest: 'crates/proxenos-test-client/Cargo.toml' },
      { manifest: 'crates/proxenos-ssh/Cargo.toml' },
      { manifest: 'crates/proxenos-hcs-helper/Cargo.toml' },
    ],
  },
  // scripts/build-app-appimage-linux.sh.
  appimage: {
    target: 'x86_64-unknown-linux-gnu',
    js: true,
    rust: [
      { manifest: 'crates/proxenos-daemon/Cargo.toml' },
      { manifest: 'crates/proxenos-factor/Cargo.toml' },
      { manifest: 'app/src-tauri/Cargo.toml', features: 'desktop' },
    ],
  },
  // scripts/build-app-dmg-macos.sh (proxd and proxenos-approval inside the app).
  dmg: {
    target: 'aarch64-apple-darwin',
    js: true,
    rust: [
      { manifest: 'crates/proxenos-daemon/Cargo.toml' },
      { manifest: 'app/src-tauri/Cargo.toml', features: 'desktop' },
      { manifest: 'macos/proxenos-factor-ffi/Cargo.toml' },
    ],
  },
  // LLM Root links ios/mesh-cert-ffi (ios/mesh-cert-ffi/build-ios.sh).
  root: {
    target: 'aarch64-apple-ios',
    rust: [{ manifest: 'ios/mesh-cert-ffi/Cargo.toml' }],
  },
};

// ---- pure rules (table-tested in licences.test.mjs) -------------------------

// A licence file by name. `.spdx` files are SPDX documents, not licence text.
// scanPackage also takes every text file in a REUSE-style `LICENSES/`
// directory (crc-catalog's LICENSES/MIT.txt), whose names are the ids.
export function isLicenceFile(name) {
  return (
    /^(licen[cs]e|copying|unlicense|notice)/i.test(name) &&
    !/\.(spdx|rs|ya?ml|toml|json|[ch]|cc|py|sh|js|ts)$/i.test(name)
  );
}

// A COPYRIGHT file is an attribution notice: it always ships beside its
// package's licence text (rr-licence-texts-17).
// The notice names the tool reads: COPYRIGHT or COPYRIGHTS, with no extension
// or a text one, optionally suffixed with no dot (COPYRIGHT-RUST.txt). Any
// other file, at any depth, whose name contains "copyright" fails closed as a
// `copyright-unclassified` finding, never skipped (rr-licence-texts-17, -26,
// -31): no table of extensions decides what to ignore.
export function isCopyrightFile(name) {
  return /^copyrights?([-_][\w-]*)?(\.(txt|text|md|markdown|rst|adoc|asciidoc))?$/i.test(name);
}
export const looksLikeCopyright = (name) => /copyright/i.test(name);

// The licences a notice's TEXT names, by their standard names, as id
// families: ["GFDL", "GPL", ...]. A COPYRIGHT file that names one outside the
// package's expression, or grants terms without naming any licence this list
// knows, is flagged for review (foreign-terms), never passed.
const MENTIONS = [
  [/Apache License|\bApache[- ]2(\.0)?\b/i, 'Apache-2.0'],
  [/\bMIT\b/, 'MIT'],
  [/\bBSD\b|\b0BSD\b/, 'BSD-*'],
  [/GNU (Lesser|Library) General Public License|\bLGPL\b/i, 'LGPL'],
  [/GNU Free Documentation License|\bGFDL\b/i, 'GFDL'],
  [/GNU (Affero )?General Public License|\b(A?GPL)\b/, 'GPL'],
  [/Mozilla Public License|\bMPL\b/, 'MPL'],
  [/Creative Commons|\bCC-BY\b/i, 'CC'],
  [/\bCC0\b/, 'CC0'],
  [/public domain/i, 'public-domain'],
  [/\bUnlicense\b/i, 'Unlicense'],
  [/\bISC\b/, 'ISC'],
  [/Boost Software License|\bBSL-1\.0\b/i, 'BSL-1.0'],
  [/zlib License/i, 'Zlib'],
  [/\bZlib\b/, 'Zlib'],
  [/Community Data License Agreement|\bCDLA\b/, 'CDLA'],
  [/Unicode/, 'Unicode'],
];
const GRANT = /permission is (hereby )?granted|redistribution and use|licensed under|terms and conditions/i;

export function noticeMentions(text) {
  return [...new Set(MENTIONS.filter(([re]) => re.test(text)).map(([, id]) => id))];
}

function familyCovered(fam, exprIds) {
  if (fam === 'BSD-*') return idCovered('BSD-*', exprIds);
  if (fam === 'GPL') return exprIds.some((e) => /^(A?GPL)-/.test(e));
  if (fam === 'Unicode') return exprIds.some((e) => e.startsWith('Unicode-'));
  return exprIds.some((e) => e === fam || e.startsWith(`${fam}-`) || e.startsWith(`${fam} `));
}

export function isNoticeFile(name) {
  return /^notice/i.test(name);
}

// The licence ids a file's NAME points at, or [] when the name is generic
// (LICENSE, COPYING) or names a component (LICENSE-THIRD-PARTY).
const NAME_IDS = [
  [/apache/i, 'Apache-2.0'],
  [/(^|[-_.])a2llvm($|[-_.])/i, 'Apache-2.0 WITH LLVM-exception'],
  [/(^|[-_.])a2($|[-_.])/i, 'Apache-2.0'],
  [/mit-?0/i, 'MIT-0'],
  [/(^|[-_.])mit($|[-_.])/i, 'MIT'],
  [/0bsd/i, '0BSD'],
  [/bsd-?3|bsd3/i, 'BSD-3-Clause'],
  [/bsd-?2|bsd2/i, 'BSD-2-Clause'],
  [/(^|[-_.])isc($|[-_.])/i, 'ISC'],
  [/zlib/i, 'Zlib'],
  [/^unlicense/i, 'Unlicense'],
  [/(^|[-_.])mpl/i, 'MPL-2.0'],
  [/cc0/i, 'CC0-1.0'],
  [/boost|(^|[-_.])bsl/i, 'BSL-1.0'],
  [/unicode/i, 'Unicode-3.0'],
];

export function nameIds(name) {
  const out = new Set();
  for (const [re, id] of NAME_IDS) if (re.test(name)) out.add(id);
  if (out.has('MIT-0')) out.delete('MIT');
  if (out.has('0BSD')) {
    out.delete('BSD-3-Clause');
    out.delete('BSD-2-Clause');
  }
  // A bare "BSD" name (LICENSE-BSD) points at a BSD licence of unstated clauses.
  if (out.size === 0 && /(^|[-_.])bsd($|[-_.])/i.test(name)) out.add('BSD-*');
  return [...out];
}

// The licence ids an SPDX expression names (the WITH exception kept attached).
export function expressionIds(expr) {
  if (!expr) return [];
  const toks = expr.replace(/[()]/g, ' ').split(/\s+|\//).filter(Boolean);
  const ids = [];
  for (let i = 0; i < toks.length; i++) {
    const t = toks[i];
    if (t === 'OR' || t === 'AND') continue;
    if (t === 'WITH') {
      ids[ids.length - 1] = `${ids[ids.length - 1]} WITH ${toks[++i]}`;
      continue;
    }
    ids.push(t);
  }
  return ids;
}

// The expression shapes this tool reads: ids joined by OR (or the legacy
// "/"), by AND, or AND-joined OR groups in parentheses ("(MIT OR Apache-2.0)
// AND Unicode-3.0"). An AND inside an OR group ("(MIT AND BSD-3-Clause) OR
// ISC"), or AND and OR side by side without parentheses ("MIT AND
// BSD-3-Clause OR Apache-2.0", where AND binds tighter), is refused: reading
// it as OR groups could pick one id and drop the text its AND requires.
// Whether to move onto a full SPDX parser is owed before the repository goes
// public (rr-licence-texts-14).
// The expression's tokens, without parentheses that wrap the WHOLE
// expression: npm writes "(MIT AND Zlib)", which holds no OR group.
function exprTokens(expr) {
  let toks = expr.replace(/\(/g, ' ( ').replace(/\)/g, ' ) ').split(/\s+/).filter(Boolean);
  const wrapsAll = (t) => {
    if (t[0] !== '(' || t[t.length - 1] !== ')') return false;
    let depth = 0;
    for (let i = 0; i < t.length - 1; i++) {
      if (t[i] === '(') depth++;
      else if (t[i] === ')') depth--;
      if (depth === 0) return false;
    }
    return true;
  };
  while (toks.length > 2 && wrapsAll(toks)) toks = toks.slice(1, -1);
  return toks;
}

export function unsupportedExpression(expr) {
  if (!expr) return false;
  const toks = exprTokens(expr);
  let depth = 0;
  const atTop = new Set();
  for (const t of toks) {
    if (t === '(') depth++;
    else if (t === ')') depth--;
    else if (t === 'AND' && depth > 0) return true;
    else if (depth === 0 && (t === 'AND' || t === 'OR')) atTop.add(t);
    else if (depth === 0 && t.includes('/')) atTop.add('OR');
  }
  return atTop.has('AND') && atTop.has('OR');
}

// An SPDX expression of a supported shape as its AND conjuncts, each an OR
// group of ids: "(MIT OR Apache-2.0) AND Unicode-3.0" -> [["MIT",
// "Apache-2.0"], ["Unicode-3.0"]]. Callers refuse an unsupportedExpression
// first; on one, the groups are not meaningful.
export function orGroups(expr) {
  if (!expr) return [];
  const conjuncts = [];
  let depth = 0;
  let cur = '';
  for (const t of exprTokens(expr)) {
    if (t === '(') depth++;
    else if (t === ')') depth--;
    if (t === 'AND' && depth === 0) {
      conjuncts.push(cur);
      cur = '';
    } else cur += ` ${t}`;
  }
  conjuncts.push(cur);
  return conjuncts
    .map((c) => expressionIds(c.replace(/\bAND\b/g, 'OR')))
    .filter((g) => g.length);
}

// Whether a text carries the exception an "X WITH Y" id names: Y's name, its
// hyphens read as spaces ("LLVM-exception" as "LLVM exception"), case-blind.
export function mentionsException(text, withId) {
  const y = withId.split(' WITH ')[1];
  if (!y) return true;
  const words = y.split('-').map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  return new RegExp(words.join('[-\\s]+'), 'i').test(text);
}

function idCovered(id, exprIds) {
  if (id === 'BSD-*') return exprIds.some((e) => e.startsWith('BSD-') || e === '0BSD');
  return exprIds.some((e) => e === id || e.startsWith(`${id} WITH `));
}

export const norm = (t) => t.replace(/\s+/g, ' ').trim();


// A waiver holds when it gives a reason and, for a file subject, the file's
// bytes are still the ones reviewed.
// The licences whose generic text the tool may supply: their texts name no
// copyright holder, so the generic text is complete (rr-licence-texts-31).
const TOOL_TEXT_ALLOWED = new Set(['Apache-2.0', 'MPL-2.0']);
const FILE_RULES = new Set(['undeclared-licence', 'unshipped-file', 'notice-not-carried', 'foreign-terms', 'copyright-unclassified']);
// A file subject is one of the package's licence files or its COPYRIGHT notices.
function subjectFile(pkg, subject) {
  return [...(pkg.files ?? []), ...(pkg.copyrights ?? []), ...(pkg.unclassified ?? [])].find((x) => x.rel === subject);
}
function waiverHolds(w, subject, pkg) {
  if (!w) return false;
  if (typeof w === 'string') return true;
  const f = subjectFile(pkg, subject);
  return Boolean(w.why) && (!w.sha256 || !f || f.sha === w.sha256);
}

// One package's findings. `pkg` = { key, expression, files: [{ rel, name,
// text }], emitted: [{ id, text }] }: `files` are the package's own licence
// files, `emitted` the texts this artifact ships for it (cargo-about's, plus
// any exception's). `exception` is that package's exceptions.json entry.
export function findings(pkg, exception = {}) {
  const out = [];
  const exprIds = expressionIds(pkg.expression);
  const waived = exception.waive ?? {};
  const add = (rule, subject, detail) => {
    if (!waiverHolds(waived[rule]?.[subject], subject, pkg)) out.push({ key: pkg.key, rule, subject, detail });
  };
  const own = new Map(pkg.files.map((f) => [f.rel, norm(f.text)]));
  const emittedNorm = new Set(pkg.emitted.map((e) => norm(e.text)));
  const fromCheckedIn = new Set((exception.texts ?? []).map((t) => t.id));

  const nothingShips = pkg.emitted.filter((e) => !e.copyright).length === 0;
  if (nothingShips) add('no-text', '*', 'no licence text to ship');
  for (const u of pkg.unclassified ?? []) {
    if ((exception.ship ?? []).some((x) => x.path === u.rel)) continue;
    add('copyright-unclassified', u.rel, `${u.rel}'s name contains "copyright" but it is not a notice this tool reads (COPYRIGHT or COPYRIGHTS, no extension or a text one): read it, then ship it through a ship entry or waive it`);
  }
  if (unsupportedExpression(pkg.expression)) {
    add('unsupported-expression', '*', `"${pkg.expression}" nests an AND inside an OR group, or mixes AND and OR without parentheses; this tool cannot tell which texts it requires`);
  } else if (pkg.expression !== 'Unknown' && !nothingShips) {
    // Every AND conjunct needs a text: one id of its OR group shipped, or a
    // reviewed file that `replaces` one (rr-licence-texts-22). Without this, a
    // kept id that matched no file would drop out unseen, while `no-text`
    // above fires only when nothing at all ships. ("Unknown" is cargo-about's
    // expression for a crate that names a licence file instead, rust-criu's
    // `license-file`: there is no conjunct to check.)
    // A text counts for an "X WITH Y" id only if it carries Y's text, read by
    // Y's name (rr-licence-texts-31, R9): a plain X text labelled with the
    // WITH id, or a stand-in file without Y, covers nothing.
    const texts = pkg.emitted.filter((e) => !e.copyright && e.id !== 'notice');
    const shipped = texts.filter((e) => !e.id.includes(' WITH ') || mentionsException(e.text, e.id)).map((e) => e.id);
    const standIns = new Set([...(exception.ship ?? []), ...(exception.texts ?? [])]
      .filter((x) => x.replaces && (!x.replaces.includes(' WITH ') || texts.some((e) => e.id === x.id && mentionsException(e.text, x.replaces))))
      .map((x) => x.replaces));
    // A shipped "X WITH Y" text covers X; a plain X text never covers
    // "X WITH Y", whose exception text it lacks.
    for (const g of orGroups(pkg.expression)) {
      if (!g.some((id) => standIns.has(id) || idCovered(id, shipped))) {
        add('no-text', g.join(' OR '), `the expression requires ${g.join(' or ')}, and no text for it ships`);
      }
    }
  }

  for (const e of pkg.emitted) {
    if (e.checkedIn || e.copyright || fromCheckedIn.has(e.id)) continue;
    const isOwn = [...own.values()].some((t) => t === norm(e.text));
    // A text the package carries verbatim in any of its files is its own: the
    // generator's extract of a source-file notice, or a file a `ship` entry
    // ships (rr-licence-texts-34).
    if (isOwn || TOOL_TEXT_ALLOWED.has(e.id) || (pkg.dir && packageCarries(pkg.dir, e.text))) continue;
    // Not through add(): no waiver can clear it (rr-licence-texts-31).
    out.push({ key: pkg.key, rule: 'canonical-text', subject: e.id, detail: `${e.id}: the text shipped is none of the package's own files, and the tool supplies a text only for ${[...TOOL_TEXT_ALLOWED].join(' or ')}; ship the package's own file, or check in its upstream text` });
  }

  for (const c of pkg.copyrights ?? []) {
    const fams = noticeMentions(c.text);
    const outside = fams.filter((f) => !familyCovered(f, exprIds));
    if (outside.length) add('foreign-terms', c.rel, `${c.rel} names ${outside.join(', ')}, outside "${pkg.expression}"`);
    else if (fams.length === 0 && GRANT.test(c.text)) add('foreign-terms', c.rel, `${c.rel} grants terms under no licence this tool can name`);
  }

  const chosen = new Set(pkg.emitted.map((e) => e.id));
  for (const f of pkg.files) {
    const ids = nameIds(f.name);
    const outside = ids.filter((id) => !idCovered(id, exprIds));
    if (outside.length) add('undeclared-licence', f.rel, `${f.rel} names ${outside.join(', ')}, outside "${pkg.expression}"`);
    if (emittedNorm.has(own.get(f.rel))) continue;
    if (isNoticeFile(f.name)) {
      add('notice-not-carried', f.rel, `${f.rel} is not carried`);
      continue;
    }
    if (outside.length) continue; // already a finding
    // The unchosen half of an OR, or a chosen Apache-2.0 file the canonical
    // text stands in for (canonical-text's exemption).
    // The unchosen half: each of the file's ids sits in an OR group in which
    // another member was emitted. An id an AND requires is never one.
    const groups = orGroups(pkg.expression);
    const unchosenHalf = ids.length > 0 && ids.every((id) =>
      groups.some((g) => g.length > 1 && idCovered(id, g) && g.some((o) => !idCovered(id, [o]) && chosen.has(o))) &&
      ![...chosen].some((c) => idCovered(id, [c])));
    const apacheStandIn = ids.length > 0 && ids.every((id) => id === 'Apache-2.0') && chosen.has('Apache-2.0');
    if (!unchosenHalf && !apacheStandIn) add('unshipped-file', f.rel, `${f.rel} is not carried`);
  }
  return out;
}

// Exception files must still be what was reviewed.
// Every file's text in a package folder, read once: the generator's extract
// of a source-file notice (ring's ISC headers) counts as the package's own
// text when it occurs verbatim in one of them (rr-licence-texts-34). target/,
// node_modules/ and dot folders are skipped, as in scanPackage.
const CONTENTS = new Map();
function packageContents(dir) {
  if (CONTENTS.has(dir)) return CONTENTS.get(dir);
  const out = [];
  const walk = (d) => {
    for (const ent of readdirSync(d, { withFileTypes: true })) {
      if (ent.isDirectory()) {
        if (ent.name.startsWith('.') || ent.name === 'target' || ent.name === 'node_modules') continue;
        walk(join(d, ent.name));
      } else if (ent.isFile()) out.push(readFileSync(join(d, ent.name), 'utf8'));
    }
  };
  if (dir && existsSync(dir)) walk(dir);
  CONTENTS.set(dir, out);
  return out;
}
export function packageCarries(dir, text) {
  const t = text.replace(/^\n+|\n+$/g, '');
  return t.length > 0 && packageContents(dir).some((x) => x.includes(t));
}

export function exceptionFindings(key, exception, pkgDir, pkg = {}) {
  const out = [];
  if (exception.waive?.['canonical-text']) {
    out.push({ key, rule: 'exception', subject: 'canonical-text', detail: 'waive canonical-text: not waivable; ship the package\'s own file, or check in its upstream text (rr-licence-texts-31)' });
  }
  if (exception.texts?.length && exception.version !== pkg.version) {
    out.push({ key, rule: 'exception', subject: 'version', detail: `its checked-in text is for version ${exception.version ?? '(none recorded)'}, not ${pkg.version}: review the new release's licence file` });
  }
  for (const s of exception.ship ?? []) {
    // A file that is not a licence file (a COPYRIGHT-like or unclassified name)
    // ships only as a notice: under a licence id it would replace that id's
    // real text (rr-licence-texts-34, lens 2).
    if (s.id !== 'notice' && !isLicenceFile(basename(s.path)) && basename(dirname(s.path)) !== 'LICENSES') {
      out.push({ key, rule: 'exception', subject: s.path, detail: `ship ${s.path}: not a licence file, so it ships only under the id "notice", which replaces nothing` });
    }
    const p = join(pkgDir, s.path);
    if (!existsSync(p)) out.push({ key, rule: 'exception', detail: `ship ${s.path}: missing` });
    else if (sha256(readFileSync(p)) !== s.sha256) out.push({ key, rule: 'exception', subject: s.path, detail: `ship ${s.path}: its bytes changed since review` });
  }
  for (const t of exception.texts ?? []) {
    const p = join(ROOT, t.path);
    if (!existsSync(p)) out.push({ key, rule: 'exception', detail: `text ${t.path}: missing` });
    else if (sha256(readFileSync(p)) !== t.sha256) out.push({ key, rule: 'exception', detail: `text ${t.path}: sha256 changed` });
  }
  for (const [rule, subjects] of Object.entries(exception.waive ?? {})) {
    if (typeof subjects !== 'object' || subjects === null) {
      out.push({ key, rule: 'exception', detail: `waive ${rule}: must map each subject to its reason` });
      continue;
    }
    for (const [subject, w] of Object.entries(subjects)) {
      const why = typeof w === 'string' ? w : w?.why;
      if (!why) out.push({ key, rule: 'exception', detail: `waive ${rule} ${subject}: no reason` });
      if (FILE_RULES.has(rule) && typeof w === 'string') {
        out.push({ key, rule: 'exception', detail: `waive ${rule} ${subject}: a file waiver needs {"why", "sha256"}` });
      }
      const f = subjectFile(pkg, subject);
      if (FILE_RULES.has(rule) && typeof w === 'object' && w !== null) {
        if (!w.sha256) out.push({ key, rule: 'exception', subject, detail: `waive ${rule} ${subject}: no sha256` });
        else if (pkg.files && !f) out.push({ key, rule: 'exception', subject, detail: `waive ${rule} ${subject}: this version ships no such file; drop the waiver` });
        else if (f && w.sha256 !== f.sha) out.push({ key, rule: 'exception', subject, detail: `waive ${rule} ${subject}: its bytes changed since review` });
      }
    }
  }
  return out;
}

// Where an MPL-2.0 package's source is published, at its exact version, or
// null when the package came from anywhere but a public registry.
export function sourceLocation(pkg) {
  if (pkg.registry === 'crates.io') return `https://crates.io/crates/${pkg.name}/${pkg.version}`;
  if (pkg.registry === 'npm') return `https://www.npmjs.com/package/${pkg.name}/v/${pkg.version}`;
  return null;
}

// The app's runtime dependencies that the bundle does not list, minus the
// ones exceptions.json names under `npm_not_bundled` with a reason. Any left
// is a finding (rr-licence-texts-18): a package whose code or assets ship
// without the Vite hook seeing it would otherwise ship without its texts.
export function unlistedDependencies(dependencies, bundledNames, notBundled = {}) {
  return Object.keys(dependencies ?? {})
    .filter((d) => !bundledNames.has(d) && !notBundled[d])
    .sort();
}

// The exception keys no checked graph used, less an npm package named under
// `npm_not_bundled`: it ships only in some builds, so its entry is not stale
// in a build without it.
// The npm package name in an exception key: `npm:<name>` or
// `npm:<name>@<version>`, a scoped `@scope/name` included.
export const npmKeyName = (k) => /^npm:(@?[^@]+)(@.+)?$/.exec(k)?.[1] ?? null;
// Exempt only while the package is absent from every checked graph: once a
// build bundles it, a stale entry for it is stale.
const absentNotBundled = (name, notBundled, presentNpm) => name !== null && Object.hasOwn(notBundled, name) && !presentNpm.has(name);
export function staleExceptions(keys, used, notBundled = {}, presentNpm = new Set()) {
  return keys.filter((k) => !used.has(k) && !absentNotBundled(npmKeyName(k), notBundled, presentNpm));
}
// A reviewed COPYRIGHT hash no checked graph ships is stale, unless every
// package its note names is an absent `npm_not_bundled` one ("npm:<name>@<v> <path>").
export function staleCopyrightHashes(reviewed, usedHashes, notBundled = {}, presentNpm = new Set()) {
  const absentOnly = (note) => {
    const names = note.split(';').map((x) => npmKeyName(x.trim().split(' ')[0]));
    return names.length > 0 && names.every((n) => absentNotBundled(n, notBundled, presentNpm));
  };
  return Object.keys(reviewed).filter((h) => !usedHashes.has(h) && !absentOnly(reviewed[h]));
}

// Every COPYRIGHT file a shipped package carries has been read by a person:
// its sha256 is listed under exceptions.json's `copyright_reviewed`, keyed by
// hash, so an unchanged file survives any version bump. A new or changed file
// fails until someone reads it and adds the printed line. The name list
// (MENTIONS) still decides which files also need a written `why`
// (foreign-terms) (rr-licence-texts-26).
export function unreadCopyrights(pkg, reviewed = {}) {
  return (pkg.copyrights ?? [])
    .filter((c) => !Object.hasOwn(reviewed, c.sha))
    .map((c) => ({ key: pkg.key, rule: 'copyright-unread', subject: c.rel, detail: `${c.rel} has not been read: read it, then add under copyright_reviewed in tools/licences/exceptions.json: "${c.sha}": "${pkg.registry === 'npm' ? 'npm:' : ''}${pkg.name}@${pkg.version} ${c.rel}"` }));
}

export const isMpl = (pkg) => pkg.emitted.some((e) => e.id.startsWith('MPL-'));

export const sha256 = (buf) => createHash('sha256').update(buf).digest('hex');

// ---- I/O --------------------------------------------------------------------

// A package folder's licence files and COPYRIGHT notices, at any depth (a
// vendored component's files are judged too; rr-licence-texts-17 ships every
// COPYRIGHT file). Scanned once per folder: `check` sees the shared proxd
// graph in five artifacts.
const SCANS = new Map();
export function scanPackage(dir) {
  if (SCANS.has(dir)) return SCANS.get(dir);
  const files = [];
  const copyrights = [];
  const unclassified = [];
  const read = (p, name) => {
    const buf = readFileSync(p);
    // '/' on every OS: exceptions.json keys nested subjects that way.
    return { rel: relative(dir, p).split(sep).join('/'), name, text: buf.toString('utf8'), sha: sha256(buf) };
  };
  const walk = (d) => {
    for (const ent of readdirSync(d, { withFileTypes: true })) {
      if (ent.isDirectory()) {
        if (ent.name.startsWith('.') || ent.name === 'target' || ent.name === 'node_modules') continue;
        walk(join(d, ent.name));
      } else if (ent.isFile() && (isLicenceFile(ent.name) || (basename(d) === 'LICENSES' && /\.(txt|md)$|^[^.]+$/i.test(ent.name)))) {
        files.push(read(join(d, ent.name), ent.name));
      } else if (ent.isFile() && isCopyrightFile(ent.name)) {
        copyrights.push(read(join(d, ent.name), ent.name));
      } else if (ent.isFile() && looksLikeCopyright(ent.name)) {
        unclassified.push(read(join(d, ent.name), ent.name));
      }
    }
  };
  walk(dir);
  const byRel = (x, y) => x.rel.localeCompare(y.rel);
  const scan = { files: files.sort(byRel), copyrights: copyrights.sort(byRel), unclassified: unclassified.sort(byRel) };
  SCANS.set(dir, scan);
  return scan;
}

function cargoAbout(bin) {
  const v = execFileSync(bin, ['--version'], { encoding: 'utf8' }).trim();
  if (v !== `cargo-about ${CARGO_ABOUT_VERSION}`) {
    throw new Error(`${bin} is "${v}"; this wrapper is pinned to cargo-about ${CARGO_ABOUT_VERSION} (cargo install --locked cargo-about --version ${CARGO_ABOUT_VERSION} --features cli)`);
  }
  return bin;
}

const ABOUT_RUNS = new Map();
const FETCHED = new Set();
// The Cargo.lock a manifest resolves against: the nearest one above it. One
// fetch per lock, since the workspace members share the root's.
function lockFor(manifest) {
  for (let d = dirname(manifest); ; d = dirname(d)) {
    if (existsSync(join(d, 'Cargo.lock'))) return join(d, 'Cargo.lock');
    if (dirname(d) === d) return manifest;
  }
}

function rustPackages(bin, artifact) {
  const pkgs = new Map();
  for (const r of artifact.rust) {
    // cargo-about always runs --offline. Online, it crawls a crate's git
    // repository for licence files the package lacks, so the texts would
    // depend on the network at generation time. Offline, they depend only on
    // Cargo.lock and the pinned binary. `cargo fetch --locked` downloads the
    // lock's crates first (by checksum); PROXENOS_LICENCES_OFFLINE=1 says the
    // local registry already holds them.
    const manifest = join(ROOT, r.manifest);
    const lock = lockFor(manifest);
    if (process.env.PROXENOS_LICENCES_OFFLINE !== '1' && !FETCHED.has(lock)) {
      execFileSync('cargo', ['fetch', '--locked', '--manifest-path', manifest], { stdio: ['ignore', 'inherit', 'inherit'] });
      FETCHED.add(lock);
    }
    const args = ['generate', '--format', 'json', '--locked', '--offline', '-c', join(ROOT, 'about.toml'),
      '-m', manifest, '--target', artifact.target];
    if (r.features) args.push('--features', r.features);
    // `check` runs several artifacts that share a (manifest, target, features)
    // run, proxd's above all: cargo-about runs once per distinct one.
    const runKey = args.join('\0');
    if (!ABOUT_RUNS.has(runKey)) ABOUT_RUNS.set(runKey, execFileSync(bin, args, { encoding: 'utf8', maxBuffer: 1 << 30, stdio: ['ignore', 'pipe', 'inherit'] }));
    const json = JSON.parse(ABOUT_RUNS.get(runKey));
    for (const c of json.crates) {
      const p = c.package;
      const key = `${p.name}@${p.version}`;
      if (!pkgs.has(key)) {
        const dir = dirname(p.manifest_path);
        pkgs.set(key, {
          key, label: `${p.name} ${p.version}`, name: p.name, version: p.version,
          registry: p.source === CRATES_IO ? 'crates.io' : null,
          dir, expression: c.license, ...scanPackage(dir), emitted: [],
        });
      }
    }
    for (const l of json.licenses) {
      for (const u of l.used_by) {
        const pkg = pkgs.get(`${u.crate.name}@${u.crate.version}`);
        if (pkg && !pkg.emitted.some((e) => e.id === l.id && norm(e.text) === norm(l.text))) {
          pkg.emitted.push({ id: l.id, text: l.text });
        }
      }
    }
  }
  return pkgs;
}

// about.toml's `accepted`, in its order: the order cargo-about picks an OR
// branch in, so the npm side picks the same one.
const ACCEPTED_ORDER = [...(/^accepted\s*=\s*\[([^\]]*)\]/m.exec(readFileSync(join(ROOT, 'about.toml'), 'utf8'))?.[1] ?? '')
  .matchAll(/"([^"]+)"/g)].map((m) => m[1]);
if (ACCEPTED_ORDER.length === 0) throw new Error('about.toml: no `accepted` list read');

function jsPackages(listFile) {
  const pkgs = new Map();
  const dirs = JSON.parse(readFileSync(listFile, 'utf8'));
  // An empty list, or one without svelte (whose runtime every build bundles),
  // means the bundler hook measured nothing: refuse rather than pass.
  if (!Array.isArray(dirs) || !dirs.some((d) => /[\\/]node_modules[\\/]svelte$/.test(d))) {
    throw new Error(`${listFile} lists no svelte package: the app's Vite build hook (app/vite.config.ts) measured nothing`);
  }
  const canonicalApache = readFileSync(join(HERE, 'canonical', 'Apache-2.0.txt'), 'utf8');
  for (const dir of dirs) {
    const pj = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
    const key = `npm:${pj.name}@${pj.version}`;
    const { files, copyrights, unclassified } = scanPackage(dir);
    const exprIds = expressionIds(pj.license);
    // Every AND conjunct is kept; within an OR group the first accepted id
    // is picked, as cargo-about does.
    const ids = orGroups(pj.license).map((g) => (g.length === 1 ? g[0] : ACCEPTED_ORDER.find((a) => g.includes(a)) ?? g[0]));
    const emitted = [];
    for (const id of ids) {
      const named = files.filter((f) => !isNoticeFile(f.name) && nameIds(f.name).includes(id));
      // A generically named file stands for the package's one licence only at
      // its root; a nested one (a vendored LICENSE, a banner) is judged by the
      // normal rules instead of shipping under the package's id.
      const generic = files.filter((f) => !isNoticeFile(f.name) && nameIds(f.name).length === 0 && !f.rel.includes('/'));
      const pick = named.length ? named : exprIds.length === 1 ? generic : [];
      if (pick.length) for (const f of pick) emitted.push({ id, text: f.text });
      else if (id === 'Apache-2.0') emitted.push({ id, text: canonicalApache });
    }
    pkgs.set(key, { key, label: `${pj.name} ${pj.version} (npm)`, name: pj.name, version: pj.version, registry: 'npm', dir, expression: pj.license, files, copyrights, unclassified, emitted });
  }
  return pkgs;
}

// The entry for a package: its exact `name@version` key, else its name.
export function exceptionKey(exceptions, pkg) {
  const prefix = pkg.registry === 'npm' ? 'npm:' : '';
  for (const k of [`${prefix}${pkg.name}@${pkg.version}`, `${prefix}${pkg.name}`]) if (exceptions[k]) return k;
  return null;
}

// The entry a failing package needs, to review and paste: the existing entry
// with every licence file's current sha256, and a placeholder where a reason
// or a choice is the reviewer's.
export function suggestEntry(pkg, ex = {}, exKey = null) {
  const key = exKey ?? `${pkg.registry === 'npm' ? 'npm:' : ''}${pkg.name}`;
  const entry = structuredClone(ex);
  for (const s of entry.ship ?? []) {
    const f = pkg.files.find((x) => x.rel === s.path);
    if (f) s.sha256 = f.sha;
  }
  for (const [rule, subjects] of Object.entries(entry.waive ?? {})) {
    for (const [subject, w] of Object.entries(subjects)) {
      const f = subjectFile(pkg, subject);
      if (FILE_RULES.has(rule) && f) subjects[subject] = { why: typeof w === 'string' ? w : w.why, sha256: f.sha };
    }
  }
  entry.files_now = Object.fromEntries([...pkg.files, ...(pkg.copyrights ?? []), ...(pkg.unclassified ?? [])].map((f) => [f.rel, f.sha]));
  entry.todo = 'ship the files whose text belongs in the artifact, waive the rest with a reason, then delete files_now and todo';
  return `${JSON.stringify(key)}: ${JSON.stringify(entry, null, 2)}`;
}

// exceptions.json, read once: { packages, npm_not_bundled, copyright_reviewed }.
let EXCEPTIONS_DOC = null;
function exceptionsDoc() {
  EXCEPTIONS_DOC ??= JSON.parse(readFileSync(join(HERE, 'exceptions.json'), 'utf8'));
  return EXCEPTIONS_DOC;
}
function loadExceptions() {
  return exceptionsDoc().packages;
}

function applyException(pkg, ex) {
  // `ship` and `texts` replace the text cargo-about chose for the same id (a
  // generic text, or none), so the reviewed file is what ships.
  // `replaces` names a different id the reviewed file stands in for: a
  // crate whose metadata says MIT but whose file is MITNFA ships its file
  // under its real name, in place of the generic MIT text.
  const replaced = new Set([...(ex.ship ?? []), ...(ex.texts ?? [])].flatMap((x) => [x.id, ...(x.replaces ? [x.replaces] : [])]));
  pkg.emitted = pkg.emitted.filter((e) => !replaced.has(e.id));
  for (const s of ex.ship ?? []) {
    const p = join(pkg.dir, s.path);
    if (existsSync(p)) pkg.emitted.push({ id: s.id, text: readFileSync(p, 'utf8') });
  }
  for (const t of ex.texts ?? []) {
    const p = join(ROOT, t.path);
    if (existsSync(p)) pkg.emitted.push({ id: t.id, text: readFileSync(p, 'utf8'), checkedIn: true });
  }
}

// What a failed `cargo tree -i <crate>` means. Only "not in this manifest's
// graph" is a skip; any other failure (a cold offline registry, say) would
// leave a feature guard unread, so it stops the check. Table-tested here; the
// exec call that feeds it goes unobserved by that pin.
export function treeFailure(stderr) {
  return /did not match any packages/.test(stderr) ? 'skip' : 'fail';
}

// The cargo features a crate is built with in this artifact: the union over
// its Rust entries whose graph holds the crate.
function enabledFeatures(artifact, name, version) {
  const on = new Set();
  for (const r of artifact.rust) {
    const args = ['tree', '--offline', '--locked', '-e', 'features', '-i', `${name}@${version}`,
      '--target', artifact.target, '--manifest-path', join(ROOT, r.manifest), '--prefix', 'none'];
    if (r.features) args.push('--features', r.features);
    let out;
    try {
      out = execFileSync('cargo', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
    } catch (e) {
      if (treeFailure(String(e.stderr)) === 'skip') continue;
      throw new Error(`cargo tree -e features for ${name}@${version} (${r.manifest}) failed: ${String(e.stderr).trim()}`);
    }
    const re = new RegExp(`^${name.replace(/[-]/g, '\\-')} feature "([^"]+)"`);
    for (const line of out.split('\n')) {
      const m = re.exec(line);
      if (m) on.add(m[1]);
    }
  }
  return on;
}

export function featureFindings(key, exception, enabled) {
  return (exception.features_off ?? [])
    .filter((f) => enabled.has(f))
    .map((f) => ({ key, rule: 'feature-on', subject: f, detail: `feature "${f}" is on, and this package's exception holds only while it is off` }));
}

export function collect(name, opts) {
  const artifact = ARTIFACTS[name];
  if (!artifact) throw new Error(`unknown artifact ${name}; known: ${Object.keys(ARTIFACTS).join(', ')}`);
  const pkgs = rustPackages(opts.bin, artifact);
  const extra = [];
  if (artifact.js) {
    if (!opts.jsPackages) throw new Error(`${name} bundles the app's frontend: pass --js-packages (app/vite.config.ts writes it)`);
    const js = jsPackages(opts.jsPackages);
    for (const [k, v] of js) pkgs.set(k, v);
    const appPkg = JSON.parse(readFileSync(join(ROOT, 'app', 'package.json'), 'utf8'));
    const notBundled = exceptionsDoc().npm_not_bundled ?? {};
    for (const d of unlistedDependencies(appPkg.dependencies, new Set([...js.values()].map((p) => p.name)), notBundled)) {
      extra.push({ key: `npm:${d}`, rule: 'unbundled-dependency', subject: '*', detail: `app/package.json depends on ${d}, but the build's bundled list does not hold it; name it under npm_not_bundled in tools/licences/exceptions.json with why, or find what ships it` });
    }
    // A not-bundled name the app no longer depends on would excuse it unseen if it came back.
    for (const d of Object.keys(notBundled).filter((n) => !(n in (appPkg.dependencies ?? {})))) {
      extra.push({ key: `npm:${d}`, rule: 'exception', subject: 'npm_not_bundled', detail: `npm_not_bundled names ${d}, which app/package.json no longer depends on; drop it` });
    }
  }
  const exceptions = loadExceptions();
  const reviewed = exceptionsDoc().copyright_reviewed ?? {};
  const out = [...extra];
  const used = new Set();
  const usedCopyrights = new Set();
  for (const pkg of pkgs.values()) {
    for (const c of pkg.copyrights ?? []) usedCopyrights.add(c.sha);
    out.push(...unreadCopyrights(pkg, reviewed));
    const exKey = exceptionKey(exceptions, pkg);
    if (exKey) used.add(exKey);
    const ex = exKey ? exceptions[exKey] : {};
    applyException(pkg, ex);
    for (const c of pkg.copyrights ?? []) pkg.emitted.push({ id: 'notice', text: c.text, copyright: true });
    const found = [...exceptionFindings(pkg.key, ex, pkg.dir, pkg), ...findings(pkg, ex)];
    if (found.length) found[0].hint = suggestEntry(pkg, ex, exKey);
    out.push(...found);
    if (ex.features_off?.length) {
      // `features_off` names cargo features; on an npm entry no guard could
      // ever be read, so the waiver it qualifies must not stand.
      if (pkg.registry === 'npm') out.push({ key: pkg.key, rule: 'exception', detail: 'features_off names cargo features; an npm entry cannot carry it' });
      else out.push(...featureFindings(pkg.key, ex, enabledFeatures(artifact, pkg.name, pkg.version)));
    }
    if (isMpl(pkg) && !sourceLocation(pkg)) {
      out.push({ key: pkg.key, rule: 'no-source-location', subject: '*', detail: 'MPL-2.0, and its source has no known public location' });
    }
  }
  return { pkgs, findings: out, used, usedCopyrights };
}

export function render(name, pkgs, binaries = []) {
  const groups = new Map();
  for (const pkg of pkgs.values()) {
    for (const e of pkg.emitted) {
      const k = `${e.id}\u0000${norm(e.text)}`;
      if (!groups.has(k)) groups.set(k, { id: e.id, text: e.text.replace(/\r\n/g, '\n').trimEnd(), users: new Set() });
      groups.get(k).users.add(pkg.label);
    }
  }
  const sorted = [...groups.values()]
    .map((g) => ({ ...g, users: [...g.users].sort() }))
    .sort((a, b) => a.id.localeCompare(b.id) || a.users[0].localeCompare(b.users[0]));
  const rule = '='.repeat(80);
  const lines = [
    `Third-party licences: ${name}`,
    '',
    'This artifact contains the third-party software listed below, each under the',
    'licence whose text follows its name. See NOTICE for the attributions that',
    'accompany these texts. Generated by tools/licences/licences.mjs (cargo-about',
    `${CARGO_ABOUT_VERSION}).`,
  ];
  if (binaries.length) lines.push('', `Covers: ${binaries.join(' ')}`);
  for (const g of sorted) {
    lines.push('', rule, `${g.id}, used by:`, ...g.users.map((u) => `  ${u}`), rule, '', g.text);
  }
  const sources = [...pkgs.values()]
    .filter((p) => isMpl(p) && sourceLocation(p))
    .map((p) => `Source for ${p.name} ${p.version}: ${sourceLocation(p)}`)
    .sort();
  if (sources.length) lines.push('', rule, 'Source locations', rule, '', ...sources);
  return `${lines.join('\n')}\n`;
}

function parseArgs(argv) {
  const opts = { artifacts: [], bin: process.env.CARGO_ABOUT ?? 'cargo-about' };
  const cmd = argv.shift();
  while (argv.length) {
    const a = argv.shift();
    if (a === '--artifact') opts.artifacts.push(argv.shift());
    else if (a === '--out') opts.out = argv.shift();
    else if (a === '--js-packages') opts.jsPackages = resolve(argv.shift());
    else throw new Error(`unknown argument ${a}`);
  }
  return { cmd, opts };
}

function report(found) {
  for (const f of found) console.error(`licences: ${f.key}: ${f.rule}: ${f.detail}`);
  const hints = [...new Set(found.filter((f) => f.hint).map((f) => f.hint))];
  if (hints.length) {
    console.error('licences: entries to review and paste into tools/licences/exceptions.json (tools/licences/README.md says who may add which):');
    for (const h of hints) console.error(h);
  }
}

function main() {
  const { cmd, opts } = parseArgs(process.argv.slice(2));
  opts.bin = cargoAbout(opts.bin);
  if (cmd === 'generate') {
    if (opts.artifacts.length !== 1 || !opts.out) throw new Error('generate takes one --artifact and --out');
    const { pkgs, findings: found } = collect(opts.artifacts[0], opts);
    if (found.length) {
      report(found);
      console.error(`licences: ${found.length} finding(s); nothing written (exceptions: tools/licences/exceptions.json)`);
      process.exit(1);
    }
    writeFileSync(opts.out, render(opts.artifacts[0], pkgs, ARTIFACTS[opts.artifacts[0]].binaries));
    console.error(`licences: wrote ${opts.out} (${pkgs.size} packages)`);
  } else if (cmd === 'check') {
    const names = opts.artifacts.length ? opts.artifacts : Object.keys(ARTIFACTS).filter((n) => !ARTIFACTS[n].js || opts.jsPackages);
    const found = [];
    const used = new Set();
    const usedCopyrights = new Set();
    const presentNpm = new Set();
    for (const n of names) {
      const r = collect(n, opts);
      found.push(...r.findings.map((f) => ({ ...f, key: `${n}: ${f.key}` })));
      for (const k of r.used) used.add(k);
      for (const h of r.usedCopyrights) usedCopyrights.add(h);
      for (const p of r.pkgs.values()) if (p.registry === 'npm') presentNpm.add(p.name);
    }
    // An exception no checked graph uses is stale: a bump moved past it. An
    // npm package named under `npm_not_bundled` ships only in some builds
    // (dompurify, with VITE_PROXENOS_CRITIC=1), so its entry is not stale in
    // a build without it.
    if (!opts.artifacts.length && opts.jsPackages) {
      const doc = exceptionsDoc();
      const notBundled = doc.npm_not_bundled ?? {};
      for (const k of staleExceptions(Object.keys(doc.packages), used, notBundled, presentNpm)) found.push({ key: k, rule: 'exception', detail: 'stale: no checked artifact has this package' });
      const reviewed = doc.copyright_reviewed ?? {};
      for (const h of staleCopyrightHashes(reviewed, usedCopyrights, notBundled, presentNpm)) found.push({ key: `copyright_reviewed ${h.slice(0, 12)}`, rule: 'exception', detail: `stale: no checked artifact ships this COPYRIGHT file (${reviewed[h]})` });
    }
    if (found.length) {
      report(found);
      console.error(`licences: ${found.length} finding(s) across ${names.join(', ')}`);
      process.exit(1);
    }
    console.error(`licences: OK (${names.join(', ')})`);
  } else {
    throw new Error('usage: licences.mjs generate|check (see the header)');
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
