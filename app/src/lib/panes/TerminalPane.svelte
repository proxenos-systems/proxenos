<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The terminal pane (v1.0/8.5): xterm.js over the tag-91 PTY pipe.
     The pane stays MOUNTED across pane switches (App.svelte hides it
     instead of unmounting) — sessions are app-level state and a pane
     switch must never hang up a PTY. Each session's xterm DOM node is
     adopted into the host when it becomes active. -->
<script lang="ts">
  import PaneLede from "../PaneLede.svelte";
  import "@xterm/xterm/css/xterm.css";
  import { attach, closeTerminal, terminalFor } from "../attach.svelte";
  import InstructionsMark from "../InstructionsMark.svelte";
  import { ui } from "../ui.svelte";

  let host: HTMLDivElement | undefined = $state();
  let confirmClose: string | null = $state(null);

  // Adopt the active session's terminal into the host when the active
  // session changes or the pane becomes visible. `term.open` is
  // once-per-terminal; afterwards the element is reparented.
  $effect(() => {
    const id = attach.active;
    const visible = ui.active === "Terminal";
    if (!host || !id || !visible) return;
    const t = terminalFor(id);
    if (!t) return;
    host.replaceChildren();
    if (t.term.element) {
      host.appendChild(t.term.element);
    } else {
      t.term.open(host);
    }
    t.fit.fit();
    t.term.focus();
  });

  // Keep the PTY's winsize matched to the pane (fit() triggers
  // term.onResize, which sends the resize frame).
  $effect(() => {
    if (!host) return;
    const observer = new ResizeObserver(() => {
      const id = attach.active;
      if (!id || ui.active !== "Terminal") return;
      terminalFor(id)?.fit.fit();
    });
    observer.observe(host);
    return () => observer.disconnect();
  });

  async function closeSession(id: string) {
    const s = attach.sessions.find((s) => s.attachId === id);
    // A live session gets a two-click confirm (close = hangup, no
    // reattach in v1.0); an exited one closes immediately.
    if (s?.status === "open" && confirmClose !== id) {
      confirmClose = id;
      setTimeout(() => {
        if (confirmClose === id) confirmClose = null;
      }, 3000);
      return;
    }
    confirmClose = null;
    await closeTerminal(id);
  }
</script>

<div class="pane-head">
  <h1>Terminal</h1>
</div>
<PaneLede pane="Terminal" lede="Sessions inside sandboxes. Closing one hangs it up.">
  <p>
    Interactive sessions inside sandboxes, attached over the daemon's
    PTY channel. Launch a recipe with “Launch &amp; attach”, or attach
    to a running sandbox, from the Sandboxes pane. Closing a session
    hangs it up (the in-sandbox process gets SIGHUP) — there is no
    reattach in v1.0.
  </p>
</PaneLede>

{#if attach.sessions.length === 0}
  <p class="muted">No sessions open.</p>
{:else}
  <div class="tabs">
    {#each attach.sessions as s (s.attachId)}
      <div
        class="tab"
        class:active={attach.active === s.attachId}
        class:exited={s.status === "exited"}
      >
        <button class="tab-label" onclick={() => (attach.active = s.attachId)}>
          {s.title}
          {#if s.status === "exited"}
            <span class="exit-note">
              {s.signal != null
                ? `sig ${s.signal}`
                : s.exitCode != null
                  ? `exit ${s.exitCode}`
                  : "closed"}
            </span>
          {/if}
        </button>
        {#if s.status === "open"}
          <InstructionsMark sandboxId={s.sandboxId} />
        {/if}
        <button
          class="tab-close"
          class:danger={confirmClose === s.attachId}
          title={s.status === "open"
            ? "Close (hangs up the session)"
            : "Close"}
          onclick={() => closeSession(s.attachId)}
        >
          {confirmClose === s.attachId ? "confirm" : "✕"}
        </button>
      </div>
    {/each}
  </div>
  <div class="term-host" bind:this={host}></div>
{/if}

<style>
  .pane-head {
    display: flex;
    align-items: baseline;
    gap: 12px;
  }

  .tabs {
    display: flex;
    gap: 4px;
    margin-bottom: 8px;
    flex-wrap: wrap;
  }

  .tab {
    display: inline-flex;
    align-items: center;
    border: 1px solid var(--border);
    border-radius: 7px 7px 0 0;
    background: var(--bg-sidebar);
    overflow: hidden;
  }

  .tab.active {
    --instructions-mark: var(--term-fg);
    background: var(--term-bg);
    border-color: var(--term-bg);
  }

  .tab.exited {
    opacity: 0.7;
  }

  .tab-label {
    border: none;
    background: transparent;
    font: inherit;
    font-size: 12px;
    padding: 5px 8px 5px 12px;
    color: var(--fg-muted);
    cursor: pointer;
  }

  .tab.active .tab-label {
    color: var(--term-fg);
  }

  .exit-note {
    margin-left: 6px;
    font-size: 11px;
    color: var(--warn);
  }

  .tab-close {
    border: none;
    background: transparent;
    font: inherit;
    font-size: 11px;
    padding: 5px 9px;
    color: var(--fg-muted);
    cursor: pointer;
  }

  .tab-close:hover,
  .tab-close.danger {
    color: var(--err);
  }

  /* The terminal carries its own dark scheme regardless of app theme —
     it is a window into the sandbox, not an app surface. */
  .term-host {
    /* 150px of pane chrome + the always-present PaneLede row, which
       moves the content below the head down 16px (measured: the head
       block's bottom edge 87px -> 103px at the base and this change). */
    height: calc(100vh - 166px);
    background: var(--term-bg);
    border-radius: 0 8px 8px 8px;
    padding: 8px;
  }
</style>
