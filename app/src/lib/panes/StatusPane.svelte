<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The daemon-connection pane (extracted from the 8.3 shell):
     connect / disconnect / refresh over the shared daemon state
     module, the connection facts (one Connection card, with the
     always-present "Run setup again"), and the session-capability
     table. -->
<script lang="ts">
  import PaneLede from "../PaneLede.svelte";
  import { connect, daemon, disconnect, refresh } from "../daemon.svelte";
  import { ui } from "../ui.svelte";
</script>

<h1>Status</h1>
<PaneLede pane="Status" lede="The daemon this app is connected to." />

<!-- The connection card (D2b, arbiter ruling 5): "Run setup again" is a
     secondary action here in EVERY state — never gated on the onboarding
     flag, so a connected seat always has a way back to Setup. -->
<section class="card">
  <h2>Connection</h2>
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
    <button class="btn" onclick={() => (ui.active = "Setup")}>
      Run setup again
    </button>
  </div>
  <!-- Reserved line (no-CLS): a failed Connect/Refresh fills it without
       moving the facts below. -->
  <p class="error error-slot" title={daemon.error ?? ""}>{daemon.error ?? ""}</p>
  <dl class="facts">
    <dt>State</dt>
    <dd>
      <span class="badge" class:up={daemon.status.connected}>
        {daemon.status.connected ? "connected" : "disconnected"}
      </span>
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
</section>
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
  .card {
    /* The panes' usual content width, so the card's one-line error shows
       more as the window widens; the facts keep their own 640 px. */
    max-width: 880px;
    padding: 14px 16px;
    border: 1px solid var(--border);
    border-radius: 8px;
  }

  .card h2 {
    margin: 0 0 10px;
  }

  .card .actions {
    margin-bottom: 12px;
  }

  .error-slot {
    margin: 0 0 10px;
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

  .caps {
    max-width: 760px;
  }

  .caps tr.revoked td {
    color: var(--fg-muted);
    text-decoration: line-through;
  }
</style>
