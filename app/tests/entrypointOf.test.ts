// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import { expect, it } from "vitest";
import { entrypointOf } from "../src/lib/launchPlan";

it("Attach runs the program of the sandbox's own recipe, also when another has its name now", () => {
  // "pi" was removed and made again, and the old one's sandbox still runs.
  const recipes = [
    { id: "new", name: "pi", entrypoint: ["pi", "--new"] },
    { id: "other", name: "opencode", entrypoint: ["opencode"] },
  ];
  expect(entrypointOf("other", recipes)).toEqual(["opencode"]);
  expect(entrypointOf("old", recipes)).toEqual([]);
  expect(entrypointOf(null, recipes)).toEqual([]);
});
