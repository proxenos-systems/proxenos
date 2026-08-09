#!/usr/bin/env bun
// summarize.ts — turn results/session-bind.jsonl into the survey's answer:
// per client, how often does a signature arrive with a usable statement of
// where it is going?
//
//   bun summarize.ts [results/session-bind.jsonl] > results/SUMMARY.md

const path = process.argv[2] ?? "results/session-bind.jsonl";
const lines = (await Bun.file(path).text()).split("\n").filter((l) => l.trim() !== "");
const recs = lines.map((l, i) => {
  try {
    return JSON.parse(l) as Record<string, any>;
  } catch (e) {
    throw new Error(`${path}:${i + 1} is not JSON — evidence file is corrupt: ${e}`);
  }
});

interface Row {
  client: string;
  conns: number;
  signs: number;
  sessionBind: number;
  tbsHostkey: number;
  bound: number;
  kinds: Map<string, number>;
  disagreements: number;
}

const rows = new Map<string, Row>();
const row = (client: string): Row => {
  let r = rows.get(client);
  if (r === undefined) {
    r = {
      client,
      conns: 0,
      signs: 0,
      sessionBind: 0,
      tbsHostkey: 0,
      bound: 0,
      kinds: new Map(),
      disagreements: 0,
    };
    rows.set(client, r);
  }
  return r;
};

for (const rec of recs) {
  const r = row(rec.client);
  if (rec.event === "connect") r.conns += 1;
  if (rec.event !== "sign_request") continue;
  r.signs += 1;
  if (rec.session_bind_matches === true) r.sessionBind += 1;
  if (rec.tbs_carries_hostkey === true) r.tbsHostkey += 1;
  if (rec.destination_bound === true) r.bound += 1;
  if (rec.hostkey_agreement === false) r.disagreements += 1;
  const kind =
    rec.tbs?.kind === "userauth"
      ? (rec.tbs.method as string)
      : rec.tbs?.kind === "sshsig"
        ? `SSHSIG(${rec.tbs.namespace})`
        : `unrecognized(${rec.tbs?.why ?? "?"})`;
  r.kinds.set(kind, (r.kinds.get(kind) ?? 0) + 1);
}

const pct = (n: number, d: number): string => (d === 0 ? "—" : `${Math.round((n / d) * 100)}%`);

const out: string[] = [];
out.push("# Session-bind survey — results\n");
out.push(
  "How often does a real client tell the agent where a signature is going?" +
    " Two independent channels count as a statement of destination: the" +
    " `session-bind@openssh.com` extension, and the" +
    " `publickey-hostbound-v00@openssh.com` userauth method, which carries the" +
    " server host key inside the to-be-signed blob.\n",
);
out.push("| Client / leg | Conns | Signatures | session-bind | TBS hostkey | Destination-bound | Signature shapes |");
out.push("|---|--:|--:|--:|--:|--:|---|");
const sorted = [...rows.values()].sort((a, b) => a.client.localeCompare(b.client));
for (const r of sorted) {
  if (r.signs === 0 && r.conns === 0) continue;
  const shapes = [...r.kinds.entries()].map(([k, n]) => `${k} ×${n}`).join("<br>") || "—";
  out.push(
    `| \`${r.client}\` | ${r.conns} | ${r.signs} | ${r.sessionBind} (${pct(r.sessionBind, r.signs)}) | ` +
      `${r.tbsHostkey} (${pct(r.tbsHostkey, r.signs)}) | **${r.bound} (${pct(r.bound, r.signs)})** | ${shapes} |`,
  );
}

const tot = sorted.reduce(
  (a, r) => ({
    signs: a.signs + r.signs,
    sessionBind: a.sessionBind + r.sessionBind,
    tbsHostkey: a.tbsHostkey + r.tbsHostkey,
    bound: a.bound + r.bound,
    disagreements: a.disagreements + r.disagreements,
  }),
  { signs: 0, sessionBind: 0, tbsHostkey: 0, bound: 0, disagreements: 0 },
);
out.push(
  `\n**Totals:** ${tot.signs} signatures — ${tot.sessionBind} carried a matching session-bind ` +
    `(${pct(tot.sessionBind, tot.signs)}), ${tot.tbsHostkey} carried the host key in the signed blob ` +
    `(${pct(tot.tbsHostkey, tot.signs)}), ${tot.bound} were destination-bound by at least one channel ` +
    `(${pct(tot.bound, tot.signs)}). Host-key disagreements between the two channels: ${tot.disagreements}.`,
);

console.log(out.join("\n"));
