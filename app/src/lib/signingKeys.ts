// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The Grants pane's Signing keys pivot (PRD ux.md D11, 0213's records half),
// kept free of Svelte so it runs under a plain `node --test`. Decoded
// ssh-signing bindings only: a scheduled or expired record carries no
// binding, so it can never supply a key row. Each record stays whole under
// its key — never unioned with another record's constraints into a
// broader-looking permission.

import type { InstalledGrantsView } from "./bindings/InstalledGrantsView";

export type GrantRecord = NonNullable<InstalledGrantsView["installed_set"]>["records"][number];
export type SigningBinding = Extract<GrantRecord["binding"], { kind: "ssh_signing" }>;
export type SigningRecord = { record: GrantRecord; binding: SigningBinding };
export type SigningKey = { fingerprint: string; records: SigningRecord[] };

/** Keys in first-seen signed order; per key, its records in signed order. A
 * key a record names twice is listed once for it. */
export function signingKeys(records: GrantRecord[]): SigningKey[] {
  const byKey = new Map<string, SigningRecord[]>();
  for (const record of records) {
    if (record.binding.kind !== "ssh_signing") continue;
    const binding = record.binding;
    for (const fp of new Set(binding.key_fingerprints)) {
      const list = byKey.get(fp) ?? [];
      list.push({ record, binding });
      byKey.set(fp, list);
    }
  }
  return [...byKey.entries()].map(([fingerprint, rs]) => ({ fingerprint, records: rs }));
}

/** A fingerprint in readable chunks: the `SHA256:` prefix, then the body in
 * groups of four. Display only; Copy carries the exact string. */
export function chunked(fp: string): string {
  const colon = fp.indexOf(":");
  const head = colon >= 0 ? fp.slice(0, colon + 1) : "";
  const body = colon >= 0 ? fp.slice(colon + 1) : fp;
  return head + (body.match(/.{1,4}/g) ?? []).join(" ");
}
