// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Settings sends the user of an old release to a guide in this repository. A
// released app shows that address for good, so the file must stay where it is.

import { existsSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

const GUIDE = "docs/user/updating.md";
const pane = readFileSync(
  new URL("../src/lib/panes/SettingsPane.svelte", import.meta.url),
  "utf8",
);

it("names a guide to updating by hand that is there", () => {
  expect(pane).toContain(`https://github.com/proxenos-systems/proxenos/blob/main/${GUIDE}`);
  expect(existsSync(new URL(`../../${GUIDE}`, import.meta.url))).toBe(true);
});
