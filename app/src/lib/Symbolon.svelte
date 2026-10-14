<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The app logo (PRD ux.md D2, ruled 2026-10-12): a plain filled circle
     in the brand cerulean — no split, no diamond. The symbolon artwork
     stays in proxenos_branding/ for the later branding pass (future/0068);
     the component keeps its name so that pass has one seam to replace. -->
<script lang="ts">
  let { size = 28 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 26 26" role="img" aria-label="Proxenos">
  <circle class="logo" cx="13" cy="13" r="13" />
</svg>

<style>
  /* A CSS property, not the fill presentation attribute: var() is not
     reliably resolved inside presentation attributes. */
  .logo {
    fill: var(--logo);
  }
</style>
