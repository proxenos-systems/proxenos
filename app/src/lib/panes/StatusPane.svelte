<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The daemon-connection pane (extracted from the 8.3 shell):
     connect / disconnect / refresh over the shared daemon state
     module, the connection facts, and the session-capability table. -->
<script lang="ts">
  import PaneLede from "../PaneLede.svelte";
  import { connect, daemon, disconnect, refresh } from "../daemon.svelte";
</script>

<h1>Status</h1>
<PaneLede pane="Status" lede="The daemon this app is connected to." />
<div class="actions">
  {#if daemon.status.connected}
    <button class="btn" disabled={daemon.busy} onclick={() => disconnect()}>
      Disconnect
    </button>
    <button class="btn" disabled={daemon.busy} onclick={() => refresh()}>
      Refresh
    </button>
  {:else}
    <button
      class="btn primary"
      disabled={daemon.busy}
      onclick={() => connect()}
    >
      Connect
    </button>
  {/if}
</div>
{#if daemon.error}
  <p class="error">{daemon.error}</p>
{/if}
<dl class="facts">
  <dt>State</dt>
  <dd class={daemon.status.connected ? "ok" : "muted"}>
    {daemon.status.connected ? "connected" : "disconnected"}
  </dd>
  <dt>Daemon version</dt>
  <dd>{daemon.status.daemon_version ?? "—"}</dd>
  <dt>Session</dt>
  <dd class="mono">{daemon.status.session_id ?? "—"}</dd>
  <dt>User</dt>
  <dd>{daemon.status.user_handle ?? "—"}</dd>
  <dt>Capabilities issued</dt>
  <dd>{daemon.status.capabilities_issued ?? "—"}</dd>
  <dt>Socket</dt>
  <dd class="mono">{daemon.status.socket_path ?? "—"}</dd>
</dl>
{#if daemon.status.connected}
  <h2>Session capabilities</h2>
  {#if daemon.capabilities.length === 0}
    <p class="muted">None.</p>
  {:else}
    <table class="data caps">
      <thead>
        <tr>
          <th>Grant kind</th>
          <th>Label</th>
          <th>Binding</th>
          <th>Expires</th>
        </tr>
      </thead>
      <tbody>
        {#each daemon.capabilities as cap (cap.id)}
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

<style>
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

  .caps {
    max-width: 760px;
  }

  .caps tr.revoked td {
    color: var(--fg-muted);
    text-decoration: line-through;
  }
</style>
