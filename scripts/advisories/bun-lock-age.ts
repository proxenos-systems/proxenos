// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The advisories lane's package-age and registry check over a bun.lock
// re-resolve (.github/workflows/advisories.yml, the frontend-autofix-verify
// job, which runs no dependency code). Run by the repo-pinned bun
// (.bun-version); no dependencies; network only for the npm registry's
// packuments.
//
//   bun-lock-age.ts <base.lock> <new.lock> [<name@version>...]
//
// For every package entry whose content differs from base.lock's entry
// under the same key (or is new), against the registry's packument:
//   - its `dependencies` and `optionalDependencies` equal the registry's
//     `versions[<version>]` lists (order-free), and its integrity equals
//     `versions[<version>].dist.integrity`. bun-lock-guard.ts grows the
//     advisory closure from the new lock's dependency lists, so a forged list
//     would pull any package into the closure; this holds every changed list
//     to the registry's.
//   - if its name@version is new to base.lock, it was published at least
//     MIN_AGE_SECONDS ago (default 3 days, operator ruling 2026-10-21) by the
//     registry's `time[<version>]`. The exact name@version ids on the command
//     line are exempt from the AGE rule only: the targets of the verify job's
//     own `bun audit fix --dry-run` over the base lock, whose fresh fixed
//     release is the point of the fix. Exact, never by name: a fix job that
//     picked a fresher release of a fixed package is refused.
//
// Why: app/bunfig.toml's minimumReleaseAge steers a resolve and never
// rejects a lockfile, and the fix job that produced new.lock ran freshly
// resolved npm code. A compromised fix job could hand over a lock holding a
// days-old release, or a forged dependency list, inside the closure. A
// missing or unreadable registry answer fails: never a pass on no answer.
//
// Environment (tests override): MIN_AGE_SECONDS, NPM_REGISTRY, NOW_EPOCH.
// Prints one line per changed entry; exit 1 if any failed.

type Lock = { packages: Record<string, unknown[]> };

const readLock = async (path: string): Promise<Lock> => Bun.JSONC.parse(await Bun.file(path).text()) as Lock;
const idName = (id: string) => id.slice(0, id.lastIndexOf("@"));
const idVersion = (id: string) => id.slice(id.lastIndexOf("@") + 1);
// A default-registry entry: [id, "", meta, integrity]. Anything else is the
// closure guard's to refuse; here it fails too: the registry cannot vouch for it.
const isRegistryEntry = (e: unknown[]) =>
  e.length === 4 && typeof e[0] === "string" && e[1] === "" && typeof e[2] === "object" && typeof e[3] === "string";

const [basePath, newPath, ...targets] = process.argv.slice(2);
if (!basePath || !newPath) {
  console.error("usage: bun-lock-age.ts <base.lock> <new.lock> [<name@version>...]");
  process.exit(2);
}
const minAge = Number(process.env.MIN_AGE_SECONDS ?? 259200);
const registry = (process.env.NPM_REGISTRY ?? "https://registry.npmjs.org").replace(/\/$/, "");
const now = Number(process.env.NOW_EPOCH ?? Math.floor(Date.now() / 1000));
const exempt = new Set(targets);

// Bun.JSONC keeps the file's key order; compare order-free.
const canon = (v: unknown): string =>
  Array.isArray(v)
    ? `[${v.map(canon).join(",")}]`
    : v && typeof v === "object"
      ? `{${Object.keys(v).sort().map((k) => `${JSON.stringify(k)}:${canon((v as Record<string, unknown>)[k])}`).join(",")}}`
      : JSON.stringify(v);

type Manifest = { dependencies?: object; optionalDependencies?: object; dist?: { integrity?: string } };
type Packument = { time?: Record<string, string>; versions?: Record<string, Manifest> };

const base = (await readLock(basePath)).packages;
const next = (await readLock(newPath)).packages;
const had = new Set(Object.values(base).map((e) => e[0]));
const changed = Object.entries(next)
  .filter(([key, e]) => !(key in base) || canon(base[key]) !== canon(e))
  .sort(([a], [b]) => a.localeCompare(b));

let fails = 0;
const fail = (msg: string) => {
  console.log(`FAIL  ${msg}`);
  fails++;
};
const packuments = new Map<string, Packument | Error>();
for (const [key, e] of changed) {
  const id = String(e[0]);
  if (!isRegistryEntry(e)) {
    fail(`${key}: ${id} — not a default-registry entry`);
    continue;
  }
  const name = idName(id);
  const version = idVersion(id);
  if (!packuments.has(name)) {
    try {
      const res = await fetch(`${registry}/${name.replace("/", "%2f")}`);
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      packuments.set(name, (await res.json()) as Packument);
    } catch (err) {
      packuments.set(name, err as Error);
    }
  }
  const doc = packuments.get(name);
  if (doc instanceof Error || !doc) {
    fail(`${key}: ${id} — no packument from ${registry} (${(doc as Error)?.message}); never a pass on a missing answer`);
    continue;
  }
  const manifest = doc.versions?.[version];
  if (!manifest) {
    fail(`${key}: ${id} — the registry has no ${version}`);
    continue;
  }
  const meta = e[2] as Manifest;
  // A registry manifest may list an optional dependency under BOTH
  // dependencies and optionalDependencies (dompurify@3.4.17 does); bun
  // writes it once, as optional. So `dependencies` is compared with the
  // optional names removed on both sides; a forged extra still differs.
  const own = (m: Manifest) => {
    const d = { ...((m.dependencies ?? {}) as Record<string, string>) };
    for (const k of Object.keys(m.optionalDependencies ?? {})) delete d[k];
    return d;
  };
  const forged = [
    canon(own(meta)) !== canon(own(manifest)) && "dependencies",
    canon(meta.optionalDependencies ?? {}) !== canon(manifest.optionalDependencies ?? {}) && "optionalDependencies",
  ].filter((f): f is string => typeof f === "string");
  if (forged.length) {
    fail(`${key}: ${id} — ${forged.join(" and ")} differ from the registry's`);
    continue;
  }
  if (e[3] !== manifest.dist?.integrity) {
    fail(`${key}: ${id} — integrity differs from the registry's`);
    continue;
  }
  if (had.has(id)) {
    console.log(`OK    ${key}: ${id} — matches the registry (an existing release)`);
    continue;
  }
  if (exempt.has(id)) {
    console.log(`OK    ${key}: ${id} — matches the registry; the lowest safe release of a package this fix clears, age-exempt`);
    continue;
  }
  const published = Date.parse(doc.time?.[version] ?? "") / 1000;
  if (!Number.isFinite(published)) {
    fail(`${key}: ${id} — the registry lists no publish time for ${version}`);
    continue;
  }
  const age = now - published;
  if (age < minAge) fail(`${key}: ${id} — published ${Math.floor(age / 3600)} h ago, under the ${minAge / 3600} h minimum`);
  else console.log(`OK    ${key}: ${id} — matches the registry; published ${Math.floor(age / 86400)} d ago`);
}
if (!changed.length) console.log("OK    no package entry changed");
if (fails) {
  console.log(`${fails} failure(s)`);
  process.exit(1);
}
