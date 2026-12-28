// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The way from the app core's command to the page. A name that the core does not
// register fails only when it is called, and the app then never says that it is
// old. So this file mocks the call below ipc.ts, not ipc.ts itself.

import { readFileSync } from "node:fs";
import { expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const { checkReleaseAge, releaseAge } = await import("../src/lib/releaseAge.svelte");

const core = readFileSync(new URL("../src-tauri/src/lib.rs", import.meta.url), "utf8");

it("asks the release's age by a name that the app core has", async () => {
  invoke.mockResolvedValue("3 March 2027");
  await checkReleaseAge();
  expect(releaseAge.date).toBe("3 March 2027");
  expect(invoke.mock.calls).toEqual([["release_age_notice"]]);
  expect(core).toContain(invoke.mock.calls[0][0]);
});
