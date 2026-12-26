// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// app/src/lib/launchPlan.ts (PR #642 D4/D5): the dialog's words for a role
// this build cannot name, keyed on the plan's explicit `known` flag.
import { test } from "node:test";
import assert from "node:assert/strict";
const mod = await import(process.env.LP_PATH ?? "../src/lib/launchPlan.ts");

const role = (o) => ({ role: "workspace", guest_path: "/workspace", read_write: true, known: true,
  pickable: true, required: true, managed: false, temporary: false, ...o });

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
  // `known`, never on the inferred required && !pickable && !managed.
  const roles = [role({ role: "future", pickable: false, required: true, known: true })];
  assert.equal(mod.unknownRoleRefusal(roles), null);
});

test("a remembered folder that is not filled in is explained, optional or not", () => {
  const plan = (o) => ({ remembered_missing: false, remembered_link: false, ...o });
  const ask = "Choose a workspace folder.";
  const link = "The remembered workspace folder goes through a link.";
  const gone = "The remembered workspace folder is gone.";
  const line = (o, required, cleared = false) => mod.noWorkspaceLine(plan(o), required, cleared);
  assert.equal(line({}, true), ask);
  assert.equal(line({}, false), "");
  assert.equal(line({ remembered_link: true }, true), `${link} ${ask}`);
  assert.equal(line({ remembered_link: true }, false), link);
  assert.equal(line({ remembered_missing: true }, true), `${gone} ${ask}`);
  assert.equal(line({ remembered_missing: true }, false), gone);
  // Cleared by the user: the remembered folder is no longer the reason.
  assert.equal(line({ remembered_link: true }, false, true), "");
  assert.equal(line({ remembered_missing: true }, true, true), ask);
});
