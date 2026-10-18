// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The Signing keys pivot (app/src/lib/signingKeys.ts, PRD ux.md D11): its
// pins, run by `scripts/gate.sh app` (`node --test app/tests/`). Plain
// `node:test` over the Svelte-free module; Node strips the TS types.
// SK_PATH points the suite at a spliced copy for a discrimination run.
import { test } from "node:test";
import assert from "node:assert/strict";
const mod = await import(process.env.SK_PATH ?? "../src/lib/signingKeys.ts");

const sign = (id, fps, extra = {}) => ({
  grant_id: id, human_in_loop: false, window_state: "in_window",
  binding: { kind: "ssh_signing", key_fingerprints: fps, kinds: ["userauth"], any_user: false,
    users: ["git"], any_destination: false, dest_hostkey_fingerprints: [], allow_unbound_destination: false,
    sshsig_namespaces: [], allow_self_requester: true, requester_device_uuids: [] },
  ...extra,
});

test("records pivot by key, each kept whole, signed order", () => {
  const a = sign("a", ["SHA256:k1"]);
  const b = sign("b", ["SHA256:k2", "SHA256:k1"]);
  const keys = mod.signingKeys([a, b]);
  assert.deepEqual(keys.map((k) => k.fingerprint), ["SHA256:k1", "SHA256:k2"]);
  assert.deepEqual(keys[0].records.map((r) => r.record.grant_id), ["a", "b"]);
  assert.equal(keys[0].records[1].binding, b.binding);
});

test("withheld and non-signing bindings supply no key row", () => {
  const w = { grant_id: "w", window_state: "scheduled", binding: { kind: "withheld" } };
  const adm = { grant_id: "s", binding: { kind: "ssh_admission", dialer_device_uuids: [], target_services: [] } };
  assert.deepEqual(mod.signingKeys([w, adm]), []);
});

test("a key named twice by one record lists that record once", () => {
  const keys = mod.signingKeys([sign("a", ["SHA256:k1", "SHA256:k1"])]);
  assert.equal(keys[0].records.length, 1);
});

test("chunked keeps the prefix and groups the body by four", () => {
  assert.equal(mod.chunked("SHA256:abcdefghij"), "SHA256:abcd efgh ij");
  assert.equal(mod.chunked("abcdef"), "abcd ef");
});
