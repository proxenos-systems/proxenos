// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Docs tracker — the markdown docs under docs/decisions/ and docs/future/ are
// the source of truth for tracked items; GitHub issues are a generated mirror
// carrying each doc's full text (ADR 0025). This tool is the whole mechanism:
//
//   lint    validate every in-scope doc against the corpus schema (status enum,
//           date shape, ID uniqueness, filename↔H1 agreement) and check that
//           the generated README index regions are fresh. Exit nonzero on any
//           finding. Runs in CI on every PR (ci.yml `docs-tracker`).
//   index   regenerate the README index regions in place, between the
//           `<!-- tracker:index:begin -->` / `<!-- tracker:index:end -->`
//           markers (slot-stable: see renderIndex). The prose around the
//           region stays hand-written.
//           Also: the CLAUDE.md checklist shape, and the CHANGELOG fragments
//           (tools/release/changelog.mjs `lintChangelog`).
//   triage  print one phase-owed dir's items with their fates (the close
//           triage's table; tools/tracker/README.md "Phase-owed items").
//   sync    reconcile GitHub issues to the docs (one issue per doc, identity
//           via a body marker, one-way — manual issue edits are drift and get
//           reverted). Runs from tracker.yml on pushes to main + a daily cron.
//           `--dry-run` prints the plan without writing; `--expect-clean`
//           makes a nonzero diff a failure (the post-sync idempotency check).
//
// Portable on purpose (same conventions as tools/offload/offload.mjs): plain
// ESM, `node:` builtins only, no npm deps, runs verbatim under node and bun.
// The schema this enforces is documented in tools/tracker/README.md.

import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, realpathSync, statSync } from 'node:fs';
import { readdir, readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import process from 'node:process';
import { FRAGMENT_DIR, lintChangelog, workspaceVersion } from '../release/changelog.mjs';
import { PENDING_DIR, RULING_ID_RE, fragmentIds, fragmentNames, ledgerIds, lintRulingsFragments } from '../release/rulings-fold.mjs';
import { SCOPES as RESULT_SCOPES } from '../evidence/scopes.mjs';

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(SCRIPT_DIR, '..', '..');

// Corpus scope switch for the flat corpora: lint, index, and sync are all gated
// by this one list. A new corpus joins by adding its CORPORA config and its name
// here — the switch moves in the same commit as that corpus's normalization,
// never before (an unnormalized corpus fails the schema by construction). The
// phase-owed corpora are not listed: they are discovered per phase dir
// (`discoverOwed`), linted and indexed, and never mirrored.
const SCOPES = ['decisions', 'future'];

const INDEX_BEGIN = '<!-- tracker:index:begin -->';
const INDEX_END = '<!-- tracker:index:end -->';
// The index is slot-stable so concurrent PRs merge cleanly on GitHub's own
// merges (PR mergeability, the merge queue), where no custom merge driver
// runs. Each entry is one line, blank-line separated, and every unfiled ID up
// to a ceiling holds a placeholder line, so filing a note or editing a header
// rewrites only that note's line and two such edits are never adjacent. The
// ceiling moves only once the newest ID is within INDEX_SLOT_MARGIN of it, and
// every PR that moves it computes the same new ceiling, so their tails match.
// The margin must exceed the IDs concurrent PRs file past main's newest: over
// main's 60 days to 2026-10-08 one merge filed at most 20 futures (151 in all,
// and 8 ADRs). The grid only sets how often the tail moves. These are the
// 4-digit corpora's; a corpus may set its own `slotGrid`/`slotMargin`/`maxId`
// (the owed dirs do).
const INDEX_SLOT_GRID = 50;
const INDEX_SLOT_MARGIN = 25;

const CORPORA = {
  decisions: {
    dir: 'docs/decisions',
    // `# ADR 0009 — Title` — em dash, zero-padded 4-digit ID matching the filename.
    h1: /^# ADR (\d{4}) — (.+)$/,
    h1Shape: '# ADR NNNN — Title',
    statusEnum: ['Draft', 'Proposed', 'Accepted', 'Superseded', 'Deprecated'],
    // Fields whose value must be a single bare line (no trailing narrative,
    // no continuation) — the machine-consumed ones.
    singleLine: ['Status', 'Date'],
    validate(doc, fields, fail) {
      const date = fields.get('Date');
      if (!date) {
        fail(doc.bqStart + 1, 'missing `> **Date:** YYYY-MM-DD`');
      } else if (!/^\d{4}-\d{2}-\d{2}$/.test(date.value)) {
        fail(date.line, `Date must be a bare YYYY-MM-DD (got \`${date.value}\`)`);
      }
      if (doc.status === 'Superseded') {
        const by = fields.get('Superseded-by');
        if (!by || !/^\[?ADR (\d{4})\]?/.test(by.value)) {
          fail(
            (by ?? fields.get('Status')).line,
            'Status: Superseded requires `> **Superseded-by:** ADR NNNN` (link form allowed)',
          );
        }
      }
    },
    slot: (id) => `ADR ${id}`,
    indexEntry: (doc) => `**[${doc.id}](./${doc.file})** ${doc.title} — ${doc.status}.`,
    issue: (doc) => {
      const state =
        doc.status === 'Draft' || doc.status === 'Proposed'
          ? { state: 'open', stateReason: null }
          : doc.status === 'Accepted'
            ? { state: 'closed', stateReason: 'completed' }
            : { state: 'closed', stateReason: 'not_planned' }; // Superseded | Deprecated
      return {
        title: `ADR ${doc.id} — ${doc.title}`,
        labels: ['tracker:adr', `status:${doc.status.toLowerCase()}`],
        ...state,
      };
    },
  },
  future: {
    dir: 'docs/future',
    h1: /^# future\/(\d{4}) — (.+)$/,
    h1Shape: '# future/NNNN — Title',
    statusEnum: ['Open', 'Resolved', 'Declined'],
    kindEnum: ['defect', 'deferred-feature', 'deferred-refinement', 'hardening', 'limitation', 'design-input'],
    severityEnum: ['trivial', 'low', 'minor', 'moderate', 'medium'],
    singleLine: ['Status'],
    validate(doc, fields, fail) {
      validateKindSeverity(this, doc, fields, fail);
      const origin = fields.get('Origin');
      if (origin && !OWED_ID_RE.test(origin.value)) {
        fail(origin.line, `Origin must be the promoted owed item, \`owed/<track>/<phase>/NN\` (got \`${origin.value}\`)`);
      }
      const blocking = fields.get('Blocking');
      if (!blocking?.value) {
        fail(doc.bqStart + 1, 'missing `> **Blocking:** …` (hoisted verbatim into the README index)');
      }
      if (doc.status === 'Resolved' && !fields.get('Resolved')?.value) {
        fail(fields.get('Status').line, 'Status: Resolved requires `> **Resolved:** <milestone> (<date>) — <note>`');
      }
    },
    slot: (id) => `future/${id}`,
    indexEntry: (doc) => {
      const facets = [doc.status, doc.fields.get('Kind')?.value, doc.fields.get('Severity')?.value];
      const blocking = doc.fields.get('Blocking')?.value ?? '';
      return `**[${doc.id}](./${doc.file})** ${doc.title} — ${facets.filter(Boolean).join(' · ')}. ${blocking}`.trimEnd();
    },
    issue: (doc) => {
      const state =
        doc.status === 'Open'
          ? { state: 'open', stateReason: null }
          : doc.status === 'Resolved'
            ? { state: 'closed', stateReason: 'completed' }
            : { state: 'closed', stateReason: 'not_planned' }; // Declined
      const labels = ['tracker:future', `status:${doc.status.toLowerCase()}`];
      const kind = doc.fields.get('Kind')?.value;
      if (kind) labels.push(`kind:${kind}`);
      const sev = doc.fields.get('Severity')?.value;
      if (sev) labels.push(`severity:${sev}`);
      return { title: `future/${doc.id} — ${doc.title}`, labels, ...state };
    },
  },
};

// The future Kind/Severity rule, shared with the owed corpora (an owed item is a
// future-in-waiting, so it is classified the same way).
function validateKindSeverity(corpus, doc, fields, fail) {
  const kind = fields.get('Kind');
  if (!kind) {
    fail(doc.bqStart + 1, `missing \`> **Kind:** <${corpus.kindEnum.join('|')}>\``);
  } else if (!corpus.kindEnum.includes(kind.value)) {
    fail(kind.line, `Kind must be exactly one of ${corpus.kindEnum.join(' | ')} (got \`${kind.value}\`)`);
  }
  const sev = fields.get('Severity');
  if (sev && !corpus.severityEnum.includes(sev.value)) {
    fail(sev.line, `Severity must be one of ${corpus.severityEnum.join(' | ')} (got \`${sev.value}\`)`);
  }
  if (!sev && kind?.value === 'defect') {
    fail(kind.line, 'Kind: defect requires a `> **Severity:** …` line');
  }
}

// --- phase-owed corpora -------------------------------------------------------
//
// A deferral found during a phase is filed under the phase's own path, never as
// docs/future/NNNN, until the phase's close triage gives it a fate (grammar:
// tools/tracker/README.md "Phase-owed items"). One corpus per discovered dir
// docs/prds/<track>/owed/<phase>/. No `issue` spec: an owed item never becomes a
// GitHub issue — only its promotion to a future does.

const OWED_ROOT = 'docs/prds';
// An owed item's number: two digits, then three from the 100th item (100 to
// 999). A three-digit spelling never starts with 0, so each number has one
// spelling (`099` is refused, `99` is the item). Shared by the filename, the H1
// and the cited form; exported for owed.test.mjs's table.
export const OWED_NUM = '(?:\\d{2}|[1-9]\\d{2})';
// OWED_NUM's shape for the refusals' messages (the filename and the H1).
export const OWED_SHAPE = '(NN|NNN)';
// The cited form, as strict as the dir names `discoverOwed` accepts.
const OWED_ID_RE = new RegExp(`^owed\\/(?:release-readiness\\/t\\d+|(?!release-readiness\\/)[a-z0-9]+(?:-[a-z0-9]+)*\\/phase-\\d+)\\/${OWED_NUM}$`);
const OWED_SEGMENT_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
// The phase segment: a release-readiness track's `tN`, every other track's
// `phase-N`. Close rule 2 keys on the one shape and rule 4 on the other, so a
// dir of neither shape would fall between them.
const owedPhaseRe = (track) => (track === 'release-readiness' ? /^t\d+$/ : /^phase-\d+$/);
// The one fate field each status requires, its value shape, and the shape's
// description; a fate field on any other status is refused (iff).
const OWED_FATE = {
  Fixed: ['Fixed', /^\S.* \(\d{4}-\d{2}-\d{2}\) — \S/, '<PR or sha> (YYYY-MM-DD) — <close-text line>'],
  'Follow-up': ['Follow-up', /^\S/, '<kickoff path | PR #N>'],
  Accepted: ['Accepted', /^\S.* — \S/, '<where the residual is stated> — <note>'],
  Promoted: ['Promoted-to', /^future\/\d{4}$/, 'future/NNNN'],
};

// The owed item form: an item filed on or after OWED_FORM_SINCE holds its body in fixed sections, in this
// order, each at most OWED_SECTION_MAX nonblank lines, so a reader finds the gap, its bounds and the fix in
// the same place in every item and the restated prose stays short. Items filed before keep the shape they were
// written in (none is rewritten); a Promoted item keeps its tombstone line. `owed new` prints the skeleton.
// CommonMark's type-6 HTML block names (spec 0.31.2, 4.6), for the owed form's reading of HTML blocks
const HTML_BLOCK_NAMES = 'address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|dd|details|dialog|dir|div|dl|dt|'
  + 'fieldset|figcaption|figure|footer|form|frame|frameset|h1|h2|h3|h4|h5|h6|head|header|hr|html|iframe|legend|li|link|'
  + 'main|menu|menuitem|nav|noframes|ol|optgroup|option|p|param|search|section|summary|table|tbody|td|tfoot|th|thead|title|tr|track|ul';
export const OWED_FORM_SINCE = '2026-12-06';
export const OWED_SECTIONS = ['The gap', 'Bounds', 'Candidate fix'];
const OWED_SECTION_REQUIRED = 'The gap';
export const OWED_SECTION_MAX = 12;

// lines: the whole file; start: the first line after the header blockquote (0-based).
export function owedFormFindings(lines, start) {
  const out = [];
  const fail = (i, msg) => out.push({ line: i + 1, msg });
  const want = OWED_SECTIONS.map((n) => `\`## ${n}\``).join(', ');
  const sections = []; // { name, line, count }
  // Fences and headings as CommonMark reads them, so no shape hides a heading from this rule: a fence opens on
  // three or more ` or ~ indented at most three spaces (a ` fence's info string holds no `), and closes only on
  // a run of the same character at least as long; a heading is ATX indented at most three spaces, or setext.
  // An HTML comment opened at the start of a line runs to the first line holding `-->`, and hides a heading as a
  // fence does. A CRLF checkout's `\r` is dropped first, or no heading, underline or fence close would match.
  // Where CommonMark's reading turns on a container (a list item's content column, an HTML block's end), the
  // form refuses the shape outright instead of modelling it (rr-tf-r3-triage-1): an indented heading line, a
  // fence opened indented or behind a list or quote marker, an underline inside a quote or list item, and a
  // heading line inside an HTML block are each a finding, so none can pass as a section or hide a heading.
  lines = lines.map((x) => x.replace(/\r$/, ''));
  // CommonMark's HTML block starts (spec 0.31.2, 4.6). Type 1 runs to its end tag, blank lines included; types
  // 6 and 7 run to a blank line. Any other line opening with a tag (an inline tag with text after it) is
  // paragraph text, read by the fence, comment, heading and setext rules like any other line.
  const html1 = /^ {0,3}<(?:script|pre|style|textarea)(?=[ \t>]|$)/i;
  const html6 = new RegExp(`^ {0,3}</?(?:${HTML_BLOCK_NAMES})(?=[ \t]|/?>|$)`, 'i');
  const attr = `[ \t]+[A-Za-z_:][A-Za-z0-9_.:-]*(?:[ \t]*=[ \t]*(?:[^ \t"'=<>\`]+|'[^']*'|"[^"]*"))?`;
  const html7 = new RegExp(`^ {0,3}(?:<(?!(?:script|pre|style|textarea)\\b)[A-Za-z][A-Za-z0-9-]*(?:${attr})*[ \t]*/?>|</(?!(?:script|pre|style|textarea)\\b)[A-Za-z][A-Za-z0-9-]*[ \t]*>)[ \t]*$`, 'i');
  const containers = /^(?: {0,3}(?:>[ \t]?|[-+*][ \t]+|\d{1,9}[.)][ \t]+))+/;
  const headingLine = /^[ \t]*#{1,6}(?:[ \t]|$)/;
  let fence = null; // the open fence: { ch, len, line }
  let comment = null; // the line of the open HTML comment
  let html = null; // the open HTML block: { end }, the end tag that closes it, or null for the next blank line
  for (let i = start; i < lines.length; i++) {
    const l = lines[i];
    let hidden = false; // a line of an HTML comment: no heading
    let inHtml = false; // a line of an HTML block: a heading line here is HTML, and a finding
    if (fence) {
      const close = l.match(/^ {0,3}(`{3,}|~{3,})[ \t]*$/);
      if (close && close[1][0] === fence.ch && close[1].length >= fence.len) fence = null;
    } else if (comment !== null) {
      hidden = true;
      if (l.includes('-->')) comment = null;
    } else if (html) {
      inHtml = true;
      if (html.end ? html.end.test(l) : l.trim() === '') html = null;
    } else if (/^ {0,3}<!--/.test(l)) {
      hidden = true;
      if (!l.slice(l.indexOf('<!--') + 2).includes('-->')) comment = i; // `<!-->` and `<!--->` close on their line
    } else {
      const boxed = l.match(/^([ \t]*(?:(?:>|[-+*]|\d{1,9}[.)])[ \t]*)*)(`{3,}|~{3,})/);
      if (boxed && boxed[1] !== '' && !(boxed[2][0] === '`' && l.slice(boxed[0].length).includes('`'))) {
        fail(i, `a code fence in an item filed from ${OWED_FORM_SINCE} opens at column 0, outside a list item or quote (got \`${l.trim()}\`)`);
      }
      // HTML blocks of types 3-5: `<?` to `?>`, `<![CDATA[` to `]]>`, `<!` and a letter to `>`
      const special = l.match(/^ {0,3}(<\?|<!\[CDATA\[|<![A-Za-z])/);
      const open = l.match(/^ {0,3}(`{3,}|~{3,})(.*)$/);
      if (special) {
        const end = special[1] === '<?' ? /\?>/ : special[1] === '<![CDATA[' ? /\]\]>/ : />/;
        inHtml = true;
        html = end.test(l.slice(special[0].length)) ? null : { end };
      } else if (html1.test(l)) {
        const end = /<\/(?:script|pre|style|textarea)>/i;
        inHtml = true;
        html = end.test(l) ? null : { end };
      } else if (html6.test(l)) {
        inHtml = true;
        html = { end: null };
      } else if (html7.test(l)) {
        // a lone tag cannot interrupt a paragraph, so whether it opens a block turns on the line above: refused
        // under a nonblank line rather than modelled (rr-tf-delta1-triage-1)
        if ((lines[i - 1] ?? '').trim() !== '') {
          fail(i, `a tag alone on its line opens an HTML block only after a blank line, and is paragraph text after any other line: put a blank line before it (got \`${l.trim()}\`)`);
          continue;
        }
        inHtml = true;
        html = { end: null };
      } else if (open && !(open[1][0] === '`' && open[2].includes('`'))) fence = { ch: open[1][0], len: open[1].length, line: i };
    }
    // a heading inside a block quote or a list item (`> ## h`, `- ## h`, `1. ## h`) is a heading too, never a section
    const inner = l.replace(containers, '');
    if (inHtml && headingLine.test(inner)) {
      fail(i, `a heading line inside an HTML block is HTML to CommonMark, never a heading or a section: end the block first, with a blank line or its end tag (got \`${l.trim()}\`)`);
      continue;
    }
    if (!fence && !hidden && !inHtml && /^[ \t]/.test(l) && headingLine.test(l)) {
      fail(i, `an item filed from ${OWED_FORM_SINCE} has no heading but its sections ${want}, each at column 0; an indented heading line may sit in a list item or be code (got \`${l.trim()}\`)`);
      continue;
    }
    const atx = !fence && !hidden && !inHtml && inner.match(/^ {0,3}(#{1,6})(?:[ \t]+(.*?))?(?:[ \t]+#+)?[ \t]*$/);
    const heading = atx ? [l, atx[1], inner === l ? atx[2] ?? '' : l.trim()] : null;
    const next = lines[i + 1] ?? '';
    const setext = !fence && !hidden && !inHtml && !heading && l.trim() !== '' && /^ {0,3}(=+|-+)[ \t]*$/.test(next)
      && !/^ {0,3}(`{3,}|~{3,}|>|[-+*][ \t]|\d{1,9}[.)][ \t])/.test(l); // a list item or quote is not underlined
    if (setext) {
      fail(i, `an item filed from ${OWED_FORM_SINCE} has no heading but its sections ${want}; a line underlined with = or - is a setext heading (got \`${l.trim()}\`)`);
      i++;
      continue;
    }
    // inside a quote or list item: an underline behind a `>`, or indented under a list item (at column 0 after a
    // list item, `---` is a thematic break and `===` lazy text, so neither is refused)
    const under = /^ {0,3}>/.test(next) ? next.replace(containers, '') : /^[ \t]/.test(next) ? next.trimStart() : null;
    if (!fence && !hidden && !inHtml && !heading && inner !== l && inner.trim() !== '' && under !== null && /^(=+|-+)[ \t]*$/.test(under)) {
      fail(i, `an item filed from ${OWED_FORM_SINCE} has no heading but its sections ${want}; a line underlined with = or - inside a quote or list item is a setext heading there (got \`${l.trim()}\`)`);
      i++;
      continue;
    }
    if (heading && heading[1] === '##' && OWED_SECTIONS.includes(heading[2])) {
      const at = OWED_SECTIONS.indexOf(heading[2]);
      const prev = sections.at(-1);
      if (sections.length === 0 && heading[2] !== OWED_SECTION_REQUIRED) {
        fail(i, `the body's first section is \`## ${OWED_SECTION_REQUIRED}\` (got \`## ${heading[2]}\`)`);
      } else if (prev && at <= OWED_SECTIONS.indexOf(prev.name)) {
        fail(i, `sections come once each, in the order ${want} (\`## ${heading[2]}\` after \`## ${prev.name}\`)`);
      }
      sections.push({ name: heading[2], line: i, count: 0 });
      continue;
    }
    if (heading) {
      fail(i, `an item filed from ${OWED_FORM_SINCE} has no heading but its sections ${want} (got \`${l.trim()}\`)`);
      continue;
    }
    if (l.trim() === '') continue;
    if (sections.length === 0) {
      if (!out.some((f) => f.msg.startsWith('the body starts'))) {
        fail(i, `the body starts with \`## ${OWED_SECTION_REQUIRED}\`: no text before the first section`);
      }
      continue;
    }
    sections.at(-1).count++;
  }
  if (fence) fail(fence.line, `a code fence opened here is never closed: every heading after it is hidden`);
  if (comment !== null) fail(comment, `an HTML comment opened here is never closed: every heading after it is hidden`);
  if (!sections.some((x) => x.name === OWED_SECTION_REQUIRED)) {
    fail(start, `an item filed from ${OWED_FORM_SINCE} has a \`## ${OWED_SECTION_REQUIRED}\` section (the form: ${want}, the last two optional)`);
  }
  for (const x of sections) {
    if (x.count === 0) fail(x.line, `\`## ${x.name}\` is empty: write it, or delete an optional section you do not use`);
    if (x.count > OWED_SECTION_MAX) {
      fail(x.line, `\`## ${x.name}\` has ${x.count} nonblank lines; a section holds at most ${OWED_SECTION_MAX}`);
    }
  }
  return out;
}

// The close line of an item filed from OWED_FORM_SINCE: the Fixed field's close-text line is fields, so each
// fact the close rests on is one a lint can resolve instead of a sentence a reader must check. No `;` inside a
// field's value: it separates the fields. A close line is record text, so its names resolve in the tree of the
// last commit that changed the item, never today's tree, and a later rename leaves a closed item clean; an item
// modified or not yet committed resolves in the working tree (rr-text-forms-close-tree-1).
export const CLOSE_LINE_SHAPE = 'shipped <path>::<symbol>; deviation <none or text>; pin <crate or path>::<test>; ' +
  'run <run id> <MET|VIOLATED>[ <passed>/<failed>][; record <name>]; applies when <condition or always>';
const CLOSE_KEYS = ['shipped', 'deviation', 'pin', 'run', 'record', 'applies when']; // record alone is optional
const RUN_ID_RE = /^\d{8}-\d{6}Z-\d+-\d{6}$/;

function isFile(abs) {
  try {
    return statSync(abs).isFile();
  } catch {
    return false;
  }
}

function rsFiles(dir, out = []) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    if (e.name === 'target' || e.name.startsWith('.')) continue;
    const abs = path.join(dir, e.name);
    // a symlink is neither walked nor read (isDirectory and isFile are false for one): it could lead outside
    if (e.isDirectory()) rsFiles(abs, out);
    else if (e.isFile() && e.name.endsWith('.rs')) out.push(abs);
  }
  return out;
}

// The two trees a close line resolves in, each read through the same five calls (paths repo-relative). In
// both, a symlink, or a path through one, is neither a file nor a dir: the working tree would follow it, maybe
// out of the repository, and the commit tree would read the link's target text as the file.
export function workingTree(root = REPO_ROOT) {
  const linkFree = (rel) => {
    try {
      return realpathSync(path.join(root, rel)) === path.join(realpathSync(root), rel);
    } catch {
      return false;
    }
  };
  const rsUnder = (rel) => rsFiles(path.join(root, rel)).map((abs) => path.relative(root, abs));
  return {
    label: 'the working tree',
    isFile: (rel) => linkFree(rel) && isFile(path.join(root, rel)),
    isDir: (rel) => linkFree(rel) && statSync(path.join(root, rel)).isDirectory(),
    read: (rel) => readFileSync(path.join(root, rel), 'utf8'),
    rsUnder,
    // read in-process, with the word match shipped's symbol takes (commitTree runs one git grep instead)
    rsHolding: (rel, word) => rsUnder(rel).filter((f) => wordRe(word).test(readFileSync(path.join(root, f), 'utf8'))),
  };
}

// git in cwd: a name git would C-quote is printed as it is, and a whole tree's listing fits the buffer
const gitIn = (cwd) => (args) => execFileSync('git', ['-c', 'core.quotePath=false', ...args], { cwd, stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 256 * 1024 * 1024 }).toString();
// the first line of a failed call's reason: git's stderr when it has one
const errorLine = (e) => String(e.stderr || e.message || e).trim().split('\n')[0];

export function commitTree(sha, cwd = REPO_ROOT) {
  const git = gitIn(cwd);
  // ls-tree -z entries: `<mode> <type> <object>\t<name>`; a symlink is a blob of mode 120000
  const entries = (out) => out.split('\0').filter(Boolean).map((e) => {
    const tab = e.indexOf('\t');
    const [mode, type] = e.slice(0, tab).split(' ');
    return { mode, type, name: e.slice(tab + 1) };
  });
  // the path's own entry, read from its parent tree by name (a tree object, so no pathspec reads the name)
  const entry = (rel) => {
    const at = rel.lastIndexOf('/');
    try {
      return entries(git(['ls-tree', '-z', `${sha}:${at < 0 ? '' : rel.slice(0, at)}`])).find((e) => e.name === rel.slice(at + 1)) ?? null;
    } catch {
      return null;
    }
  };
  // as the working tree's walk reads them: no `target` or dot entry below rel, so a pin reads alike in both
  const rsUnder = (rel) => entries(git(['ls-tree', '-r', '-z', sha, '--', rel]))
    .filter((e) => e.type === 'blob' && e.mode !== '120000' && e.name.endsWith('.rs')
      && !e.name.slice(rel.length + 1).split('/').some((d) => d === 'target' || d.startsWith('.')))
    .map((e) => e.name);
  return {
    label: `the tree of ${sha.slice(0, 12)}`,
    isFile: (rel) => {
      const e = entry(rel);
      return e?.type === 'blob' && e.mode !== '120000';
    },
    isDir: (rel) => entry(rel)?.type === 'tree',
    // cat-file, never show: no textconv; -z: a name git would C-quote is read as it is
    read: (rel) => git(['cat-file', 'blob', `${sha}:${rel}`]),
    rsUnder,
    // rsUnder's files that hold word as a word: one git grep, so a pin search reads only those, never one
    // process per file (exit 1 is no match); --no-color: a color.grep config would wrap the names. The one
    // ls-tree after it stays: it carries the mode that keeps a symlink out, which grep's names do not.
    rsHolding: (rel, word) => {
      let out = '';
      try {
        out = git(['grep', '--no-color', '-l', '-z', '-F', '-w', '-e', word, sha, '--', rel]);
      } catch (e) {
        if (e.status !== 1) throw e;
      }
      const held = new Set(out.split('\0').filter(Boolean).map((n) => n.slice(sha.length + 1)));
      if (!held.size) return [];
      return rsUnder(rel).filter((f) => held.has(f));
    },
  };
}

const escapeRe = (x) => x.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const wordRe = (x) => new RegExp(`${/^\w/.test(x) ? '\\b' : ''}${escapeRe(x)}${/\w$/.test(x) ? '\\b' : ''}`);

// text: the close-text line after `<PR or sha> (YYYY-MM-DD) — `; tree: workingTree() or commitTree(sha).
export function closeLineFindings(text, tree) {
  const out = [];
  const got = {};
  let k = 0;
  for (const seg of text.split(';').map((x) => x.trim())) {
    while (k < CLOSE_KEYS.length && seg !== CLOSE_KEYS[k] && !seg.startsWith(`${CLOSE_KEYS[k]} `)) {
      if (CLOSE_KEYS[k] !== 'record') return [`the close line is \`${CLOSE_LINE_SHAPE}\`: expected \`${CLOSE_KEYS[k]} …\` (got \`${seg}\`)`];
      k++;
    }
    if (k === CLOSE_KEYS.length) return [`the close line ends with \`applies when …\` (then got \`${seg}\`)`];
    got[CLOSE_KEYS[k]] = seg.slice(CLOSE_KEYS[k].length).trim();
    k++;
  }
  const missing = CLOSE_KEYS.slice(k).filter((x) => x !== 'record');
  if (missing.length) return [`the close line is \`${CLOSE_LINE_SHAPE}\`: missing \`${missing[0]} …\``];
  for (const [key, value] of Object.entries(got)) if (!value) out.push(`the close line's \`${key}\` field is empty`);
  if (out.length) return out;

  // a path in the repository: never absolute and never through `..`, which the working tree would read outside it
  const outside = (p) => /^(?:[A-Za-z]:)?[\\/]/.test(p) || p.split(/[\\/]/).includes('..');
  // the path ends at the first `::`, so a path-qualified symbol reads as one, and is refused as one
  const shipped = got.shipped.match(/^(\S+?)::(\S.*)$/);
  if (!shipped) out.push(`shipped is \`<path>::<symbol>\` (got \`${got.shipped}\`)`);
  else if (shipped[2].includes('::')) out.push(`shipped names \`${shipped[2]}\`, a path-qualified symbol, which is not supported: name one symbol the file holds`);
  else if (outside(shipped[1])) out.push(`shipped names ${shipped[1]}, which is absolute or goes through \`..\`: a path in the repository`);
  else if (!tree.isFile(shipped[1])) out.push(`shipped names ${shipped[1]}, which is not a file in ${tree.label}`);
  else if (!wordRe(shipped[2]).test(tree.read(shipped[1]))) {
    out.push(`shipped names \`${shipped[2]}\`, which ${shipped[1]} does not contain in ${tree.label}`);
  }

  const pin = got.pin.match(/^(\S+?)::(\S.*)$/);
  if (!pin) out.push(`pin is \`<crate or path>::<test>\` (got \`${got.pin}\`)`);
  else if (pin[1].includes('/')) {
    if (outside(pin[1])) out.push(`pin names ${pin[1]}, which is absolute or goes through \`..\`: a path in the repository`);
    else if (!tree.isFile(pin[1])) out.push(`pin names ${pin[1]}, which is not a file in ${tree.label}`);
    // as a word, as shipped's symbol is: a test named `open` is not held by a file holding only `reopen_later`
    else if (!wordRe(pin[2]).test(tree.read(pin[1]))) out.push(`pin names \`${pin[2]}\`, which ${pin[1]} does not contain in ${tree.label}`);
  } else {
    const dir = `crates/${pin[1]}`;
    // a test is a fn under a #[test] or #[<path>::test] attribute (other attributes and comments may sit
    // between), on code lines: a doc comment, a string or a plain fn of that name does not define one. Each line
    // between matches one way only (an attribute holds no `//`, the comment starts at the first), so a search that
    // fails is linear, never a backtrack that hangs the lint on a long comment run.
    const fnRe = new RegExp(`^[ \\t]*#\\[(?:[\\w:]+::)?test\\b[^\\]\\n]*\\](?:[ \\t]*(?://[^\\r\\n]*)?\\r?\\n(?:[ \\t]*(?:#\\[(?:[^\\r\\n/]|/(?!/))*\\][ \\t]*)?(?://[^\\r\\n]*)?\\r?\\n)*)?[ \\t]*(?:pub(?:\\([^)\\n]*\\))?[ \\t]+)?(?:async[ \\t]+)?fn[ \\t]+${escapeRe(pin[2])}\\b`, 'm');
    // a crate name, never `.` or `..`: crates/.. is the whole tree, and a test anywhere in it would pass
    if (!/^[A-Za-z0-9_-]+$/.test(pin[1])) out.push(`pin names crate ${pin[1]}, which is not a crate name`);
    else if (pin[2].includes('::')) out.push(`pin names test \`${pin[2]}\`, a path-qualified test, which is not supported: name the test's fn`);
    else if (!tree.isDir(dir)) out.push(`pin names crate ${pin[1]}, which has no ${dir}/ in ${tree.label}`);
    else if (!tree.rsHolding(dir, pin[2]).some((f) => fnRe.test(tree.read(f)))) out.push(`pin names test \`${pin[2]}\`, which no \`#[test] fn ${pin[2]}\` under ${dir}/ defines in ${tree.label}`);
  }

  const run = got.run.match(/^(\S+) (MET|VIOLATED)(?: (\d+)\/(\d+))?$/);
  if (!run || !RUN_ID_RE.test(run[1])) out.push(`run is \`<run id> <MET|VIOLATED>[ <passed>/<failed>]\`, the id as panoptest prints it (got \`${got.run}\`)`);
  else if (got.record !== undefined) {
    // A malformed registry or verdicts line is a finding on this item, never a crash of the whole lint.
    const parse = (rel, json) => {
      try {
        return JSON.parse(json);
      } catch (e) {
        out.push(`${rel} does not parse in ${tree.label}: ${e.message}`);
        return null;
      }
    };
    const scope = RESULT_SCOPES.find((d) => {
      const reg = `${d}/evidence-registry.json`;
      return tree.isFile(reg) && Object.hasOwn(parse(reg, tree.read(reg))?.records ?? {}, got.record);
    });
    const verdicts = scope && `${scope}/transcripts/${got.record}/evidence/verdicts.jsonl`;
    const line = scope && tree.isFile(verdicts) ? tree.read(verdicts).split('\n').map((l) => l.trim() && parse(verdicts, l)).find((o) => o?.id === run[1]) : undefined;
    // a line is id + show, or id + meta (panoptest's meta.json), as evidence.mjs checkVerdictLines reads it
    const v = (line?.show ?? line?.meta)?.verdict;
    // counts as the record holds them: a run whose verdict holds no test counts is written without any
    const said = run[3] === undefined ? run[2] : `${run[2]} ${run[3]}/${run[4]}`;
    const tests = v?.counts?.tests;
    const read = v && (tests ? `${String(v.kind).toUpperCase()} ${tests.passed}/${tests.failed}` : String(v.kind).toUpperCase());
    if (!scope) out.push(`record ${got.record} is registered in no results directory (${RESULT_SCOPES.join(', ')}) in ${tree.label}`);
    else if (!line) out.push(`run ${run[1]} is not in record ${got.record}'s verdicts (${verdicts})`);
    else if (read !== said) out.push(`run ${run[1]} reads ${read} in record ${got.record}'s verdicts (${verdicts}), not ${said}`);
  }
  return out;
}

function owedCorpus(track, phase) {
  const name = `owed/${track}/${phase}`;
  return {
    dir: `${OWED_ROOT}/${track}/owed/${phase}`,
    track,
    phase,
    owed: true,
    h1: new RegExp(`^# ${name}/(${OWED_NUM}) — (.+)$`),
    h1Shape: `# ${name}/${OWED_SHAPE} — Title`,
    fileShape: OWED_SHAPE, // the filename refusal's number, beside fileNote's range
    idWidth: 2, // the placeholders' padding; the filename rule is idRe
    idRe: OWED_NUM,
    fileFilter: /^\d+-.+\.md$/,
    fileNote: ' (2 digits, then 3 from 100: an owed dir holds at most 999 items)',
    // The 4-digit corpora's 50/25 scaled down: up to ten items filed past the
    // newest by concurrent sub-PRs land on pre-slotted lines, and the
    // placeholder tail stays short. Not measured per phase; the margin rule
    // above (concurrent filings must stay under it) is what to re-check.
    slotGrid: 10,
    slotMargin: 10,
    maxId: 999,
    statusEnum: ['Owed', 'Fixed', 'Follow-up', 'Accepted', 'Promoted'],
    kindEnum: CORPORA.future.kindEnum,
    severityEnum: CORPORA.future.severityEnum,
    // second-opinion = review-fix rule A, fix-optimization = rule B (the
    // builder agents' "Review-fix rounds"); cost and later-phase cover the rest.
    owedBecauseEnum: ['second-opinion', 'fix-optimization', 'cost', 'later-phase'],
    singleLine: ['Status'],
    validate(doc, fields, fail) {
      validateKindSeverity(this, doc, fields, fail);
      const because = fields.get('Owed-because');
      if (!because) {
        fail(doc.bqStart + 1, `missing \`> **Owed-because:** <${this.owedBecauseEnum.join('|')}>\``);
      } else if (!this.owedBecauseEnum.includes(because.value)) {
        fail(because.line, `Owed-because must be exactly one of ${this.owedBecauseEnum.join(' | ')} (got \`${because.value}\`)`);
      }
      const filed = fields.get('Filed');
      if (!filed) {
        fail(doc.bqStart + 1, 'missing `> **Filed:** YYYY-MM-DD — <source: round, PR or builder>`');
      } else if (!/^\d{4}-\d{2}-\d{2} — \S/.test(filed.value)) {
        fail(filed.line, `Filed must be \`YYYY-MM-DD — <source>\` (got \`${filed.value}\`)`);
      } else if (filed.value.slice(0, 10) >= OWED_FORM_SINCE && doc.status !== 'Promoted') {
        // The header holds fields and their wrapped lines only: a heading or prose there would escape the form.
        const lines = doc.text.split('\n');
        for (let n = doc.bqStart; n < doc.bqEnd; n++) {
          if (/^ {0,3}(?:#{1,6}(?:[ \t]|$)|(?:=+|-+)[ \t]*$)/.test(lines[n].replace(/^>[ \t]?/, ''))) {
            fail(n + 1, `the header of an item filed from ${OWED_FORM_SINCE} holds its fields only: a heading or underline inside it renders as one (got \`${lines[n].trim()}\`)`);
          } else if (doc.loose.includes(n)) {
            fail(n + 1, `the header of an item filed from ${OWED_FORM_SINCE} holds its fields only: move free-standing prose to a section (got \`${lines[n].trim()}\`)`);
          }
        }
        for (const f of owedFormFindings(lines, doc.bqEnd)) fail(f.line, f.msg);
      }
      for (const [status, [field, shape, describe]] of Object.entries(OWED_FATE)) {
        const f = fields.get(field);
        if (doc.status === status) {
          if (!f) fail(fields.get('Status').line, `Status: ${status} requires \`> **${field}:** ${describe}\``);
          else if (!shape.test(f.value)) fail(f.line, `${field} must be \`${describe}\` (got \`${f.value}\`)`);
        } else if (f) {
          fail(f.line, `\`${field}:\` belongs only on Status: ${status} (this item is ${doc.status})`);
        }
      }
      // A promoted item is a tombstone: the future holds the content, the owed
      // path keeps resolving through one pointer line.
      if (doc.status === 'Promoted') {
        const body = doc.text.split('\n').slice(doc.bqEnd).filter((l) => l.trim() !== '');
        if (body.length !== 1) {
          fail(doc.bqEnd + 1, `a Promoted item is a tombstone: its body is one nonblank line (found ${body.length}); the content moves to the future`);
        }
      }
    },
    slot: (id) => `${name}/${id}`,
    indexEntry: (doc) => {
      const facets = [doc.status, doc.fields.get('Kind')?.value, doc.fields.get('Severity')?.value, doc.fields.get('Owed-because')?.value];
      const [field] = OWED_FATE[doc.status] ?? [];
      const fate = field && doc.fields.get(field)?.value ? ` ${field}: ${doc.fields.get(field).value}` : '';
      return `**[${doc.id}](./${doc.file})** ${doc.title} — ${facets.filter(Boolean).join(' · ')}.${fate}`;
    },
  };
}

// Registers one corpus per docs/prds/<track>/owed/<phase>/ dir and returns
// their names. A malformed segment is a finding, never a silent skip.
async function discoverOwed(findings) {
  const names = [];
  const tracks = await readdir(path.join(REPO_ROOT, OWED_ROOT), { withFileTypes: true }).catch(() => []);
  for (const t of tracks.filter((e) => e.isDirectory()).map((e) => e.name).sort()) {
    const owedAbs = path.join(REPO_ROOT, OWED_ROOT, t, 'owed');
    const phases = await readdir(owedAbs, { withFileTypes: true }).catch(() => []);
    for (const ph of phases.filter((e) => e.isDirectory()).map((e) => e.name).sort()) {
      if (!OWED_SEGMENT_RE.test(t) || !owedPhaseRe(t).test(ph)) {
        findings.push({ rel: `${OWED_ROOT}/${t}/owed/${ph}`, line: 0, msg: 'an owed dir is docs/prds/<track>/owed/phase-N/, or docs/prds/release-readiness/owed/tN/' });
        continue;
      }
      const name = `owed/${t}/${ph}`;
      CORPORA[name] ??= owedCorpus(t, ph);
      names.push(name);
    }
  }
  return names;
}

// The dir README's header: `# owed/<track>/<phase> — owed items`, then
// `> **Phase:** Open | Closed` and `> **Closed-at:** X.Y.Z` iff Closed.
function parseOwedReadme(name, text, findings) {
  const rel = `${CORPORA[name].dir}/README.md`;
  const fail = (line, msg) => findings.push({ rel, line, msg });
  const lines = text.split('\n');
  let i = 0;
  while (i < lines.length && lines[i].trim() === '') i++;
  if (lines[i] !== `# ${name} — owed items`) {
    fail(i + 1, `first content line must be \`# ${name} — owed items\``);
    return null;
  }
  i++;
  while (i < lines.length && lines[i].trim() === '') i++;
  const fields = new Map();
  const bqStart = i;
  for (; i < lines.length && lines[i].startsWith('>'); i++) {
    const m = lines[i].match(FIELD_RE);
    if (m && !fields.has(m[1])) fields.set(m[1], { value: m[2].trim(), line: i + 1 });
  }
  const phase = fields.get('Phase');
  if (!phase || phase.line !== bqStart + 1 || !['Open', 'Closed'].includes(phase.value)) {
    fail(bqStart + 1, 'the H1 is followed by `> **Phase:** Open | Closed` (first blockquote line, bare value)');
    return null;
  }
  const closedAt = fields.get('Closed-at');
  if (phase.value === 'Closed' && !/^\d+\.\d+\.\d+$/.test(closedAt?.value ?? '')) {
    fail(phase.line, 'Phase: Closed requires `> **Closed-at:** X.Y.Z` (the close\'s version)');
  }
  if (phase.value === 'Open' && closedAt) fail(closedAt.line, '`Closed-at:` belongs only on Phase: Closed');
  return { rel, phase: phase.value, phaseLine: phase.line, closedAt: closedAt?.value ?? null };
}

// The close rules (tools/tracker/README.md "The close triage"):
//   1. a Closed dir holds no item still `Owed`;
//   2. a `<track>/phase-N close` row in docs/versioning.md's table ⇔ that phase
//      dir is Closed at the row's version (so the bump commit closes it);
//   3. once the workspace minor is past a dir's Closed-at, a `Follow-up` left
//      there is a finding — fix it (Fixed, citing the PR) or promote it;
//   4. a release-readiness track has no versioning row: its cut's checklist
//      (BETA-6 / REL-9) closes it, and from workspace 1.0.0 on any item still
//      `Owed` in such a dir is a finding (operator ruling 2026-10-17);
// plus the promotion cross-check, both directions: Promoted-to names a future
// whose Origin names the item back, and every future Origin is such an item.
async function lintOwedClose(owed, futures, findings) {
  const versioning = await readFile(path.join(REPO_ROOT, 'docs/versioning.md'), 'utf8').catch(() => '');
  const rows = new Map();
  for (const m of versioning.matchAll(/^\| `(\d+\.\d+\.\d+)` \| ([a-z0-9-]+)\/(phase-\d+) close\b/gm)) {
    rows.set(`owed/${m[2]}/${m[3]}`, m[1]);
  }
  const ws = (workspaceVersion(REPO_ROOT) ?? '').split('.').map(Number);
  const pastMinor = (v) => {
    const [maj, min] = v.split('.').map(Number);
    return ws[0] > maj || (ws[0] === maj && ws[1] > min);
  };
  const byOwedId = new Map();
  for (const { name, readme, docs } of owed) {
    for (const doc of docs) byOwedId.set(`${name}/${doc.id}`, doc);
    if (!readme) continue;
    const row = rows.get(name);
    if (CORPORA[name].track !== 'release-readiness') {
      if (row && (readme.phase !== 'Closed' || readme.closedAt !== row)) {
        findings.push({ rel: readme.rel, line: readme.phaseLine, msg: `docs/versioning.md records the ${name.slice(5)} close at ${row}: this dir must say \`Phase: Closed\` with \`Closed-at: ${row}\`` });
      } else if (!row && readme.phase === 'Closed') {
        findings.push({ rel: readme.rel, line: readme.phaseLine, msg: `Phase: Closed, but docs/versioning.md has no \`${name.slice(5)} close\` row (the bump commit adds both)` });
      }
    }
    if (CORPORA[name].track === 'release-readiness' && ws[0] >= 1) {
      for (const doc of docs.filter((d) => d.status === 'Owed')) {
        findings.push({ rel: doc.rel, line: doc.fields.get('Status').line, msg: `Status: Owed at workspace ${ws.join('.')}: a release-readiness track's items take their fates by its gate's cut (BETA-6 / REL-9), and none stays Owed past 1.0.0` });
      }
    }
    if (readme.phase !== 'Closed') continue;
    for (const doc of docs) {
      if (doc.status === 'Owed') {
        findings.push({ rel: doc.rel, line: doc.fields.get('Status').line, msg: 'Status: Owed in a Closed phase — the close triage gives every item a fate (Fixed | Follow-up | Accepted | Promoted)' });
      }
      if (doc.status === 'Follow-up' && readme.closedAt && pastMinor(readme.closedAt)) {
        findings.push({ rel: doc.rel, line: doc.fields.get('Status').line, msg: `Follow-up outlived the next close (closed at ${readme.closedAt}, workspace now ${ws.join('.')}): mark it Fixed citing the PR, or promote it` });
      }
    }
  }
  const futureById = new Map(futures.map((d) => [d.id, d]));
  for (const [id, doc] of byOwedId) {
    if (doc.status !== 'Promoted') continue;
    const to = doc.fields.get('Promoted-to');
    const target = futureById.get(to?.value.slice('future/'.length));
    if (!to) continue; // already a fate-field finding
    if (!target) {
      findings.push({ rel: doc.rel, line: to.line, msg: `Promoted-to names ${to.value}, which does not exist` });
    } else if (target.fields.get('Origin')?.value !== id) {
      findings.push({ rel: doc.rel, line: to.line, msg: `${to.value} must carry \`> **Origin:** ${id}\` (it points back at its tombstone)` });
    }
  }
  for (const fut of futures) {
    const origin = fut.fields.get('Origin');
    if (!origin || !OWED_ID_RE.test(origin.value)) continue; // shape is the future schema's finding
    const src = byOwedId.get(origin.value);
    if (src?.status !== 'Promoted' || src.fields.get('Promoted-to')?.value !== `future/${fut.id}`) {
      findings.push({ rel: fut.rel, line: origin.line, msg: `Origin names ${origin.value}, which must exist with \`Status: Promoted\` and \`Promoted-to: future/${fut.id}\`` });
    }
  }
}

// Loads every owed dir: its items, its README header, and its index region.
async function loadOwed(findings, { write }) {
  const owed = [];
  for (const name of await discoverOwed(findings)) {
    const docs = await loadCorpus(name, findings);
    const readmeRel = `${CORPORA[name].dir}/README.md`;
    const text = await readFile(path.join(REPO_ROOT, readmeRel), 'utf8').catch(() => null);
    if (text === null) {
      findings.push({ rel: readmeRel, line: 0, msg: `an owed dir needs a README: \`# ${name} — owed items\`, \`> **Phase:** Open\`, then the index markers` });
      owed.push({ name, docs, readme: null });
      continue;
    }
    const readme = parseOwedReadme(name, text, findings);
    const wrote = await checkOrWriteIndex(name, docs, { write }, findings);
    owed.push({ name, docs, readme, wrote });
  }
  return owed;
}

// --- parsing ----------------------------------------------------------------

// A doc's machine-read surface is its H1 plus the metadata blockquote directly
// under it. Inside the blockquote, `> **Field:** value` lines start fields;
// other `> …` lines are free prose/continuations (many fields wrap). Blank
// `>` lines break paragraphs. Only Status/Date/Superseded-by are validated —
// everything else in the blockquote is deliberately unconstrained.
const FIELD_RE = /^> \*\*([A-Za-z][A-Za-z0-9 ()-]*):\*\* ?(.*)$/;
// The drifted variant this repo used in places (`> **Status: Open**`) — match
// it only to produce a targeted error.
const COLON_INSIDE_RE = /^>\s*\*\*([A-Za-z][A-Za-z0-9 ()-]*):\s/;

function parseDoc(corpusName, file, text, findings) {
  const corpus = CORPORA[corpusName];
  const rel = `${corpus.dir}/${file}`;
  const lines = text.split('\n');
  const fail = (line, msg) => findings.push({ rel, line, msg });

  const width = corpus.idWidth ?? 4;
  const idFromName = file.match(new RegExp(`^(${corpus.idRe ?? `\\d{${width}}`})-[a-z0-9-]+\\.md$`))?.[1];
  if (!idFromName) {
    fail(0, `filename must match ${corpus.fileShape ?? 'N'.repeat(width)}-<lower-kebab-slug>.md${corpus.fileNote ?? ''}`);
    return null;
  }

  // H1 must be the first content line.
  let i = 0;
  while (i < lines.length && lines[i].trim() === '') i++;
  const h1 = lines[i]?.match(corpus.h1);
  if (!h1) {
    fail(i + 1, `first content line must be \`${corpus.h1Shape}\``);
    return null;
  }
  const [, id, title] = h1;
  if (id !== idFromName) {
    fail(i + 1, `H1 number ${id} does not match filename number ${idFromName}`);
  }

  // The metadata blockquote: consecutive `>` lines after the H1 (blank lines
  // between H1 and blockquote are fine).
  i++;
  while (i < lines.length && lines[i].trim() === '') i++;
  const bqStart = i;
  const fields = new Map(); // name -> { value, line }
  const loose = []; // the free-standing prose lines (0-based), which attach to no field
  let prevWasField = null; // name of the field a bare continuation would extend
  for (; i < lines.length && lines[i].startsWith('>'); i++) {
    const line = lines[i];
    const field = line.match(FIELD_RE);
    if (field) {
      const [, name, value] = field;
      if (fields.has(name)) {
        fail(i + 1, `duplicate \`${name}:\` field (first at line ${fields.get(name).line})`);
      } else {
        fields.set(name, { value: value.trim(), line: i + 1 });
      }
      prevWasField = name;
      continue;
    }
    if (COLON_INSIDE_RE.test(line)) {
      fail(i + 1, 'field colon belongs outside the bold: `> **Field:** value`, not `> **Field: value**`');
      prevWasField = null;
      continue;
    }
    if (line.trim() === '>') {
      prevWasField = null; // paragraph break
      continue;
    }
    // Wrapped continuation of the previous field (fields may span lines and
    // the full value matters — e.g. `Blocking:` is hoisted into the index) —
    // except under the single-line machine fields, where narrative is refused.
    if (prevWasField && corpus.singleLine.includes(prevWasField)) {
      fail(i + 1, `\`${prevWasField}:\` must be a single line — move narrative to another field or the body`);
      prevWasField = null;
      continue;
    }
    if (prevWasField) {
      const f = fields.get(prevWasField);
      f.value = `${f.value} ${line.replace(/^>\s?/, '').trim()}`.trim();
      continue;
    }
    // Free-standing blockquote prose — allowed, attaches to nothing (an owed item's form refuses it).
    loose.push(i);
  }
  if (i === bqStart) {
    fail(bqStart + 1, 'H1 must be followed by the metadata blockquote (`> **Status:** …`)');
    return null;
  }

  // Status: required, first field of the blockquote, bare enum token.
  const status = fields.get('Status');
  if (!status) {
    fail(bqStart + 1, `missing \`> **Status:** <${corpus.statusEnum.join('|')}>\``);
  } else {
    if (status.line !== bqStart + 1) {
      fail(status.line, 'Status must be the first line of the metadata blockquote');
    }
    if (!corpus.statusEnum.includes(status.value)) {
      fail(
        status.line,
        `Status must be exactly one of ${corpus.statusEnum.join(' | ')} (got \`${status.value}\`); ` +
          'move trailing prose to another field or the body',
      );
    }
  }

  const doc = {
    corpus: corpusName,
    file,
    rel,
    id: idFromName,
    title: title.trim(),
    status: status?.value ?? null,
    date: fields.get('Date')?.value ?? null,
    fields,
    bqStart,
    bqEnd: i, // the first line after the blockquote (0-based)
    loose,
    // Retained for the issue mirror: the doc's full text IS the issue body, so
    // the item reads on GitHub without a round trip to the repo.
    text,
  };
  corpus.validate?.(doc, fields, (line, msg) => findings.push({ rel, line, msg }));
  return doc;
}

// --- corpus loading ---------------------------------------------------------

async function loadCorpus(corpusName, findings) {
  const corpus = CORPORA[corpusName];
  const dirAbs = path.join(REPO_ROOT, corpus.dir);
  const entries = await readdir(dirAbs, { withFileTypes: true });
  // Top-level regular NNNN-*.md files only: README.md is the index, and
  // digit-prefixed *directories* (0013-evidence/, 0023-evidence/) hold
  // non-tracked material. An owed dir takes every digit-prefixed file, so a
  // misnumbered one (`1000-…`, `099-…`) is refused by parseDoc rather than
  // skipped. Sorted by number, then bytes: an owed dir's `100-…` follows `99-…`
  // (a byte sort puts it before `11-…`), and `triage` prints this order.
  const fileRe = corpus.fileFilter ?? /^\d{4}-.+\.md$/;
  const files = entries
    .filter((e) => e.isFile() && fileRe.test(e.name))
    .map((e) => e.name)
    .sort((a, b) => parseInt(a, 10) - parseInt(b, 10) || (a < b ? -1 : a > b ? 1 : 0));

  const docs = [];
  const byId = new Map();
  for (const file of files) {
    const text = await readFile(path.join(dirAbs, file), 'utf8');
    const doc = parseDoc(corpusName, file, text, findings);
    if (!doc) continue;
    const clash = byId.get(doc.id);
    if (clash) {
      findings.push({
        rel: doc.rel,
        line: 0,
        msg: `duplicate ID ${doc.id} (also ${clash.file}) — IDs are append-only and unique`,
      });
    } else {
      byId.set(doc.id, doc);
    }
    docs.push(doc);
  }
  return docs;
}

// --- index generation -------------------------------------------------------

function renderIndex(corpusName, docs) {
  const corpus = CORPORA[corpusName];
  const byNumber = new Map();
  for (const doc of docs) { // loadCorpus's order: by number, then bytes, the same on every machine
    const n = Number(doc.id);
    byNumber.set(n, [...(byNumber.get(n) ?? []), doc]); // a duplicate ID is a lint finding; keep both
  }
  const newest = Math.max(0, ...byNumber.keys());
  const grid = corpus.slotGrid ?? INDEX_SLOT_GRID;
  const margin = corpus.slotMargin ?? INDEX_SLOT_MARGIN;
  const ceiling = Math.min(corpus.maxId ?? Infinity, (Math.floor((newest + margin) / grid) + 1) * grid);
  const lines = [];
  for (let n = Math.min(1, ...byNumber.keys()); n <= ceiling; n++) {
    const filed = byNumber.get(n);
    if (filed) lines.push(...filed.map((d) => corpus.indexEntry(d)));
    else lines.push(`<!-- ${corpus.slot(String(n).padStart(corpus.idWidth ?? 4, '0'))}: unfiled -->`);
  }
  return [INDEX_BEGIN, ...lines, INDEX_END].join('\n\n');
}

function spliceIndex(readmeText, rendered) {
  const begin = readmeText.indexOf(INDEX_BEGIN);
  const end = readmeText.indexOf(INDEX_END);
  if (begin === -1 || end === -1 || end < begin) return null;
  return readmeText.slice(0, begin) + rendered + readmeText.slice(end + INDEX_END.length);
}

async function checkOrWriteIndex(corpusName, docs, { write }, findings) {
  const corpus = CORPORA[corpusName];
  const readmeRel = `${corpus.dir}/README.md`;
  const readmeAbs = path.join(REPO_ROOT, readmeRel);
  const current = await readFile(readmeAbs, 'utf8');
  const rendered = renderIndex(corpusName, docs);
  const next = spliceIndex(current, rendered);
  if (next === null) {
    findings.push({
      rel: readmeRel,
      line: 0,
      msg: `missing ${INDEX_BEGIN} / ${INDEX_END} markers around the index`,
    });
    return false;
  }
  if (next === current) return false;
  if (write) {
    await writeFile(readmeAbs, next);
    return true;
  }
  findings.push({
    rel: readmeRel,
    line: 0,
    msg: 'generated index region is stale — run `node tools/tracker/tracker.mjs index` and commit the result',
  });
  return false;
}

// --- GitHub mirror (sync) ---------------------------------------------------

// Issue identity is this marker, never the title or labels: IDs come from
// filenames, so slug renames don't orphan issues, and humans can't make an
// issue invisible to the reconciler by stripping labels.
const MARKER_RE = /<!-- proxenos-tracker:v1 id=([a-z]+\/\d{4}) -->/;
const REVERT_NOTE_MARKER = '<!-- proxenos-tracker:revert-note -->';
// The reconciler owns exactly these label namespaces; labels outside them
// (e.g. `good first issue`) are the humans' and are never touched.
const MANAGED_LABEL_RE = /^(tracker|status|kind|severity):/;

const LABEL_STYLE = {
  'tracker:adr': {
    color: '1d76db',
    description: 'Mirrors docs/decisions/ — the doc is the source of truth (ADR 0025)',
  },
  'tracker:future': {
    color: '5319e7',
    description: 'Mirrors docs/future/ — the doc is the source of truth (ADR 0025)',
  },
  'tracker:orphaned': {
    color: 'b60205',
    description: 'Tracker-labeled issue with no matching doc — needs operator attention',
  },
};
const STATUS_COLORS = {
  draft: 'd4c5f9',
  proposed: 'fbca04',
  accepted: '0e8a16',
  superseded: 'd93f0b',
  deprecated: 'e4e669',
  open: 'fbca04',
  resolved: '0e8a16',
  declined: 'd93f0b',
};

function labelStyle(name) {
  if (LABEL_STYLE[name]) return LABEL_STYLE[name];
  const status = name.match(/^status:(.+)$/)?.[1];
  if (status) {
    return { color: STATUS_COLORS[status] ?? 'ededed', description: `Doc header Status: ${status}` };
  }
  const kind = name.match(/^kind:(.+)$/)?.[1];
  if (kind) return { color: 'c5def5', description: `Doc header Kind: ${kind}` };
  const sev = name.match(/^severity:(.+)$/)?.[1];
  if (sev) return { color: 'f9d0c4', description: `Doc header Severity: ${sev}` };
  return { color: 'ededed', description: '' };
}

// GitHub caps issue bodies at 65536 chars; stay clear of the ceiling and point
// at the doc for the (currently hypothetical — the largest note is ~25 KB)
// overflow case rather than truncating mid-sentence with no signpost.
const MAX_BODY = 60000;

// A doc's relative links resolve against its directory in the repo, which is
// meaningless inside an issue body — rewrite them to absolute blob URLs so the
// mirrored text stays navigable on the issue page.
function absolutizeLinks(md, doc, repo) {
  const docDir = path.posix.dirname(doc.rel);
  return md.replace(/\]\(([^)\s]+)((?:\s+"[^"]*")?)\)/g, (whole, target, title) => {
    if (/^(?:[a-z][a-z0-9+.-]*:|\/\/|#)/i.test(target)) return whole; // absolute, protocol-relative, anchor
    const [pathPart, anchor] = target.split(/(#.*)$/, 2);
    if (!pathPart) return whole;
    const resolved = path.posix.normalize(path.posix.join(docDir, pathPart));
    const kind = pathPart.endsWith('/') ? 'tree' : 'blob';
    return `](https://github.com/${repo}/${kind}/main/${resolved}${anchor ?? ''}${title})`;
  });
}

function issueBody(doc, repo) {
  const docUrl = `https://github.com/${repo}/blob/main/${doc.rel}`;
  // The H1 is dropped: the issue title already carries it.
  const withoutH1 = doc.text.replace(/^\s*#[^\n]*\n+/, '');
  let content = absolutizeLinks(withoutH1, doc, repo).trimEnd();
  const header = [
    `<!-- proxenos-tracker:v1 id=${doc.corpus}/${doc.id} -->`,
    '',
    `**Source of truth:** [\`${doc.rel}\`](${docUrl}) — this issue mirrors the doc (ADR 0025).`,
    "Manual edits here, including open/close, are reverted; to change the state, open a PR editing the doc's `Status:` line.",
    'Comments and 👍 reactions are the human space — use them freely.',
    '',
    '---',
    '',
    '',
  ].join('\n');
  const footer = `\n\n---\n\n_Mirrored from [\`${doc.rel}\`](${docUrl}) by [\`tools/tracker\`](https://github.com/${repo}/blob/main/tools/tracker/README.md)._`;
  const room = MAX_BODY - header.length - footer.length;
  if (content.length > room) {
    content = `${content.slice(0, room - 100).trimEnd()}\n\n…truncated — [read the rest in the doc](${docUrl}).`;
  }
  return header + content + footer;
}

// GitHub returns bodies with CRLF regardless of what was POSTed — comparing
// without normalizing would make every issue "drift" on every run.
function normalizeBody(s) {
  return (s ?? '').replaceAll('\r\n', '\n').trim();
}

let cachedToken = null;
async function ghAuthToken() {
  if (cachedToken) return cachedToken;
  cachedToken = process.env.GH_TOKEN || process.env.GITHUB_TOKEN || null;
  if (!cachedToken) {
    // Local runs ride the operator's gh login.
    const { execFile } = await import('node:child_process');
    cachedToken = await new Promise((resolve, reject) => {
      execFile('gh', ['auth', 'token'], (err, stdout) => {
        if (err) reject(new Error('no GH_TOKEN/GITHUB_TOKEN in the env and `gh auth token` failed'));
        else resolve(stdout.trim());
      });
    });
  }
  return cachedToken;
}

// Content writes are spaced ~1s apart (GitHub's secondary content-creation
// limits trip on tight bursts) and retried once on 403/429 honoring
// Retry-After. Reads are unthrottled.
const WRITE_SPACING_MS = 1000;
let lastWriteAt = 0;

async function ghApi(method, apiPath, body) {
  const isWrite = method !== 'GET';
  if (isWrite) {
    const wait = lastWriteAt + WRITE_SPACING_MS - Date.now();
    if (wait > 0) await new Promise((r) => setTimeout(r, wait));
  }
  for (let attempt = 0; ; attempt++) {
    const res = await fetch(`https://api.github.com${apiPath}`, {
      method,
      headers: {
        authorization: `Bearer ${await ghAuthToken()}`,
        accept: 'application/vnd.github+json',
        'x-github-api-version': '2022-11-28',
        ...(body ? { 'content-type': 'application/json' } : {}),
      },
      body: body ? JSON.stringify(body) : undefined,
    });
    if (isWrite) lastWriteAt = Date.now();
    if ((res.status === 403 || res.status === 429) && attempt === 0) {
      const after = Number(res.headers.get('retry-after')) || 60;
      console.error(`  rate-limited (${res.status}) on ${method} ${apiPath} — retrying once in ${after}s`);
      await new Promise((r) => setTimeout(r, after * 1000));
      continue;
    }
    const text = await res.text();
    let json = null;
    try {
      json = text ? JSON.parse(text) : null;
    } catch {
      /* non-JSON error body — surfaced via status below */
    }
    if (!res.ok) {
      const err = new Error(`${method} ${apiPath} → HTTP ${res.status}: ${json?.message ?? text.slice(0, 200)}`);
      err.status = res.status;
      throw err;
    }
    return json;
  }
}

async function ghPaginate(apiPath) {
  const sep = apiPath.includes('?') ? '&' : '?';
  const out = [];
  for (let page = 1; ; page++) {
    const batch = await ghApi('GET', `${apiPath}${sep}per_page=100&page=${page}`);
    out.push(...batch);
    if (batch.length < 100) return out;
  }
}

async function repoSlug() {
  if (process.env.GITHUB_REPOSITORY) return process.env.GITHUB_REPOSITORY;
  const { execFile } = await import('node:child_process');
  const url = await new Promise((resolve, reject) => {
    execFile('git', ['remote', 'get-url', 'origin'], { cwd: REPO_ROOT }, (err, stdout) => {
      if (err) reject(err);
      else resolve(stdout.trim());
    });
  });
  const m = url.match(/github\.com[:/]([^/]+\/[^/\s]+?)(\.git)?$/);
  if (!m) throw new Error(`cannot derive owner/repo from origin remote: ${url}`);
  return m[1];
}

async function postRevertNote(repo, issue, want) {
  let comments = [];
  try {
    comments = await ghPaginate(`/repos/${repo}/issues/${issue.number}/comments`);
  } catch {
    /* comment listing failed — post anyway */
  }
  // One note per disagreement, ever: a human re-closing daily must not
  // accumulate a comment per cron tick.
  if (comments.at(-1)?.body?.includes(REVERT_NOTE_MARKER)) return;
  const body = [
    REVERT_NOTE_MARKER,
    `This issue mirrors \`${want.doc.rel}\`, which is the source of truth (ADR 0025) — the tracker has restored the doc-derived state (**${want.state}**).`,
    "To change the state, open a PR editing the doc's `Status:` line. Comments and reactions here are always welcome.",
  ].join('\n\n');
  try {
    await ghApi('POST', `/repos/${repo}/issues/${issue.number}/comments`, { body });
  } catch (e) {
    if (e.status === 403) console.error(`  #${issue.number}: locked — state reverted, note skipped`);
    else throw e;
  }
}

async function cmdSync({ dryRun, expectClean }) {
  // Lint is a hard precondition: on any schema/duplicate-ID failure the sync
  // exits nonzero with ZERO API writes (a duplicate ID on main must surface as
  // a red tracker.yml run, never as issue flapping).
  //
  // Only a corpus with an `issue` spec is mirrored. The phase-owed corpora have
  // none, so an untriaged deferral never becomes a public issue; only its
  // promotion to docs/future/ does (pinned by sync.test.mjs).
  const findings = [];
  const docs = [];
  const mirrored = [...SCOPES, ...(await discoverOwed(findings))].filter((name) => CORPORA[name].issue);
  for (const scope of mirrored) {
    const loaded = await loadCorpus(scope, findings);
    await checkOrWriteIndex(scope, loaded, { write: false }, findings);
    docs.push(...loaded);
  }
  if (findings.length > 0) {
    report(findings);
    console.error('\ntracker sync: refusing to reconcile with schema findings above (zero API writes)');
    process.exit(1);
  }

  const repo = await repoSlug();
  const desired = new Map(
    docs.map((doc) => {
      const spec = CORPORA[doc.corpus].issue(doc);
      return [`${doc.corpus}/${doc.id}`, { doc, ...spec, body: issueBody(doc, repo) }];
    }),
  );

  // One unfiltered list drives everything: the issues API returns PRs too
  // (filtered — a mislabeled PR must never be PATCHed), and label-filtered
  // listing would let a stripped label cause duplicate creation.
  const scan = async () => {
    const live = (await ghPaginate(`/repos/${repo}/issues?state=all`)).filter((i) => !i.pull_request);
    const byMarker = new Map();
    const orphans = [];
    for (const issue of live) {
      const marker = (issue.body ?? '').match(MARKER_RE);
      if (marker) {
        const id = marker[1];
        if (!mirrored.includes(id.split('/')[0])) continue; // out-of-scope corpus: leave alone
        const prev = byMarker.get(id);
        if (!prev) {
          byMarker.set(id, issue);
        } else {
          // Pathological duplicate markers: lowest issue number is canonical,
          // the other is flagged — never flap between them.
          const [canon, dup] = prev.number < issue.number ? [prev, issue] : [issue, prev];
          byMarker.set(id, canon);
          orphans.push({ issue: dup, reason: `duplicate marker ${id} (canonical: #${canon.number})` });
        }
      } else if (issue.labels.some((l) => MANAGED_LABEL_RE.test(l.name) && l.name.startsWith('tracker:'))) {
        orphans.push({ issue, reason: 'tracker-labeled but no parseable marker in the body' });
      }
    }
    for (const [id, issue] of byMarker) {
      if (!desired.has(id)) orphans.push({ issue, reason: `no doc for ${id} (deleted or renumbered?)` });
    }
    return { live, byMarker, orphans };
  };

  let { live, byMarker, orphans } = await scan();
  // The issues list lags its own writes: right after a bulk backfill it can
  // omit just-created issues, which reads as "missing" and would double-create
  // on the next run. Never conclude an issue is absent from a single read —
  // re-scan once before planning any create. (Found live: the 0.20.0 backfill's
  // self-check planned two phantom creates for issues that already existed.)
  if ([...desired.keys()].some((id) => !byMarker.has(id))) {
    await new Promise((r) => setTimeout(r, 5000));
    ({ live, byMarker, orphans } = await scan());
  }

  const actions = [];

  // Labels first, so creates can carry them.
  const wantedLabels = new Set([...desired.values()].flatMap((w) => w.labels));
  if (orphans.length > 0) wantedLabels.add('tracker:orphaned');
  const existingLabels = new Set((await ghPaginate(`/repos/${repo}/labels`)).map((l) => l.name));
  for (const name of wantedLabels) {
    if (existingLabels.has(name)) continue;
    actions.push({
      describe: `create label ${name}`,
      apply: async () => {
        try {
          await ghApi('POST', `/repos/${repo}/labels`, { name, ...labelStyle(name) });
        } catch (e) {
          if (e.status !== 422) throw e; // 422 = already exists (race) — fine
        }
      },
    });
  }

  for (const [id, want] of desired) {
    const have = byMarker.get(id);
    if (!have) {
      const born = want.state === 'closed' ? ` [born-closed: ${want.stateReason}]` : '';
      actions.push({
        describe: `create ${id} — "${want.title}"${born}`,
        apply: async () => {
          // Labels ride the create payload — a crash between create and a
          // separate label call would strand an unlabeled issue.
          const created = await ghApi('POST', `/repos/${repo}/issues`, {
            title: want.title,
            body: want.body,
            labels: want.labels,
          });
          if (want.state === 'closed') {
            await ghApi('PATCH', `/repos/${repo}/issues/${created.number}`, {
              state: 'closed',
              state_reason: want.stateReason,
            });
          }
        },
      });
      continue;
    }

    const patch = {};
    if (have.title !== want.title) patch.title = want.title;
    if (normalizeBody(have.body) !== normalizeBody(want.body)) patch.body = want.body;
    const haveManaged = have.labels.map((l) => l.name).filter((n) => MANAGED_LABEL_RE.test(n)).sort();
    const wantManaged = [...want.labels].sort();
    if (JSON.stringify(haveManaged) !== JSON.stringify(wantManaged)) {
      const foreign = have.labels.map((l) => l.name).filter((n) => !MANAGED_LABEL_RE.test(n));
      patch.labels = [...foreign, ...want.labels];
    }
    // state_reason is part of the diff (completed vs not-planned drift must be
    // visible); open issues compare equal regardless of reason ('reopened').
    const stateEq =
      have.state === want.state && (want.state === 'open' || have.state_reason === want.stateReason);
    const contentEq = !patch.title && !patch.body && !patch.labels;
    if (!stateEq) {
      patch.state = want.state;
      patch.state_reason = want.state === 'closed' ? want.stateReason : 'reopened';
    }
    if (Object.keys(patch).length === 0) continue;

    // Doc-driven changes always alter the rendered body (it embeds Status);
    // a state-only diff therefore means a manual edit on the GitHub side.
    const manualDrift = !stateEq && contentEq;
    const supersededBy = want.doc.fields.get('Superseded-by');
    actions.push({
      describe:
        `patch #${have.number} (${id}): ${Object.keys(patch).join(', ')}` +
        (manualDrift ? ' — manual state drift: revert + note' : ''),
      apply: async () => {
        await ghApi('PATCH', `/repos/${repo}/issues/${have.number}`, patch);
        if (manualDrift) {
          await postRevertNote(repo, have, want);
        } else if (!stateEq && want.stateReason === 'not_planned' && supersededBy) {
          await ghApi('POST', `/repos/${repo}/issues/${have.number}/comments`, {
            body: `Superseded by ${supersededBy.value} — see the doc for the successor.`,
          }).catch(() => {});
        }
      },
    });
  }

  for (const { issue, reason } of orphans) {
    if (issue.labels.some((l) => l.name === 'tracker:orphaned')) continue; // already flagged
    actions.push({
      describe: `orphan #${issue.number}: ${reason}`,
      apply: async () => {
        await ghApi('POST', `/repos/${repo}/issues/${issue.number}/labels`, {
          labels: ['tracker:orphaned'],
        });
        await ghApi('POST', `/repos/${repo}/issues/${issue.number}/comments`, {
          body: `${REVERT_NOTE_MARKER}\n\nFlagged by the tracker: ${reason}. Left untouched otherwise — operator attention needed.`,
        }).catch(() => {});
      },
    });
  }

  if (actions.length === 0) {
    console.log(
      `tracker sync: in sync (${desired.size} docs, ${live.length} issues examined) — zero writes`,
    );
    return;
  }
  console.log(`tracker sync${dryRun ? ' (dry-run)' : ''}: ${actions.length} action(s)`);
  for (const a of actions) console.log(`  ${a.describe}`);
  if (dryRun) {
    if (expectClean) {
      console.error('tracker sync: --expect-clean, but the diff is nonzero — sync is not idempotent');
      process.exit(1);
    }
    return;
  }
  for (const a of actions) await a.apply();
  console.log('tracker sync: applied');
}

// --- citation lint (cite) ----------------------------------------------------
//
// A doc citation is a claim about the tree. When a normative doc says a property
// is "pinned by `foo_bar`", the reader stops looking — so a renamed or deleted
// test turns the sentence into unpinned prose with no diff and no red anywhere.
// Three checks, all over the NORMATIVE corpus only (a PRD is a dated record):
//
//   resolution   a backticked lower_snake ident in a citation clause must
//                resolve — the #[test] index first, then any code symbol.
//   containment  where a bullet cites an in-repo .sh enforcer, every token the
//                bullet names must appear literally in that script. A grep-based
//                assertion that never greps for its own token prints PASS
//                forever (byzantion/10 audit, P23).
//   constants    a doc-cited `CONST = N` must equal the Rust const or proto
//                enum of that name.
//
// It never REQUIRES a citation, and it cannot tell a real pin from a test that
// pins the wrong shape. Grammar + scope rationale in tools/tracker/README.md.

const CITE_SCOPE = ['CLAUDE.md', '.claude/rules', 'docs/architecture', 'docs/decisions'];
// The rulings ledger's entries are immutable (its rule 3), so a later rename of a name one
// cites could never be fixed there: it is a dated record, like the PRDs outside this scope
// (operator ruling rr-rulings-ledger-30). Its pending fragments are the same entries before
// the fold (rr-process-12).
const CITE_EXCLUDE = new Set(['docs/decisions/rulings.md']);

// CLAUDE.md is loaded into every agent session, so its checklist has a shape,
// not a byte budget (a budget fails whoever touches the file last): a closed
// set of cross-cutting H3s — subtree headlines go in .claude/rules/ — and
// headline-sized bullets.
const CLAUDE_MD_CHECKLIST_H3 = ['Audit & identity', 'Capabilities', 'Credentials', 'Sandboxing', 'Backends, pools & recipes', 'Routing & inference endpoint'];
const CLAUDE_MD_BULLET_MAX_LINES = 4; // measured 2026-09-16: mode 3, p95 4 — a 5+-line bullet is two rules

// The code index is DERIVED, not curated: every tracked non-markdown text file,
// per `git ls-files`. That inherits .gitignore (no target/, no node_modules/),
// needs no root list and no extension allow-list, picks up a new crate the day
// it lands, and — because untracked files are invisible to it — a citation can
// never be satisfied by a scratch file lying around the working tree.
//
// The ONE curated list left is this deny-list, and it is a policy, not a path
// inventory: an invariant pinned to a throwaway or a vendored upstream test
// silently unpins on a spike cleanup or a vendor bump, so citing one must FAIL.
// Vendored code still contributes SYMBOLS (invariants legitimately name
// vendored knobs) — it is only excluded from the #[test] index.
const CITE_TEST_DENY = ['spikes/', 'third_party/'];

// Append-only. Not adversary-proof ("checked by" evades it) — this is a
// regression bar on the citation shapes the house style already uses.
const CITE_VERBS = /\b([Pp]inned|[Tt]ripwired|[Aa]sserted|[Gg]uarded|[Ee]nforced|[Pp]roven|[Cc]overed)\s+(?:by|in)\b/g;

const IDENT_RE = /^[a-z][a-z0-9]*(?:_[a-z0-9]+)+$/;
const TEST_FN_RE =
  /#\[(?:tokio::)?test(?:\([^)]*\))?\]\s*(?:#\[[^\]]*\]\s*)*(?:pub\s+)?(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)/g;

async function walkFiles(rel, exts) {
  const out = [];
  const abs = path.join(REPO_ROOT, rel);
  let entries;
  try {
    entries = await readdir(abs, { withFileTypes: true });
  } catch {
    return out; // a missing root is an empty index, never an error (ee/ may be absent)
  }
  for (const e of entries) {
    if (e.name === 'target' || e.name === 'node_modules' || e.name === '.git') continue;
    const child = path.join(rel, e.name);
    if (e.isDirectory()) out.push(...(await walkFiles(child, exts)));
    else if (exts.some((x) => e.name.endsWith(x))) out.push(child);
  }
  return out;
}

const RUST_CONST_RE =
  /\b(?:const|static)\s+([A-Z][A-Z0-9_]*)\s*:\s*[^=;]+=\s*(0[xX][0-9a-fA-F_]+|[0-9][0-9_]*)(?:[iu](?:8|16|32|64|128|size))?\s*;/g;
const PROTO_ENUM_RE = /\b([A-Z][A-Z0-9_]*)\s*=\s*([0-9]+)\s*;/g;

/// One `git ls-files`, one read per file, every index built in that single pass:
/// #[test] names, whole-word symbols, constant values, and the retained text the
/// containment arm greps. Constants are indexed rather than looked up per
/// citation — a per-constant scan is O(citations x files).
async function buildCodeIndex() {
  const tests = new Set();
  const symbols = new Set();
  const consts = new Map(); // NAME -> { rel, value }
  const sources = new Map(); // rel -> text, for the containment arm
  const testable = (rel) => rel.endsWith('.rs') && !CITE_TEST_DENY.some((d) => rel.startsWith(d));

  const tracked = execFileSync('git', ['ls-files', '-z'], {
    cwd: REPO_ROOT,
    maxBuffer: 64 * 1024 * 1024,
  })
    .toString()
    .split('\0')
    .filter(Boolean);

  for (const rel of tracked) {
    if (rel.endsWith('.md')) continue;
    let text;
    try {
      text = await readFile(path.join(REPO_ROOT, rel), 'utf8');
    } catch {
      continue; // unreadable or gone (a stale index entry)
    }
    if (text.includes('\u0000')) continue; // binary
    sources.set(rel, text);
    // the file's own basename is a citable symbol (`sandbox_e2e`, `neutrality_table`)
    symbols.add(path.basename(rel).replace(/\.[^.]+$/, ''));
    for (const m of text.matchAll(/[A-Za-z_][A-Za-z0-9_]*/g)) symbols.add(m[0]);
    if (testable(rel)) for (const m of text.matchAll(TEST_FN_RE)) tests.add(m[1]);
    // A computed initializer (`24 * 3600`) does not match RUST_CONST_RE, so the
    // name never enters the index and its doc citation is skipped, not compared.
    const re = rel.endsWith('.proto') ? PROTO_ENUM_RE : RUST_CONST_RE;
    if (rel.endsWith('.rs') || rel.endsWith('.proto')) {
      for (const m of text.matchAll(re)) {
        if (!consts.has(m[1])) consts.set(m[1], { rel, value: parseNum(m[2]) });
      }
    }
  }
  return { tests, symbols, consts, sources };
}

/// Blank out FENCED code blocks, preserving line count so line numbers survive
/// (CLAUDE.md's gate fence otherwise yields a phantom "covered by" site). Only
/// fences — a 4-space indent inside a list is a continuation, not a code block,
/// and blanking those eats the nested sub-bullets where most tokens live.
function stripFences(text) {
  let fenced = false;
  return text
    .split('\n')
    .map((line) => {
      if (/^\s*(```|~~~)/.test(line)) {
        fenced = !fenced;
        return '';
      }
      return fenced ? '' : line;
    })
    .join('\n');
}

/// The citation clause: from the end of the verb, up to 600 chars, stopping at a
/// blank line, a new bullet/heading/table row, or an unquoted `;` / sentence end.
/// Backtick spans never terminate, so `foo.rs` and `v1.0` are safe.
function citationClause(text, from) {
  const slice = text.slice(from, from + 600);
  let out = '';
  let inTick = false;
  let i = 0;
  while (i < slice.length) {
    const ch = slice[i];
    if (ch === '`') {
      inTick = !inTick;
      out += ch;
      i += 1;
      continue;
    }
    if (ch === '\n') {
      const nl = slice.indexOf('\n', i + 1);
      const next = slice.slice(i + 1, nl === -1 ? slice.length : nl).trimStart();
      if (next === '') break;
      if (!inTick && (/^[-*+]\s/.test(next) || /^#{1,6}\s/.test(next) || next.startsWith('|'))) break;
      out += '\n';
      i += 1;
      continue;
    }
    if (!inTick) {
      if (ch === ';') break;
      if (ch === '.' && /^\s+[A-Z*(]/.test(slice.slice(i + 1))) break;
    }
    out += ch;
    i += 1;
  }
  return out;
}

function backtickSpans(clause) {
  return [...clause.matchAll(/`([^`\n]+)`/g)].map((m) => m[1]);
}

function lineOf(text, index) {
  let line = 1;
  for (let i = 0; i < index; i += 1) if (text[i] === '\n') line += 1;
  return line;
}

/// The whole top-level bullet containing `index` — backward to the nearest
/// column-0 `- ` lead, forward to the next one. Continuation lines are indented,
/// so this is the real bullet boundary in both invariants.md (`- **Rule.** …`)
/// and CLAUDE.md (`- Plain text …`); anchoring on `- **` swallows whole sections.
function enclosingBullet(text, index) {
  const before = text.lastIndexOf('\n- ', index);
  const start = before === -1 ? 0 : before + 1;
  const after = text.indexOf('\n- ', index);
  return text.slice(start, after === -1 ? text.length : after);
}

// CamelCase, an underscore-joined identifier (SCREAMING_SNAKE *and* mixed-case
// build settings like `INFOPLIST_KEY_NSAppTransportSecurity*` — a strict
// `_[A-Z0-9]+` tail cannot match the very token this arm exists to catch), or a
// source-file basename. A trailing `*` is a doc glob and is stripped before the
// containment test.
const CONTAINMENT_TOKEN =
  /^(?:[A-Z][A-Za-z0-9]*[a-z][A-Za-z0-9]*|[A-Z][A-Za-z0-9]*(?:_[A-Za-z0-9]+)+\*?|[A-Za-z][A-Za-z0-9_]*\.(?:swift|rs))$/;

const DOC_CONST_RE = /`([A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+)\s*=\s*(0[xX][0-9a-fA-F_]+|[0-9][0-9_]*)\s*`/g;

function parseNum(s) {
  const t = s.replace(/_/g, '');
  return /^0[xX]/.test(t) ? Number.parseInt(t.slice(2), 16) : Number.parseInt(t, 10);
}

async function runCite(findings) {
  const { tests, symbols, consts, sources } = await buildCodeIndex();

  const docs = [];
  for (const entry of CITE_SCOPE) {
    if (entry.endsWith('.md')) docs.push(entry);
    // walkFiles joins with the platform separator; the exclusion is spelled with '/'.
    else {
      // A fragment is a direct child of pending/ (a nested path is refused by the fragment
      // lint); the directory's README is the format spec and stays in scope.
      docs.push(...(await walkFiles(entry, ['.md'])).map((rel) => rel.split(path.sep).join('/'))
        .filter((rel) => !CITE_EXCLUDE.has(rel) && !(path.posix.dirname(rel) === PENDING_DIR && rel !== `${PENDING_DIR}/README.md`)));
    }
  }

  const stats = { docs: docs.length, cited: 0, viaTest: 0, viaSymbol: 0, consts: 0, skipped: 0, enforcers: 0, tokens: 0 };

  for (const rel of docs) {
    const raw = await readFile(path.join(REPO_ROOT, rel), 'utf8');
    const text = stripFences(raw);

    CITE_VERBS.lastIndex = 0;
    for (const m of text.matchAll(CITE_VERBS)) {
      const from = m.index + m[0].length;
      const clause = citationClause(text, from);
      const line = lineOf(text, m.index);
      const spans = backtickSpans(clause);

      for (const span of spans) {
        if (!IDENT_RE.test(span)) continue; // types, paths, commands, consts, single words
        stats.cited += 1;
        if (tests.has(span)) {
          stats.viaTest += 1;
        } else if (symbols.has(span)) {
          stats.viaSymbol += 1;
        } else {
          findings.push({
            rel,
            line,
            msg:
              `citation \`${span}\` resolves to nothing.\n` +
              `    searched ${tests.size} #[test]/#[tokio::test] names, then every whole-word token and\n` +
              `    source-file basename across ${sources.size} git-tracked non-markdown files.\n` +
              `    ${CITE_TEST_DENY.join(' and ')} are excluded from the TEST index on purpose — never pin\n` +
              `    an invariant to a throwaway or a vendored upstream test.\n` +
              `    A normative doc that names its enforcement makes a reader stop looking. If the test\n` +
              `    was renamed, update the citation; if it was deleted, the invariant is now unenforced —\n` +
              `    say so in the text or write the test back. Do NOT delete the citation to make this green.`,
          });
        }
      }

      // containment: a cited in-repo .sh enforcer must contain the tokens its bullet names
      for (const span of spans) {
        const cand = span.replace(/^(?:node|bash|sh)\s+/, '').replace(/\s+\S+$/, '');
        if (!cand.endsWith('.sh') || !sources.has(cand)) continue;
        stats.enforcers += 1;
        const script = sources.get(cand);
        for (const tok of backtickSpans(enclosingBullet(text, m.index))) {
          if (!CONTAINMENT_TOKEN.test(tok)) continue;
          stats.tokens += 1;
          if (!script.includes(tok.replace(/\*$/, ''))) {
            findings.push({
              rel,
              line,
              msg:
                `\`${tok}\` is named in this bullet but does not appear in \`${cand}\`, which the same\n` +
                `    bullet cites as the enforcer.\n` +
                `    A grep-based check that never greps for the token the rule is about prints PASS\n` +
                `    forever (byzantion/10 audit, P23). Add the token to the script, or stop citing the\n` +
                `    script as the enforcer of this rule.`,
            });
          }
        }
      }
    }

    for (const m of text.matchAll(DOC_CONST_RE)) {
      const [, name, doc] = m;
      const found = consts.get(name);
      if (!found) {
        stats.skipped += 1; // env vars, build flags, non-literal initializers
        continue;
      }
      stats.consts += 1;
      const want = parseNum(doc);
      if (found.value !== want) {
        findings.push({
          rel,
          line: lineOf(text, m.index),
          msg:
            `\`${name} = ${doc}\` in the docs, but ${found.rel} declares ${name} = ${found.value}.\n` +
            `    Code is the source of truth. Update the doc citation in the same commit as the constant.`,
        });
      }
    }
  }

  return stats;
}

function citeSummary(s) {
  return (
    `${s.docs} docs — ${s.cited} citations: ${s.viaTest} tests, ${s.viaSymbol} symbols; ` +
    `${s.consts} constants matched, ${s.skipped} skipped; ${s.enforcers} script enforcer(s), ` +
    `${s.tokens} tokens contained`
  );
}

async function lintClaudeMdShape(findings) {
  const rel = 'CLAUDE.md';
  const lines = (await readFile(path.join(REPO_ROOT, rel), 'utf8')).split(/\r?\n/);
  let active = false;
  let found = false;
  let fence = null;
  let bullet = null; // { line, count, indent }
  let blank = false;
  const close = () => {
    if (bullet && bullet.count > CLAUDE_MD_BULLET_MAX_LINES) {
      findings.push({ rel, line: bullet.line,
        msg: `checklist bullet is ${bullet.count} lines (max ${CLAUDE_MD_BULLET_MAX_LINES}): split it, or move the clauses into docs/architecture/invariants.md` });
    }
    bullet = null;
  };
  for (let i = 0; i < lines.length; i += 1) {
    const l = lines[i];
    const marker = l.match(/^ *(\`{3,}|~{3,})(.*)$/);
    if (fence) {
      if (active && bullet && l.trim()) bullet.count += 1;
      if (marker && marker[1][0] === fence[0] && marker[1].length >= fence.length && !marker[2].trim()) fence = null;
      continue;
    }
    if (marker) {
      fence = marker[1];
      if (active && bullet) bullet.count += 1;
      continue;
    }
    const heading = l.match(/^ {0,3}(#{1,6})[ \t]+(.+?)\s*#*\s*$/);
    if (heading) {
      if (active) close();
      if (heading[1].length <= 2) {
        if (active) break;
        active = heading[1] === '##' && heading[2] === 'Normative invariants (checklist)';
        found ||= active;
      } else if (active && heading[1] === '###' && !CLAUDE_MD_CHECKLIST_H3.includes(heading[2])) {
        findings.push({ rel, line: i + 1,
          msg: `checklist H3 "${heading[2]}" is not in CLAUDE_MD_CHECKLIST_H3: new subsystem headlines go in .claude/rules/<subtree>.md; adding a checklist H3 is a deliberate edit of CLAUDE_MD_CHECKLIST_H3` });
      }
      blank = false;
      continue;
    }
    if (!active) continue;
    if (!l.trim()) { blank = true; continue; }
    const lead = l.match(/^( {0,3})[-*+][ \t]+/);
    if (lead && (!bullet || lead[1].length <= bullet.indent)) {
      close();
      bullet = { line: i + 1, count: 1, indent: lead[1].length };
    } else if (bullet) {
      // Lazy paragraph continuations need no indent. After a blank, only
      // indented content continues the list; nested content belongs to it too.
      if (blank && !/^\s/.test(l)) close();
      else bullet.count += 1;
    }
    blank = false;
  }
  close();
  if (!found) findings.push({ rel, line: 0, msg: 'no "## Normative invariants (checklist)" section' });
}

// --- commands ---------------------------------------------------------------

function report(findings) {
  for (const f of findings.sort((a, b) => a.rel.localeCompare(b.rel) || a.line - b.line)) {
    console.error(`${f.rel}${f.line ? `:${f.line}` : ''}: ${f.msg}`);
  }
}

// Every tracked corpus's schema and index, the owed dirs, and their close
// rules. Exported for owed.test.mjs, which imports a copy of this file placed
// in a throwaway repo (REPO_ROOT follows the file).
export async function lintCorpora(findings) {
  let total = 0;
  let futures = [];
  for (const scope of SCOPES) {
    const docs = await loadCorpus(scope, findings);
    total += docs.length;
    if (scope === 'future') futures = docs;
    await checkOrWriteIndex(scope, docs, { write: false }, findings);
  }
  const owed = await loadOwed(findings, { write: false });
  await lintOwedClose(owed, futures, findings);
  return { total, owed };
}

// An owed item's Filed date is the author date of the commit that files it (rr-filed-date-1).
// "Files" is the oldest commit that added the item's file, renames followed back (a renumber
// is not a filing), dated in the author's own offset (`%as`). This reads history, so it runs
// from `lint` alone: `index`, `sync` and `triage` load the same corpora on shallow checkouts
// (tracker.yml's sync) and never call it (rr-hook-lints-plan-1).

// One log over all of OWED_ROOT's history: Map(path -> { sha, date }) of each file's oldest
// add, carried across every rename, plus the set of paths tracked at HEAD. The index's own
// renames against HEAD (a staged `git mv`) are carried the same way, with the same -M
// detection, so a lint run before the commit says what one after it will
// (rr-hook-lints-plan-1). A rename made with plain `mv` and not staged reads as a new file.
// The history checks read this tree's own repository: git walks up from cwd, so a tree with no .git of its own
// under another work tree (a dotfiles home) would read that one's history. Throws, like the shallow check.
// The same directory by identity, not by spelling: a path in another letter case or a Windows short name
// is still this tree. A file system that reports no inode numbers (0 on some Windows network and virtual file
// systems) would make every directory one, so there the canonical paths are compared. stat: the tests' stub.
export function ownRepository(git, cwd, stat = statSync) {
  const top = git(['rev-parse', '--show-toplevel']).trim();
  const [a, b] = [stat(top, { bigint: true }), stat(cwd, { bigint: true })];
  const same = a.ino !== 0n && b.ino !== 0n ? a.dev === b.dev && a.ino === b.ino
    : realpathSync.native(top) === realpathSync.native(cwd);
  if (!same) throw new Error(`git reads the repository at ${top}, not this tree's own`);
}

export function readFilings(cwd = REPO_ROOT) {
  const git = gitIn(cwd);
  ownRepository(git, cwd);
  if (git(['rev-parse', '--is-shallow-repository']).trim() === 'true') {
    throw new Error('this clone is shallow (git fetch --unshallow)');
  }
  // --date-order, read reversed below: no commit is read before its parents, so an add is
  // read before the renames that carry it whatever the machines' clocks say (git's default
  // order does not promise that) (rr-hook-lints-plan-1). A known limit
  // (owed/release-readiness/t9/85): a path added on two lines of history takes the add the walk
  // reads first, after git's history simplification, which may not be the oldest by author date.
  const log = git(['log', '--date-order', '-M', '--diff-filter=AR', '--name-status', '--format=%x01%H%x09%as', '--', OWED_ROOT]);
  const filings = new Map();
  // One commit's (or the index's) entries. A rename drops its source, so a later add at a
  // renamed-away path is a filing of its own. Under -M git pairs a rename only between a path
  // the commit removes and one it adds, so one commit's sources and targets never overlap (a
  // content swap between two paths is two edits to git, not two renames).
  const step = (lines, at) => {
    for (const line of lines.filter(Boolean)) {
      const [status, from, to] = line.split('\t');
      if (status === 'A') {
        if (!filings.has(from)) filings.set(from, at);
      } else if (status.startsWith('R')) {
        // A second rename of a source already renamed away (the same renumber on another line
        // of history, a cherry-pick merged back) keeps the target's filing. A known limit
        // (owed/release-readiness/t9/85): deletes are not read, so a deleted item's path keeps its
        // entry, and a rename onto that path whose source has no filing takes the deleted item's.
        const carried = filings.get(from) ?? filings.get(to) ?? at;
        filings.delete(from);
        if (carried) filings.set(to, carried);
      }
    }
  };
  // Oldest first, so an add is seen before the renames that carry it.
  for (const rec of log.split('\x01').slice(1).reverse()) {
    const [head, ...lines] = rec.trim().split('\n');
    const [sha, date] = head.split('\t');
    step(lines, { sha, date });
  }
  // A staged rename carries a filing only when its source has one: the index is no commit.
  step(git(['diff', '--cached', '-M', '--name-status', '--diff-filter=R', 'HEAD', '--', OWED_ROOT]).split('\n'), null);
  const tracked = new Set(git(['ls-tree', '-r', '--name-only', 'HEAD', '--', OWED_ROOT]).split('\n').filter(Boolean));
  return { filings, tracked };
}

// The decision, apart from git: each owed doc's Filed date against its filing, or, for a file
// HEAD does not hold yet, against today's local date (the date a commit made today carries).
export function filedDateFindings(docs, { filings, tracked }, today) {
  const out = [];
  for (const doc of docs) {
    const filed = doc.fields.get('Filed');
    const date = filed?.value.match(/^(\d{4}-\d{2}-\d{2}) — /)?.[1];
    if (!date) continue; // the shape check in validate() reports it
    const at = filings.get(doc.rel);
    const fail = (msg) => out.push({ rel: doc.rel, line: filed.line, msg });
    if (at) {
      if (at.date !== date) {
        fail(`Filed ${date} is not the author date of the commit that files this item: ${at.sha.slice(0, 12)} on ${at.date} (rr-filed-date-1: the oldest commit that added the file, renames followed, in the author's own offset)`);
      }
    } else if (tracked.has(doc.rel)) {
      fail("no commit adds this item's file (a merge's own change is not a filing)");
    } else if (date !== today) {
      fail(`Filed ${date}, and this item is not committed yet: it is checked against today's local date, ${today}, the author date a commit made today carries`);
    }
  }
  return out;
}

function localDate(d = new Date()) {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

// No history (a shallow clone, no git, not a repository) is one finding: never a silent pass.
export function lintFiledDates(owed, findings, today = localDate()) {
  const docs = owed.flatMap((o) => o.docs);
  if (docs.length === 0) return;
  let read;
  try {
    read = readFilings();
  } catch (e) {
    const why = errorLine(e);
    findings.push({ rel: OWED_ROOT, line: 0, msg: `the Filed-date check needs this repository's full git history: ${why}` });
    return;
  }
  findings.push(...filedDateFindings(docs, read, today));
}

// Each Fixed close line of an item filed from OWED_FORM_SINCE, resolved in the tree of the last commit that
// changed the item, or in the working tree while the item is modified or untracked. Like the Filed check, it
// needs the full history: a shallow clone or a tree without git is one finding, never a pass.
export function lintCloseLines(owed, findings, cwd = REPO_ROOT) {
  const docs = owed.flatMap((o) => o.docs).filter((d) => {
    const filed = d.fields.get('Filed')?.value ?? '';
    return d.status === 'Fixed' && /^\d{4}-\d{2}-\d{2} — /.test(filed) && filed.slice(0, 10) >= OWED_FORM_SINCE
      && OWED_FATE.Fixed[1].test(d.fields.get('Fixed')?.value ?? '');
  });
  if (docs.length === 0) return;
  const git = gitIn(cwd);
  try {
    ownRepository(git, cwd);
    if (git(['rev-parse', '--is-shallow-repository']).trim() === 'true') throw new Error('this clone is shallow (git fetch --unshallow)');
  } catch (e) {
    const why = errorLine(e);
    findings.push({ rel: OWED_ROOT, line: 0, msg: `the close-line check needs this repository's full git history: ${why}` });
    return;
  }
  for (const d of docs) {
    const fixed = d.fields.get('Fixed');
    // A git error or an unreadable file is a finding on its item, never a crash that hides the other findings.
    try {
      // --no-optional-locks: a read-only check never takes index.lock or rewrites the index with a stat refresh
      const changed = git(['--no-optional-locks', 'status', '--porcelain', '--untracked-files=all', '--', d.rel]).trim() !== '';
      // --no-show-signature: a log.showSignature config would print the signature check before the hash
      const sha = changed ? '' : git(['log', '-1', '--no-show-signature', '--format=%H', '--', d.rel]).trim();
      const tree = sha ? commitTree(sha, cwd) : workingTree(cwd);
      for (const msg of closeLineFindings(fixed.value.slice(fixed.value.indexOf(') — ') + 4), tree)) {
        findings.push({ rel: d.rel, line: fixed.line, msg });
      }
    } catch (e) {
      const why = errorLine(e);
      findings.push({ rel: d.rel, line: fixed.line, msg: `the close line could not be checked: ${why}` });
    }
  }
}

async function cmdLint() {
  const findings = [];
  const { total, owed } = await lintCorpora(findings);
  lintFiledDates(owed, findings);
  lintCloseLines(owed, findings);
  const owedItems = owed.reduce((n, o) => n + o.docs.length, 0);
  const cite = await runCite(findings);
  await lintClaudeMdShape(findings);
  lintChangelog(REPO_ROOT, findings);
  await lintRulingsPrivacy(findings);
  lintRulingsFragments(REPO_ROOT, findings);
  // The shape, changelog, index, owed, sync, rulings and context-footprint fixtures ride this
  // command so the CI docs-tracker job runs them; output is shown only when
  // one fails.
  for (const [cmd, args] of [
    ['node', ['--test', 'tools/tracker/shape.test.mjs']],
    ['node', ['--test', 'tools/tracker/changelog.test.mjs']],
    ['node', ['--test', 'tools/tracker/index.test.mjs']],
    ['node', ['--test', 'tools/tracker/owed.test.mjs']],
    ['node', ['--test', 'tools/tracker/sync.test.mjs']],
    ['node', ['--test', 'tools/tracker/rulings.test.mjs', 'tools/release/rulings-fold.test.mjs']],
    ['python3', ['-B', '-m', 'unittest', 'discover', '-s', 'tools/context-footprint', '-p', 'test_*.py']],
  ]) {
    try {
      execFileSync(cmd, args, { cwd: REPO_ROOT, stdio: 'pipe' });
    } catch (e) {
      process.stderr.write(`${e.stdout ?? ''}${e.stderr ?? ''}`);
      findings.push({ rel: `${cmd} ${args.join(' ')}`, line: 0, msg: 'fixtures failed (output above)' });
    }
  }
  if (findings.length > 0) {
    report(findings);
    console.error(`\ntracker lint: ${findings.length} finding(s) across ${SCOPES.join(', ')}, owed, cite, claude-md shape, changelog, rulings privacy, rulings fragments`);
    process.exit(1);
  }
  console.log(`tracker lint: OK (${total} docs across ${SCOPES.join(', ')}; ${owedItems} owed item(s) in ${owed.length} phase dir(s))`);
  console.log(`tracker cite: OK (${citeSummary(cite)})`);
  console.log('tracker claude-md shape: OK');
  const fragments = (await readdir(path.join(REPO_ROOT, FRAGMENT_DIR)).catch(() => [])).filter((n) => n !== 'README.md');
  console.log(`tracker changelog: OK (${fragments.length} fragment(s) in ${FRAGMENT_DIR}/)`);
  console.log('tracker fixtures: OK (shape.test.mjs, changelog.test.mjs, index.test.mjs, owed.test.mjs, sync.test.mjs, rulings.test.mjs, rulings-fold.test.mjs, tools/context-footprint/test_*.py)');
}

async function cmdCite() {
  const findings = [];
  const stats = await runCite(findings);
  if (findings.length > 0) {
    report(findings);
    console.error(`\ntracker cite: ${findings.length} finding(s)`);
    process.exit(1);
  }
  console.log(`tracker cite: OK (${citeSummary(stats)})`);
}

async function cmdIndex() {
  const findings = [];
  for (const scope of SCOPES) {
    const docs = await loadCorpus(scope, findings);
    const wrote = await checkOrWriteIndex(scope, docs, { write: true }, findings);
    console.log(`${CORPORA[scope].dir}/README.md: ${wrote ? 'regenerated' : 'unchanged'}`);
  }
  for (const { name, readme, wrote } of await loadOwed(findings, { write: true })) {
    if (readme) console.log(`${CORPORA[name].dir}/README.md: ${wrote ? 'regenerated' : 'unchanged'}`);
  }
  if (findings.length > 0) {
    report(findings);
    console.error('\ntracker index: schema findings above — index written from parseable docs only');
    process.exit(1);
  }
}

// `owed new <track>/<phase> ...`: prints a new item's filled header and its empty sections, for the writer to
// fill and save at the printed path. The number stays NN until it is assigned; the H1 and the filename take it.
export function owedNewText(target, opts, today = localDate()) {
  const errs = [];
  const [track, phase, extra] = (target ?? '').split('/');
  if (!track || !phase || extra !== undefined || !OWED_SEGMENT_RE.test(track) || !owedPhaseRe(track).test(phase)) {
    errs.push('the target is <track>/phase-N, or release-readiness/tN');
  }
  const kinds = CORPORA.future.kindEnum;
  const sevs = CORPORA.future.severityEnum;
  const becauses = ['second-opinion', 'fix-optimization', 'cost', 'later-phase'];
  const title = (opts.title ?? '').trim();
  const source = (opts.source ?? '').trim();
  if (!title || /[\r\n]/.test(title)) errs.push('--title <one line> is required');
  if (!kinds.includes(opts.kind)) errs.push(`--kind is one of ${kinds.join(' | ')}`);
  if (opts.kind === 'defect' && !sevs.includes(opts.severity)) errs.push(`--kind defect needs --severity, one of ${sevs.join(' | ')}`);
  if (opts.severity !== undefined && !sevs.includes(opts.severity)) errs.push(`--severity is one of ${sevs.join(' | ')}`);
  if (!becauses.includes(opts.because)) errs.push(`--because is one of ${becauses.join(' | ')}`);
  if (!source || /[\r\n]/.test(source)) errs.push('--source <the round, PR or builder> is required');
  const nn = opts.nn ?? 'NN';
  if (opts.nn !== undefined && !new RegExp(`^${OWED_NUM}$`).test(opts.nn)) errs.push(`--nn is ${OWED_SHAPE} (2 digits, then 3 from 100)`);
  if (errs.length) return { errs };
  const slug = title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '') || 'item';
  const header = [
    `# owed/${track}/${phase}/${nn} — ${title}`,
    '',
    '> **Status:** Owed',
    `> **Kind:** ${opts.kind}`,
    ...(opts.severity !== undefined ? [`> **Severity:** ${opts.severity}`] : []),
    `> **Owed-because:** ${opts.because}`,
    `> **Filed:** ${today} — ${source}`,
  ];
  const body = OWED_SECTIONS.flatMap((n) => ['', `## ${n}`, '']);
  return { path: `${OWED_ROOT}/${track}/owed/${phase}/${nn}-${slug}.md`, text: `${[...header, ...body].join('\n')}\n` };
}

function cmdOwed(flags) {
  const [sub, target, ...rest] = flags;
  const opts = {};
  const names = { '--title': 'title', '--kind': 'kind', '--severity': 'severity', '--because': 'because', '--source': 'source', '--nn': 'nn' };
  let bad = sub !== 'new';
  for (let i = 0; i < rest.length; i += 2) {
    if (!names[rest[i]] || rest[i + 1] === undefined || rest[i + 1].startsWith('--')) bad = true;
    else opts[names[rest[i]]] = rest[i + 1];
  }
  const r = bad ? { errs: ['usage: owed new <track>/<phase> --title T --kind K [--severity S] --because B --source S [--nn NN]'] } : owedNewText(target, opts);
  if (r.errs) {
    for (const e of r.errs) console.error(`tracker owed new: ${e}`);
    process.exit(1);
  }
  console.error(`save as ${r.path}; fill \`## The gap\`, then fill or delete the two optional sections (each at most ${OWED_SECTION_MAX} nonblank lines)`);
  process.stdout.write(r.text);
}

// The close triage's table: every item of one owed dir with its fate, for the
// operator to rule on. Read-only; exits 1 on that dir's schema findings.
async function cmdTriage(target) {
  const findings = [];
  const name = `owed/${target ?? ''}`;
  const owed = (await loadOwed(findings, { write: false })).find((o) => o.name === name);
  if (!owed) {
    console.error(`tracker triage: no owed dir ${OWED_ROOT}/${(target ?? '<track>/<phase>').replace('/', '/owed/')}/ (usage: triage <track>/<phase>)`);
    process.exit(1);
  }
  const mine = findings.filter((f) => f.rel.startsWith(`${CORPORA[name].dir}/`));
  console.log(`${name} — Phase: ${owed.readme?.phase ?? '?'}${owed.readme?.closedAt ? ` (closed at ${owed.readme.closedAt})` : ''}`);
  const rows = owed.docs.map((d) => {
    const [field] = OWED_FATE[d.status] ?? [];
    return [d.id, d.status ?? '?', d.fields.get('Kind')?.value ?? '?', d.fields.get('Owed-because')?.value ?? '?', (field && d.fields.get(field)?.value) || '—', d.title];
  });
  const head = ['NN', 'Status', 'Kind', 'Owed-because', 'Fate', 'Title'];
  const widths = head.map((h, c) => Math.min(48, Math.max(h.length, ...rows.map((r) => r[c].length))));
  const cell = (v, c) => (c === head.length - 1 ? v : (v.length > widths[c] ? `${v.slice(0, widths[c] - 1)}…` : v.padEnd(widths[c])));
  for (const r of [head, ...rows]) console.log(`  ${r.map(cell).join('  ')}`);
  const untriaged = owed.docs.filter((d) => d.status === 'Owed').length;
  console.log(`\n${owed.docs.length} item(s); ${untriaged} still Owed (each needs a fate: Fixed | Follow-up | Accepted | Promoted)`);
  if (mine.length > 0) {
    report(mine);
    process.exit(1);
  }
}

// `Ruling: <id>` trailers (docs/decisions/rulings.md, rule 8). A commit that rests on a
// ruling names it in a trailer, and the PR carrying the change adds the ruling's row, so
// every trailer in a PR's range must be exactly one id with a summary-table row in the
// ledger at the range's head (operator ruling rr-rulings-ledger-1; the strict grammar and
// the head read are rr-rulings-ledger-9). The ledger is rulings.md plus every pending
// fragment under docs/decisions/pending/, read as one (rr-process-12). A line that starts `Ruling:` but that git does
// not parse as a trailer (in the body, or in a last paragraph mixed with prose) is refused
// too (rr-rulings-ledger-28): the commit-msg hook accepts it, and git's trailer read would
// never show it. History's few prose `Ruling:` lines sit outside every PR's range, so no
// value is skipped or grandfathered.
export { RULING_ID_RE };
const RULINGS_LEDGER = 'docs/decisions/rulings.md';

// The message's own shape, which needs no ledger: a line git did not read as a trailer, or a
// value that is not one ruling id. The commit-msg hook refuses the same two through
// `ruling-message` (its rule 6), so both word them alike. null when the shape is right.
export function rulingShapeFinding({ value, outside }) {
  const v = value.trim();
  if (outside) return `a \`Ruling:\` line outside the trailer block (git does not read it): Ruling: ${v}`;
  if (!RULING_ID_RE.test(v)) return `Ruling: ${v || '(empty)'} is not one ruling id (one id per trailer line)`;
  return null;
}

// entries: [{ sha, value, outside? }] in log order (`outside`: a `Ruling:` line git did not
// read as a trailer); ledgerText: the ledger at the range's head; fragmentTexts: its pending
// fragments there. Returns { findings, ids }.
export function checkRulingTrailers(entries, ledgerText, fragmentTexts = []) {
  // Rows come from each summary table alone (its header and separator, then every row up
  // to the first line that is not a table line), so an id-shaped first cell in any later
  // table never counts as a row.
  const rows = new Set([...ledgerIds(ledgerText), ...fragmentTexts.flatMap(fragmentIds)]);
  const findings = [];
  let ids = 0;
  for (const entry of entries) {
    const v = entry.value.trim();
    const shape = rulingShapeFinding(entry);
    if (shape) {
      findings.push(`${entry.sha.slice(0, 12)}: ${shape}`);
      continue;
    }
    const at = entry.sha.slice(0, 12);
    ids += 1;
    if (!rows.has(v)) {
      findings.push(`${at}: Ruling: ${v} has no row in ${RULINGS_LEDGER} or ${PENDING_DIR}/ (an entry rides the PR that carries the ruling)`);
    }
  }
  return { findings, ids };
}

// git's own trailer parser gives the trailers; the full message (%B) gives every line that
// starts `Ruling:` (spaces or tabs allowed before the colon), and each one git did not parse comes back marked `outside`. The key is kept (no `valueonly`): with it, a bare
// `Ruling:` trailer and no trailer at all print the same empty string, and the empty
// one would pass unchecked (rr-rulings-ledger-14). git matches the key case-insensitively,
// so the prefix is stripped the same way, and every value, empty ones included, goes to
// checkRulingTrailers.
export function readRulingTrailers(base, head, cwd = REPO_ROOT) {
  const out = execFileSync(
    'git',
    ['log', '--format=%H%x00%(trailers:key=Ruling,unfold,separator=%x1f)%x00%B%x01', `${base}..${head}`],
    { cwd, maxBuffer: 64 * 1024 * 1024 },
  ).toString();
  const entries = [];
  for (const rec of out.split('\x01')) {
    const [sha, trailers, body = ''] = rec.replace(/^\n/, '').split('\x00');
    if (!sha) continue;
    entries.push(...rulingEntries(sha, trailers ? trailers.split('\x1f') : [], body));
  }
  return entries;
}

// git also reads `Ruling : x` in the block (and prints it `Ruling: x`), so the strip and
// the line scan take the same spacing; a narrower strip would leave such a line
// matching no trailer and refuse a valid one (rr-rulings-ledger-34).
const stripRulingKey = (line) => line.replace(/^ruling[ \t]*:[ \t]?/i, '');

// One message: `trailers` are git's parsed `Ruling` trailers as it prints them (`Ruling: x`,
// unfolded), `body` the message's text. Returns the trailers' entries, then one `outside`
// entry for each column-0 `Ruling:` line no trailer accounts for. The one matcher: CI's range
// read above and the commit-msg hook's `ruling-message` both come here.
export function rulingEntries(sha, trailers, body) {
  const values = trailers.map(stripRulingKey);
  const entries = values.map((value) => ({ sha, value }));
  // Each parsed trailer accounts for one message line: the same value once trimmed
  // (git trims it), or its first line when `unfold` joined a folded one (an empty first
  // line when the value starts on the continuation line). Exact matches
  // are taken over every line first, so a prefix match never takes another line's
  // trailer (`rr-x-1` in the body above an `rr-x-12` trailer), and an empty line takes
  // only a trailer no other line could. A line left over sat outside the block.
  const unread = values.map((v) => v.trim());
  const lines = body.split('\n').filter((l) => /^ruling[ \t]*:/i.test(l)).map((l) => stripRulingKey(l).trim());
  const left = lines.map(() => true);
  for (const matches of [(u, v) => u === v, (u, v) => v !== '' && u.startsWith(v), (u, v) => v === '']) {
    lines.forEach((v, i) => {
      const j = left[i] ? unread.findIndex((u) => matches(u, v)) : -1;
      if (j >= 0) {
        unread.splice(j, 1);
        left[i] = false;
      }
    });
  }
  lines.forEach((v, i) => left[i] && entries.push({ sha, value: v, outside: true }));
  return entries;
}

// git's scissors line: git's trailer parser stops there, and an edited `commit -v` message is
// cut there; unless `-v` or `commit.verbose` is in effect, `-F` and `-m` keep what is
// below it.
export const SCISSORS_LINE = '# ------------------------ >8 ------------------------';

// The text above the scissors line, `#` lines dropped: what git's trailer parser reads
// (it skips `#` lines even where `-m` keeps them, so dropping them changes no verdict). The
// line scan does not use it: it reads the whole file.
export function hookMessageView(text) {
  const lines = text.split('\n');
  const cut = lines.findIndex((l) => l.replace(/\r$/, '') === SCISSORS_LINE);
  return (cut >= 0 ? lines.slice(0, cut) : lines).filter((l) => !l.startsWith('#')).join('\n');
}

// The hook's door (rule 6 of .githooks/commit-msg; rr-hook-lints-plan-1): the same entries
// CI's `rulings` would read from the stored commit, from git's own parser.
// `interpret-trailers --parse` is the parser behind `%(trailers)`; `--no-divider` because
// a commit message has no patch part, and without it a `---` body line hides the block.
// git's parse reads above the scissors line, as git's own trailer parser does in a stored
// message; the column-0 line scan reads the whole file, as CI's scan of the stored text (%B)
// does, since, unless `-v` or `commit.verbose` is in effect, `-F` and `-m` store what is
// below that line (rr-hook-lints-plan-1). Below it, a real `commit -v` holds only a diff, whose lines never
// start with a key.
// It runs in the caller's directory: a hook's GIT_DIR may be relative to it.
export function readMessageRulings(text) {
  const parsed = execFileSync('git', ['interpret-trailers', '--parse', '--no-divider'], { input: hookMessageView(text) }).toString();
  return rulingEntries('', parsed.split('\n').filter((l) => /^ruling[ \t]*:/i.test(l)), text);
}

// Exit 0 with nothing printed, 1 with one `commit-msg:` line per finding, 2 when the file
// or git cannot be read (the hook refuses on any non-zero).
export function runRulingMessage(file) {
  let entries;
  try {
    entries = readMessageRulings(readFileSync(file, 'utf8'));
  } catch (e) {
    return { code: 2, err: [`commit-msg: the Ruling-line check could not run: ${String(e.message ?? e).split('\n')[0]}`] };
  }
  const err = entries.map(rulingShapeFinding).filter(Boolean).map((f) => `commit-msg: ${f}`);
  return { code: err.length > 0 ? 1 : 0, err };
}

function cmdRulingMessage(file) {
  if (!file) {
    console.error('usage: tracker.mjs ruling-message <message file>');
    process.exit(2);
  }
  const { code, err } = runRulingMessage(file);
  for (const line of err) console.error(line);
  if (code) process.exit(code);
}

// The ledger as the range's head has it, never the working tree: the row must ride the
// commits under check.
export function readLedgerAt(head, cwd = REPO_ROOT) {
  return execFileSync('git', ['show', `${head}:${RULINGS_LEDGER}`], { cwd, maxBuffer: 64 * 1024 * 1024 }).toString();
}

// Every pending fragment at `head` as { name, text } (README.md aside); no pending/ there
// is none.
export function readFragmentsAt(head, cwd = REPO_ROOT) {
  let names;
  try {
    // -z: an unquoted name, so a non-ASCII one reaches `git show` as spelled.
    names = execFileSync('git', ['ls-tree', '-z', '--name-only', `${head}:${PENDING_DIR}`], { cwd, stdio: ['ignore', 'pipe', 'ignore'] }).toString();
  } catch {
    return [];
  }
  return names.split('\0').filter((n) => n.endsWith('.md') && n !== 'README.md')
    .map((name) => ({ name, text: execFileSync('git', ['show', `${head}:${PENDING_DIR}/${name}`], { cwd, maxBuffer: 64 * 1024 * 1024 }).toString() }));
}

// A fragment already at `base` gains no id by `head` (operator ruling rr-process-12-6): the
// fold names a fragment's PR from the commit that created it, so entries a later PR appended
// would get the earlier PR's number. An in-place edit of an entry (rule 3) adds no id.
export function checkFragmentReuse(baseFragments, headFragments) {
  const findings = [];
  for (const { name, text } of headFragments) {
    const before = baseFragments.find((f) => f.name === name);
    if (!before) continue;
    const had = new Set(fragmentIds(before.text));
    const added = fragmentIds(text).filter((id) => !had.has(id));
    if (added.length > 0) {
      findings.push(`${PENDING_DIR}/${name}: adds ${added.join(', ')} to a fragment already merged at the base; a PR's new entries go in a new fragment`);
    }
  }
  return findings;
}

// Part of the ledger's rule 4 (no private values): a line holding an email, a
// key/cert-shaped hex run, a Team-ID-shaped token, a home, private-.claude or tmp path,
// or a chat or session link is refused (operator ruling rr-rulings-ledger-10). Times of
// day are not scanned (rr-rulings-ledger-21: every commit already publishes its times).
// LAN address literals are scripts/check-private-addresses.py's, over every tracked
// file. Hostnames, key bytes, account ids, keychain names and paraphrase (quoted words,
// a sensitive subject) are the review's privacy read. No exemption list: a legitimate
// hit is rephrased. Measured at zero hits on the backfilled ledger.
export const RULINGS_PRIVACY = [
  ['an email address', /\b[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}\b/],
  ['a 16+ character hex run (a key, certificate or fingerprint)', /(?<![0-9A-Fa-f])[0-9A-Fa-f]{16,}(?![0-9A-Fa-f])/],
  ['a Team-ID-shaped token', /(?<![A-Za-z0-9])(?=[A-Z0-9]*\d)(?=[A-Z0-9]*[A-Z])[A-Z0-9]{10}(?![A-Za-z0-9])/],
  ['a home-directory path', /\/Users\/|\/home\/[a-z]|\/var\/home\/[a-z]|(?<![\w.])\/root\/|[A-Za-z]:\\Users\\|~\//],
  // Tracked, public .claude/ paths are allowed; the rest of .claude/ is private.
  ['a private .claude/ path', /\.claude\/(?!(?:hooks|rules|skills)\/|settings\.json\b)/],
  ['a tmp path', /\/private\/var\/|\/private\/tmp\/|(?<![\w.])\/var\/(?:folders|tmp)\/|(?<![\w.])\/tmp\//],
  ['a chat or session link', /claude\.ai\/|chatgpt\.com\/|\/chat\/|\/session\//],
];

// text: the ledger; returns [{ line, msg }] for every line holding a private value.
export function scanRulingsPrivacy(text) {
  const hits = [];
  text.split('\n').forEach((l, i) => {
    for (const [what, re] of RULINGS_PRIVACY) {
      if (re.test(l)) hits.push({ line: i + 1, msg: `${what} (rule 4: no private values in the ledger)` });
    }
  });
  return hits;
}

// The ledger and its pending fragments (rr-process-12).
export async function lintRulingsPrivacy(findings, root = REPO_ROOT) {
  let lines = 0;
  let hits = 0;
  for (const rel of [RULINGS_LEDGER, ...fragmentNames(root).map((n) => `${PENDING_DIR}/${n}`)]) {
    const text = await readFile(path.join(root, rel), 'utf8').catch(() => null);
    if (text === null) continue;
    lines += text.split('\n').length;
    for (const h of scanRulingsPrivacy(text)) {
      findings.push({ rel, line: h.line, msg: h.msg });
      hits += 1;
    }
  }
  if (hits === 0) console.log(`tracker rulings privacy: OK (${lines} lines of ${RULINGS_LEDGER} and ${PENDING_DIR}/)`);
}

// The whole check for one range, returning the exit code and the lines to print, so a
// fixture repo can drive it (the CLI below only prints).
export function runRulings(base, head = 'HEAD', cwd = REPO_ROOT) {
  // Both ends must name a commit before git log or git show runs: a ref that resolves to
  // nothing is an instrument error (exit 2), not a refusal and not a missing ledger.
  for (const ref of [base, head]) {
    try {
      execFileSync('git', ['rev-parse', '--verify', '--quiet', `${ref}^{commit}`], { cwd, stdio: 'ignore' });
    } catch {
      return { code: 2, out: [], err: [`tracker rulings: cannot resolve ${ref}`] };
    }
  }
  // The reuse check reads the fragments, not the trailers, so it runs on every range; its
  // findings lead every refusal below, and its own FAILED line ends it.
  const headFragments = readFragmentsAt(head, cwd);
  const reuse = checkFragmentReuse(readFragmentsAt(base, cwd), headFragments);
  const reuseFailed = reuse.length > 0 ? [`tracker rulings: FAILED (${reuse.length} merged fragment(s) gained entries)`] : [];
  const entries = readRulingTrailers(base, head, cwd);
  if (entries.length === 0) {
    if (reuse.length > 0) return { code: 1, out: [], err: [...reuse, ...reuseFailed] };
    return { code: 0, out: ['tracker rulings: OK (no Ruling trailers in the range)'], err: [] };
  }
  // A line outside the trailer block is refused without the ledger.
  let ledger = '';
  try {
    if (entries.some((e) => !e.outside)) ledger = readLedgerAt(head, cwd);
  } catch {
    return {
      code: 1,
      out: [],
      err: [
        ...reuse,
        `${RULINGS_LEDGER} does not exist at ${head}, but the range carries ${entries.length} Ruling trailer(s)`,
        'tracker rulings: FAILED (no ledger to check the trailers against)',
        ...reuseFailed,
      ],
    };
  }
  const { findings, ids } = checkRulingTrailers(entries, ledger, headFragments.map((f) => f.text));
  if (findings.length) {
    return { code: 1, out: [], err: [...reuse, ...findings, `tracker rulings: FAILED (${findings.length} Ruling line(s) refused)`, ...reuseFailed] };
  }
  if (reuse.length > 0) return { code: 1, out: [], err: [...reuse, ...reuseFailed] };
  const commits = new Set(entries.map((e) => e.sha)).size;
  return { code: 0, out: [`tracker rulings: OK (${ids} trailer id(s) in ${commits} commit(s))`], err: [] };
}

function cmdRulings(base, head = 'HEAD') {
  if (!base) {
    console.error('usage: tracker.mjs rulings <base> [<head>]');
    process.exit(2);
  }
  const { code, out, err } = runRulings(base, head);
  for (const line of out) console.log(line);
  for (const line of err) console.error(line);
  if (code) process.exit(code);
}

const USAGE = `tracker — docs-as-source-of-truth tracker (see tools/tracker/README.md)

USAGE
  node tools/tracker/tracker.mjs lint     validate doc schemas + index freshness + citations (CI: docs-tracker)
  node tools/tracker/tracker.mjs cite     citation/containment/constant checks alone (runs inside lint)
  node tools/tracker/tracker.mjs index    regenerate the README index regions in place
  node tools/tracker/tracker.mjs rulings <base> [<head>]
                                          every \`Ruling:\` trailer in base..head is one id with a row in
                                          docs/decisions/rulings.md or a pending/ fragment at head, and no
                                          fragment at base gains an id (CI: docs-tracker, PR and queue)
  node tools/tracker/tracker.mjs ruling-message <file>
                                          the commit-msg hook's rule 6: no \`Ruling:\` line outside git's
                                          trailer block, and each value one ruling id (no ledger read)
  node tools/tracker/tracker.mjs triage <track>/<phase>
                                          print one phase-owed dir's items and fates (the close triage)
  node tools/tracker/tracker.mjs owed new <track>/<phase> --title T --kind K [--severity S]
                                          --because B --source S [--nn NN]
                                          print a new owed item: its filled header and empty sections
  node tools/tracker/tracker.mjs sync [--dry-run] [--expect-clean]
                                          reconcile GitHub issues to the docs (CI: tracker.yml;
                                          needs GH_TOKEN/GITHUB_TOKEN or a local gh login)
`;

// The CLI runs only when this file is the entry point, so a test can import it.
const isMain = (() => {
  try {
    return realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
})();
const cmd = process.argv[2];
const flags = process.argv.slice(3);
if (!isMain) {
  // imported
} else if (cmd === 'lint') await cmdLint();
else if (cmd === 'cite') await cmdCite();
else if (cmd === 'index') await cmdIndex();
else if (cmd === 'rulings') cmdRulings(flags[0], flags[1]);
else if (cmd === 'ruling-message') cmdRulingMessage(flags[0]);
else if (cmd === 'triage') await cmdTriage(flags[0]);
else if (cmd === 'owed') cmdOwed(flags);
else if (cmd === 'sync')
  await cmdSync({ dryRun: flags.includes('--dry-run'), expectClean: flags.includes('--expect-clean') });
else {
  console.error(USAGE);
  process.exit(cmd === undefined || cmd === 'help' || cmd === '--help' ? 0 : 1);
}

