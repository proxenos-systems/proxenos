// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The recipe editor's rules for a row's private-address opt-in (owed t13/27).

import { describe, expect, it } from "vitest";
import type { AllowedDestinationView } from "../src/lib/bindings/AllowedDestinationView";
import { offersPrivateBox, setPrivateOptIn } from "../src/lib/privateOptIn";

const row = (over: Partial<AllowedDestinationView> = {}): AllowedDestinationView => ({
  pattern: "nas.lan.example",
  ports: [443],
  protocols: ["https"],
  ...over,
});

describe("the private address box", () => {
  const read = new Map([
    ["nas.lan.example", true],
    ["seat.mesh", false],
  ]);

  it.each([
    ["the core says it applies", row(), true],
    ["the core says it does not", row({ pattern: "seat.mesh" }), false],
    ["the host has no answer yet", row({ pattern: "new.lan.example" }), false],
    [
      "a mesh row already carries it",
      row({ pattern: "seat.mesh", allow_private_addresses: true }),
      true,
    ],
    [
      "it is on and the host has no answer yet",
      row({ pattern: "new.lan.example", allow_private_addresses: true }),
      true,
    ],
  ])("is offered as the row needs: %s", (_case, r, offered) => {
    expect(offersPrivateBox(r, read)).toBe(offered);
  });

  it("turned on and off again leaves the row as it was loaded", () => {
    const r = row();
    setPrivateOptIn(r, true);
    expect(r.allow_private_addresses).toBe(true);
    setPrivateOptIn(r, false);
    expect(Object.keys(r)).toEqual(Object.keys(row()));
  });
});
