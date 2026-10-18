<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     A pane's opening line (PRD ux.md D1): one short ruled lede under the
     h1, and — when the pane has a long form — an (i) button that opens a
     right-hand About sheet carrying that text verbatim. The sheet is a
     fixed overlay (out of flow): opening it changes neither the table
     widths nor the content position underneath (no-CLS). Close and Escape
     return focus to the (i). A pane with no long form passes no children
     and gets no (i). -->
<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import Icon from "./icons/Icon.svelte";

  let {
    pane,
    lede,
    children,
  }: { pane: string; lede: string; children?: Snippet } = $props();

  let open = $state(false);
  let opener: HTMLButtonElement | undefined = $state();
  let closer: HTMLButtonElement | undefined = $state();
  const sheetId = $derived(`about-${pane.toLowerCase().replace(/\W+/g, "-")}`);

  async function show() {
    open = true;
    // After the sheet renders: focus moves into it.
    await tick();
    closer?.focus();
  }

  function hide() {
    open = false;
    opener?.focus();
  }
</script>

<div class="lede-wrap">
  <p class="lede">{lede}</p>
  {#if children}
    <button
      bind:this={opener}
      class="about-btn"
      aria-label={`About ${pane}`}
      title={`About ${pane}`}
      aria-expanded={open}
      aria-controls={sheetId}
      onclick={() => (open ? hide() : show())}
    >
      <Icon name="info" />
    </button>
  {/if}
</div>

{#if children && open}
  <div
    id={sheetId}
    class="sheet"
    role="dialog"
    aria-modal="false"
    aria-labelledby={`${sheetId}-title`}
    tabindex="-1"
    onkeydown={(e) => {
      if (e.key === "Escape") hide();
    }}
  >
    <h2 id={`${sheetId}-title`}>About {pane}</h2>
    <div class="body">{@render children()}</div>
    <button bind:this={closer} class="btn" onclick={() => hide()}>Close</button>
  </div>
{/if}

<style>
  .lede-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: -8px 0 16px;
    max-width: 760px;
  }

  .lede {
    margin: 0;
    color: var(--fg-muted);
  }

  .about-btn {
    display: inline-flex;
    align-items: center;
    padding: 3px;
    border: 1px solid transparent;
    border-radius: 50%;
    background: transparent;
    color: var(--fg-muted);
    cursor: pointer;
  }

  .about-btn:hover,
  .about-btn[aria-expanded="true"] {
    color: var(--brand-text);
    background: var(--brand-hover);
  }

  .sheet {
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 20;
    width: min(360px, 100%);
    overflow-y: auto;
    padding: 22px 22px 18px;
    background: var(--bg);
    color: var(--fg);
    border-left: 1px solid var(--border);
    box-shadow: -6px 0 18px var(--shadow);
  }

  .sheet h2 {
    margin: 0 0 12px;
    font-size: 15px;
  }

  .body {
    font-size: 13px;
    line-height: 1.55;
    margin-bottom: 16px;
  }

  .body :global(p) {
    margin: 0 0 10px;
  }

  .body :global(h3) {
    margin: 14px 0 6px;
    font-size: 13px;
  }

  .body :global(ul) {
    margin: 0 0 10px;
    padding-left: 18px;
  }
</style>
