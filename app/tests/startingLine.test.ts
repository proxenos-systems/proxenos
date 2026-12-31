// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import { describe, expect, it } from "vitest";
import { startingLine } from "../src/lib/launchPlan";

describe("the line of a launch that runs", () => {
  it("counts minutes and seconds", () => {
    const clock = (ms: number) => startingLine(ms, false);
    expect(clock(0)).toBe("Starting, 0:00.");
    expect(clock(42_999)).toBe("Starting, 0:42.");
    expect(clock(60_000)).toBe("Starting, 1:00.");
    expect(clock(605_000)).toBe("Starting, 10:05.");
    // The computer's clock was set back.
    expect(clock(-3_000)).toBe("Starting, 0:00.");
  });

  it("speaks of a download only for a recipe with a setup step", () => {
    expect(startingLine(42_000, true)).toBe(
      "Starting, 0:42. The first launch may download the agent, which can take a few minutes.",
    );
  });
});
