<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The unreadable-preferences line (operator ruling 2026-10-13): while the
     app-local preferences file cannot be read, nothing is written; Start
     fresh moves the file aside (never deletes it) and begins a new one. One
     component for every pane that reads preferences, so the wording and the
     error handling cannot drift: a failed Start fresh shows its error beside
     the button (which stays), and a successful one clears it and hands the
     new preferences back.
     Inline and always mounted by its caller's reserved line (no-CLS). -->
<script lang="ts">
  import { describeError, prefsStartFresh, type AppPrefsView } from "./ipc";

  let {
    unreadable,
    message,
    onfresh,
  }: {
    unreadable: string | null;
    message: string;
    onfresh: (prefs: AppPrefsView) => void;
  } = $props();

  let freshError: string | null = $state(null);

  // A failed Start fresh belongs to the read it answered: a new read (the
  // caller passes a new `unreadable`, as on every dialog open) clears it,
  // so a stale error never outlives the state it described.
  $effect(() => {
    void unreadable;
    freshError = null;
  });

  async function startFresh() {
    try {
      const next = await prefsStartFresh();
      freshError = null;
      onfresh(next);
    } catch (e) {
      freshError = describeError(e);
    }
  }
</script>

<!-- The button stays whenever the file is unreadable; a failed attempt
     (a transient EACCES, a locked file) adds its error beside it rather
     than replacing it, so Start fresh can always be retried. -->
<span class="prefs-fault" title={freshError ?? unreadable ?? ""}>
  {#if unreadable}
    {message}
    <button class="btn small" onclick={() => startFresh()}>Start fresh</button>
    {#if freshError}<span class="fresh-error">{freshError}</span>{/if}
  {/if}
</span>

<style>
  .prefs-fault {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    color: var(--warn);
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .fresh-error {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .btn.small {
    padding: 2px 10px;
    font-size: 12px;
  }
</style>
