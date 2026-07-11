<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The Fleet pane (byzantion/6.2): the read-only view of the seat's
     own mesh picture over the tag-98 read — header strip (epoch /
     membership / this seat), Peers (presence + reason + RTT + path +
     last transition), Relays (the authorized ceiling with selected /
     effective badges; the 6.3 selection editor mounts here), and
     Coordinator (serving + the seat's own client-side targets).
     Always in the nav (ledger entry 4): a daemon without [mesh]
     renders the friendly mesh-off state. Freshness is a FIXED 2.5 s
     poll (ledger entry 5 — the route-decided-feed precedent, NOT the
     refreshMs ladder); transient states fill reserved slots (no-CLS). -->
<script lang="ts">
  import { connect, daemon } from "../daemon.svelte";
  import { goneReasonLabel, pathLabel, relTime, rttLabel, shortId } from "../format";
  import { describeError, fleetStatus, type MeshStatusView } from "../ipc";

  /** The last-good frame; null = never loaded this session. */
  let status: MeshStatusView | null = $state(null);
  let loading = $state(false);
  let error: string | null = $state(null);
  /** Re-render clock for relative times (ticks with the poll). */
  let now = $state(Date.now());

  // Derived lookups ($derived.by: a closure sees the declared
  // `MeshStatusView | null`, where the inline form would flow-narrow
  // `status` to its `null` initializer).
  /** relay_url -> ceremony name, from the authorized ceiling (the
   * "relay (fsn1)" path rendering). */
  const relayNameByUrl = $derived.by(
    () => new Map((status?.relays.authorized ?? []).map((a) => [a.url, a.name])),
  );
  /** null = all-authorized (no relay_selection key). */
  const selectedNames = $derived.by(() =>
    status?.relays.selection == null ? null : new Set(status.relays.selection),
  );
  const effectiveNames = $derived.by(
    () => new Set((status?.relays.effective ?? []).map((e) => e.name)),
  );
  /** device_uuid -> user_id, from the installed set — the closest
   * thing to a display name before byzantion/6.4. */
  const userByUuid = $derived.by(
    () => new Map((status?.members ?? []).map((m) => [m.device_uuid, m.user_id])),
  );

  async function load() {
    loading = true;
    error = null;
    try {
      status = await fleetStatus();
    } catch (e) {
      error = describeError(e);
    } finally {
      loading = false;
    }
  }

  /** Silent refresh: keep the last-good frame on a transient failure
   * (no spinner, no banner churn — the next tick retries). */
  async function loadQuiet() {
    try {
      status = await fleetStatus();
      error = null;
    } catch {
      // Transient; surfaced only if a user-initiated load also fails.
    }
  }

  // (Re)load whenever a session is (re)established; clear when it ends.
  $effect(() => {
    if (daemon.status.connected) {
      void load();
    } else {
      status = null;
      error = null;
    }
  });

  // The fixed 2.5 s poll (ledger entry 5): a local-UDS RAM read is
  // cheap, and this keeps the offline-demo latency ≈ the daemon's
  // keepalive bounds. Teardown on pane switch/disconnect is the
  // $effect return.
  $effect(() => {
    if (!daemon.status.connected) return;
    const t = setInterval(() => {
      now = Date.now();
      void loadQuiet();
    }, 2500);
    return () => clearInterval(t);
  });
</script>

<div class="pane-head">
  <h1>Fleet</h1>
  {#if daemon.status.connected}
    <div class="head-actions">
      <button class="btn" disabled={loading} onclick={() => load()}>
        Refresh
      </button>
    </div>
  {/if}
</div>

<p class="hint">
  The mesh links this daemon to the other machines in your fleet. This
  pane is a read-only view of this seat's own picture: who is in the
  installed membership, which peers it can currently reach and how,
  which relays it may use, and whether it serves fleet coordination.
</p>

<!-- The header strip — ONE always-mounted reserved slot so mode flips
     (daemon-down / mesh-off / loading / facts) never shift the
     sections below. -->
<div class="status-slot">
  {#if !daemon.status.connected}
    <p class="muted">Not connected to the daemon.</p>
    <button class="btn primary" disabled={daemon.busy} onclick={() => connect()}>
      Connect
    </button>
  {:else if status && !status.enabled}
    <p class="muted">
      Mesh isn't enabled on this daemon — there is no
      <span class="mono">[mesh]</span> section in its
      <span class="mono">config.toml</span>. See
      <span class="mono">docs/prds/byzantion/README.md</span> for how a
      seat joins a fleet.
    </p>
  {:else if status}
    <dl class="facts">
      <dt>Installed epoch</dt>
      <dd>
        {status.installed_epoch}
        {#if status.installed_epoch === 0}<span class="badge">bootstrap</span>{/if}
      </dd>
      <dt>Members</dt>
      <dd>
        {status.members.length}
        <span class="muted">(this seat + {status.peers.length} peer{status.peers.length === 1 ? "" : "s"})</span>
      </dd>
      <dt>This seat</dt>
      <dd class="mono" title={`${status.device_uuid ?? "not in the installed set"}\n${status.endpoint_id}`}>
        {#if status.device_uuid}
          {shortId(status.device_uuid)} · {shortId(status.endpoint_id)}
        {:else}
          {shortId(status.endpoint_id)}
          <span class="muted not-mono">not yet in the installed set</span>
        {/if}
      </dd>
    </dl>
    <!-- Reserved line: the epoch-0 bootstrap explanation. -->
    <p class="note">
      {status.installed_epoch === 0
        ? "Bootstrap window: no membership ceremony is installed yet — config relay_urls is in force and membership is empty."
        : ""}
    </p>
  {:else}
    <p class="muted">{error ? "Couldn't read the fleet status." : "Loading…"}</p>
  {/if}
</div>

<!-- Reserved error line (no-CLS: always occupies its line). -->
<p class="error error-slot">{error ?? ""}</p>

{#if daemon.status.connected && status?.enabled}
  <h2>Peers</h2>
  {#if status.peers.length === 0}
    <p class="muted">
      No peers — {status.installed_epoch === 0
        ? "nothing is installed yet."
        : "this seat is the only installed member."}
    </p>
  {:else}
    <table class="data">
      <thead>
        <tr>
          <th>Peer</th>
          <th>State</th>
          <th>Reason</th>
          <th>RTT</th>
          <th>Path</th>
          <th>Last change</th>
        </tr>
      </thead>
      <tbody>
        {#each status.peers as p (p.device_uuid)}
          <tr>
            <td>
              <span class="mono" title={`${p.device_uuid}\n${p.endpoint_id}`}>
                {shortId(p.device_uuid)}
              </span>
              {#if userByUuid.get(p.device_uuid)}
                <span class="muted">{userByUuid.get(p.device_uuid)}</span>
              {/if}
              {#if p.advertises_inference}
                <span class="badge" title="advertises the fleet inference service">inference</span>
              {/if}
            </td>
            <td><span class="badge presence {p.presence}">{p.presence}</span></td>
            <td class="muted" title={p.gone_reason}>
              {p.gone_reason ? goneReasonLabel(p.gone_reason) : "—"}
            </td>
            <td>{rttLabel(p.rtt_ms)}</td>
            <td title={p.relay_url}>
              {pathLabel(p.path_kind, p.relay_url, relayNameByUrl)}
            </td>
            <td class="muted" title={p.last_transition_at}>
              {relTime(p.last_transition_at, now)}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}

  <h2>Relays</h2>
  <!-- Two always-mounted banner slots (no-CLS); the 6.3 selection
       editor mounts in this section later. -->
  <p class="warn-slot">
    {status.relays.bootstrap_active
      ? "Bootstrap window: no relay ceiling is installed — config relay_urls is in force."
      : ""}
  </p>
  <p class="warn-slot">
    {status.relays.staged_rebind
      ? "Relay ceiling installed but staged — it binds at the next daemon restart."
      : ""}
  </p>
  {#if status.relays.authorized.length === 0}
    <p class="muted">No authorized relays in the installed ceiling.</p>
  {:else}
    <table class="data relays">
      <thead>
        <tr>
          <th>Name</th>
          <th>Region</th>
          <th>URL</th>
          <th>Status</th>
        </tr>
      </thead>
      <tbody>
        {#each status.relays.authorized as r (r.name)}
          <tr>
            <td>{r.name}</td>
            <td>{r.region ?? "—"}</td>
            <td class="mono">{r.url}</td>
            <td>
              {#if selectedNames === null || selectedNames.has(r.name)}
                <span class="badge selected" title="in this seat's relay selection (authorized ∩ selected = effective)">selected</span>
              {/if}
              {#if effectiveNames.has(r.name)}
                <span class="badge effective" title="in the effective set — what this seat binds and self-publishes">effective</span>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
  <p class="muted selection-note">
    {#if selectedNames === null}
      Selection: all authorized (the default — no
      <span class="mono">relay_selection</span> key).
    {:else if selectedNames.size === 0}
      Selection: none — this seat opts out of every relay.
    {:else}
      Selection: {[...selectedNames].join(", ")}.
    {/if}
  </p>

  <h2>Coordinator</h2>
  <dl class="facts">
    <dt>Serving</dt>
    <dd>
      {status.coordinator.serving
        ? `yes — epoch ${status.coordinator.served_epoch}`
        : "no"}
    </dd>
  </dl>
  {#if status.coordinator.connections.length === 0}
    <p class="muted">No coordinator targets — none configured, none learned.</p>
  {:else}
    <table class="data">
      <thead>
        <tr>
          <th>Endpoint</th>
          <th>Origin</th>
          <th>Connected</th>
        </tr>
      </thead>
      <tbody>
        {#each status.coordinator.connections as c (c.endpoint_id)}
          <tr>
            <td class="mono" title={c.endpoint_id}>{shortId(c.endpoint_id)}</td>
            <td>
              <span
                class="badge {c.origin}"
                title={c.origin === "static"
                  ? "a configured [[mesh.coordinators]] target"
                  : "learned from the fleet directory"}
              >{c.origin}</span>
            </td>
            <td>{c.connected ? "yes" : "—"}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
{/if}

<style>
  .pane-head {
    display: flex;
    align-items: baseline;
    gap: 12px;
  }

  .pane-head h1 {
    margin-right: auto;
  }

  .head-actions {
    display: flex;
    gap: 8px;
  }

  .hint {
    max-width: 760px;
    color: var(--fg-muted);
    font-size: 13px;
    margin: 2px 0 12px;
  }

  /* Reserved slot: min-height covers the tallest content (the facts
     grid + its note line) so daemon-down / mesh-off / loading / facts
     mode flips never shift the sections below (no-CLS). */
  .status-slot {
    min-height: 108px;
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

  .not-mono {
    font-family:
      system-ui,
      -apple-system,
      "Segoe UI",
      Roboto,
      sans-serif;
    font-size: 13px;
    margin-left: 6px;
  }

  /* Reserved line: the epoch-0 bootstrap explanation. */
  .note {
    min-height: 1.5em;
    margin: 8px 0 0;
    max-width: 760px;
    color: var(--fg-muted);
    font-size: 13px;
  }

  /* Reserved line: a load error never shifts the sections below. */
  .error-slot {
    min-height: 1.5em;
    margin: 2px 0 8px;
    font-size: 13px;
  }

  /* Reserved lines: the relay-posture banners (bootstrap / staged). */
  .warn-slot {
    min-height: 1.5em;
    margin: 0 0 4px;
    max-width: 760px;
    color: var(--warn);
    font-size: 13px;
  }

  .selection-note {
    margin: 8px 0 0;
    font-size: 13px;
  }

  .relays {
    max-width: 860px;
  }

  /* The ratified "presence dot + state": the dot rides the badge's own
     text color, so up/degraded/gone (and any future discriminant)
     color it consistently. */
  .badge.presence::before {
    content: "";
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    margin-right: 6px;
    background: currentColor;
    vertical-align: baseline;
  }

  /* Pane-derived posture badges (not wire discriminants — scoped). */
  .badge.selected {
    background: rgba(0, 123, 167, 0.1);
    color: var(--brand);
  }

  .badge.effective {
    background: rgba(46, 125, 50, 0.12);
    color: var(--ok);
  }
</style>
