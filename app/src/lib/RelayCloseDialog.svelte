<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The close prompt for an unsaved relay draft (release-readiness T4 E,
     PRD ux.md "E implementation contract"; scene 8 of
     ux/relay-compare.html). Mounted by the shell so it shows over any
     pane: the app core holds the window's close while a draft exists
     (close_guard.rs) and raises `relays.closePrompt`. Save is save-only
     and uses the same guarded write as the pane; a conflict or failure
     keeps the window open and says why. -->
<script lang="ts">
  import { closeDiscard, closeKeepEditing, closeSave, relays } from "./relays.svelte";

  let el: HTMLDialogElement | undefined = $state();
  $effect(() => {
    if (relays.closePrompt && el && !el.open) el.showModal();
    if (!relays.closePrompt && el?.open) el.close();
  });
</script>

<dialog
  bind:this={el}
  class="close-prompt"
  aria-labelledby="relay-close-title"
  oncancel={(e) => {
    e.preventDefault();
    closeKeepEditing();
  }}
>
  <h3 id="relay-close-title">Save your relay changes?</h3>
  <p>Saving does not restart the daemon. Changes take effect at its next restart.</p>
  <!-- Reserved line (no-CLS): a failed close-time save. -->
  <p class="err-line">{relays.closeError ?? ""}</p>
  <div class="dialog-actions">
    <button class="btn" disabled={relays.busy !== null} onclick={() => closeDiscard()}>Discard</button>
    <button class="btn" disabled={relays.busy !== null} onclick={() => closeKeepEditing()}>
      Keep editing
    </button>
    <button class="btn primary" disabled={relays.busy !== null} onclick={() => closeSave()}>
      {relays.busy === "save" ? "Saving…" : "Save"}
    </button>
  </div>
</dialog>

<style>
  .close-prompt {
    max-width: 460px;
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 16px 18px;
    font-size: 13px;
  }

  h3 {
    margin: 0 0 10px;
    font-size: 15px;
  }

  .err-line {
    min-height: 1.5em;
    margin: 6px 0 0;
    color: var(--err);
  }

  .dialog-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 10px;
  }
</style>
