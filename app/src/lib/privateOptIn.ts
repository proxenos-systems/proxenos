// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The recipe editor's two rules for a destination row's private-address
// opt-in (owed t13/27). Svelte-free, so vitest pins them (app/tests/).

import type { AllowedDestinationView } from "./bindings/AllowedDestinationView";

/** Whether the row's Private address box is offered. `appliesByHost` holds
 * the app core's answer (`false` on a `.mesh` name) by the host text it was
 * read for. A row that carries the opt-in always is, so it can be turned
 * off; a host with no answer yet is not, so a `.mesh` row never slips in. */
export function offersPrivateBox(
  row: AllowedDestinationView,
  appliesByHost: ReadonlyMap<string, boolean>,
): boolean {
  return row.allow_private_addresses === true || (appliesByHost.get(row.pattern) ?? false);
}

/** Off removes the field rather than writing `false`, so a row turned on and
 * off again is the row that was loaded. */
export function setPrivateOptIn(row: AllowedDestinationView, on: boolean): void {
  if (on) row.allow_private_addresses = true;
  else delete row.allow_private_addresses;
}
