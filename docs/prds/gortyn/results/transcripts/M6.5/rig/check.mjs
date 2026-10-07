// gortyn/6.5 rig checker (§4.1 row scoping, the expected SIGN multiset, the notice predicate; §4.2).
// Not the instrument (tools/gortyn-m65 is written after collection): a per-launch reading for the
// operator and the session. On a PROVISIONAL rows file its verdict is provisional; only a rows file
// re-read through a checkpoint fence (harvest.mjs interval) can say PASS.
//   check.mjs <launch-dir> <rows.json> <spec> [--fenced]
import { readFileSync, existsSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const [dir, rowsPath, spec, ...flags] = process.argv.slice(2);
const fenced = flags.includes('--fenced');
const env = Object.fromEntries(readFileSync(join(process.env.HOME, 'grant-evidence/6-ops/rig/rig.env'), 'utf8')
  .split('\n').map(l => l.match(/^([A-Z_0-9]+)="([^"]*)"/)).filter(Boolean).map(m => [m[1], m[2]]));
const meta = Object.fromEntries(readFileSync(join(dir, 'host/meta.txt'), 'utf8').split('\n')
  .flatMap(l => [...l.matchAll(/(\w+)=(\S+)/g)].map(m => [m[1], m[2]])));
const sandbox = meta.sandbox;
const T0 = Number(meta.T0);
const rows = JSON.parse(readFileSync(rowsPath, 'utf8'));
const mine = rows.filter(r => r.actor_sandbox === sandbox || r.payload?.sandbox_id === sandbox);
const SIGN = 13, IDS = 11;
const signs = mine.filter(r => r.event_kind === 'agent.request' && r.payload.message_type === SIGN);
const ids = mine.filter(r => r.event_kind === 'agent.request' && r.payload.message_type === IDS);
const verdicts = mine.filter(r => /^grant\.(allowed|denied)$/.test(r.event_kind) && r.payload.enforcement_point === 'ssh_signing');
const closes = mine.filter(r => r.event_kind === 'agent.connection_closed');
const life = mine.filter(r => /^sandbox\.(created|destroyed)$/.test(r.event_kind));
const after = r => r.sequence > Number(meta.bookmark);
const routes = rows.filter(r => r.event_kind === 'route.decided' && after(r));
const infEgress = rows.filter(r => /^grant\./.test(r.event_kind) && r.payload?.class === 'inference-egress' && after(r));
const KEYS = { [env.FP_F]: 'K_F', [env.FP_U]: 'K_U', [env.FP_X]: 'K_X', [env.FP_FETCH]: 'github-2', [env.FP_ODIN]: 'odin-dev' };
const keyName = fp => KEYS[fp] || fp || '-';
const FACTOR = ['factor_kind', 'factor_policy', 'factor_key_fp', 'factor_registration'];
const hasFactor = p => FACTOR.every(k => !!p[k]);
const approvalFields = p => ['human_in_loop', 'approval_wait_ms', 'approval_timeout_secs', 'approved']
  .filter(k => p[k] !== undefined && p[k] !== null).concat(FACTOR.filter(k => p[k]));

const findings = [];
const note = (ok, what) => findings.push({ ok: !!ok, what });

for (const r of [...signs, ...verdicts]) {
  if (r.payload.advisory === true) note(false, `seq ${r.sequence} advisory true`);
  if (r.payload.peer_device_uuid) note(false, `seq ${r.sequence} peer ${r.payload.peer_device_uuid}`);
}

const fmtSign = r => `seq ${r.sequence} ${r.timestamp} SIGN ${keyName(r.payload.key_fingerprint)} ${r.payload.sign_kind}${r.payload.namespace ? ' ns=' + r.payload.namespace : ''}${r.payload.user ? ' user=' + r.payload.user : ''} ${r.payload.outcome}${r.payload.reason ? ' reason=' + r.payload.reason : ''}${r.payload.detail ? ' detail=' + r.payload.detail : ''} grant=${r.payload.grant_id || '-'} conn=${r.payload.connection_id}`;
const fmtVerdict = r => `seq ${r.sequence} ${r.timestamp} ${r.event_kind} ${r.payload.reason ? 'reason=' + r.payload.reason + ' ' : ''}grant=${r.payload.grant_id || '-'} counted=${r.payload.counted} hil=${r.payload.human_in_loop} approved=${r.payload.approved} wait_ms=${r.payload.approval_wait_ms} timeout=${r.payload.approval_timeout_secs} factor=${hasFactor(r.payload) ? r.payload.factor_key_fp.slice(0, 15) + '…' : '-'}`;

function noticePredicate(act, reason, fp) {
  const log = existsSync(join(dir, 'ws/out/arm.log')) ? readFileSync(join(dir, 'ws/out/arm.log'), 'utf8') : '';
  const ret = log.match(new RegExp(`act ${act} return wall=([0-9.]+)`));
  if (!ret) return { ok: false, why: `no "act ${act} return" line` };
  const retWall = Number(ret[1]);
  for (const m of log.matchAll(/notice read (\d+) wall=([0-9.]+) elapsed_ms=\d+: (.*)/g)) {
    const [, i, wall, line] = m;
    const at = line.match(/ at=(\S+) /), rs = line.match(/ reason=(\S+) /), k = line.match(/ key=(\S+) /);
    if (!at || !rs || !k) continue;
    if (rs[1] === reason && k[1] === fp && Date.parse(at[1]) / 1000 >= T0) {
      const lag = Number(wall) - retWall;
      return { ok: lag <= 1.1, read: Number(i), lag_s: Number(lag.toFixed(6)), at: at[1], T0, line };
    }
  }
  return { ok: false, why: 'no matching read (reason, key, at >= T0)' };
}

// The expected SIGN multiset per spec (FB-Q31): SIGN request rows and signing verdict rows, each
// matched EXACTLY — an extra or a missing row is a finding.
const ask = (grant, extra = {}) => ({ grant, ask: true, ...extra });
const standing = () => ({ grant: env.G_GH2, ask: false, counted: false });
const S = (key, outcome, more = {}) => ({ key, outcome, ...more });
// §4.3 live drain (R-D/R-F/R-H/R-I; ruling B: R = refused upstream_failed + detail upstream_refused).
// A per-launch READING for D1/D2/F; the instrument (tools/gortyn-m65) does the full reconciliation.
const drainA = () => {
  multiset('signing verdicts', [
    { ev: 'grant.denied', reason: 'approval_withdrawn', ...ask(env.G_UNLIM, { counted: false, timeout: 30, approvedAbsent: true }), n: 1 },
    { ev: 'grant.denied', reason: 'approval_withdrawn', grant: '', queued: true, timeout: 30, n: 31 }], verdicts, verdictMatches);
  note(signs.every(r => r.payload.key_fingerprint === env.FP_U), `A SIGN rows (teardown may leave none): ${signs.length}, all K_U`);
  const ok = closes.filter(r => r.payload.reason === 'sandbox_closed' && r.payload.requests === 2);
  const distinct = new Set(closes.map(r => r.payload.connection_id)).size;
  note(closes.length === 32 && ok.length === 32 && distinct === 32, `A connection accounting: ${closes.length} closes, ${ok.length} sandbox_closed with requests 2, ${distinct} distinct (expect 32/32/32)`);
  note(!verdicts.some(r => r.payload.reason === 'approval_timeout'), 'A: no approval_timeout row');
  out.drainA = { withdrawn: verdicts.length, sign_rows: signs.length, closes: closes.length, waits_ms: verdicts.map(r => r.payload.approval_wait_ms) };
};
const drainB = () => {
  const std = verdicts.filter(r => verdictMatches({ ev: 'grant.allowed', ...standing() }, r));
  note(std.length === verdicts.length && std.length >= 1 && std.length <= 8, `B verdicts: ${verdicts.length}, all standing github-2 uncounted (H + R in 1..8)`);
  const R = signs.filter(r => r.payload.key_fingerprint === env.FP_FETCH && r.payload.outcome === 'refused' && r.payload.reason === 'upstream_failed' && r.payload.detail === 'upstream_refused');
  note(R.length === signs.length, `B SIGN rows: ${signs.length}, all R (refused upstream_failed/upstream_refused); no served SIGN, no ask`);
  out.drainB = { standing_verdicts: std.length, R: R.length, H_plus_unknown: std.length - R.length, closes: closes.map(r => r.payload.reason) };
};
const SPECS = {
  'drain1-A': { fn: drainA }, 'drain2-A': { fn: drainA }, 'drain1-B': { fn: drainB }, 'drain2-B': { fn: drainB },
  'pf-flagship': { signs: [S(env.FP_FETCH, 'served', { kind: 'userauth' }), S(env.FP_FETCH, 'refused', { reason: 'no_matching_grant', kind: 'sshsig', ns: 'git' })],
    verdicts: [{ ev: 'grant.allowed', ...standing() }, { ev: 'grant.denied', reason: 'no_matching_grant', ask: false }],
    notice: ['refusal', 'no_matching_grant', env.FP_FETCH] },
  'pf-rerun': { signs: [S(env.FP_FETCH, 'served', { kind: 'userauth' })], verdicts: [{ ev: 'grant.allowed', ...standing() }] },
  'pf-deny': { signs: [], verdicts: [] },
  'dry-cmprobe': { signs: [], verdicts: [] },
  pc: { signs: [S(env.FP_FETCH, 'served', { kind: 'userauth' })], verdicts: [{ ev: 'grant.allowed', ...standing() }],
    guest: [['ssh-add.txt', /proxenos-touch-finite|SHA256:LVaTK/], ['ssh-add.txt', /some uses may need human approval/]] },
  arm2: { signs: [S(env.FP_F, 'served', { kind: 'userauth', grant: env.G_FINITE }), S(env.FP_FETCH, 'served')],
    verdicts: [{ ev: 'grant.allowed', ...ask(env.G_FINITE, { counted: true, timeout: 30 }) }, { ev: 'grant.allowed', ...standing() }] },
  arm4: { signs: [S(env.FP_F, 'refused', { reason: 'approval_timeout' })],
    verdicts: [{ ev: 'grant.denied', reason: 'approval_timeout', ...ask(env.G_FINITE, { counted: true, timeout: 30, minWait: 30000 }) }],
    notice: ['push', 'approval_timeout', env.FP_F] },
  arm7: { signs: [S(env.FP_F, 'refused', { reason: 'approval_declined' })],
    verdicts: [{ ev: 'grant.denied', reason: 'approval_declined', ...ask(env.G_FINITE, { counted: true, timeout: 30 }) }],
    notice: ['push', 'approval_declined', env.FP_F] },
  arm3: { signs: [S(env.FP_F, 'refused', { reason: 'budget_exhausted' })],
    verdicts: [{ ev: 'grant.denied', reason: 'budget_exhausted', ...ask(env.G_FINITE, { counted: false, timeout: 30, approvedAbsent: true }) }],
    notice: ['push', 'budget_exhausted', env.FP_F] },
  arm5a: { signs: [S(env.FP_F, 'refused', { reason: 'no_matching_grant', kind: 'sshsig', ns: 'git' })],
    verdicts: [{ ev: 'grant.denied', reason: 'no_matching_grant', ask: false }], notice: ['sign', 'no_matching_grant', env.FP_F] },
  arm5b: { signs: [S(env.FP_U, 'refused', { reason: 'no_matching_grant', kind: 'sshsig', ns: 'file' })],
    verdicts: [{ ev: 'grant.denied', reason: 'no_matching_grant', ask: false }], notice: ['sign', 'no_matching_grant', env.FP_U] },
  arm6: { signs: [S(env.FP_X, 'refused', { reason: 'grant_expired', kind: 'sshsig', ns: 'git' })],
    verdicts: [{ ev: 'grant.denied', reason: 'grant_expired', ...ask(env.G_EXPIRE, { counted: true, approvedTrue: true }) }],
    notice: ['sign', 'grant_expired', env.FP_X], guestNoSig: true },
  arm8: { signs: [S(env.FP_F, 'refused', { reason: 'prompt_unavailable' })],
    verdicts: [{ ev: 'grant.denied', reason: 'prompt_unavailable', ask: false }], notice: ['push', 'prompt_unavailable', env.FP_F],
    guest: [['ssh-add.txt', /some uses may not be available to this sandbox/]] },
  'arm9-setup': { signs: [S(env.FP_FETCH, 'served', { n: 6 }), S(env.FP_U, 'served', { n: 2, grant: env.G_UNLIM })],
    verdicts: [{ ev: 'grant.allowed', ...standing(), n: 6 }, { ev: 'grant.allowed', ...ask(env.G_UNLIM), n: 2 }] },
  'inf-check': { signs: [], verdicts: [] },   // the inference-only launch (inference.sh check): no SIGN, no grant verdict
  'rehearse-confirm': { signs: [S(env.FP_U, 'served', { n: 1, grant: env.G_UNLIM })], verdicts: [{ ev: 'grant.allowed', ...ask(env.G_UNLIM), n: 1 }] },
  'arm9-ro': { signs: [S(env.FP_FETCH, 'served', { n: 2 })], verdicts: [{ ev: 'grant.allowed', ...standing(), n: 2 }] },
  'arm9-nosetup': { signs: [S(env.FP_U, 'served', { n: 8, grant: env.G_UNLIM })], verdicts: [{ ev: 'grant.allowed', ...ask(env.G_UNLIM), n: 8 }] },
  'arm9-shared': { signs: [S(env.FP_U, 'served', { n: 1, grant: env.G_UNLIM })], verdicts: [{ ev: 'grant.allowed', ...ask(env.G_UNLIM), n: 1 }],
    guest: [['check.stderr', /Master running/]] },
  // rig dry-runs (spend nothing): the same guest code on the standing key
  'dry-arm9-setup': { signs: [S(env.FP_FETCH, 'served', { n: 8, kind: 'userauth' })], verdicts: [{ ev: 'grant.allowed', ...standing(), n: 8 }] },
  'dry-arm9-shared': { signs: [S(env.FP_FETCH, 'served', { n: 1, kind: 'userauth' })], verdicts: [{ ev: 'grant.allowed', ...standing(), n: 1 }],
    guest: [['check.stderr', /Master running/], ['check2.stderr', /Master running/]] },
  'dry-arm9-ro': { signs: [S(env.FP_FETCH, 'served', { n: 2 })], verdicts: [{ ev: 'grant.allowed', ...standing(), n: 2 }] },
  'dry-drain2-A': { signs: [S(env.FP_FETCH, 'refused', { n: 32, reason: 'no_matching_grant', kind: 'sshsig', ns: 'git' })],
    verdicts: [{ ev: 'grant.denied', reason: 'no_matching_grant', ask: false, n: 32 }] },
  'dry-drain2-B': { signs: [S(env.FP_FETCH, 'served', { n: 8, kind: 'userauth' })], verdicts: [{ ev: 'grant.allowed', ...standing(), n: 8 }] },
  'arm6-dry': { signs: [S(env.FP_FETCH, 'refused', { reason: 'no_matching_grant', kind: 'sshsig', ns: 'git' })],
    verdicts: [{ ev: 'grant.denied', reason: 'no_matching_grant', ask: false }], notice: ['sign', 'no_matching_grant', env.FP_FETCH], guestNoSig: true },
};

const signMatches = (e, r) => r.payload.key_fingerprint === e.key && r.payload.outcome === e.outcome
  && (e.reason === undefined || r.payload.reason === e.reason) && (e.kind === undefined || r.payload.sign_kind === e.kind)
  && (e.ns === undefined || r.payload.namespace === e.ns) && (e.grant === undefined || r.payload.grant_id === e.grant);
const verdictMatches = (e, r) => {
  const p = r.payload;
  if (r.event_kind !== e.ev || (e.reason !== undefined && p.reason !== e.reason) || (e.grant !== undefined && (p.grant_id || '') !== e.grant)) return false;
  if (e.queued) { // §4.3: a QUEUED exit — human_in_loop, timeout, counted false (present), no grant_id, no factor fields
    if (p.human_in_loop !== true || p.approval_timeout_secs === undefined || p.counted !== false || hasFactor(p)) return false;
    if (e.timeout !== undefined && p.approval_timeout_secs !== e.timeout) return false;
    if (p.approved !== undefined && p.approved !== null) return false;
    return true;
  }
  if (e.ask) {
    if (p.human_in_loop !== true || p.approval_timeout_secs === undefined) return false;
    if (e.counted !== undefined && p.counted !== e.counted) return false;
    if (e.timeout !== undefined && p.approval_timeout_secs !== e.timeout) return false;
    if (e.minWait !== undefined && !(Number(p.approval_wait_ms) >= e.minWait)) return false;
    if (e.approvedAbsent && p.approved !== undefined && p.approved !== null) return false;
    if (e.approvedTrue && p.approved !== true) return false;
    if (!hasFactor(p)) return false; // an ask that read readiness carries the factor fields
  } else {
    if (approvalFields(p).length) return false;
    if (e.counted !== undefined && p.counted !== e.counted) return false;
  }
  return true;
};
function multiset(name, expected, actual, match) {
  const left = [...actual];
  for (const e of expected) {
    const n = e.n ?? 1;
    let got = 0;
    for (let i = left.length - 1; i >= 0; i--) if (got < n && match(e, left[i])) { left.splice(i, 1); got++; }
    note(got === n, `${name}: ${n} × ${JSON.stringify(e)} — matched ${got}`);
  }
  note(left.length === 0, `${name}: no unexpected rows (${left.length} left: ${left.map(r => r.sequence).join(',') || 'none'})`);
}

const out = { dir, sandbox, T0, bookmark: Number(meta.bookmark), rows_in_file: rows.length, fenced, spec };
out.sign_rows = signs.map(fmtSign);
out.verdict_rows = verdicts.map(fmtVerdict);
out.identities_rows = ids.map(r => `seq ${r.sequence} ids ${r.payload.outcome}${r.payload.reason ? ' reason=' + r.payload.reason : ''} answered=${r.payload.identities_answered} withheld=${r.payload.identities_withheld} conn=${r.payload.connection_id}`);
out.closes = closes.map(r => `seq ${r.sequence} close ${r.payload.reason} requests=${r.payload.requests} conn=${r.payload.connection_id}`);
out.lifecycle = life.map(r => `seq ${r.sequence} ${r.timestamp} ${r.event_kind}${r.payload.kind ? ' kind=' + r.payload.kind : ''}${r.payload.recipe_content_hash ? ' recipe_hash=' + r.payload.recipe_content_hash.slice(0, 12) : ''}`);
out.route_decided_seqs = routes.map(r => r.sequence);
out.inference_egress = infEgress.map(r => `seq ${r.sequence} ${r.event_kind} counted=${r.payload.counted} grant=${r.payload.grant_id}`);
const kinds = {};
for (const r of mine) kinds[r.event_kind] = (kinds[r.event_kind] || 0) + 1;
out.kinds_for_sandbox = kinds;
const logins = join(dir, 'ws/out/ssh-logins.log');
if (existsSync(logins)) {
  const ls = readFileSync(logins, 'utf8').trim().split('\n').filter(Boolean);
  const probe = l => /login start: -G /.test(l);
  out.logins = { total: ls.filter(l => !probe(l)).length, push: ls.filter(l => /git-receive-pack/.test(l)).length, fetch_class: ls.filter(l => /git-upload-pack/.test(l)).length, probes: ls.filter(probe).length, other: ls.filter(l => !probe(l) && !/git-(receive|upload)-pack/.test(l)).length };
}
out.sheets_by_rows = verdicts.filter(r => r.payload.human_in_loop === true && hasFactor(r.payload) && (r.event_kind === 'grant.allowed' || ['approval_declined', 'approval_timeout', 'grant_expired'].includes(r.payload.reason))).length;

const sp = SPECS[spec];
if (sp?.fn) sp.fn();
else if (sp) {
  multiset('SIGN rows', sp.signs, signs, signMatches);
  multiset('signing verdicts', sp.verdicts, verdicts, verdictMatches);
  if (sp.notice) { out.notice = noticePredicate(...sp.notice); note(out.notice.ok, `notice predicate: ${JSON.stringify(out.notice)}`); }
  for (const [file, re] of sp.guest || []) {
    const f = join(dir, 'ws/out', file);
    note(existsSync(f) && re.test(readFileSync(f, 'utf8')), `guest ${file} matches ${re}`);
  }
  if (sp.guestNoSig) note(/no \.sig written/.test(readFileSync(join(dir, 'ws/out/arm.log'), 'utf8')), 'guest: no .sig written');
  note(infEgress.filter(r => r.payload.counted === true).length === 0, 'no counted inference-egress grant row');
} else if (spec !== 'dump') note(false, `unknown spec ${spec}`);
// A launch alive at a checkpoint signal is closed by the REPLACEMENT instance (orphan_reconciled,
// daemon_restart), never sandbox.destroyed (the 2026-10-06 dry drain). Ruling C (operator,
// 2026-10-06, narrowly): only the drain's A/B sandboxes are signal survivors by design; every other
// launch ends before any checkpoint, so an orphan row there is a finding, never a terminal row.
const signalSurvivor = /(^|-)drain\d-[AB]$/.test(spec);
const orphanRows = mine.filter(r => r.event_kind === 'sandbox.orphan_reconciled');
const terminal = mine.filter(r => r.event_kind === 'sandbox.destroyed' || (signalSurvivor && r.event_kind === 'sandbox.orphan_reconciled' && r.payload.reason === 'daemon_restart'));
out.terminal = terminal.map(r => `seq ${r.sequence} ${r.timestamp} ${r.event_kind}${r.payload.reason ? ' ' + r.payload.reason : ''}`);
note(terminal.length === 1, signalSurvivor
  ? 'exactly one terminal row (sandbox.destroyed, or orphan_reconciled{daemon_restart} for this drain signal survivor)'
  : 'exactly one terminal row (sandbox.destroyed)');
if (!signalSurvivor) note(orphanRows.length === 0, `no sandbox.orphan_reconciled row for a non-drain launch (ruling C): ${orphanRows.length}`);
out.findings = findings;
out.verdict = findings.every(f => f.ok) ? (fenced ? 'PASS' : 'PASS (provisional)') : (fenced ? 'FAIL' : 'FAIL (provisional)');
writeFileSync(join(dir, `host/check-${spec}${fenced ? '-fenced' : '-provisional'}.json`), JSON.stringify(out, null, 1));
console.log(JSON.stringify(out, null, 1));
