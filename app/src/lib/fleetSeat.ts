// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The Fleet pane's "This seat" text when the daemon names no seat uuid. The
// daemon resolves the uuid only by the LIVE endpoint, so an endpoint-only
// rotation lands here too: the text follows the same KeyBindingState as the
// key-binding badge below it, so the two can never disagree (PR #642 F2).
// Svelte-free, so `node --test` pins it (app/tests/).

import type { KeyBindingState } from "./bindings/KeyBindingState";

/** The visible line for a seat the daemon did not name. Only a state that
 * established a fact may claim one: an unavailable or absent key binding
 * claims nothing, since the seat may still be a member (a missing
 * capability key, say). */
export function unnamedSeatText(state: KeyBindingState | null | undefined): string {
  switch (state) {
    case "rotation_pending":
      return "endpoint key changed; rotation not yet installed";
    case "not_in_installed_set":
      return "not in the installed set";
    default:
      return "not named by the daemon";
  }
}

/** The row's hover title: the full uuid when named, else the same text as
 * the visible line, then the live endpoint id. An empty uuid counts as
 * unnamed, whatever shape it arrives in. */
export function seatTitle(
  deviceUuid: string | null | undefined,
  endpointId: string,
  state: KeyBindingState | null | undefined,
): string {
  return `${deviceUuid || unnamedSeatText(state)}\n${endpointId}`;
}
