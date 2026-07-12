<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The Fleet pane (byzantion/6.2 + 6.3): the seat's own mesh picture
     over the tag-98 read — header strip (epoch / membership / this
     seat), Peers (presence + reason + RTT + path + last transition),
     Relays (the authorized ceiling with selected / effective badges +
     the 6.3 relay-selection editor — the app's ONE write surface,
     `[mesh].relay_selection` in the CONNECTED daemon's config.toml),
     and Coordinator (serving + the seat's own client-side targets).
     Always in the nav (ledger entry 4): a daemon without [mesh]
     renders the friendly mesh-off state. Freshness is a FIXED 2.5 s
     poll (ledger entry 5 — the route-decided-feed precedent, NOT the
     refreshMs ladder); transient states fill reserved slots (no-CLS).
     A selection change applies at the daemon's next restart (ADR 0021
     d3): configured-vs-running renders as the staged badge until a
     restart converges them, with the restart affordance beside it. -->
<script lang="ts">
  import { connect, daemon, refresh } from "../daemon.svelte";
  import { goneReasonLabel, pathLabel, relTime, rttLabel, shortId } from "../format";
  import {
    describeError,
    fleetSelectionSet,
    fleetSelectionStatus,
    fleetStatus,
    launchAgentStatus,
    proxdRestart,
    type FleetSelectionStatus,
    type LaunchAgentStatus,
    type MeshStatusView,
  } from "../ipc";

  /** The last-good frame; null = never loaded this session. */
  let status: MeshStatusView | null = $state(null);
  let loading = $state(false);
  let error: string | null = $state(null);
  /** Re-render clock for relative times (ticks with the poll). */
  let now = $state(Date.now());

  /** The file half of the staged diff (the connected daemon's
   * config.toml); null = not loaded / unreadable. */
  let selStatus: FleetSelectionStatus | null = $state(null);
  /** Whether the login service manages a daemon here (fetched once per
   * connect — it shells out to launchctl/systemctl). */
  let launchAgent: LaunchAgentStatus | null = $state(null);

  // The editor's working copy: explicit Save (each save is one
  // deliberate write on the app's one write surface); the poll never
  // clobbers a touched draft.
  let draftMode: "all" | "named" = $state("all");
  /** Checked ceiling names (named mode). Replaced wholesale, never
   * mutated in place (runes reactivity). */
  let draftNames: Set<string> = $state(new Set());
  /** User touched the draft since the last seed/save/revert. */
  let dirty = $state(false);
  let saveBusy = $state(false);
  let restartBusy = $state(false);
  let saveError: string | null = $state(null);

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

  const authorizedNames = $derived.by(
    () => new Set((status?.relays.authorized ?? []).map((a) => a.name)),
  );
  /** Names in the FILE selection but not in the ceiling — the daemon
   * skips them with a WARN ("selection never widens the ceiling");
   * rendered as warning rows with one-click removal. */
  const unknownNames = $derived.by(() =>
    (selStatus?.selection ?? []).filter((n) => !authorizedNames.has(n)),
  );
  const editable = $derived.by(
    () => selStatus != null && selStatus.mesh_present && selStatus.parse_error == null,
  );
  /** The configured-vs-running diff: the file's selection vs what the
   * running supervisor captured at startup (the tag-98 echo). */
  const staged = $derived.by(() => {
    if (!selStatus || !status || !selStatus.mesh_present || selStatus.parse_error) return false;
    return !sameSelection(selStatus.selection, status.relays.selection);
  });
  /** Restart offered ONLY for the login-service daemon in the DEFAULT
   * state dir — bouncing any other daemon than the one being edited
   * would never converge the badge. */
  const restartOffered = $derived.by(
    () => (launchAgent?.running ?? false) && (selStatus?.default_state_dir ?? false),
  );
  /** What Save would write. `null` = key-absent (the all-authorized
   * default) — including a named draft equal to the full ceiling with
   * no unknown leftovers (never an enumerated-all array). */
  const draftSelection = $derived.by((): string[] | null => {
    if (draftMode === "all") return null;
    const ceiling = (status?.relays.authorized ?? []).map((a) => a.name);
    const named = ceiling.filter((n) => draftNames.has(n));
    if (named.length === ceiling.length && unknownNames.length === 0) return null;
    // Ceiling order first, then any not-yet-removed unknown names —
    // Save never silently drops an unknown; removal is the one-click.
    return [...named, ...unknownNames];
  });
  const draftDiffers = $derived.by(
    () => selStatus != null && !sameSelection(draftSelection, selStatus.selection),
  );
  /** The reserved editor-notice line: save failures, then the two
   * refusal states (parse error / no [mesh] table in the file). */
  const editorNotice = $derived.by(() => {
    if (saveError) return saveError;
    if (!selStatus) return "";
    if (selStatus.parse_error) {
      return `config.toml didn't parse — the editor refuses to write: ${selStatus.parse_error}`;
    }
    if (!selStatus.mesh_present) {
      return `no [mesh] table in ${selStatus.config_path} — the running daemon read a different config`;
    }
    return "";
  });
  /** The selection-note reads the CONFIGURED (file) truth when
   * available; the tag-98 running echo is the fallback while loading. */
  const noteSelection = $derived.by(() =>
    selStatus && selStatus.mesh_present && !selStatus.parse_error
      ? selStatus.selection
      : (status?.relays.selection ?? null),
  );

  /** Three-state selection equality (order-insensitive; null = key
   * absent ≠ empty array). */
  function sameSelection(a: string[] | null, b: string[] | null): boolean {
    if (a === null || b === null) return a === b;
    if (a.length !== b.length) return false;
    const as = [...a].sort();
    const bs = [...b].sort();
    return as.every((n, i) => n === bs[i]);
  }

  /** Re-seed the draft from the file truth (only ever called when the
   * draft is untouched). */
  function seedDraft(s: FleetSelectionStatus) {
    if (s.selection === null) {
      draftMode = "all";
      draftNames = new Set();
    } else {
      draftMode = "named";
      draftNames = new Set(s.selection.filter((n) => authorizedNames.has(n)));
    }
  }

  async function load() {
    loading = true;
    error = null;
    try {
      status = await fleetStatus();
    } catch (e) {
      error = describeError(e);
      loading = false;
      // Truth-check the shared session state: a daemon restart under
      // the pane (the 6.3 apply flow) leaves a dead session that would
      // otherwise read stale-"connected" with no reconnect affordance.
      // refresh() pings; a dead session flips to disconnected and the
      // status slot offers Connect.
      void refresh();
      return;
    }
    await loadSelection(false);
    loading = false;
  }

  /** Silent refresh: keep the last-good frame on a transient failure
   * (no spinner, no banner churn — the next tick retries). */
  async function loadQuiet() {
    try {
      status = await fleetStatus();
      error = null;
    } catch {
      // Transient; surfaced only if a user-initiated load also fails —
      // but still truth-check the session (see load()).
      void refresh();
      return;
    }
    await loadSelection(true);
  }

  /** The file half. Polled beside tag-98 (a local file read is cheap)
   * so hand-edits of config.toml surface within a tick — including the
   * unknown-name warning rows. */
  async function loadSelection(quiet: boolean) {
    try {
      const sel = await fleetSelectionStatus();
      selStatus = sel;
      if (!dirty) seedDraft(sel);
    } catch (e) {
      // The file half failed (io): the editor disables; the tag-98
      // read half stands on its own.
      if (!quiet) {
        selStatus = null;
        saveError = describeError(e);
      }
    }
  }

  function setMode(mode: "all" | "named") {
    if (mode === "named" && draftMode === "all") {
      // Entering named mode starts from the current file truth; from
      // the all-default that's every ceiling relay checked, so
      // UNCHECKING is the gesture (the editor can only ever narrow).
      const fileSel = selStatus?.selection;
      draftNames =
        fileSel == null
          ? new Set((status?.relays.authorized ?? []).map((a) => a.name))
          : new Set(fileSel.filter((n) => authorizedNames.has(n)));
    }
    draftMode = mode;
    dirty = true;
  }

  function toggleName(name: string, checked: boolean) {
    const next = new Set(draftNames);
    if (checked) {
      next.add(name);
    } else {
      next.delete(name);
    }
    draftNames = next;
    dirty = true;
  }

  async function save() {
    saveBusy = true;
    saveError = null;
    try {
      selStatus = await fleetSelectionSet(draftSelection);
      dirty = false;
      seedDraft(selStatus);
    } catch (e) {
      saveError = describeError(e);
    } finally {
      saveBusy = false;
    }
  }

  function revert() {
    dirty = false;
    saveError = null;
    if (selStatus) seedDraft(selStatus);
  }

  /** One-click removal of a config name absent from the ceiling: an
   * immediate targeted write (the file's selection minus that name). */
  async function removeUnknown(name: string) {
    const current = selStatus?.selection;
    if (!current) return;
    saveBusy = true;
    saveError = null;
    try {
      selStatus = await fleetSelectionSet(current.filter((n) => n !== name));
      if (!dirty) seedDraft(selStatus);
    } catch (e) {
      saveError = describeError(e);
    } finally {
      saveBusy = false;
    }
  }

  /** Bounce the login-service daemon so the staged selection applies,
   * then reconnect (the restart drops our session). Reconnect failure
   * falls back to the pane's ordinary disconnected state. */
  async function restartDaemon() {
    restartBusy = true;
    saveError = null;
    try {
      await proxdRestart();
    } catch (e) {
      saveError = describeError(e);
      restartBusy = false;
      return;
    }
    for (let i = 0; i < 8; i++) {
      await new Promise((r) => setTimeout(r, 1000));
      await connect();
      if (daemon.status.connected) break;
    }
    if (daemon.status.connected) await load();
    restartBusy = false;
  }

  // (Re)load whenever a session is (re)established; clear when it ends.
  $effect(() => {
    if (daemon.status.connected) {
      void load();
      // Once per connect: whether the login service manages a daemon
      // here (a process spawn — not worth polling).
      launchAgentStatus()
        .then((s) => (launchAgent = s))
        .catch(() => (launchAgent = null));
    } else {
      status = null;
      selStatus = null;
      error = null;
      saveError = null;
      dirty = false;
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
  <!-- Two always-mounted banner slots (no-CLS); the 6.3 editor's
       standing neighbors. -->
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
  <!-- Reserved slot (no-CLS): restart honesty + the staged badge + the
       restart affordance (byzantion/6.3, ADR 0021 d3). -->
  <div class="staged-slot">
    {#if staged}
      <span
        class="badge staged"
        title="config.toml differs from what the running daemon read at startup"
      >selection staged</span>
    {/if}
    <span class="muted">Selection changes apply at the next daemon restart.</span>
    {#if staged && !restartOffered}
      <span class="muted">This daemon isn't app-managed — restart it manually to apply.</span>
    {/if}
  </div>
  {#if status.relays.authorized.length === 0}
    <p class="muted">No authorized relays in the installed ceiling.</p>
  {:else}
    <table class="data relays">
      <thead>
        <tr>
          <th title="include this relay in the seat's selection (the editor can only narrow the ceiling)">Use</th>
          <th>Name</th>
          <th>Region</th>
          <th>URL</th>
          <th>Status</th>
        </tr>
      </thead>
      <tbody>
        {#each status.relays.authorized as r (r.name)}
          <tr>
            <td>
              <input
                type="checkbox"
                disabled={!editable || draftMode === "all" || saveBusy}
                checked={draftMode === "all" || draftNames.has(r.name)}
                onchange={(e) => toggleName(r.name, e.currentTarget.checked)}
                title={draftMode === "all"
                  ? "all authorized relays are selected (the default)"
                  : "include this relay in the selection"}
              />
            </td>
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
        {#each unknownNames as n (n)}
          <!-- A config name absent from the ceiling: the daemon skips
               it with a WARN; mirrored here with one-click removal.
               Remove sits in the Use column (operator ask, 6.3 live
               pass) — the action column for selection edits. -->
          <tr>
            <td>
              <button
                class="btn"
                disabled={!editable || saveBusy}
                onclick={() => removeUnknown(n)}
              >Remove</button>
            </td>
            <td>{n}</td>
            <td class="warn-text" colspan="3">
              not in the authorized ceiling — the daemon skips it
              (selection never widens the ceiling)
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
    <!-- The editor controls: mode + explicit Save (working copy — a
         save is one deliberate write on the app's one write surface). -->
    <div class="editor-controls">
      <label>
        <input
          type="radio"
          name="sel-mode"
          disabled={!editable || saveBusy}
          checked={draftMode === "all"}
          onchange={() => setMode("all")}
        />
        All authorized (default)
      </label>
      <label>
        <input
          type="radio"
          name="sel-mode"
          disabled={!editable || saveBusy}
          checked={draftMode === "named"}
          onchange={() => setMode("named")}
        />
        Named selection
      </label>
      <button
        class="btn primary"
        disabled={!editable || saveBusy || !draftDiffers}
        onclick={() => save()}
      >
        {saveBusy ? "Saving…" : "Save"}
      </button>
      <button class="btn" disabled={!editable || saveBusy || !dirty} onclick={() => revert()}>
        Revert
      </button>
      <!-- Beside Save/Revert (operator ask, 6.3 live pass). Always
           visible (discoverability); enabled only when a change is
           staged AND the login service manages the daemon being edited
           — kickstarting any other daemon would never converge the
           staged badge. -->
      <button
        class="btn"
        disabled={!staged || !restartOffered || restartBusy}
        title={!staged
          ? "nothing staged — the running daemon matches the file"
          : restartOffered
            ? "restart the daemon to apply the staged selection"
            : "the app doesn't manage this daemon (dev run / non-default state dir) — restart it manually"}
        onclick={() => restartDaemon()}
      >
        {restartBusy ? "Restarting…" : "Restart"}
      </button>
    </div>
  {/if}
  <p class="muted selection-note">
    {#if noteSelection === null}
      Selection: all authorized (the default — no
      <span class="mono">relay_selection</span> key).
    {:else if noteSelection.length === 0}
      Selection: none — this seat opts out of every relay.
    {:else}
      Selection: {noteSelection.join(", ")}.
    {/if}
  </p>
  <!-- Reserved line (no-CLS): save failures + the two write-refusal
       states (parse error / no [mesh] table in the file). -->
  <p class="error editor-notice">{editorNotice}</p>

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

  /* Reserved slot (no-CLS): tall enough for the restart button, so the
     staged badge / button appearing never shifts the table below. */
  .staged-slot {
    min-height: 34px;
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 0 0 6px;
    max-width: 860px;
    font-size: 13px;
  }

  .editor-controls {
    display: flex;
    align-items: center;
    gap: 14px;
    margin: 10px 0 0;
    font-size: 13px;
  }

  .editor-controls label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  /* Reserved line (no-CLS): the save/refusal notice. */
  .editor-notice {
    min-height: 1.5em;
    margin: 6px 0 0;
    max-width: 860px;
    font-size: 13px;
  }

  .warn-text {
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

  .badge.staged {
    background: rgba(237, 108, 2, 0.12);
    color: var(--warn);
  }
</style>
