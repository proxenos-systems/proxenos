// gortyn/6.5 audit harvest (§4.1; CX-Q10/18/22, FB-Q28). Portable ESM (bun first, node works).
//   harvest.mjs newest                       newest sequence now (pages from a cached floor)
//   harvest.mjs capture <since> <dir>        PROVISIONAL read of (since, now]: never establishes absence
//   harvest.mjs fence <earliest> <dir>       after a producer checkpoint: tail read at --limit 10000,
//                                            paging while full, <= 10 pages; fence = last seq of the
//                                            first short page
//   harvest.mjs interval <since> <fence> <dir>  fenced re-read of (since, fence] at
//                                            --limit min(1000, fence - cur), continuity from cur + 1
// Every raw response is kept under <dir>/; rows past the fence are retained raw, never checked.
import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync, readFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';

const HOME = process.env.HOME;
const TC = `${HOME}/.proxenos/selfhost/bin/test-client`;
const SD = `${HOME}/.proxenos/selfhost/state`;
const FLOOR = `${HOME}/grant-evidence/6-ops/rig/state/floor`;

function query(since, limit, kind = '') {
  const args = ['--state-dir', SD, 'query-audit', '--since', String(since), '--limit', String(limit)];
  if (kind) args.push('--kind', kind);
  const r = spawnSync(TC, args, { maxBuffer: 1 << 30, encoding: 'utf8' });
  if (r.status !== 0) throw new Error(`query-audit --since ${since} --limit ${limit} exit ${r.status}: ${r.stderr}`);
  return { raw: r.stdout, rows: JSON.parse(r.stdout) };
}

function floor() {
  if (existsSync(FLOOR)) return Number(readFileSync(FLOOR, 'utf8').trim());
  const { rows } = query(0, 10000, 'grant.posture_resolved');
  return rows.length ? rows[rows.length - 1].sequence : 0;
}

function newest() {
  let cur = floor();
  for (let i = 0; i < 1000; i++) {
    const { rows } = query(cur, 10000);
    if (rows.length) cur = rows[rows.length - 1].sequence;
    if (rows.length < 10000) {
      writeFileSync(FLOOR, `${cur}\n`);
      return cur;
    }
  }
  throw new Error('newest: no short page within 1000 pages');
}

function capture(since, dir) {
  mkdirSync(dir, { recursive: true });
  let cur = since, n = 0, all = [], short = false;
  while (n < 200 && !short) {
    const { raw, rows } = query(cur, 1000);
    writeFileSync(join(dir, `page-${String(n).padStart(3, '0')}.json`), raw);
    n++;
    all.push(...rows);
    if (rows.length) cur = rows[rows.length - 1].sequence;
    short = rows.length < 1000;
  }
  writeFileSync(join(dir, 'rows.json'), JSON.stringify(all));
  const s = { kind: 'provisional', since, last: cur, rows: all.length, pages: n, reached_short_page: short, note: 'provisional: cannot establish absence of extra SIGNs' };
  writeFileSync(join(dir, 'capture.json'), JSON.stringify(s, null, 1));
  return s;
}

function fence(earliest, dir) {
  mkdirSync(dir, { recursive: true });
  let cur = earliest, fenceSeq = null, pages = 0;
  for (; pages < 10; pages++) {
    const { raw, rows } = query(cur, 10000);
    writeFileSync(join(dir, `tail-${pages}.json`), raw);
    if (rows.length) cur = rows[rows.length - 1].sequence;
    if (rows.length < 10000) { fenceSeq = cur; pages++; break; }
  }
  const s = { earliest, fence: fenceSeq, pages, complete: fenceSeq !== null, at: new Date().toISOString() };
  writeFileSync(join(dir, 'fence.json'), JSON.stringify(s, null, 1));
  return s;
}

function interval(since, fenceSeq, dir) {
  mkdirSync(dir, { recursive: true });
  let cur = since, n = 0, kept = [], overshoot = 0, problem = null;
  while (cur < fenceSeq) {
    const lim = Math.min(1000, fenceSeq - cur);
    const { raw, rows } = query(cur, lim);
    writeFileSync(join(dir, `page-${String(n).padStart(4, '0')}.json`), raw);
    n++;
    if (!rows.length) { problem = `empty page at cur=${cur} before the fence ${fenceSeq}`; break; }
    let advanced = false;
    for (const r of rows) {
      if (r.sequence > fenceSeq) { overshoot++; continue; }
      if (r.sequence !== cur + 1) { problem = `continuity: expected ${cur + 1}, got ${r.sequence}`; break; }
      kept.push(r); cur = r.sequence; advanced = true;
    }
    if (problem) break;
    if (!advanced) { problem = `no in-fence progress at cur=${cur}`; break; }
    if (n > 100000) { problem = 'page bound'; break; }
  }
  writeFileSync(join(dir, 'rows.json'), JSON.stringify(kept));
  const s = { since, fence: fenceSeq, rows: kept.length, pages: n, overshoot_discarded: overshoot, continuity: problem === null && cur === fenceSeq, problem };
  writeFileSync(join(dir, 'interval.json'), JSON.stringify(s, null, 1));
  return s;
}

const [cmd, a, b, c] = process.argv.slice(2);
try {
  if (cmd === 'newest') console.log(newest());
  else if (cmd === 'capture') console.log(JSON.stringify(capture(Number(a), b)));
  else if (cmd === 'fence') console.log(JSON.stringify(fence(Number(a), b)));
  else if (cmd === 'interval') console.log(JSON.stringify(interval(Number(a), Number(b), c)));
  else { console.error('usage: harvest.mjs newest | capture <since> <dir> | fence <earliest> <dir> | interval <since> <fence> <dir>'); process.exit(2); }
} catch (e) {
  console.error(String(e.stack || e));
  process.exit(1);
}
