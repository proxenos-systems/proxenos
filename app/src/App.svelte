<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Dustin Douglas

     The control-plane shell (v1.0/8.3): sidebar nav + pane area. The
     Status pane is live (daemon connect/status/disconnect over the
     typed invoke wrappers); the other panes are stubs that land with
     their phase-8 milestones. -->
<script lang="ts">
  import Symbolon from "./lib/Symbolon.svelte";
  import {
    daemonCapabilities,
    daemonConnect,
    daemonDisconnect,
    daemonStatus,
    describeError,
    type DaemonStatus,
    type SessionCapability,
  } from "./lib/ipc";

  const panes = [
    "Status",
    "Recipes",
    "Pools",
    "Routing",
    "Credentials",
  ] as const;
  type Pane = (typeof panes)[number];

  let active: Pane = $state("Status");
  let status: DaemonStatus = $state({
    connected: false,
    daemon_version: null,
    session_id: null,
    user_handle: null,
    capabilities_issued: null,
    socket_path: null,
  });
  let capabilities: SessionCapability[] = $state([]);
  let busy = $state(false);
  let error: string | null = $state(null);

  async function withBusy(op: () => Promise<DaemonStatus>) {
    busy = true;
    error = null;
    try {
      status = await op();
      // Capability discovery rides every status transition: show what
      // the session holds, or nothing when there is no session.
      capabilities = status.connected ? await daemonCapabilities() : [];
    } catch (e) {
      error = describeError(e);
    } finally {
      busy = false;
    }
  }

  // First paint reflects reality, not an assumed "disconnected".
  $effect(() => {
    void withBusy(daemonStatus);
  });
</script>

<div class="shell">
  <aside class="sidebar">
    <div class="masthead">
      <span class="mark"><Symbolon size={26} /></span>
      <span class="title">Proxenos</span>
    </div>
    <nav>
      {#each panes as pane (pane)}
        <button
          class="nav-item"
          class:active={active === pane}
          onclick={() => (active = pane)}
        >
          {pane}
        </button>
      {/each}
    </nav>
    <div class="conn-dot" class:up={status.connected}>
      {status.connected ? "connected" : "disconnected"}
    </div>
  </aside>

  <main class="pane">
    {#if active === "Status"}
      <h1>Daemon</h1>
      <div class="actions">
        {#if status.connected}
          <button disabled={busy} onclick={() => withBusy(daemonDisconnect)}>
            Disconnect
          </button>
          <button disabled={busy} onclick={() => withBusy(daemonStatus)}>
            Refresh
          </button>
        {:else}
          <button
            class="primary"
            disabled={busy}
            onclick={() => withBusy(() => daemonConnect())}
          >
            Connect
          </button>
        {/if}
      </div>
      {#if error}
        <p class="error">{error}</p>
      {/if}
      <dl class="facts">
        <dt>State</dt>
        <dd class={status.connected ? "ok" : "muted"}>
          {status.connected ? "connected" : "disconnected"}
        </dd>
        <dt>Daemon version</dt>
        <dd>{status.daemon_version ?? "—"}</dd>
        <dt>Session</dt>
        <dd class="mono">{status.session_id ?? "—"}</dd>
        <dt>User</dt>
        <dd>{status.user_handle ?? "—"}</dd>
        <dt>Capabilities issued</dt>
        <dd>{status.capabilities_issued ?? "—"}</dd>
        <dt>Socket</dt>
        <dd class="mono">{status.socket_path ?? "—"}</dd>
      </dl>
      {#if status.connected}
        <h2>Session capabilities</h2>
        {#if capabilities.length === 0}
          <p class="muted">None.</p>
        {:else}
          <table class="caps">
            <thead>
              <tr>
                <th>Grant kind</th>
                <th>Label</th>
                <th>Binding</th>
                <th>Expires</th>
              </tr>
            </thead>
            <tbody>
              {#each capabilities as cap (cap.id)}
                <tr class:revoked={cap.revoked}>
                  <td class="mono">{cap.grant_kind}</td>
                  <td>{cap.label || "—"}</td>
                  <td>{cap.binding}</td>
                  <td class="mono">{cap.expires_at || "—"}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      {/if}
    {:else}
      <h1>{active}</h1>
      <p class="muted">This pane arrives with a later phase-8 milestone.</p>
    {/if}
  </main>
</div>

<style>
  .shell {
    display: grid;
    grid-template-columns: 200px 1fr;
    height: 100vh;
  }

  .sidebar {
    display: flex;
    flex-direction: column;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border);
    padding: 14px 10px;
    gap: 14px;
  }

  .masthead {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 2px 8px;
    color: var(--brand);
  }

  .mark {
    display: flex;
  }

  .title {
    font-size: 16px;
    font-weight: 650;
    letter-spacing: 0.2px;
    color: var(--fg);
  }

  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .nav-item {
    text-align: left;
    padding: 7px 10px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--fg-muted);
    font: inherit;
    cursor: pointer;
  }

  .nav-item:hover {
    background: rgba(0, 123, 167, 0.08);
  }

  .nav-item.active {
    background: rgba(0, 123, 167, 0.12);
    color: var(--brand);
    font-weight: 600;
  }

  .conn-dot {
    margin-top: auto;
    padding: 4px 10px;
    font-size: 12px;
    color: var(--fg-muted);
  }

  .conn-dot::before {
    content: "";
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    margin-right: 7px;
    background: var(--fg-muted);
  }

  .conn-dot.up::before {
    background: var(--ok);
  }

  .pane {
    padding: 26px 32px;
    overflow-y: auto;
  }

  h1 {
    font-size: 19px;
    margin: 0 0 16px;
  }

  h2 {
    font-size: 15px;
    margin: 26px 0 10px;
  }

  .caps {
    border-collapse: collapse;
    max-width: 760px;
    width: 100%;
  }

  .caps th,
  .caps td {
    text-align: left;
    padding: 5px 14px 5px 0;
    border-bottom: 1px solid var(--border);
  }

  .caps th {
    color: var(--fg-muted);
    font-weight: 600;
    font-size: 12px;
  }

  .caps tr.revoked td {
    color: var(--fg-muted);
    text-decoration: line-through;
  }

  .actions {
    display: flex;
    gap: 8px;
    margin-bottom: 18px;
  }

  .actions button {
    padding: 6px 16px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    cursor: pointer;
  }

  .actions button.primary {
    background: var(--brand);
    border-color: var(--brand);
    color: #fff;
  }

  .actions button:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .facts {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 6px 22px;
    margin: 0;
    max-width: 640px;
  }

  .facts dt {
    color: var(--fg-muted);
  }

  .facts dd {
    margin: 0;
  }

  .mono {
    font-family: ui-monospace, Menlo, monospace;
    font-size: 13px;
  }

  .ok {
    color: var(--ok);
    font-weight: 600;
  }

  .muted {
    color: var(--fg-muted);
  }

  .error {
    color: var(--err);
    max-width: 640px;
  }
</style>
