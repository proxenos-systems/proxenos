<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The app's icon set (PRD ux.md D2): hand-authored 16 px line icons,
     one stroke weight, painted in currentColor so they take the text
     colour (and the dark scheme) of whatever they sit in. No icon font,
     no dependency.

     Accessible name: pass `label` when the icon carries meaning on its
     own (a status glyph, an icon-only control) — it renders
     role="img" + aria-label + <title> (the hover text). Omit it ONLY when
     a visible text label beside the icon already names the thing (a nav
     item), and the icon is aria-hidden so a screen reader does not read
     the name twice. -->
<script lang="ts" module>
  /** Every drawable name. The nav set mirrors the panes; the glyph set
   * replaces the ✓ / ⚠ / ✗ / ⓘ / ↗ characters, which render differently
   * on every platform's fonts. */
  export type IconName =
    | "sandboxes"
    | "terminal"
    | "pools"
    | "routing"
    | "fleet"
    | "grants"
    | "credentials"
    | "status"
    | "settings"
    | "done"
    | "warning"
    | "refused"
    | "info"
    | "external";

  // Path data on a 16-unit grid (system.html#d2, the ruled set).
  const PATHS: Record<IconName, string[]> = {
    sandboxes: ["M4 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2Z", "M5 8l2 2 4-4"],
    terminal: ["M3.5 3h9A1.5 1.5 0 0 1 14 4.5v7a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5v-7A1.5 1.5 0 0 1 3.5 3Z", "M5 7l2 1.5L5 10", "M8.5 10H11"],
    pools: ["M3 4a5 2 0 1 0 10 0a5 2 0 1 0-10 0", "M3 4v8c0 1 2 2 5 2s5-1 5-2V4", "M3 8c0 1 2 2 5 2s5-1 5-2"],
    routing: ["M2 8h5", "M7 8l4-4h3", "M7 8l4 4h3"],
    fleet: ["M2 12a2 2 0 1 0 4 0a2 2 0 1 0-4 0", "M10 12a2 2 0 1 0 4 0a2 2 0 1 0-4 0", "M6 4a2 2 0 1 0 4 0a2 2 0 1 0-4 0", "M5.5 10.5L7 6", "M10.5 10.5L9 6", "M6 12h4"],
    grants: ["M8 2l5 2v4c0 3-2 5-5 6c-3-1-5-3-5-6V4Z", "M6 8l1.5 1.5 3-3"],
    credentials: ["M2.5 6a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0-7 0", "M8.5 8.5L14 14", "M12 12l1.5-1.5", "M10.5 10.5L12 9"],
    status: ["M2 8a6 6 0 1 0 12 0a6 6 0 1 0-12 0", "M8 4v4l3 2"],
    settings: ["M5.5 8a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0-5 0", "M8 1.5v2", "M8 12.5v2", "M1.5 8h2", "M12.5 8h2", "M3.4 3.4l1.4 1.4", "M11.2 11.2l1.4 1.4", "M3.4 12.6l1.4-1.4", "M11.2 4.8l1.4-1.4"],
    done: ["M3 8.5L6.5 12L13 4.5"],
    warning: ["M8 2l6.5 11.5h-13Z", "M8 6.5v3", "M8 11.5v.1"],
    refused: ["M4 4l8 8", "M12 4l-8 8"],
    info: ["M2 8a6 6 0 1 0 12 0a6 6 0 1 0-12 0", "M8 7v4", "M8 5v.1"],
    external: ["M6 3h7v7", "M13 3L5 11", "M3 6v7h7"],
  };
</script>

<script lang="ts">
  let {
    name,
    label,
    size = 16,
  }: { name: IconName; label?: string; size?: number } = $props();
</script>

{#if label}
  <svg
    class="icon"
    width={size}
    height={size}
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    role="img"
    aria-label={label}
  >
    <title>{label}</title>
    {#each PATHS[name] as d (d)}<path {d} />{/each}
  </svg>
{:else}
  <svg
    class="icon"
    width={size}
    height={size}
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    focusable="false"
  >
    {#each PATHS[name] as d (d)}<path {d} />{/each}
  </svg>
{/if}

<style>
  .icon {
    flex: none;
    vertical-align: -3px;
  }
</style>
