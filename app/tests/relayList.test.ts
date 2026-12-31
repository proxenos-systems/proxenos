// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What the Fleet pane says about the member list at the relay (owed
// release-readiness/t9/99): the relay's own answer, and nothing where there is none.

import { describe, expect, it } from "vitest";
import type { MeshCoordinatorConnView } from "../src/lib/bindings/MeshCoordinatorConnView";
import type { MeshMemberView } from "../src/lib/bindings/MeshMemberView";
import { relayListText } from "../src/lib/fleetSeat";

const RELAY = "7b43";
const MACHINE = "e7a1";

function member(endpoint_id: string, capability_pubkey: string): MeshMemberView {
  return {
    device_uuid: "22222222-2222-4222-8222-222222222222",
    endpoint_id,
    capability_pubkey,
    user_id: "operator",
    not_after: "2027-03-01T00:00:00Z",
    words: null,
  };
}

/** The relay's coordinator is the member without a key. */
const members = [member(RELAY, ""), member(MACHINE, "c1c1")];

function coordinator(over: Partial<MeshCoordinatorConnView>): MeshCoordinatorConnView {
  return {
    endpoint_id: RELAY,
    origin: "static",
    connected: true,
    has_installed_list: true,
    ...over,
  };
}

describe("relayListText", () => {
  it("says what the relay answered", () => {
    expect(relayListText(coordinator({}), members, true)).toBe("The relay has this list.");
    expect(relayListText(coordinator({ has_installed_list: false }), members, true)).toBe(
      "The relay does not have this list yet.",
    );
  });

  it("says nothing where nothing is known", () => {
    expect(relayListText(coordinator({ has_installed_list: null }), members, true)).toBeNull();
    expect(relayListText(coordinator({ connected: false }), members, true)).toBeNull();
  });

  it("says nothing from a frame that was kept after a failed read", () => {
    for (const has_installed_list of [true, false]) {
      expect(relayListText(coordinator({ has_installed_list }), members, false)).toBeNull();
    }
  });

  it("says nothing of a coordinator that has a key", () => {
    for (const has_installed_list of [true, false]) {
      const machine = coordinator({ endpoint_id: MACHINE, has_installed_list });
      expect(relayListText(machine, members, true)).toBeNull();
    }
  });

  it("says nothing of a coordinator that the list does not name", () => {
    expect(relayListText(coordinator({ endpoint_id: "ffff" }), members, true)).toBeNull();
    expect(relayListText(coordinator({}), [], true)).toBeNull();
  });
});
