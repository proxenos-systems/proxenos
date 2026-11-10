// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// CHANGELOG fragments. A change adds one file under changelog.d/ instead of
// editing CHANGELOG.md, so two PRs in one merge wave never touch the same line
// (the merge queue ejects a PR whose CHANGELOG hunk collides with one ahead of
// it). The version-bump commit folds the fragments into a version section:
//
//   node tools/release/changelog.mjs preview [--main <ref>]
//       print the section the next bump would write; touches nothing
//   node tools/release/changelog.mjs assemble <version> <YYYY-MM-DD> [--main <ref>]
//       insert `## <version> — <date>` above the newest version, sections in
//       SECTIONS order, then `git rm` the fragments and stage CHANGELOG.md
//
// A fragment cannot know its PR number when it is written, so assemble reads
// it from git: the commit that added the fragment, then the first commit on
// <ref>'s first-parent line that contains it, which must be a
// "Merge pull request #N" merge. Anything else is refused, never guessed.
// <ref> defaults to origin/main (main when there is no origin).
//
// The fragment format lives in changelog.d/README.md. `lintChangelog` is the
// tree-level half, run by `tools/tracker/tracker.mjs lint` (CI: docs-tracker).
// Plain ESM, `node:` builtins only, like tracker.mjs.

import { spawnSync } from 'node:child_process';
import { lstatSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

export const SECTIONS = ['Added', 'Changed', 'Fixed', 'Security'];
export const FRAGMENT_DIR = 'changelog.d';
const PR_URL = 'https://github.com/proxenos-systems/proxenos/pull/';
const SLUG = /^[a-z0-9][a-z0-9._-]*\.md$/;
const UNRELEASED = /^##[ \t]+unreleased\b/i;
const VERSION_HEADING = /^## (\d+)\.(\d+)\.(\d+) — /;
const LINK_LINE = /^  \(\[#(\d+)\]\((\S+)\)\)$/;

export class Refusal extends Error {}

// Returns { section, lines, pr } or { error, line }. `lines` is the entry as it
// appears in CHANGELOG.md, without the PR link line; `pr` is set only when the
// fragment carries that link itself (entries migrated from a released
// `## Unreleased` section keep the PR they were written for).
export function parseFragment(text) {
  const lines = text.replace(/\r\n/g, '\n').split('\n');
  const head = lines[0].match(/^section: (\S+)$/);
  if (!head) return { error: 'first line must be `section: <name>`', line: 1 };
  if (!SECTIONS.includes(head[1])) {
    return { error: `unknown section \`${head[1]}\` (known: ${SECTIONS.join(', ')})`, line: 1 };
  }
  let start = 1;
  while (start < lines.length && !lines[start].trim()) start += 1;
  let end = lines.length;
  while (end > start && !lines[end - 1].trim()) end -= 1;
  const body = lines.slice(start, end);
  if (body.length === 0) return { error: 'no entry text after the section line', line: 1 };
  const lead = body.join('\n').match(/^- \*\*(?=\S)([\s\S]+?)\*\*/);
  if (!lead || /\s$/.test(lead[1])) {
    return { error: 'the entry is one bullet that opens with a bold lead: `- **…**`', line: start + 1 };
  }
  for (let i = 1; i < body.length; i += 1) {
    if (!/^  \S/.test(body[i]) || /^  (?:[-+*]\s|\d+[.)]\s|`{3,}|~{3,}|#{1,6}(?:\s|$)|>)/.test(body[i])) {
      return {
        error: 'continuation lines are indented two spaces, with no blank line or second bullet',
        line: start + i + 1,
      };
    }
    if (i < body.length - 1 && /^  \(\[#/.test(body[i])) {
      return { error: 'the PR link must appear only on the entry\'s last line', line: start + i + 1 };
    }
  }
  const last = body[body.length - 1].match(LINK_LINE);
  if (last) {
    if (last[2] !== PR_URL + last[1]) {
      return { error: `the PR link must read ([#${last[1]}](${PR_URL}${last[1]}))`, line: start + body.length };
    }
    if (body.length === 1) return { error: 'the entry has no text before its PR link', line: start + 1 };
    return { section: head[1], lines: body.slice(0, -1), pr: Number(last[1]) };
  }
  if (/^  \(\[#/.test(body[body.length - 1])) {
    return { error: `the PR link must read ([#N](${PR_URL}N)) on its own line`, line: start + body.length };
  }
  return { section: head[1], lines: body, pr: null };
}

function fragmentNames(root) {
  let names;
  try {
    names = readdirSync(path.join(root, FRAGMENT_DIR));
  } catch (e) {
    if (e.code === 'ENOENT') return [];
    throw e;
  }
  return names.filter((n) => n !== 'README.md').sort();
}

// Heading examples inside fences or HTML comments are not sections. Keep source
// line numbers for both lint diagnostics and insertion without rewriting prose.
function changelogHeadings(lines) {
  const headings = [];
  let fence = null;
  let comment = false;
  lines.forEach((raw, line) => {
    const text = raw.replace(/\r$/, '');
    if (fence) {
      if (new RegExp(`^ {0,3}${fence[0]}{${fence.length},}[ \\t]*$`).test(text)) fence = null;
      return;
    }
    if (comment || /^ {0,3}<!--/.test(text)) {
      comment = !text.includes('-->');
      return;
    }
    const opening = text.match(/^ {0,3}(`{3,}|~{3,})(.*)$/);
    if (opening && (opening[1][0] !== '`' || !opening[2].includes('`'))) {
      fence = opening[1];
      return;
    }
    const heading = text.match(/^ {0,3}##[ \t]+(.*)/);
    if (heading) headings.push({ line, text: `## ${heading[1].replace(/[ \t]+#+[ \t]*$/, '').trimEnd()}` });
  });
  return headings;
}

// Tree-level: every fragment parses; CHANGELOG.md has no `## Unreleased`
// heading (the one line every PR used to insert under — the collision point);
// and the workspace version has its section, so a bump that skipped
// `assemble` is red rather than leaving its fragments to the next version.
export function lintChangelog(root, findings) {
  for (const name of fragmentNames(root)) {
    const rel = `${FRAGMENT_DIR}/${name}`;
    if (!SLUG.test(name)) {
      findings.push({ rel, line: 0, msg: 'a fragment is `<slug>.md`, slug lowercase [a-z0-9._-] (README.md aside)' });
      continue;
    }
    const parsed = parseFragment(readFileSync(path.join(root, rel), 'utf8'));
    if (parsed.error) findings.push({ rel, line: parsed.line, msg: parsed.error });
  }
  const headings = changelogHeadings(readFileSync(path.join(root, 'CHANGELOG.md'), 'utf8').split('\n'));
  headings.forEach(({ text, line }) => {
    if (UNRELEASED.test(text)) {
      findings.push({ rel: 'CHANGELOG.md', line: line + 1,
        msg: `no \`## Unreleased\` section: a change adds a ${FRAGMENT_DIR}/<slug>.md fragment (${FRAGMENT_DIR}/README.md)` });
    }
  });
  const version = workspaceVersion(root);
  if (!version) {
    findings.push({ rel: 'Cargo.toml', line: 0, msg: 'no `[workspace.package]` version to check CHANGELOG.md against' });
  } else if (!headings.some(({ text }) => text === `## ${version}` || text.startsWith(`## ${version} `))) {
    findings.push({ rel: 'CHANGELOG.md', line: 0,
      msg: `no \`## ${version} — <date>\` section for the workspace version: the bump commit runs \`node tools/release/changelog.mjs assemble ${version} <date>\`` });
  }
}

// The `[workspace.package]` version literal, or null. Also read by the tracker's
// owed-item lint, which compares it with a closed phase's `Closed-at:`.
export function workspaceVersion(root) {
  const cargo = readFileSync(path.join(root, 'Cargo.toml'), 'utf8').replace(/\r\n/g, '\n');
  const pkg = cargo.match(/^[ \t]*\[workspace\.package\][ \t]*(?:#[^\n]*)?(?:\n|$)((?:(?![ \t]*\[).*\n?)*)/m);
  const literal = pkg?.[1].match(/^[ \t]*version[ \t]*=[ \t]*(?:"([^"\\]*)"|'([^']*)')[ \t]*(?:#.*)?$/m);
  return literal?.[1] ?? literal?.[2] ?? null;
}

// --- git ----------------------------------------------------------------------

// An inherited GIT_DIR (a hook exports one) outranks the cwd; drop the
// repository-local variables so the cwd alone names the repository.
const GIT_ENV = (() => {
  const local = spawnSync('git', ['rev-parse', '--local-env-vars'], { encoding: 'utf8' });
  const env = { ...process.env };
  for (const name of (local.stdout ?? '').split('\n').filter(Boolean)) delete env[name];
  return env;
})();

export function git(root, args, { allowFail = false, env = {} } = {}) {
  const r = spawnSync('git', args, { cwd: root, encoding: 'utf8', env: { ...GIT_ENV, ...env }, maxBuffer: 1 << 28 });
  if (r.status !== 0 && !allowFail) {
    throw new Refusal(`git ${args.join(' ')}: ${(r.stderr || r.stdout).trim()}`);
  }
  return r;
}

export function mainRef(root, flag) {
  if (flag) {
    git(root, ['rev-parse', '--verify', '--quiet', `${flag}^{commit}`]);
    return flag;
  }
  for (const ref of ['origin/main', 'main']) {
    if (git(root, ['rev-parse', '--verify', '--quiet', `${ref}^{commit}`], { allowFail: true }).status === 0) return ref;
  }
  throw new Refusal('neither origin/main nor main resolves; pass --main <ref>');
}

export function isAncestor(root, a, b) {
  return git(root, ['merge-base', '--is-ancestor', a, b], { allowFail: true }).status === 0;
}

// The PR that brought `rel` onto `ref` (with `at`, its merge's index in `chain`, `merge` and
// `added`, the commit that added `rel`), or a reason it has none. `chain` is `ref`'s first-parent line, oldest first. Shared with the
// rulings fold, which orders fragments by `at`.
export function resolvePr(root, ref, chain, rel) {
  const adds = git(root, ['log', '--diff-filter=A', '--format=%H', ref, '--', rel]).stdout.split('\n').filter(Boolean);
  const localAdd = git(root, ['log', '-1', '--diff-filter=A', '--format=%H', 'HEAD', '--', rel]).stdout.trim();
  const onMain = git(root, ['rev-parse', '--verify', `${ref}:${rel}`], { allowFail: true });
  const onHead = git(root, ['rev-parse', '--verify', `HEAD:${rel}`], { allowFail: true });
  // A path a merge created while being finalized appears in no commit's own
  // diff, so nothing "adds" it; say so rather than "not on main" (ruled on
  // #498: the hand-written link is the contract, never a guess at the merge).
  if (adds.length === 0 && onMain.status === 0) {
    return { reason: `on ${ref}, but no commit on it adds ${rel} (a merge created it?); add its canonical PR link by hand` };
  }
  // A slug's old, already-released history must not identify a new fragment
  // on this branch. Check its current blob AND its addition, even if the new
  // incarnation happens to have identical bytes.
  if (adds.length === 0 || adds[0] !== localAdd || onMain.status !== 0 || onHead.status !== 0
      || onMain.stdout !== onHead.stdout) {
    return { reason: `not on ${ref} yet (added on this branch, or ${ref} needs a fetch)` };
  }
  const added = adds[0];
  // Containment is monotonic along the first-parent line: the first commit on
  // it that contains `added` is where `added` reached `ref`.
  let lo = 0;
  let hi = chain.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (isAncestor(root, added, chain[mid])) hi = mid;
    else lo = mid + 1;
  }
  const landed = chain[lo];
  if (landed === added) {
    return { reason: `added by ${added.slice(0, 12)}, committed on ${ref} directly rather than merged from a PR` };
  }
  // An `ours` merge contains the commit in ancestry, but can omit its tree.
  // The ancestry search remains monotonic; that alone cannot name this PR.
  if (git(root, ['cat-file', '-e', `${landed}:${rel}`], { allowFail: true }).status !== 0) {
    return { reason: `landing merge ${landed.slice(0, 12)} does not contain ${rel}; add its canonical PR link by hand` };
  }
  const subject = git(root, ['log', '-1', '--format=%s', landed]).stdout.trim();
  const m = subject.match(/^Merge pull request #(\d+) from /);
  if (!m) return { reason: `reached ${ref} in ${landed.slice(0, 12)} ("${subject}"), not a "Merge pull request #N" merge` };
  return { pr: Number(m[1]), at: lo, merge: landed, added };
}

// Write `rel` as `text`, `git rm` each of `removed`, and stage `rel`, all or nothing: on any
// failure every file is restored and the index is untouched. Shared with the rulings fold
// (tools/release/rulings-fold.mjs), which stages its ledger and fragments the same way.
export function stageReplacing(root, rel, text, removed) {
  const backups = [rel, ...removed].map((r) => {
    const target = path.join(root, r);
    const stat = lstatSync(target);
    if (!stat.isFile()) throw new Refusal(`${r}: must be a regular file`);
    return { target, data: readFileSync(target), mode: stat.mode };
  });
  // Hold the real index lock while git operates on a private copy. A failed
  // rm/add must neither publish partial staging nor erase unrelated staging.
  const index = path.resolve(root, git(root, ['rev-parse', '--git-path', 'index']).stdout.trim());
  const lock = `${index}.lock`;
  try {
    writeFileSync(lock, '', { flag: 'wx' });
  } catch (e) {
    throw new Refusal(`cannot lock ${lock}: ${e.message}`);
  }
  let scratch;
  let touched = false;
  let ownsLock = true;
  try {
    scratch = mkdtempSync(`${index}.changelog-`);
    const privateIndex = path.join(scratch, 'index');
    writeFileSync(privateIndex, readFileSync(index));
    const env = { GIT_INDEX_FILE: privateIndex };
    touched = true;
    writeFileSync(path.join(root, rel), text);
    git(root, ['rm', '--quiet', '--', ...removed], { env });
    git(root, ['add', '--', rel], { env });
    writeFileSync(lock, readFileSync(privateIndex));
    rmSync(scratch, { recursive: true, force: true });
    scratch = null;
    renameSync(lock, index);
    ownsLock = false;
  } catch (e) {
    if (touched) {
      for (const { target, data, mode } of backups) writeFileSync(target, data, { mode });
    }
    throw new Refusal(e.message);
  } finally {
    if (scratch) rmSync(scratch, { recursive: true, force: true });
    if (ownsLock) rmSync(lock, { force: true });
  }
}

// --- assembly -------------------------------------------------------------------

function collect(root, flag) {
  const findings = [];
  const names = fragmentNames(root);
  const entries = [];
  for (const name of names) {
    const rel = `${FRAGMENT_DIR}/${name}`;
    if (!SLUG.test(name)) {
      findings.push(`${rel}: a fragment is \`<slug>.md\`, slug lowercase [a-z0-9._-]`);
      continue;
    }
    const parsed = parseFragment(readFileSync(path.join(root, rel), 'utf8'));
    if (parsed.error) findings.push(`${rel}:${parsed.line}: ${parsed.error}`);
    else entries.push({ name, rel, ...parsed });
  }
  if (findings.length > 0) throw new Refusal(findings.join('\n'));
  if (entries.some((e) => e.pr === null)) {
    const ref = mainRef(root, flag);
    const chain = git(root, ['rev-list', '--first-parent', '--reverse', ref]).stdout.split('\n').filter(Boolean);
    for (const e of entries) {
      if (e.pr !== null) continue;
      const r = resolvePr(root, ref, chain, e.rel);
      if (r.reason) e.unresolved = r.reason;
      else e.pr = r.pr;
    }
  }
  return entries;
}

// Within a section: newest PR first, then by slug.
function render(entries) {
  const out = [];
  for (const section of SECTIONS) {
    const mine = entries
      .filter((e) => e.section === section)
      .sort((a, b) => (b.pr ?? Infinity) - (a.pr ?? Infinity) || a.name.localeCompare(b.name));
    if (mine.length === 0) continue;
    out.push(`### ${section}`, '');
    for (const e of mine) {
      out.push(...e.lines);
      out.push(e.pr === null ? `  ([#?] — ${e.unresolved})` : `  ([#${e.pr}](${PR_URL}${e.pr}))`);
    }
    out.push('');
  }
  return out;
}

function cmdPreview(root, flag) {
  const entries = collect(root, flag);
  const out = ['## <next version> — <date>', ''];
  if (entries.length === 0) out.push(`(no fragments in ${FRAGMENT_DIR}/)`, '');
  else out.push(...render(entries));
  process.stdout.write(out.join('\n'));
  const pending = entries.filter((e) => e.pr === null).length;
  if (pending > 0) console.error(`changelog preview: ${pending} fragment(s) without a PR yet; assemble refuses until they reach main`);
}

function cmdAssemble(root, version, date, flag) {
  if (!/^\d+\.\d+\.\d+$/.test(version ?? '')) throw new Refusal(`version must be X.Y.Z (got \`${version}\`)`);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date ?? '') || Number.isNaN(Date.parse(`${date}T00:00:00Z`))
      || new Date(`${date}T00:00:00Z`).toISOString().slice(0, 10) !== date) {
    throw new Refusal(`date must be a real YYYY-MM-DD (got \`${date}\`)`);
  }
  const dirty = git(root, ['status', '--porcelain', '--', 'CHANGELOG.md', FRAGMENT_DIR]).stdout.trim();
  if (dirty) throw new Refusal(`commit or discard these first:\n${dirty}`);
  const file = path.join(root, 'CHANGELOG.md');
  const original = readFileSync(file, 'utf8');
  const lines = original.split('\n');
  const headings = changelogHeadings(lines);
  const unreleased = headings.find(({ text }) => UNRELEASED.test(text));
  if (unreleased) {
    throw new Refusal(`CHANGELOG.md:${unreleased.line + 1} has a \`## Unreleased\` section; move its entries into ${FRAGMENT_DIR}/ (${FRAGMENT_DIR}/README.md)`);
  }
  const at = headings[0]?.line ?? -1;
  const newest = headings[0]?.text.match(VERSION_HEADING);
  if (!newest) throw new Refusal('CHANGELOG.md: the first `## ` heading is not `## X.Y.Z — <date>`; nothing to insert above');
  if (headings.some(({ text }) => text === `## ${version}` || text.startsWith(`## ${version} `))) {
    throw new Refusal(`CHANGELOG.md already has a ${version} section`);
  }
  const [a, b, c] = version.split('.').map(Number);
  const [x, y, z] = newest.slice(1, 4).map(Number);
  if (a < x || (a === x && (b < y || (b === y && c <= z)))) {
    throw new Refusal(`${version} is not newer than the newest section, ${x}.${y}.${z}`);
  }
  const entries = collect(root, flag);
  if (entries.length === 0) throw new Refusal(`no fragments in ${FRAGMENT_DIR}/: nothing to assemble`);
  const unresolved = entries.filter((e) => e.pr === null);
  if (unresolved.length > 0) {
    throw new Refusal(unresolved.map((e) => `${e.rel}: no PR to link: ${e.unresolved}`).join('\n'));
  }
  const cr = original.match(/\r?\n/)?.[0] === '\r\n' ? '\r' : '';
  const section = [`## ${version} — ${date}`, '', ...render(entries)].map((line) => line + cr);
  stageReplacing(root, 'CHANGELOG.md', [...lines.slice(0, at), ...section, ...lines.slice(at)].join('\n'),
    entries.map((e) => e.rel));
  console.log(`changelog: ${version} — ${entries.length} entr${entries.length === 1 ? 'y' : 'ies'} assembled; `
    + `CHANGELOG.md and the ${FRAGMENT_DIR}/ deletions are staged for the bump commit`);
}

const USAGE = `changelog — CHANGELOG fragments (format: changelog.d/README.md)

USAGE
  node tools/release/changelog.mjs preview [--main <ref>]
  node tools/release/changelog.mjs assemble <version> <YYYY-MM-DD> [--main <ref>]
`;

function main(argv) {
  const args = [...argv];
  let flag = null;
  const i = args.indexOf('--main');
  if (i >= 0) {
    flag = args[i + 1];
    if (!flag) { console.error(USAGE); return 2; }
    args.splice(i, 2);
  }
  const [cmd, ...rest] = args;
  try {
    const top = git(process.cwd(), ['rev-parse', '--show-toplevel']).stdout.trim();
    if (cmd === 'preview' && rest.length === 0) cmdPreview(top, flag);
    else if (cmd === 'assemble' && rest.length === 2) cmdAssemble(top, rest[0], rest[1], flag);
    else { console.error(USAGE); return cmd === undefined || cmd === 'help' || cmd === '--help' ? 0 : 2; }
  } catch (e) {
    if (!(e instanceof Refusal)) throw e;
    console.error(`changelog: refused: ${e.message}`);
    return 1;
  }
  return 0;
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  process.exitCode = main(process.argv.slice(2));
}
