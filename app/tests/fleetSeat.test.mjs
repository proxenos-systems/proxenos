// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// app/src/lib/fleetSeat.ts (PR #642 F2): the "This seat" visible line and
// its hover title come from one function of the key-binding state.
import { test } from "node:test";
import assert from "node:assert/strict";
const mod = await import(process.env.FS_PATH ?? "../src/lib/fleetSeat.ts");

test("an endpoint-only rotation reads as one, in the line and the title alike", () => {
  const line = mod.unnamedSeatText("rotation_pending");
  assert.equal(line, "endpoint key changed; rotation not yet installed");
  assert.equal(mod.seatTitle(null, "e7a1", "rotation_pending"), `${line}\ne7a1`);
});

test("an empty uuid is unnamed too, never an empty first line", () => {
  assert.equal(mod.seatTitle("", "e7a1", "not_in_installed_set"), "not in the installed set\ne7a1");
});

test("a named seat shows its full uuid", () => {
  assert.equal(mod.seatTitle("cf3c6ad5-4198-4b1a-967f-3f3bec254773", "e7a1", "matches"), "cf3c6ad5-4198-4b1a-967f-3f3bec254773\ne7a1");
});

test("only the not-in-set state claims the seat is outside the set", () => {
  assert.equal(mod.unnamedSeatText("not_in_installed_set"), "not in the installed set");
  for (const s of ["unavailable", null, undefined]) {
    // An unavailable key binding claims nothing (the seat may be a member).
    assert.equal(mod.unnamedSeatText(s), "not named by the daemon", String(s));
  }
});
