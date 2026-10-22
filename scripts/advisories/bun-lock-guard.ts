// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The advisories lane's narrow-change guard over a bun.lock re-resolve
// (.github/workflows/advisories.yml, the frontend-autofix jobs). Run by the
// repo-pinned bun (.bun-version); no dependencies, no network.
//
//   bun-lock-guard.ts <base.lock> <new.lock> <name>...
//
// Prints one `key: old -> new` line per changed package entry. Refuses
// (exit 1) a lockfile change outside the named packages and their own
// dependency closure (dependencies + optionalDependencies; NOT peers — a peer
// bump is exactly how #339 and #706 dragged @tauri-apps/* to 2.12), any change
// outside `packages`, any changed entry that resolves from somewhere other
// than the default registry, any changed entry whose key names a different
// package than its id (an alias or a swap: `"picomatch": ["attacker@1.0.0",
// ...]`), any changed key or id that is not a plain npm name and semver
// version (the change list goes into the run summary), and any change to an
// @tauri-apps/* entry at all:
// the npm side moves in lockstep with the Rust tauri crates, so that is a
// human's two-sided bump, never a lockfile-only fix.
//
// The fix itself is `bun audit fix` (bun >= 1.4: the lowest safe release
// inside every dependent's range). This guard exists because that command
// makes no narrowness promise of its own; #706 shows what an unguarded
// re-resolve does. The closure grows from the new lock's dependency lists
// too (a fixed release may add a dependency), which is sound only because
// bun-lock-age.ts holds every changed entry's lists and integrity to the
// registry's; the verify job runs both before it vouches for the lockfile.

type Meta = Record<string, Record<string, string> | unknown>;
type Entry = [string, string, Meta, string] | unknown[];
type Lock = { packages: Record<string, Entry>; [k: string]: unknown };

const OWN_DEP_FIELDS = ["dependencies", "optionalDependencies"];

const readLock = async (path: string): Promise<Lock> => Bun.JSONC.parse(await Bun.file(path).text()) as Lock;
const idName = (id: string) => id.slice(0, id.lastIndexOf("@"));
const entryName = (e: Entry) => (typeof e[0] === "string" ? idName(e[0]) : "");
// A bun.lock key is a path of package names ("vitest/picomatch",
// "@vitest/mocker/magic-string"); the entry is the last one.
const keyName = (key: string) => {
  const parts = key.split("/");
  return parts.length >= 2 && parts[parts.length - 2].startsWith("@") ? parts.slice(-2).join("/") : parts[parts.length - 1];
};
const NAME = /^(@[a-z0-9][a-z0-9._~-]*\/)?[a-z0-9][a-z0-9._~-]*$/i;
const KEY = /^((@[a-z0-9][a-z0-9._~-]*\/)?[a-z0-9][a-z0-9._~-]*\/)*(@[a-z0-9][a-z0-9._~-]*\/)?[a-z0-9][a-z0-9._~-]*$/i;
const SEMVER = /^\d+\.\d+\.\d+(-[0-9a-z.-]+)?(\+[0-9a-z.-]+)?$/i;
const isRegistryEntry = (e: Entry) =>
  e.length === 4 && typeof e[0] === "string" && e[1] === "" && typeof e[2] === "object" && typeof e[3] === "string";
const depMap = (meta: unknown, field: string) =>
  ((meta as Meta | undefined)?.[field] ?? {}) as Record<string, string>;
// Bun.JSONC keeps the file's key order and bun serializes deterministically,
// but compare order-free anyway: a reorder is not a change.
const canon = (v: unknown): string =>
  Array.isArray(v)
    ? `[${v.map(canon).join(",")}]`
    : v && typeof v === "object"
      ? `{${Object.keys(v).sort().map((k) => `${JSON.stringify(k)}:${canon((v as Record<string, unknown>)[k])}`).join(",")}}`
      : JSON.stringify(v);

function fail(code: number, msg: string): never {
  console.error(msg);
  process.exit(code);
}

const [basePath, newPath, ...names] = process.argv.slice(2);
if (!basePath || !newPath || !names.length) fail(2, "usage: bun-lock-guard.ts <base.lock> <new.lock> <name>...");

const base = await readLock(basePath);
const next = await readLock(newPath);
const violations: string[] = [];
for (const k of new Set([...Object.keys(base), ...Object.keys(next)])) {
  if (k !== "packages" && canon(base[k]) !== canon(next[k])) violations.push(`top-level "${k}" changed`);
}
const closure = new Set(names);
for (let grew = true; grew; ) {
  grew = false;
  for (const e of [...Object.values(base.packages), ...Object.values(next.packages)]) {
    if (!closure.has(entryName(e))) continue;
    for (const f of OWN_DEP_FIELDS) {
      for (const dep of Object.keys(depMap(e[2], f))) {
        if (!closure.has(dep)) {
          closure.add(dep);
          grew = true;
        }
      }
    }
  }
}
const changes: string[] = [];
for (const key of new Set([...Object.keys(base.packages), ...Object.keys(next.packages)])) {
  const was = base.packages[key];
  const now = next.packages[key];
  if (was && now && canon(was) === canon(now)) continue;
  const label = `${key}: ${was?.[0] ?? "(absent)"} -> ${now?.[0] ?? "(absent)"}`;
  const name = entryName(now ?? was);
  const ids = [was?.[0], now?.[0]].filter((id): id is string => typeof id === "string");
  if (!KEY.test(key) || ids.some((id) => !NAME.test(idName(id)) || !SEMVER.test(id.slice(id.lastIndexOf("@") + 1))))
    violations.push(`${JSON.stringify(key)}: a key or id that is not a plain npm name@version`);
  else if (ids.some((id) => idName(id) !== keyName(key))) violations.push(`${label}  [the key names a different package than the id]`);
  else if (!closure.has(name)) violations.push(`${label}  [outside the advisory closure]`);
  else if (name.startsWith("@tauri-apps/")) violations.push(`${label}  [@tauri-apps moves with the Rust tauri crates]`);
  else if (now && !isRegistryEntry(now)) violations.push(`${label}  [not a default-registry entry]`);
  else changes.push(label);
}
console.log(changes.length ? changes.join("\n") : "(no package changes)");
if (!changes.length) violations.push("no package changed at all");
if (violations.length) fail(1, `lockfile change is NOT narrow:\n${violations.join("\n")}`);
