<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The key of the local inference endpoint: show, copy, renew. The window
     holds the key only between Show and Hide; Copy goes through the app's core.
     Every row is always there, so nothing below it moves (no-CLS). -->
<script lang="ts">
  import {
    describeError,
    endpointKeyCopy,
    endpointKeyRenew,
    endpointKeyShow,
  } from "./ipc";

  let { disabled }: { disabled: boolean } = $props();

  let key: string | null = $state(null);
  let busy = $state(false);
  let said = $state("");
  let failed = $state(false);
  let dialogEl: HTMLDialogElement | undefined = $state();

  // The key goes when there is nothing to show it for.
  $effect(() => {
    if (disabled) {
      key = null;
      said = "";
    }
  });

  async function run(work: () => Promise<string>) {
    busy = true;
    said = "";
    try {
      said = await work();
      failed = false;
    } catch (e) {
      said = describeError(e);
      failed = true;
    } finally {
      busy = false;
    }
  }

  function show() {
    if (key !== null) {
      key = null;
      return;
    }
    void run(async () => {
      const read = await endpointKeyShow();
      if (!disabled) key = read;
      return "";
    });
  }

  function copy() {
    void run(async () => {
      await endpointKeyCopy();
      return "Copied.";
    });
  }

  function renew() {
    dialogEl?.close();
    key = null;
    void run(async () => {
      await endpointKeyRenew();
      return "There is a new key. It applies the next time the daemon starts.";
    });
  }
</script>

<div class="key">
  <code aria-label="The endpoint's key">{key ?? "••••••••••••••••"}</code>
  <button class="btn small show" disabled={disabled || busy} onclick={show}>
    {key === null ? "Show" : "Hide"}
  </button>
  <button class="btn small" disabled={disabled || busy} onclick={copy}>Copy</button>
  <button
    class="btn small"
    disabled={disabled || busy}
    onclick={() => dialogEl?.showModal()}
  >
    Make a new key
  </button>
</div>
<p class="said" class:failed role="status">{said}</p>

<dialog bind:this={dialogEl}>
  <h3>Make a new key?</h3>
  <p>
    The old key stops working when the daemon restarts. Every app that uses it
    needs the new one.
  </p>
  <div class="actions">
    <button class="btn" onclick={() => dialogEl?.close()}>Cancel</button>
    <button class="btn primary" onclick={renew}>Make a new key</button>
  </div>
</dialog>

<style>
  .key {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin: 8px 0 0;
  }

  /* A line of its own, above the buttons. */
  code {
    flex-basis: 100%;
    min-height: 1.5em;
    font-size: 12px;
    overflow-wrap: anywhere;
    user-select: text;
  }

  /* "Show" and "Hide" take the same room. */
  .show {
    min-width: 5em;
  }

  .said {
    min-height: 1.5em;
    margin: 5px 0 0;
    font-size: 12px;
    color: var(--fg-muted);
  }

  .said.failed {
    color: var(--warn);
  }

  dialog {
    max-width: 440px;
    padding: 20px 24px;
    border: 1px solid var(--border);
    border-radius: 10px;
  }

  dialog::backdrop {
    background: var(--backdrop);
  }

  h3 {
    margin: 0 0 10px;
    font-size: 15px;
  }

  .actions {
    display: flex;
    gap: 8px;
    justify-content: flex-end;
    margin: 18px 0 0;
  }
</style>
