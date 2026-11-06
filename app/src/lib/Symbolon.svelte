<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The app logo: the Proxenos symbolon mark, the split disc whose two
     halves key together, with the static seam. The master artwork is kept
     in the company records, outside this repo. favicon.svg carries the
     same paths and viewBox, and its fill is the --logo token's colour;
     tests/symbolonArtwork.test.ts holds those equal. The Tauri icon.png
     (rendered from favicon.svg) and the phone app's icons (#813) draw the
     same shape and are not checked by it. The seam is 10 units wide, as in
     the master artwork since 2026-11-04 (it was 6): each seam polyline sits
     2 units further out than before and the arcs keep their centres, so
     each arc starts 0.02 below its pole. future/0068's identity-derived
     seam is a later branding pass. The accessible name is the app's, not
     the artwork's. -->
<script lang="ts">
  let { size = 28 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="-108 -108 216 216" role="img" aria-label="Proxenos">
  <path
    class="logo"
    d="M-5 -99.98 A100 100 0 0 0 -5 99.98 L-5 82 L-29 58.5 L-5 35 L-5 23 L-28 0 L-5 -23 L-5 -35 L19 -58.5 L-5 -82 Z"
  />
  <path
    class="logo"
    d="M5 -99.98 A100 100 0 0 1 5 99.98 L5 82 L-19 58.5 L5 35 L5 23 L28 0 L5 -23 L5 -35 L29 -58.5 L5 -82 Z"
  />
</svg>

<style>
  /* A CSS property, not the fill presentation attribute: var() is not
     reliably resolved inside presentation attributes. */
  .logo {
    fill: var(--logo);
  }
</style>
