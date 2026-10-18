// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// app/src/lib/launchPlan.ts (PR #642 D4/D5): the dialog's words for a role
// this build cannot name, keyed on the plan's explicit `known` flag.
import { test } from "node:test";
import assert from "node:assert/strict";
const mod = await import(process.env.LP_PATH ?? "../src/lib/launchPlan.ts");

const role = (o) => ({ role: "workspace", guest_path: "/workspace", read_write: true, known: true,
  pickable: true, required: true, app_supplied: false, temporary: false, ...o });

test("an unknown role that binds refuses the launch, naming it", () => {
  const roles = [role(), role({ role: "cache-v9", guest_path: "/cache", known: false, pickable: false })];
  assert.match(mod.unknownRoleRefusal(roles), /declares the role cache-v9/);
  assert.deepEqual(mod.unknownScratchNotes(roles), []);
});

test("an unknown role that is scratch is named, not refused", () => {
  const roles = [role({ required: false, temporary: true }),
    role({ role: "cache-v9", guest_path: "/cache", known: false, pickable: false, required: false, temporary: true })];
  assert.equal(mod.unknownRoleRefusal(roles), null);
  assert.deepEqual(mod.unknownScratchNotes(roles), ["/cache starts empty and is lost when the sandbox ends."]);
});

test("a KNOWN non-pickable required role is never called unknown", () => {
  // e.g. a future known role the app cannot pick: the refusal keys on
  // `known`, never on the inferred required && !pickable && !app_supplied.
  const roles = [role({ role: "future", pickable: false, required: true, known: true })];
  assert.equal(mod.unknownRoleRefusal(roles), null);
});
