// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The symbolon's two SVG paths are written out twice: in the app logo
// (src/lib/Symbolon.svelte) and in the favicon (public/favicon.svg). A
// change to the artwork edits both, or this fails.

import { describe, expect, it } from "vitest";
import logoSource from "../src/lib/Symbolon.svelte?raw";
import faviconSource from "../public/favicon.svg?raw";

const paths = (src: string) => [...src.matchAll(/\bd="([^"]+)"/g)].map((m) => m[1]);

describe("the symbolon artwork", () => {
  it("draws the same two paths in the logo and the favicon", () => {
    const logo = paths(logoSource);
    expect(logo).toHaveLength(2);
    expect(paths(faviconSource)).toEqual(logo);
  });
});
