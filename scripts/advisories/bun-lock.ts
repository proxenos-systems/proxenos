// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The bun.lock reading both of the advisories lane's lockfile checks share
// (bun-lock-guard.ts, bun-lock-age.ts). One copy on purpose: the guard's
// closure is sound only because the age check verifies the same changed
// entries, so the two must agree on what a registry entry is and on when an
// entry changed.

export type Meta = Record<string, Record<string, string> | unknown>;
export type Entry = [string, string, Meta, string] | unknown[];
export type Lock = { packages: Record<string, Entry>; [k: string]: unknown };

export const readLock = async (path: string): Promise<Lock> => Bun.JSONC.parse(await Bun.file(path).text()) as Lock;
export const idName = (id: string) => id.slice(0, id.lastIndexOf("@"));
export const idVersion = (id: string) => id.slice(id.lastIndexOf("@") + 1);
// A default-registry entry: [id, "", meta, integrity].
export const isRegistryEntry = (e: Entry) =>
  e.length === 4 && typeof e[0] === "string" && e[1] === "" && typeof e[2] === "object" && typeof e[3] === "string";
// Bun.JSONC keeps the file's key order and bun serializes deterministically,
// but compare order-free anyway: a reorder is not a change.
export const canon = (v: unknown): string =>
  Array.isArray(v)
    ? `[${v.map(canon).join(",")}]`
    : v && typeof v === "object"
      ? `{${Object.keys(v).sort().map((k) => `${JSON.stringify(k)}:${canon((v as Record<string, unknown>)[k])}`).join(",")}}`
      : JSON.stringify(v);
