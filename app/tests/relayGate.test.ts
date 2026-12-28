// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// app/src/lib/relayGate.ts: the Fleet pane's words for a refused relay
// (ADR 0028, decision 21; owed/release-readiness/t14/06).
import { describe, expect, test } from "vitest";
import type { RelayGateClass } from "../src/lib/bindings/RelayGateClass";
import { gateBadge, NO_ACCESS_BANNER } from "../src/lib/relayGate";

// A Record, so a new class does not compile until it has a badge here.
const BADGES: Record<RelayGateClass, string> = {
  none: "",
  entitlement: "no access",
  unauthorized: "not admitted",
  transient: "unreachable",
};
const CLASSES = Object.keys(BADGES) as RelayGateClass[];

describe("a refused relay", () => {
  test("has one badge per class", () => {
    for (const cls of CLASSES) expect(gateBadge(cls), cls).toBe(BADGES[cls]);
  });

  test("raises a banner that says what is missing and what works", () => {
    expect(NO_ACCESS_BANNER.lead).toBe("This mesh has no access to these Proxenos relays.");
    expect(NO_ACCESS_BANNER.rest).toBe(
      "Use your own relay, or run LAN-only. This mesh keeps working on every path except these relays.",
    );
  });

  test("never tells anybody to subscribe", () => {
    const texts = [...Object.values(NO_ACCESS_BANNER), ...CLASSES.map(gateBadge)];
    for (const text of texts) expect(text).not.toMatch(/subscri|LLM Root/i);
  });
});
