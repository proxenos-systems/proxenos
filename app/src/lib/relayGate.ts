// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What the Fleet pane says when a relay refuses this mesh. No text here points
// to a subscription: until customers get the offer, no released app tells them
// to subscribe (ADR 0028, decision 21). Svelte-free, so a test can read it.

import type { RelayGateClass } from "./bindings/RelayGateClass";

/** The banner above the relay table, for the `entitlement` class only. It says
 * what the relays did, not what the mesh lacks: a mesh that has access is
 * refused the same way while this machine holds no valid voucher. */
export const NO_ACCESS_BANNER = {
  lead: "These relays refused this mesh.",
  rest: "Use your own relay, or run LAN-only. This mesh keeps working on every path except these relays.",
} as const;

/** Short Health-cell text per deny class; the sentence and the relay's own
 * (untrusted) text ride the tooltip, so a long refusal never wraps the cell
 * and shifts the table. */
export function gateBadge(cls: RelayGateClass): string {
  if (cls === "entitlement") return "no access";
  if (cls === "unauthorized") return "not admitted";
  if (cls === "transient") return "unreachable";
  return "";
}
