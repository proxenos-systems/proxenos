// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The background-refresh cadence ladder and its persisted-value parser.
// Rune-free on purpose: `settings.svelte.ts` holds the reactive state, and
// this module stays plain TypeScript so the parse can be exercised outside
// the Svelte compiler.

export const DEFAULT_REFRESH_MS = 10_000;

/** The friendly cadence ladder the Settings dropdown offers; `0` = Off
 * (no background refresh — the operator reloads by hand). */
export const REFRESH_OPTIONS = [
  { label: "Off", ms: 0 },
  { label: "Every 5s", ms: 5_000 },
  { label: "Every 10s", ms: 10_000 },
  { label: "Every 30s", ms: 30_000 },
  { label: "Every 60s", ms: 60_000 },
] as const;

/** The cadence a persisted value names: a known ladder value as stored
 * (a stored `"0"` is an operator's explicit Off), anything else — absent,
 * empty, stale, garbage — the default.
 *
 * The absent and empty cases are checked before coercing because
 * `Number(null)` and `Number("")` are both `0`, which IS a ladder value
 * (Off): coercing first turned a fresh profile's missing key into Off
 * (future/0071). */
export function parseRefreshMs(raw: string | null): number {
  if (raw === null || raw.trim() === "") return DEFAULT_REFRESH_MS;
  const v = Number(raw);
  return REFRESH_OPTIONS.some((o) => o.ms === v) ? v : DEFAULT_REFRESH_MS;
}
