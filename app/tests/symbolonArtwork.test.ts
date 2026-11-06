// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The symbolon is written out twice: in the app logo (src/lib/Symbolon.svelte,
// filled from the --logo token in src/app.css) and in the favicon
// (public/favicon.svg, filled with a literal colour). The two must draw the
// same paths in the same viewBox and colour. The Tauri icon.png and the
// phone app's icons are not checked here.

/// <reference types="node" />
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import logoSource from "../src/lib/Symbolon.svelte?raw";
import faviconSource from "../public/favicon.svg?raw";

// Read from disk: vitest does not process CSS, so a ?raw import of a .css
// file arrives empty.
const appCss = readFileSync(new URL("../src/app.css", import.meta.url), "utf8");

const paths = (src: string) => [...src.matchAll(/\bd="([^"]+)"/g)].map((m) => m[1]);
const viewBox = (src: string) => src.match(/\bviewBox="([^"]+)"/)?.[1];

describe("the symbolon artwork", () => {
  it("draws the same two paths in the logo and the favicon", () => {
    const logo = paths(logoSource);
    expect(logo).toHaveLength(2);
    expect(paths(faviconSource)).toEqual(logo);
  });

  it("uses the same viewBox in both", () => {
    expect(viewBox(logoSource)).toBe("-108 -108 216 216");
    expect(viewBox(faviconSource)).toBe(viewBox(logoSource));
  });

  it("fills the favicon with the --logo token's colour", () => {
    const token = appCss.match(/--logo:\s*(#[0-9a-fA-F]{6})/)?.[1];
    const fills = [...faviconSource.matchAll(/\bfill="(#[0-9a-fA-F]{6})"/g)].map((m) => m[1]);
    expect(token).toBeDefined();
    expect(fills).toHaveLength(2);
    for (const fill of fills) expect(fill.toLowerCase()).toBe(token!.toLowerCase());
  });
});
