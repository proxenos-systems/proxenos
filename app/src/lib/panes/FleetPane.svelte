<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The Fleet pane (byzantion/6.2 + 6.3): the seat's own mesh picture
     over the tag-98 read — header strip (epoch / membership / this
     seat), Peers (presence + reason + RTT + path + last transition),
     Relays (the authorized ceiling with selected / effective badges +
     the 6.3 relay-selection editor — the app's ONE write surface,
     `[mesh].relay_selection` in the CONNECTED daemon's config.toml),
     and Coordinator (serving + the seat's own client-side targets).
     Always in the nav (ledger entry 4): a daemon without the mesh
     renders the friendly mesh-off state. Freshness is a FIXED 2.5 s
     poll (ledger entry 5 — the route-decided-feed precedent, NOT the
     refreshMs ladder); transient states fill reserved slots (no-CLS).
     A selection change applies at the daemon's next restart (ADR 0021
     d3): configured-vs-running renders as the staged badge until a
     restart converges them, with the restart affordance beside it. -->
<script lang="ts">
  import CopyButton from "../CopyButton.svelte";
  import Info from "../Info.svelte";
  import PaneLede from "../PaneLede.svelte";
  import PrefsFault from "../PrefsFault.svelte";
  import { RELAY_LACKS_LIST, relayListText, seatTitle, unnamedSeatText } from "../fleetSeat";
  import {
    RELAY_URL_PREFIX,
    composeDraftKey,
    composeReady,
    composedRelayUrl,
    previewSlot,
  } from "../relayModel";
  import { connect, daemon, refresh } from "../daemon.svelte";
  import FleetRelays, { type RelayReload } from "./FleetRelays.svelte";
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
    fleetStatus,
    prefsGet,
    prefsSetLabel,
    prefsSetShowUuids,
    type AppPrefsView,
    type CeremonyDiffRow,
    type CeremonyPreview,
    type CeremonyRelayInput,
    type FleetMergeRefusalsView,
    type MeshStatusView,
    type SeatWordsView,
  } from "../ipc";

  /** The last-good frame; null = never loaded this session. */
  let status: MeshStatusView | null = $state(null);

  // ---- Identity display (PRD ux.md D7): words by default, the raw UUID on
  // an app-local toggle, an optional app-local label (0065). All three are
  // display aids; every action and Copy uses the full UUID, and none of it
  // reaches the compose preview below.
  let prefs: AppPrefsView | null = $state(null);
  let prefsError: string | null = $state(null);
  // `$derived.by`: a closure sees the declared type (see below).
  const showUuids = $derived.by(() => {
    const p: AppPrefsView | null = prefs;
    return p?.show_uuids ?? false;
  });
  void prefsGet()
    .then((p) => (prefs = p))
    .catch((e) => (prefsError = describeError(e)));

  function labelOf(uuid: string): string | null {
    return prefs?.labels[uuid] ?? null;
  }

  function wordsText(w: SeatWordsView): string {
    return w.suffix ? `${w.words} · ${w.suffix}` : w.words;
  }

  /** The box follows the SAVED state, not the click: on a failed write it
   * snaps back, so it never disagrees with the rows (#632 F6). */
  async function setShowUuids(next: boolean, box: HTMLInputElement) {
    try {
      prefs = await prefsSetShowUuids(next);
      prefsError = null;
    } catch (e) {
      prefsError = describeError(e);
      box.checked = showUuids;
    }
  }

  // The label sheet: out of flow, so editing a label shifts nothing.
  let labelEl: HTMLDialogElement | undefined = $state();
  let labelFor: { uuid: string; shown: string } | null = $state(null);
  let labelDraft = $state("");
  let labelError: string | null = $state(null);

  function openLabel(uuid: string, shown: string) {
    labelFor = { uuid, shown };
    labelDraft = labelOf(uuid) ?? "";
    labelError = null;
    labelEl?.showModal();
  }

  async function saveLabel(clear: boolean) {
    if (!labelFor) return;
    try {
      prefs = await prefsSetLabel(labelFor.uuid, clear ? null : labelDraft);
      labelEl?.close();
    } catch (e) {
      labelError = describeError(e);
    }
  }
  let loading = $state(false);
  let error: string | null = $state(null);
  /** The relay section's refresh signal (FleetRelays' typed seam): bumped
   * after every tag-98 read, `fresh` saying whether it succeeded and
   * `sessionId` the session it was made under, so the section re-reads its
   * file half beside a success, stops calling the last-good frame current
   * after a failure, and never files another session's frame. */
  let relayReload: RelayReload = $state({ seq: 0, quiet: false, fresh: false, sessionId: null });
  const sessionNow = () => (daemon.status.connected ? daemon.status.session_id : null);
  /** Re-render clock for relative times (ticks with the poll). */
  let now = $state(Date.now());

  /** Cumulative per-decision fleet-merge refusal occurrences (tag 97);
   * null = not read yet or the read failed in this daemon session. Polled
   * beside tag 98 because "that machine's models disappeared" is the
   * symptom an operator brings to this pane. */
  let refusals: FleetMergeRefusalsView | null = $state(null);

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
  /** device_uuid -> user_id, from the installed set — the closest
   * thing to a display name before byzantion/6.4. */
  const userByUuid = $derived.by(
    () => new Map((status?.members ?? []).map((m) => [m.device_uuid, m.user_id])),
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

  async function load() {
    loading = true;
    error = null;
    const sessionId = sessionNow();
    try {
      status = await fleetStatus();
    } catch (e) {
      error = describeError(e);
      loading = false;
      relayReload = { seq: relayReload.seq + 1, quiet: false, fresh: false, sessionId };
      // Truth-check the shared session state: a daemon restart under
      // the pane (the 6.3 apply flow) leaves a dead session that would
      // otherwise read stale-"connected" with no reconnect affordance.
      // refresh() pings; a dead session flips to disconnected and the
      // status slot offers Connect.
      void refresh();
      return;
    }
    relayReload = { seq: relayReload.seq + 1, quiet: false, fresh: true, sessionId };
    await loadRefusals();
    loading = false;
  }

  /** Silent refresh: keep the last-good frame on a transient failure
   * (no spinner, no banner churn — the next tick retries). */
  async function loadQuiet() {
    const sessionId = sessionNow();
    try {
      status = await fleetStatus();
      error = null;
    } catch {
      // Transient; surfaced only if a user-initiated load also fails —
      // but still truth-check the session (see load()).
      relayReload = { seq: relayReload.seq + 1, quiet: true, fresh: false, sessionId };
      void refresh();
      return;
    }
    relayReload = { seq: relayReload.seq + 1, quiet: true, fresh: true, sessionId };
    await loadRefusals();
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

  // --- the compose dialog (byzantion/6.4): ceiling-only ceremony
  // requests over the UNCHANGED membership. The app never signs — it
  // drafts the v3 request file for the phone (LLM Root); the
  // phone's diff + replay ledger stay the gate.
  let composeEl: HTMLDialogElement | undefined = $state();
  /** The drafted relay rows (working copy, seeded from the installed
   * ceiling on open — only the relay list is editable). */
  let composeRows: CeremonyRelayInput[] = $state([]);
  let composePreview: CeremonyPreview | null = $state(null);
  /** The key of the rows SENT with the request whose reply is shown (never
   * the rows read when that reply lands). */
  let composePreviewDraft: string | null = $state(null);
  /** The explicit LAN-only confirmation — rendered only when the draft
   * is empty (the composer XOR discipline: an accidental empty ceiling
   * must be impossible to emit silently). */
  let composeLanOnly = $state(false);
  let composeBusy = $state(false);
  let composeError: string | null = $state(null);
  let composeSavedPath: string | null = $state(null);
  /** The latest preview request's number, and the number whose reply is
   * shown: a reply, success or failure, is shown only when it answers the
   * latest request, so a late one changes nothing. */
  let composeLatestSeq = $state(0);
  let composeShownSeq = $state(0);
  /** Whether this dialog session has shown any reply yet. */
  let composeReplyShown = $state(false);
  /** The last clean preview's rows: they hold the diff's slot, hidden, while
   * a refused set shows its sentence (no layout shift). */
  let composeLastCleanRows: CeremonyDiffRow[] | null = $state(null);

  const composeDraft = $derived(composeDraftKey(composeRows));
  const composeInFlight = $derived(composeShownSeq !== composeLatestSeq);
  const composeIsReady = $derived(
    composeReady(
      composePreview,
      composePreviewDraft,
      composeDraft,
      composeRows.length,
      composeLanOnly,
      composeInFlight,
    ),
  );
  /** A newer check is in flight after an earlier reply: everything drawn from
   * that reply is hidden (its slot kept) and Compose is off. */
  const composePending = $derived(composeInFlight && composeReplyShown);
  /** What fills the preview's slot (read only while a preview is shown). */
  const composeSlot = $derived.by(() =>
    previewSlot<CeremonyDiffRow>(
      composePreview?.errors ?? [],
      composePreview?.rows ?? [],
      composeLastCleanRows,
    ),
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
    composePreviewDraft = null;
    composeReplyShown = false;
    composeLastCleanRows = null;
    composeEl?.showModal();
    void refreshComposePreview();
  }

  /** Re-run validation + diff + fingerprint against a fresh tag-98
   * baseline (a local round trip — cheap at edit cadence). */
  async function refreshComposePreview() {
    const seq = ++composeLatestSeq;
    const sent = $state.snapshot(composeRows);
    const sentDraft = composeDraftKey(sent);
    try {
      const p = await ceremonyPreview(sent);
      if (seq !== composeLatestSeq) return;
      composePreview = p;
      composePreviewDraft = sentDraft;
      if (p.errors.length === 0) composeLastCleanRows = p.rows;
      composeError = null;
    } catch (e) {
      if (seq !== composeLatestSeq) return;
      composePreview = null;
      composePreviewDraft = null;
      composeError = describeError(e);
    }
    composeShownSeq = seq;
    composeReplyShown = true;
  }

  function setComposeRow(i: number, patch: Partial<CeremonyRelayInput>) {
    composeRows = composeRows.map((r, j) => (j === i ? { ...r, ...patch } : r));
    composeSavedPath = null;
    void refreshComposePreview();
  }

  function addComposeRow() {
    composeRows = [...composeRows, { name: "", url: RELAY_URL_PREFIX, region: null }];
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
    // The button's predicate, read again at the click: the rows sent are then
    // the rows the shown preview judged, by the equality itself.
    const rows = $state.snapshot(composeRows);
    if (
      !composeReady(
        composePreview,
        composePreviewDraft,
        composeDraftKey(rows),
        rows.length,
        composeLanOnly,
        composeInFlight,
      )
    ) {
      return;
    }
    composeBusy = true;
    composeError = null;
    try {
      const out = await composeCeilingRequest(rows, composeLanOnly);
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
    } else {
      // The relay section unmounts with `status`, which discards its file
      // half, draft and save error (what this branch used to clear).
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

<PaneLede
  pane="Fleet"
  lede="This seat's mesh: members, peers, and the relays it uses."
>
  <p>
    The mesh links this daemon to the other seats in your fleet. This pane
    shows this seat's own picture: who is in the installed membership,
    which peers it can currently reach and how, which relays it may use,
    and whether it serves fleet coordination. You can change its relays
    here.
  </p>
</PaneLede>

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
      Mesh isn't enabled on this daemon. To add this machine to a mesh with
      <span class="mono">proxd join</span>, see
      <span class="mono">docs/user/adding-a-machine.md</span>.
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
      <dd title={seatTitle(status.device_uuid, status.endpoint_id, status.key_binding?.state)}>
        {#if status.device_uuid}
          {#if showUuids || !status.seat_words}
            <span class="mono device-id">{status.device_uuid}</span>
          {:else}
            <span class="words">{wordsText(status.seat_words)}</span>
          {/if}
          {#if labelOf(status.device_uuid)}
            <span class="muted seat-label">{labelOf(status.device_uuid)}</span>
          {/if}
          <CopyButton value={status.device_uuid} label="Copy UUID" name="this seat's device id" />
        {:else}
          <span class="mono">{shortId(status.endpoint_id)}</span>
          <!-- The daemon names this seat only by its live endpoint, so an
               endpoint-only rotation also lands here: say what the key
               binding below found, never contradict it. -->
          <span class="muted not-mono">{unnamedSeatText(status.key_binding?.state)}</span>
        {/if}
      </dd>
      <!-- Always rendered (no-CLS). The eight words are over the LIVE key
           pair; the badge compares the raw pair with this seat's installed
           member row (Q7). Pending is warn, never red (red is a fault). -->
      <dt>Key binding</dt>
      <dd>
        {#if status.key_binding?.live_words}
          <span class="words">{status.key_binding.live_words}</span>
        {/if}
        {#if status.key_binding?.state === "matches"}
          <span class="badge on">matches the installed set</span><Info
            text="Compare these eight live key-binding words with the phone before approving a key change. The four seat words identify the UUID, not this binding."
          />
        {:else if status.key_binding?.state === "rotation_pending"}
          <span class="badge rotation">rotation pending — not yet installed</span><Info
            text="One or both live keys differ from the installed binding. Compare the live binding on the phone before approving a ceremony; the badge clears only after the installed pair matches."
          />
        {:else if status.key_binding?.state === "not_in_installed_set"}
          <!-- A state, not a fault: the neutral badge (operator rulings
               2026-10-14; the wording covers both cases tag 98 cannot tell
               apart). -->
          <span class="badge">not in the installed set</span><Info
            text="No installed member carries these live keys: this seat has not been added yet, or both of its keys changed. Compare these eight words with the phone before approving the ceremony."
          />
        {:else}
          <span class="muted">Key binding unavailable</span><Info
            text="A live key or this seat's installed binding is missing or invalid. No match is claimed."
          />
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
<p class="error error-slot" title={error ?? ""}>{error ?? ""}</p>

{#if daemon.status.connected && status?.enabled}
  <h2>Peers</h2>
  <!-- The identity toolbar (always mounted when the mesh is on): the
       words/UUID toggle and, in a reserved line, a preferences fault with
       its Start fresh choice. -->
  <div class="id-toolbar">
    <label class="check">
      <input
        type="checkbox"
        checked={showUuids}
        disabled={prefs === null || prefs.unreadable !== null}
        onchange={(e) => setShowUuids(e.currentTarget.checked, e.currentTarget)}
      />
      Show UUIDs
    </label>
    <span class="prefs-line" title={prefsError ?? ""}>
      {#if prefsError && !prefs?.unreadable}
        {prefsError}
      {:else}
        <PrefsFault
          unreadable={prefs?.unreadable ?? null}
          message="The app's preferences can't be read, so labels and this choice aren't saved."
          onfresh={(p) => {
            prefs = p;
            prefsError = null;
          }}
        />
      {/if}
    </span>
  </div>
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
          <th aria-label="Peer">
            Peer<Info
              text="Words and local labels are display aids. Duplicate words get a UUID prefix long enough to distinguish their group. All actions and Copy use the full UUID."
            />
          </th>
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
                   and a pasted prefix is refused at save. In words mode the
                   full id rides the title and Copy UUID (D7). -->
              {#if showUuids || !p.words}
                <span class="mono device-id" title={`endpoint ${p.endpoint_id}`}>
                  {p.device_uuid}
                </span>
              {:else}
                <span class="words" title={p.device_uuid}>{wordsText(p.words)}</span>
              {/if}
              {#if labelOf(p.device_uuid)}
                <span class="seat-label">{labelOf(p.device_uuid)}</span>
              {/if}
              <button
                class="link id-link"
                aria-label={labelOf(p.device_uuid) ? "Edit display label" : "Add display label"}
                onclick={() => openLabel(p.device_uuid, p.words ? wordsText(p.words) : p.device_uuid)}
              >
                {labelOf(p.device_uuid) ? "Edit label" : "Add label"}
              </button>
              <CopyButton value={p.device_uuid} label="Copy UUID" name="device id" />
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

  <FleetRelays
    {status}
    reload={relayReload}
  />
  <!-- The 6.4 compose entry (always mounted — no CLS): the m55
       authorize-a-region workflow's in-app surface. Draft-only; the
       phone signs. -->
  <div class="compose-slot">
    <button
      class="btn"
      disabled={status.installed_epoch === 0}
      title={status.installed_epoch === 0
        ? "nothing installed yet — a ceiling ceremony composes over the installed membership"
        : "draft a relay-ceiling change for the phone (LLM Root) to sign"}
      onclick={() => openCompose()}
    >
      Compose ceremony…
    </button>
    <span class="muted">
      Changing the fleet's <em>authorized</em> relay set is a signed
      ceremony — the app drafts the request, the phone signs it.
    </span>
  </div>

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
            <td>
              <div class="relay-list">
                <span>{c.connected ? "yes" : "—"}</span>
                <span class="line muted"
                  >{relayListText(
                    c,
                    status.members,
                    relayReload.fresh && relayReload.sessionId === sessionNow(),
                  ) ?? ""}</span>
                <span class="line keeps-place" aria-hidden="true">{RELAY_LACKS_LIST}</span>
              </div>
            </td>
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
    the phone (AirDrop from Finder), and LLM Root shows the diff
    and signs.
  </p>

  <p class="compose-members">
    Members (unchanged):
    <span class="mono" class:pending={composePending}>
      {(composePreview?.member_names ?? status?.members.map((m) => m.device_uuid) ?? []).join(" · ")}
    </span>
    {#if composePreview}
      <span class="muted" class:pending={composePending}>— installed epoch {composePreview.baseline_epoch}</span>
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
              disabled={composeBusy}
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
              disabled={composeBusy}
              autocapitalize="off"
              autocorrect="off"
              spellcheck="false"
              onchange={(e) => setComposeRow(i, { url: composedRelayUrl(e.currentTarget.value) })}
            />
          </td>
          <td>
            <input
              class="mono"
              value={r.region ?? ""}
              placeholder="eu-fsn1"
              disabled={composeBusy}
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
        <input type="checkbox" bind:checked={composeLanOnly} disabled={composeBusy} />
        Compose LAN-only: an empty relay ceiling — every seat loses relay
        fallback and peers must reach each other directly.
      </label>
    {/if}
  </div>

  {#if composePreview && composePreview.errors.length > 0}
    <ul class="compose-errors" class:pending={composePending}>
      <!-- Unkeyed: refusal strings can repeat across rows. -->
      {#each composePreview.errors as e}
        <li>{e}</li>
      {/each}
    </ul>
  {/if}

  <h4>Changes the phone will show</h4>
  {#if composePreview}
    <!-- While a check of a newer draft is in flight this is an earlier
         draft's preview: hidden, its slot kept (no layout shift). -->
    <div class="compose-preview" class:pending={composePending}>
      {#if composePreview.lan_only}
        <p class="warn-text">
          LAN-only requested: the phone renders the explicit "LAN-only"
          banner and every current relay reads as removed.
        </p>
      {/if}
      <!-- One grid cell holds both the sentence and the table: the slot is
           the taller of the two, so a refused set keeps the last clean
           table's height (hidden) and the sentence never covers what
           follows. A refused set previews no rows of its own (the core
           returns none): a refused entry's text never renders. -->
      <div class="preview-slot">
        {#if composeSlot.refused}
          <p class="muted">The phone would refuse this set. Fix the refusals above to see its changes.</p>
        {:else if composeSlot.rows.length === 0}
          <p class="muted">No relays before or after — nothing to diff.</p>
        {/if}
        {#if composeSlot.rows.length > 0}
          <table class="data compose-diff" class:hidden-rows={composeSlot.rowsHidden}>
            <thead>
              <tr>
                <th></th>
                <th>Name</th>
                <th>URL</th>
                <th>Region</th>
              </tr>
            </thead>
            <tbody>
              <!-- Index-keyed: a row carries no id of its own. -->
              {#each composeSlot.rows as row, ri (ri)}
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
      </div>
    </div>
  {:else}
    <p class="muted" class:pending={composePending}>
      {composeError ? "Preview unavailable." : "Loading the baseline…"}
    </p>
  {/if}

  <p class="fingerprint">
    Root fingerprint:
    <span class:pending={composePending}>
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
    </span>
  </p>

  <!-- Reserved lines: dialog-level errors + the saved-path hand-off. -->
  <p class="error compose-notice" class:pending={composePending}>{composeError ?? ""}</p>
  <p class="compose-saved">
    {composeSavedPath
      ? `Wrote ${composeSavedPath} — AirDrop it to the phone from Finder.`
      : ""}
  </p>

  <div class="actions">
    <button class="btn" onclick={() => composeEl?.close()}>Close</button>
    <button
      class="btn primary"
      disabled={composeBusy || !composeIsReady}
      title={composeIsReady
        ? "compose the request and choose where to save it"
        : composePending
          ? "checking the changes"
          : "fix the validation errors (an empty ceiling needs the LAN-only confirmation)"}
      onclick={() => composeAndSave()}
    >
      {composeBusy ? "Composing…" : "Compose & Save…"}
    </button>
  </div>
</dialog>

<!-- The label sheet (0065): an app-local display name for one seat, kept in
     the app's own data folder. Never signed, synced, or put in a ceremony. -->
<dialog bind:this={labelEl} class="editor" onclose={() => (labelFor = null)}>
  {#if labelFor}
    <h3>Label for <span class="mono">{labelFor.shown}</span></h3>
    <label class="label-field">
      <span>
        Display label<Info
          text="Stored by this app on this computer only. It is never sent to the seat, signed, or used in a ceremony."
        />
      </span>
      <input bind:value={labelDraft} placeholder="dev seat" />
    </label>
    <p class="error error-slot" title={labelError ?? ""}>{labelError ?? ""}</p>
    <div class="actions">
      <button class="btn" onclick={() => labelEl?.close()}>Cancel</button>
      <button class="btn" disabled={!labelOf(labelFor.uuid)} onclick={() => saveLabel(true)}>
        Clear
      </button>
      <button class="btn primary" onclick={() => saveLabel(false)}>Save</button>
    </div>
  {/if}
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

  /* Reserved slot: min-height covers the tallest content (the facts
     grid + its note line) so daemon-down / mesh-off / loading / facts
     mode flips never shift the sections below (no-CLS). Five fact rows
     since the key-binding row (D7), each word rendering on one line at
     the narrow window. */
  .status-slot {
    min-height: 168px;
  }

  .words {
    font-weight: 500;
  }

  .seat-label {
    margin-left: 6px;
    color: var(--fg-muted);
  }

  /* Pending, not a fault: the warn tone (red is reserved for faults). */
  .badge.rotation {
    background: var(--warn-tint);
    color: var(--warn);
  }

  .id-toolbar {
    display: flex;
    align-items: center;
    gap: 16px;
    min-height: 1.8em;
    font-size: 13px;
  }

  .id-toolbar .check {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .prefs-line {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--warn);
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .id-link {
    margin-left: 6px;
  }

  .label-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
    color: var(--fg-muted);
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
    margin: 2px 0 8px;
    font-size: 13px;
  }

  /* Reserved slot beside "yes": the line about the relay's list and an unseen
     copy of the longer one share a cell, so the slot has that one's size also
     where it wraps, and a line that comes or goes moves no row or column. The
     first column holds "yes" and "—" alike. */
  .relay-list {
    display: grid;
    grid-template-columns: 2.2em auto;
    justify-content: start;
    column-gap: 6px;
  }

  .relay-list .line {
    grid-area: 1 / 2;
  }

  .relay-list .keeps-place {
    visibility: hidden;
  }

  /* Reserved line for the fleet-merge refusal notice. Two lines tall:
     the sentence wraps at the narrowest supported pane width, and a
     reserved slot that grows on first content is not a reserved slot. */
  .refusal-slot {
    min-height: 3em;
    margin: 2px 0 8px;
    font-size: 13px;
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
    background: var(--backdrop);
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

  /* An earlier draft's refusals and preview while a newer check runs. */
  .pending {
    visibility: hidden;
  }

  /* The preview slot: the sentence and the table share one cell. */
  .preview-slot {
    display: grid;
  }
  .preview-slot > * {
    grid-area: 1 / 1;
  }
  .hidden-rows {
    visibility: hidden;
  }

  .compose-errors {
    color: var(--err);
    font-size: 13px;
    margin: 6px 0 0;
    padding-left: 18px;
  }

  /* Diff-row verdicts (pane-scoped, not wire discriminants). */
  .badge.diff.added {
    background: var(--ok-tint);
    color: var(--ok);
  }

  .badge.diff.removed {
    background: var(--err-tint);
    color: var(--err);
  }

  .badge.diff.changed {
    background: var(--changed-tint);
    color: var(--changed);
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

</style>
