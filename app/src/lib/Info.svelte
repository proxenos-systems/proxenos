<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The (i) glyph (PRD ux.md D1, "the (i) rule"): explanatory text beside
     a badge, cell, control or heading lives here instead of an inline hint
     paragraph — hover shows it (title), a screen reader reads it
     (aria-label), and Tab, Enter, Space, a click or a tap opens it in a
     bubble, which Escape or leaving the glyph closes (infoBubble.ts). The
     glyph is inline and fixed-size and the bubble lies in the top layer, so
     neither shifts the layout around it (no-CLS). The pane's long form
     belongs in its About sheet (PaneLede), not here. -->
<script lang="ts">
  import Icon from "./icons/Icon.svelte";
  import { infoBubble } from "./infoBubble";

  // `glyph`: the (i) by default; `warning` for a cautionary note (a recipe
  // destination that may reach private addresses), painted in --warn.
  let { text, glyph = "info" }: { text: string; glyph?: "info" | "warning" } = $props();

  let glyphEl: HTMLElement | undefined = $state();
  let bubbleEl: HTMLElement | undefined = $state();
  let open = $state(false);

  $effect(() => {
    if (glyphEl && bubbleEl) return infoBubble(glyphEl, bubbleEl, (now) => (open = now));
  });
</script>

<!-- No title while the bubble is open: the sentence would show twice. The
     bubble is hidden from a screen reader, which has the label. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<span
  bind:this={glyphEl}
  class="info"
  class:warning={glyph === "warning"}
  role="img"
  aria-label={text}
  title={open ? undefined : text}
  tabindex="0"
>
  <Icon name={glyph} size={glyph === "info" ? 14 : 16} />
  <span bind:this={bubbleEl} class="bubble" popover="manual" aria-hidden="true">{text}</span>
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

  /* infoBubble.ts sets left and top. The text rules undo what a heading, a
     table head or a badge around the glyph hands down. */
  .bubble {
    display: none;
    position: fixed;
    inset: auto;
    margin: 0;
    width: max-content;
    max-width: min(360px, calc(100vw - 16px));
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    box-shadow: 0 4px 14px var(--shadow);
    cursor: auto;
    font-family: system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
    font-size: 13px;
    font-weight: normal;
    line-height: 1.5;
    letter-spacing: normal;
    text-align: left;
    text-transform: none;
    white-space: normal;
    overflow-wrap: anywhere;
  }

  .bubble:popover-open {
    display: block;
  }
</style>
