// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import { describe, expect, it } from "vitest";
import { changeRecipe, recipeChange } from "../src/lib/recipeChange.svelte";

/** A change that ends when the test says so. */
function slowChange() {
  let end = () => {};
  const ended = new Promise<void>((resolve) => (end = resolve));
  return { change: () => ended, end };
}

describe("a change of a recipe", () => {
  it("is known from its press until its end", async () => {
    const { change, end } = slowChange();
    let atItsStart = false;
    const running = changeRecipe(() => {
      atItsStart = recipeChange.running;
      return change();
    });
    expect(atItsStart).toBe(true);
    await Promise.resolve();
    expect(recipeChange.running).toBe(true);
    end();
    await running;
    expect(recipeChange.running).toBe(false);
  });

  it("does not begin while another one runs, and leaves that one running", async () => {
    const { change, end } = slowChange();
    const running = changeRecipe(change);
    let begun = false;
    await changeRecipe(async () => {
      begun = true;
    });
    expect(begun).toBe(false);
    expect(recipeChange.running).toBe(true);
    end();
    await running;
  });

  it("is over when it fails, so the next one can begin", async () => {
    const failing = changeRecipe(() => Promise.reject(new Error("refused")));
    await expect(failing).rejects.toThrow("refused");
    let begun = false;
    await changeRecipe(async () => {
      begun = true;
    });
    expect(begun).toBe(true);
  });
});
