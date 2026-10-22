// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The advisories lane's package-age check over a bun.lock re-resolve
// (.github/workflows/advisories.yml, the frontend-autofix-commit job, before
// the App token is minted). Run by the repo-pinned bun (.bun-version); no
// dependencies; network only for the npm registry's publish times.
//
//   bun-lock-age.ts <base.lock> <new.lock> [<name@version>...]
//
// Every registry package entry new.lock has and base.lock does not (by
// name@version) must have been published at least MIN_AGE_SECONDS ago
// (default 3 days, operator ruling 2026-10-21), by the registry's
// `time[<version>]`. The exact name@version ids on the command line are
// exempt: the targets of the commit job's own `bun audit fix --dry-run`
// over the base lock, whose fresh fixed release is the point of the PR
// (`bun audit fix` lets exactly those through app/bunfig.toml's
// minimumReleaseAge too). Exact, never by name: a fix job that picked a
// fresher release of a fixed package than the lowest safe one is refused.
//
// Why a check and not only the bunfig: minimumReleaseAge steers a resolve
// and never rejects a lockfile, and the fix job that produced new.lock ran
// freshly resolved npm code. A compromised fix job could hand over a lock
// holding a days-old release inside the advisory closure; the closure guard
// would pass it, this does not. A missing or unreadable publish time fails.
//
// Environment (tests override): MIN_AGE_SECONDS, NPM_REGISTRY, NOW_EPOCH.
// Prints one line per new entry; exit 1 if any failed.

type Lock = { packages: Record<string, unknown[]> };

const readLock = async (path: string): Promise<Lock> => Bun.JSONC.parse(await Bun.file(path).text()) as Lock;
const idName = (id: string) => id.slice(0, id.lastIndexOf("@"));
const idVersion = (id: string) => id.slice(id.lastIndexOf("@") + 1);
// A default-registry entry: [id, "", meta, integrity]. Anything else is the
// closure guard's to refuse; here it fails too, since it has no publish time.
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

const had = new Set(Object.values((await readLock(basePath)).packages).map((e) => e[0]));
const added = new Map<string, unknown[]>();
for (const e of Object.values((await readLock(newPath)).packages)) {
  if (typeof e[0] === "string" && !had.has(e[0])) added.set(e[0], e);
}

let fails = 0;
const fail = (msg: string) => {
  console.log(`FAIL  ${msg}`);
  fails++;
};
const times = new Map<string, Record<string, string>>();
for (const [id, e] of [...added].sort(([a], [b]) => a.localeCompare(b))) {
  const name = idName(id);
  const version = idVersion(id);
  if (exempt.has(id)) {
    console.log(`OK    ${id} — the lowest safe release of a package this fix clears, exempt`);
    continue;
  }
  if (!isRegistryEntry(e)) {
    fail(`${id} — not a default-registry entry, so no publish time`);
    continue;
  }
  if (!times.has(name)) {
    try {
      const res = await fetch(`${registry}/${name.replace("/", "%2f")}`);
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      times.set(name, ((await res.json()) as { time?: Record<string, string> }).time ?? {});
    } catch (err) {
      fail(`${id} — no publish time from ${registry} (${(err as Error).message}); the check never passes on a missing answer`);
      continue;
    }
  }
  const published = Date.parse(times.get(name)?.[version] ?? "") / 1000;
  if (!Number.isFinite(published)) {
    fail(`${id} — the registry lists no publish time for ${version}`);
    continue;
  }
  const age = now - published;
  if (age < minAge) fail(`${id} — published ${Math.floor(age / 3600)} h ago, under the ${minAge / 3600} h minimum`);
  else console.log(`OK    ${id} — published ${Math.floor(age / 86400)} d ago`);
}
if (!added.size) console.log("OK    no package entry added");
if (fails) {
  console.log(`${fails} failure(s)`);
  process.exit(1);
}
