<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The (i) glyph (PRD ux.md D1, "the (i) rule"): explanatory text beside
     a badge, cell, control or heading lives here instead of an inline hint
     paragraph — hover shows it (title), a screen reader reads it
     (aria-label), and a keyboard reaches it (tabindex). It is inline and
     fixed-size, so it never shifts the layout around it (no-CLS). The
     pane's long form belongs in its About sheet (PaneLede), not here. -->
<script lang="ts">
  import Icon from "./icons/Icon.svelte";

  // `glyph`: the (i) by default; `warning` for a cautionary note (a recipe
  // destination that may reach private addresses), painted in --warn.
  let { text, glyph = "info" }: { text: string; glyph?: "info" | "warning" } = $props();
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<span
  class="info"
  class:warning={glyph === "warning"}
  role="img"
  aria-label={text}
  title={text}
  tabindex="0"
>
  <Icon name={glyph} size={glyph === "info" ? 14 : 16} />
</span>

<style>
  .info {
    display: inline-flex;
    align-items: center;
    margin-left: 4px;
    color: var(--fg-muted);
    cursor: help;
    vertical-align: middle;
    font-weight: normal;
    border-radius: 50%;
  }

  .info:hover,
  .info:focus-visible {
    color: var(--brand-text);
  }

  .info.warning {
    color: var(--warn);
    margin-left: 0;
  }

  /* A visible cue for both variants: the warning keeps its colour, so the
     cue is a ring, not a colour change. */
  .info:hover {
    background: var(--brand-hover);
  }

  .info:focus-visible {
    outline: 2px solid var(--brand);
    outline-offset: 1px;
  }
</style>
