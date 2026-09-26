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
  import {
    canonRelayUrl,
    durationLabel,
    goneReasonLabel,
    pathLabel,
    relTime,
    rttLabel,
    shortId,
  } from "../format";
  import {
    ceremonyPreview,
    composeCeilingRequest,
    describeError,
    fleetMergeRefusals,
    fleetSelectionSet,
    fleetSelectionStatus,
    fleetStatus,
    launchAgentStatus,
    proxdRestart,
    type CeremonyPreview,
    type CeremonyRelayInput,
    type FleetMergeRefusalsView,
    type FleetSelectionStatus,
    type LaunchAgentStatus,
    type MeshStatusView,
    type RelayGateClass,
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
  /** Cumulative per-decision fleet-merge refusal occurrences (tag 97);
   * null = not read yet or the read failed in this daemon session. Polled
   * beside tag 98 because "that machine's models disappeared" is the
   * symptom an operator brings to this pane. */
  let refusals: FleetMergeRefusalsView | null = $state(null);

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
  /** canonical relay_url -> ceremony name, from the authorized ceiling
   * (the "relay (fsn1)" path rendering; canonicalized because the peer
   * row carries the transport-normalized URL, the ceiling the signed
   * raw string). */
  const relayNameByUrl = $derived.by(
    () =>
      new Map(
        (status?.relays.authorized ?? []).map((a) => [canonRelayUrl(a.url), a.name]),
      ),
  );
  /** null = all-authorized (no relay_selection key). */
  const selectedNames = $derived.by(() =>
    status?.relays.selection == null ? null : new Set(status.relays.selection),
  );
  const effectiveNames = $derived.by(
    () => new Set((status?.relays.effective ?? []).map((e) => e.name)),
  );
  /** ceremony name -> its effective row, so the authorized table can render
   * byzantion/10.5a's entitlement health on the row the operator is already
   * reading. Only effective relays have health: an authorized-but-unselected
   * relay has no connection and nothing honest to report. */
  const effectiveByName = $derived.by(
    () => new Map((status?.relays.effective ?? []).map((e) => [e.name, e])),
  );
  /** The relays currently gated on ENTITLEMENT — the only class that may
   * suggest subscribing (contract resolution 3). An `unauthorized:` deny is a
   * real problem but not a billing one, and a transient failure is not even
   * evidence of one. */
  const gatedRelays = $derived.by(() => [
    // byzantion/10.5a as-built: BOTH lists feed the banner — an effective
    // row (installed ceiling) and a bootstrap row (epoch 0, the activation
    // moment) carry the same classified gate, and the activation-moment
    // operator is exactly who the banner exists for. A bootstrap row has no
    // ceremony name, so its URL is the label.
    ...(status?.relays.effective ?? [])
      .filter((e) => e.gate_class === "entitlement")
      .map((e) => ({ label: e.name })),
    ...(status?.relays.bootstrap ?? [])
      .filter((b) => b.gate_class === "entitlement")
      .map((b) => ({ label: b.url })),
  ]);
  /** Short Status-cell text per deny class. Deliberately terse — the
   * explanatory sentence and the relay's own (untrusted) text live in the
   * tooltip, so a long refusal can never wrap the cell and shift the table. */
  function gateBadge(cls: RelayGateClass): string {
    if (cls === "entitlement") return "not subscribed";
    if (cls === "unauthorized") return "not admitted";
    if (cls === "transient") return "unreachable";
    return "";
  }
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

  /** The reserved peers-notice line. Non-empty only when this seat has
   * actually refused something — on a well-formed fleet it stays blank
   * forever, which is why it earns a permanently reserved line rather
   * than an element that would shift the peers table into view. */
  const refusalNotice = $derived.by(() => {
    if (!refusals) return "";
    const parts: string[] = [];
    if (refusals.backend_id_collisions > 0) {
      parts.push(`${refusals.backend_id_collisions} backend-view refusal(s)`);
    }
    if (refusals.pool_id_collisions > 0) {
      parts.push(`${refusals.pool_id_collisions} duplicate-pool-id refusal(s)`);
    }
    if (refusals.pools_without_accepted_backend > 0) {
      parts.push(`${refusals.pools_without_accepted_backend} dependent-pool refusal(s)`);
    }
    if (parts.length === 0) return "";
    return `Since this daemon started, routing decisions recorded ${parts.join(", ")}. Persistent conflicts are counted again on later decisions, so these are event totals, not distinct objects. Models affected by a refusal were not routable at that decision; growing totals usually mean two seats are running from a copied state directory.`;
  });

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
    await loadRefusals();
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
    await loadRefusals();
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

  /** The tag-97 half. A failure (an older daemon, no fleet view configured)
   * leaves a same-session last-good value; a session replacement clears it.
   * A diagnostics read must never turn into a banner about itself. */
  async function loadRefusals() {
    const sessionId = daemon.status.connected ? daemon.status.session_id : null;
    if (sessionId === null) {
      refusals = null;
      return;
    }
    try {
      const next = await fleetMergeRefusals();
      if (daemon.status.connected && daemon.status.session_id === sessionId) {
        refusals = next;
      }
    } catch {
      // Advisory only; the pane stands without it.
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

  // --- the compose dialog (byzantion/6.4): ceiling-only ceremony
  // requests over the UNCHANGED membership. The app never signs — it
  // drafts the v3 request file for the phone (Proxenos Root); the
  // phone's diff + replay ledger stay the gate.
  let composeEl: HTMLDialogElement | undefined = $state();
  /** The drafted relay rows (working copy, seeded from the installed
   * ceiling on open — only the relay list is editable). */
  let composeRows: CeremonyRelayInput[] = $state([]);
  let composePreview: CeremonyPreview | null = $state(null);
  /** The explicit LAN-only confirmation — rendered only when the draft
   * is empty (the composer XOR discipline: an accidental empty ceiling
   * must be impossible to emit silently). */
  let composeLanOnly = $state(false);
  let composeBusy = $state(false);
  let composeError: string | null = $state(null);
  let composeSavedPath: string | null = $state(null);
  /** Stale-response guard for the async preview round trips. */
  let previewSeq = 0;

  const composeReady = $derived.by(
    () =>
      composePreview != null &&
      composePreview.errors.length === 0 &&
      (composeRows.length > 0 || composeLanOnly),
  );

  function openCompose() {
    composeRows = (status?.relays.authorized ?? []).map((a) => ({
      name: a.name,
      url: a.url,
      region: a.region,
    }));
    composeLanOnly = false;
    composeError = null;
    composeSavedPath = null;
    composePreview = null;
    composeEl?.showModal();
    void refreshComposePreview();
  }

  /** Re-run validation + diff + fingerprint against a fresh tag-98
   * baseline (a local round trip — cheap at edit cadence). */
  async function refreshComposePreview() {
    const seq = ++previewSeq;
    try {
      const p = await ceremonyPreview($state.snapshot(composeRows));
      if (seq !== previewSeq) return;
      composePreview = p;
      composeError = null;
    } catch (e) {
      if (seq !== previewSeq) return;
      composePreview = null;
      composeError = describeError(e);
    }
  }

  function setComposeRow(i: number, patch: Partial<CeremonyRelayInput>) {
    composeRows = composeRows.map((r, j) => (j === i ? { ...r, ...patch } : r));
    composeSavedPath = null;
    void refreshComposePreview();
  }

  function addComposeRow() {
    composeRows = [...composeRows, { name: "", url: "", region: null }];
    composeLanOnly = false;
    composeSavedPath = null;
    void refreshComposePreview();
  }

  function removeComposeRow(i: number) {
    composeRows = composeRows.filter((_, j) => j !== i);
    composeSavedPath = null;
    void refreshComposePreview();
  }

  /** Compose against a FRESH baseline and hand off through the native
   * save dialog (`path: null` = canceled there — not an error). */
  async function composeAndSave() {
    composeBusy = true;
    composeError = null;
    try {
      const out = await composeCeilingRequest(
        $state.snapshot(composeRows),
        composeLanOnly,
      );
      composeSavedPath = out.path;
    } catch (e) {
      composeError = describeError(e);
    } finally {
      composeBusy = false;
    }
  }

  // (Re)load whenever a session is (re)established; clear when it ends.
  $effect(() => {
    const sessionId = daemon.status.connected ? daemon.status.session_id : null;
    // Tag 97 totals are process/session-relative. Clear before loading even
    // when connected remains true but a daemon restart replaces session_id.
    refusals = null;
    if (sessionId !== null) {
      void load();
      // Once per connect: whether the login service manages a daemon
      // here (a process spawn — not worth polling).
      launchAgentStatus()
        .then((s) => (launchAgent = s))
        .catch(() => (launchAgent = null));
    } else {
      status = null;
      selStatus = null;
      launchAgent = null;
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
      <!-- Always rendered (no-CLS). A sleeping seat is offline to the
           mesh, so a recent wake explains peers going `gone` at once. -->
      <dt>Host last woke</dt>
      <dd title={status.last_host_resume?.resumed_at ?? ""}>
        {#if status.last_host_resume}
          {relTime(status.last_host_resume.resumed_at, now)}
          <span class="muted">(asleep {durationLabel(String(status.last_host_resume.slept_secs))})</span>
        {:else}
          <span class="muted">no sleep seen since proxd started</span>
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
  <!-- Reserved refusal line (no-CLS: always occupies its line). -->
  <p class="error refusal-slot">{refusalNotice}</p>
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
              <!-- The FULL device id, selected whole by one click: it is
                   what a recipe's "Forward signing to another device" takes,
                   and a pasted prefix is refused at save. -->
              <span class="mono device-id" title={`endpoint ${p.endpoint_id}`}>
                {p.device_uuid}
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
  <!-- The subscribe banner (byzantion/10.5a). Always-mounted reserved slot
       (no-CLS), and reached ONLY by the entitlement class: an operator whose
       real problem is a stale snapshot must not be told to go buy a
       subscription, and one seeing a rate-limit blip must not be told they
       are unsubscribed. Both of those render in the relay row instead. -->
  <div class="subscribe-slot">
    {#if gatedRelays.length > 0}
      <p class="gated-banner">
        <strong>Proxenos relays serve subscribed meshes.</strong>
        Subscribe on your phone in Proxenos Root, use your own relay, or run
        LAN-only — this mesh keeps working on every path except the
        Proxenos-operated relays.
        <span class="muted">
          Affected: {gatedRelays.map((r) => r.label).join(", ")}
        </span>
      </p>
    {/if}
  </div>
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
  {#if status.relays.bootstrap.length > 0}
    <!-- byzantion/10.5a as-built: the bootstrap-window rows — the config
         relays this seat is ACTUALLY homed on before any ceiling installs.
         A separate table because they are a separate thing: nothing here is
         ceremony-derived, so nothing here may sit among the signed rows.
         This table is where the activation-moment operator sees their
         relay's status (and, via the banner above, the subscribe copy). -->
    <table class="data relays">
      <thead>
        <tr>
          <th>Bootstrap relay (from config)</th>
          <th>Status</th>
        </tr>
      </thead>
      <tbody>
        {#each status.relays.bootstrap as b (b.url)}
          <tr>
            <td class="mono">{b.url}</td>
            <td>
              <span
                class="badge bootstrap"
                title="from config relay_urls — no relay ceiling is installed yet (epoch 0)"
              >bootstrap</span>
              {#if b.tier}
                <span
                  class="badge tier"
                  title={b.tier_expiry
                    ? `subscription voucher valid until ${b.tier_expiry}`
                    : "subscription voucher presented to this relay"}
                >subscribed</span>
              {/if}
              {#if b.gate_class !== "none"}
                <span
                  class="badge {b.gate_class}"
                  title={[b.gate_label, b.gate_detail].filter(Boolean).join(" — ")}
                >{gateBadge(b.gate_class)}</span>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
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
          <!-- undefined for an authorized relay outside the selection: it has
               no connection, so it has no health to report. Every health badge
               below is gated on that PRESENCE, not on a field comparison —
               `?.x !== v` is true on a miss, which is what drew an empty badge
               on every unselected row (byzantion/10 audit P25). -->
          {@const eff = effectiveByName.get(r.name)}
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
              <!-- byzantion/10.5a. The tier badge names the credential this
                   seat presents HERE, so a BYO relay shows none even on a
                   paying mesh. `gate_label` is project-authored copy; the
                   relay's own text is secondary detail in `title=` only —
                   remote-authored, never the headline (hardening H8). -->
              {#if eff && eff.tier}
                <span
                  class="badge tier"
                  title={eff.tier_expiry
                    ? `subscription voucher valid until ${eff.tier_expiry}`
                    : "subscription voucher presented to this relay"}
                >subscribed</span>
              {/if}
              {#if eff && eff.gate_class !== "none"}
                <!-- Short, fixed-width-ish badge text so a long refusal can
                     never wrap the Status cell and shift the rows below; the
                     project-authored sentence and the relay's own text ride
                     the tooltip. -->
                <span
                  class="badge {eff.gate_class}"
                  title={[eff.gate_label, eff.gate_detail].filter(Boolean).join(" — ")}
                >{gateBadge(eff.gate_class)}</span>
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
  <!-- The 6.4 compose entry (always mounted — no CLS): the m55
       authorize-a-region workflow's in-app surface. Draft-only; the
       phone signs. -->
  <div class="compose-slot">
    <button
      class="btn"
      disabled={status.installed_epoch === 0}
      title={status.installed_epoch === 0
        ? "nothing installed yet — a ceiling ceremony composes over the installed membership"
        : "draft a relay-ceiling change for the phone (Proxenos Root) to sign"}
      onclick={() => openCompose()}
    >
      Compose ceremony…
    </button>
    <span class="muted">
      Changing the fleet's <em>authorized</em> relay set is a signed
      ceremony — the app drafts the request, the phone signs it.
    </span>
  </div>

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

<!-- The compose dialog (out-of-flow per no-CLS). Relay rows are the
     only editable part; members go in verbatim from a fresh tag-98
     read at compose time (name = device_uuid — the phone-baseline
     names). The rendered fingerprint is the seat's root-pub (the
     RootQR recipe) for the MANDATORY phone comparison; the replay
     digest is deliberately absent (phone-internal). -->
<dialog bind:this={composeEl} class="editor">
  <h3>Compose a ceiling ceremony</h3>
  <p class="muted intro">
    Draft a change to the fleet's authorized relay set (the ceiling).
    Membership is unchanged — the request carries the installed members
    verbatim. Nothing is signed here: save the request file, send it to
    the phone (AirDrop from Finder), and Proxenos Root shows the diff
    and signs.
  </p>

  <p class="compose-members">
    Members (unchanged):
    <span class="mono">
      {(composePreview?.member_names ?? status?.members.map((m) => m.device_uuid) ?? []).join(" · ")}
    </span>
    {#if composePreview}
      <span class="muted">— installed epoch {composePreview.baseline_epoch}</span>
    {/if}
  </p>

  <table class="data compose-rows">
    <thead>
      <tr>
        <th>Name</th>
        <th>URL</th>
        <th>Region <span class="optional">(optional)</span></th>
        <th></th>
      </tr>
    </thead>
    <tbody>
      {#each composeRows as r, i (i)}
        <!-- Ceremony fields are exact keys the phone diffs and the ceiling
             matches on — the platform's auto-capitalize/correct silently
             rewrites them (m65-surfaced: "hel1" → "Hel1"), so it is off on
             all three. -->
        <tr>
          <td>
            <input
              class="mono"
              value={r.name}
              placeholder="fsn1"
              autocapitalize="off"
              autocorrect="off"
              spellcheck="false"
              onchange={(e) => setComposeRow(i, { name: e.currentTarget.value })}
            />
          </td>
          <td>
            <input
              class="mono url"
              value={r.url}
              placeholder="https://…"
              autocapitalize="off"
              autocorrect="off"
              spellcheck="false"
              onchange={(e) => setComposeRow(i, { url: e.currentTarget.value })}
            />
          </td>
          <td>
            <input
              class="mono"
              value={r.region ?? ""}
              placeholder="eu-fsn1"
              autocapitalize="off"
              autocorrect="off"
              spellcheck="false"
              onchange={(e) =>
                setComposeRow(i, {
                  region: e.currentTarget.value === "" ? null : e.currentTarget.value,
                })}
            />
          </td>
          <td>
            <button class="btn" disabled={composeBusy} onclick={() => removeComposeRow(i)}>
              Remove
            </button>
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
  <div class="compose-add">
    <button class="btn" disabled={composeBusy} onclick={() => addComposeRow()}>
      Add relay
    </button>
    {#if composeRows.length === 0}
      <!-- The XOR discipline: an empty ceiling only composes with this
           explicit confirmation (and compose refuses it otherwise). -->
      <label class="lan-only">
        <input type="checkbox" bind:checked={composeLanOnly} />
        Compose LAN-only: an empty relay ceiling — every seat loses relay
        fallback and peers must reach each other directly.
      </label>
    {/if}
  </div>

  {#if composePreview && composePreview.errors.length > 0}
    <ul class="compose-errors">
      <!-- Unkeyed: refusal strings can repeat across rows. -->
      {#each composePreview.errors as e}
        <li>{e}</li>
      {/each}
    </ul>
  {/if}

  <h4>Changes the phone will show</h4>
  {#if composePreview}
    {#if composePreview.lan_only}
      <p class="warn-text">
        LAN-only requested: the phone renders the explicit "LAN-only"
        banner and every current relay reads as removed.
      </p>
    {/if}
    {#if composePreview.rows.length === 0}
      <p class="muted">No relays before or after — nothing to diff.</p>
    {:else}
      <table class="data compose-diff">
        <thead>
          <tr>
            <th></th>
            <th>Name</th>
            <th>URL</th>
            <th>Region</th>
          </tr>
        </thead>
        <tbody>
          <!-- Index-keyed: a drafted duplicate name (a validation error,
               but the preview still renders) must not collide keys. -->
          {#each composePreview.rows as row, ri (ri)}
            <tr>
              <td><span class="badge diff {row.kind}">{row.kind}</span></td>
              <td>{row.name}</td>
              <td class="mono">
                {#if row.kind === "changed" && row.prior_url !== row.url}
                  <span class="old">{row.prior_url}</span> → {row.url}
                {:else}
                  {row.url ?? row.prior_url}
                {/if}
              </td>
              <td>
                {#if row.kind === "changed" && row.prior_region !== row.region}
                  <span class="old">{row.prior_region ?? "—"}</span> → {row.region ?? "—"}
                {:else}
                  {(row.region ?? row.prior_region) ?? "—"}
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  {:else}
    <p class="muted">{composeError ? "Preview unavailable." : "Loading the baseline…"}</p>
  {/if}

  <p class="fingerprint">
    Root fingerprint:
    {#if composePreview?.fingerprint}
      <strong class="mono">{composePreview.fingerprint}</strong>
      <span class="muted">
        — must match the phone (Root → "Show root key QR + fingerprint")
        before trusting the signed result.
      </span>
    {:else if composePreview?.fingerprint_error}
      <span class="warn-text">{composePreview.fingerprint_error}</span>
    {:else}
      <span class="muted">—</span>
    {/if}
  </p>

  <!-- Reserved lines: dialog-level errors + the saved-path hand-off. -->
  <p class="error compose-notice">{composeError ?? ""}</p>
  <p class="compose-saved">
    {composeSavedPath
      ? `Wrote ${composeSavedPath} — AirDrop it to the phone from Finder.`
      : ""}
  </p>

  <div class="actions">
    <button class="btn" onclick={() => composeEl?.close()}>Close</button>
    <button
      class="btn primary"
      disabled={composeBusy || !composeReady}
      title={composeReady
        ? "compose the request and choose where to save it"
        : "fix the validation errors (an empty ceiling needs the LAN-only confirmation)"}
      onclick={() => composeAndSave()}
    >
      {composeBusy ? "Composing…" : "Compose & Save…"}
    </button>
  </div>
</dialog>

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
     mode flips never shift the sections below (no-CLS). Four fact rows
     since the host-wake row. */
  .status-slot {
    min-height: 134px;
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

  .device-id {
    user-select: all;
    -webkit-user-select: all;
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

  /* Reserved line for the fleet-merge refusal notice. Two lines tall:
     the sentence wraps at the narrowest supported pane width, and a
     reserved slot that grows on first content is not a reserved slot. */
  .refusal-slot {
    min-height: 3em;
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

  /* The compose entry row (always mounted — no CLS). */
  .compose-slot {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 10px 0 0;
    font-size: 13px;
  }

  /* The compose dialog (the sibling panes' .editor idiom — out-of-flow,
     so nothing on the page shifts). */
  .editor {
    max-width: 760px;
    padding: 20px 24px;
    border: 1px solid var(--border);
    border-radius: 10px;
  }

  .editor::backdrop {
    background: rgba(28, 39, 48, 0.35);
  }

  .editor h3 {
    margin: 0 0 10px;
    font-size: 15px;
  }

  .editor h4 {
    margin: 12px 0 6px;
    font-size: 13px;
  }

  .editor .intro {
    max-width: 680px;
    font-size: 13px;
    margin: 0 0 12px;
  }

  .compose-members {
    font-size: 13px;
    margin: 0 0 10px;
  }

  .compose-rows input {
    width: 100%;
    box-sizing: border-box;
  }

  .compose-rows input.url {
    min-width: 260px;
  }

  .optional {
    color: var(--fg-muted);
    font-weight: normal;
  }

  .compose-add {
    display: flex;
    align-items: center;
    gap: 14px;
    margin: 8px 0 4px;
    font-size: 13px;
  }

  .lan-only {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--warn);
    max-width: 520px;
  }

  .compose-errors {
    color: var(--err);
    font-size: 13px;
    margin: 6px 0 0;
    padding-left: 18px;
  }

  /* Diff-row verdicts (pane-scoped, not wire discriminants). */
  .badge.diff.added {
    background: rgba(46, 125, 50, 0.12);
    color: var(--ok);
  }

  .badge.diff.removed {
    background: rgba(179, 38, 30, 0.1);
    color: var(--err);
  }

  .badge.diff.changed {
    background: rgba(154, 103, 0, 0.12);
    color: var(--warn);
  }

  .badge.diff.unchanged {
    color: var(--fg-muted);
  }

  .old {
    color: var(--fg-muted);
    text-decoration: line-through;
  }

  .fingerprint {
    font-size: 13px;
    margin: 12px 0 0;
  }

  /* Reserved lines (the dialog's own no-jump discipline). */
  .compose-notice {
    min-height: 1.5em;
    margin: 8px 0 0;
    font-size: 13px;
  }

  .compose-saved {
    min-height: 1.5em;
    margin: 2px 0 0;
    font-size: 13px;
    color: var(--ok);
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 12px;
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

  .badge.bootstrap {
    background: rgba(120, 120, 120, 0.12);
    color: var(--fg-muted);
  }
  .badge.staged {
    background: rgba(237, 108, 2, 0.12);
    color: var(--warn);
  }

  /* byzantion/10.5a relay-health badges. `gated` is the billing class and
     reads as an error; the other two are informational — an unauthorized
     deny or a transport blip is not a payment problem and must not look
     like one. */
  .badge.tier {
    background: rgba(46, 125, 50, 0.12);
    color: var(--ok);
  }

  .badge.entitlement {
    background: rgba(198, 40, 40, 0.1);
    color: var(--err);
  }

  .badge.unauthorized,
  .badge.transient {
    background: rgba(237, 108, 2, 0.12);
    color: var(--warn);
  }

  /* Reserved slot (no-CLS): the subscribe banner appears and disappears with
     the entitlement gate, so the table below must not move when it does.
     40px covered ONE line, and the banner has never been one line
     (byzantion/10 audit P26).

     Measured in a WKWebView at the configured 1100x720 window — the pane
     content box is 836px, so the banner wraps at 814px — not derived: WebKit
     lays the 13px/1.45 text out on an 18px line box rather than the 18.85px
     the computed style reports, so a banner is 18n + 18 px, i.e. 36 / 54 / 72
     for one, two and three lines. The 206 characters of fixed copy already
     wrap to two lines whether `Affected:` names one ceremony or one bootstrap
     URL; a SECOND gated relay is what takes it to three. 76px covers three
     with slack, and also covers the 74.55px an engine that does not round the
     line box down would produce — the Linux and Windows webviews have their
     own font metrics and are not measured here.

     The affected list is unbounded, so no min-height can make the claim
     exact; three lines is where the realistic cases stop. Bounding the list
     would make the reservation exact but changes displayed copy inside a
     ratified banner, so the residual is recorded rather than papered over. */
  .subscribe-slot {
    min-height: 76px;
    max-width: 860px;
    margin: 0 0 6px;
  }

  .gated-banner {
    margin: 0;
    padding: 8px 10px;
    border-radius: 6px;
    background: rgba(198, 40, 40, 0.08);
    border: 1px solid rgba(198, 40, 40, 0.2);
    font-size: 13px;
    line-height: 1.45;
  }
</style>
