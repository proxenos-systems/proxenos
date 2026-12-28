<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The Grants pane (gortyn/1.1): the seat's factor-signed grant plane
     over the tag-99 read — the plane's own facts (posture, subject,
     seat identity, ceiling), the installed set's facts (sequence,
     issuance, freshness, scope, drop diagnostics), the full record
     inventory in SIGNED order, and each in-window record's decoded
     binding.

     Read-only, and no authority: the app is an ordinary IPC client
     (Principle 17), so arming a posture is deliberately not something
     this pane can do. Always in the nav — a seat with nothing
     installed renders the friendly empty state, which is exactly the
     answer an operator needs before delivering a set.

     Two rules the copy and the effects both serve:

     * The records are an INVENTORY of what is installed, not a list of
       what authorizes this seat. A fleet-wide set carries other seats'
       records verbatim, and nothing here is filtered or sorted.
     * ONE clock per frame. Every per-record time renders against the
       response's own `evaluated_at_unix`; only the "evaluated N ago"
       line tracks the live clock, so a deliberately static frame ages
       visibly instead of implying currency.

     There is NO automatic poll (unlike Fleet's fixed 2.5 s): every
     read appends a `capability.checked` row to the append-only audit
     chain, and the installed set changes rarely — on an operator's
     delivery, or when a parked artifact finally installs because a
     membership snapshot arrived. Loading is on mount, on session change,
     and on Refresh. -->
<script lang="ts">
  // Per-instance ids for the aria-labelledby pairs below.
  const uid = $props.id();
  import CopyButton from "../CopyButton.svelte";
  import Info from "../Info.svelte";
  import PaneLede from "../PaneLede.svelte";
  import { HIL_INVENTORY_NOTE, POLICY_ROWS, POSTURES, hilCell } from "../grantPolicy";
  import { chunked, signingKeys, type SigningBinding } from "../signingKeys";
  import { connect, daemon, refresh } from "../daemon.svelte";
  import { durationLabel, relUnix, shortId, unixTime } from "../format";
  import { tick } from "svelte";
  import {
    describeError,
    installedGrants,
    prefsGet,
    type AppPrefsView,
    type InstalledGrantsView,
    type MemberSignedStateView,
  } from "../ipc";
  import {
    cells,
    confirmedLine,
    lastHeardText,
    lookHereFirst,
    notes,
  } from "../seatStates";

  /** The last-good frame; null = never loaded for this session. */
  let frame: InstalledGrantsView | null = $state(null);
  let loading = $state(false);
  let error: string | null = $state(null);
  /** True when the frame on screen predates a failed refresh. */
  let staleFrame = $state(false);
  /** Live clock, for the "evaluated N ago" line ONLY. */
  let now = $state(Date.now());
  /** The session the current in-flight load belongs to; a result from
   * any other session is discarded rather than rendered. */
  let generation = 0;

  const set = $derived.by(() => frame?.installed_set ?? null);

  // The person's own names for machines, as in the Fleet pane. Without them the row
  // shows the machine's words.
  let prefs: AppPrefsView | null = $state(null);
  void prefsGet()
    .then((p) => (prefs = p))
    .catch(() => {});

  function machineName(m: MemberSignedStateView): string {
    const label = prefs?.labels[m.device_uuid];
    if (label) return label;
    if (!m.words) return shortId(m.device_uuid);
    return m.words.suffix ? `${m.words.words} · ${m.words.suffix}` : m.words.words;
  }

  /** How old the frame itself is, in whole seconds, as a decimal string.
   *
   * The one place the live clock is allowed to matter. Computed in BigInt
   * like every other time on this surface: `evaluated_at_unix` is carried
   * exactly precisely so it is never round-tripped through a float. */
  const frameAgeSecs = $derived.by(() => {
    if (!frame) return "0";
    try {
      const evaluated = BigInt(frame.evaluated_at_unix);
      const nowSecs = BigInt(Math.floor(now / 1000));
      const age = nowSecs - evaluated;
      return age > 0n ? age.toString() : "0";
    } catch {
      return "0";
    }
  });

  /** VIEW filter, default off. A hidden filter would defeat the pane's
   * purpose; this one is a visible control and says what it hides. */
  let thisSeatOnly = $state(false);

  /** Records the view filter admits (the table's own rows).
   *
   * The filter is only meaningful when this seat resolved itself: with an
   * unresolved identity every record is `local_unresolved`, so the filter
   * would hide the entire set and say nothing about why. The control is
   * disabled in that state rather than silently emptying the table. */
  // `$derived.by`, not the inline form: a closure sees the declared
  // `InstalledGrantsView | null`, where the inline form flow-narrows
  // `frame` to its `null` initializer.
  const canFilterBySeat = $derived.by(() => frame?.local_device_uuid != null);
  const visibleRecords = $derived.by(() => {
    const rs = set?.records ?? [];
    return thisSeatOnly && canFilterBySeat
      ? rs.filter((r) => r.seat_match === "matches")
      : rs;
  });

  /** In-window records carry a decoded binding; only those have cards.
   * Derived from the FILTERED rows so the table and the cards below it
   * always describe the same set — a filter that narrowed one and not
   * the other would be its own kind of misleading. */
  const bindingRecords = $derived.by(() =>
    visibleRecords.filter((r) => r.binding.kind !== "withheld"),
  );

  /** The Signing keys table (D11): over the WHOLE set, not the seat filter
   * — the filter is a view of the records table below. */
  const keys = $derived.by(() => signingKeys(set?.records ?? []));

  /** What the record covers, as its own signed facts. */
  function coversLines(b: SigningBinding): string[] {
    const lines: string[] = [];
    if (b.kinds.includes("userauth")) {
      lines.push(`userauth · ${b.any_user ? "any user" : `user ${b.users.join(", ")}`}`);
      const dest = destinationLabel(b);
      if (dest) lines.push(`destination ${dest}`);
    }
    if (b.kinds.includes("sshsig")) {
      lines.push(`SSHSIG · namespace ${b.sshsig_namespaces.join(", ") || "none"}`);
    }
    const requesters = [
      ...(b.allow_self_requester ? ["this seat"] : []),
      ...b.requester_device_uuids.map(shortId),
    ];
    if (requesters.length > 0) lines.push(`requester: ${requesters.join(", ")}`);
    return lines;
  }

  /** Scroll to a record: its card when the paging has mounted it, else its
   * row in the records table, which lists every record. Never mounts more
   * cards — one click must not bypass the paging bound below. The seat
   * filter is cleared first when it hides the record (a visible control). */
  async function viewRecord(grantId: string) {
    if (thisSeatOnly && !visibleRecords.some((r) => r.grant_id === grantId)) {
      thisSeatOnly = false;
      await tick();
    }
    const card = document.getElementById(`${uid}-card-${grantId}`);
    const row = document.getElementById(`${uid}-row-${grantId}`);
    (card ?? row)?.scrollIntoView({ block: "start" });
  }

  /** Cards mount a page at a time, and the reveal is INCREMENTAL.
   *
   * The format permits 1024 records whose bindings carry up to 256 rows
   * each — far more DOM than a WebView will mount comfortably. Paging
   * bounds what any single render step costs (rather than measuring what
   * an unbounded one would), which also means no single click can mount
   * the pathological case. Nothing is hidden silently: the remaining
   * count is on screen, and the table above always lists every record. */
  const CARD_PAGE = 50;
  /** Provider-scope rows rendered per card before the rest are folded away.
   *
   * A binding carries at most `BINDING_MAX_SET_LEN` (64) provider scopes, so
   * an uncapped 50-card page is ~3 200 table rows. The cap keeps the default
   * light; nothing is permanently hidden — every card with more says how
   * many and reveals them on request, and 64 rows is itself a bound. */
  const SCOPE_ROWS = 12;
  /** Grant ids whose scope list the operator has expanded. */
  let expandedScopes: string[] = $state([]);
  let cardLimit = $state(CARD_PAGE);
  const shownCards = $derived.by(() => bindingRecords.slice(0, cardLimit));

  // Toggling the filter changes which records the cards describe, so the
  // page position from the previous view no longer means anything.
  $effect(() => {
    void thisSeatOnly;
    cardLimit = CARD_PAGE;
  });

  async function load() {
    const mine = ++generation;
    loading = true;
    error = null;
    try {
      const next = await installedGrants();
      // A session change (or a disconnect) between request and response
      // makes this frame describe a daemon we are no longer talking to.
      if (mine !== generation) return;
      frame = next;
      error = null;
      staleFrame = false;
      cardLimit = CARD_PAGE;
    } catch (e) {
      if (mine !== generation) return;
      error = describeError(e);
      // The last-good frame is kept ONLY when it belongs to this same
      // session — see `resetForSession`. Within a session an unlabelled
      // stale frame is the same defect as a wrong one, so say so.
      staleFrame = frame !== null;
      loading = false;
      // Truth-check the shared session state (the Fleet precedent): a
      // daemon that died under the pane would otherwise read
      // stale-"connected" with no reconnect affordance. `refresh()` pings;
      // a dead session flips to disconnected and the status slot offers
      // Connect.
      void refresh();
      return;
    } finally {
      if (mine === generation) loading = false;
    }
  }

  /** Drop everything that described the previous session.
   *
   * Frame AND view state: a frame is one session's authorization graph, and
   * showing it under another session — which is what happens if the new
   * session's first read fails and the old frame is merely relabelled
   * "stale" — misattributes one daemon's grants to another. The seat filter
   * goes too: it was set against the old seat's identity, and inheriting it
   * would open a new session already hiding records. */
  function resetForSession() {
    generation++;
    frame = null;
    error = null;
    staleFrame = false;
    loading = false;
    thisSeatOnly = false;
    cardLimit = CARD_PAGE;
    expandedScopes = [];
  }

  /** The session key this pane's state belongs to; `null` = disconnected.
   *
   * A plain variable, deliberately non-reactive: it is the LATCH that stops
   * the effect below from re-running on every `daemon.status` replacement. */
  let loadedSession: string | null = null;

  // Load on connect and whenever the SESSION actually changes.
  //
  // Keyed on the session ID's VALUE, not on `daemon.status` identity. The
  // distinction is load-bearing: a failed read calls `refresh()`, which
  // reassigns `daemon.status` — so an identity-keyed effect would reset and
  // re-read on every failure, and a persistent one (a revoked capability,
  // say) would spin, appending a `capability.denied` row to the append-only
  // audit chain on every turn of the loop.
  $effect(() => {
    const session = daemon.status.connected
      ? (daemon.status.session_id ?? null)
      : null;
    if (session === loadedSession) return;
    loadedSession = session;
    // The reset is SYNCHRONOUS and precedes the load, so there is no window
    // in which one session's records render under another's identity.
    resetForSession();
    if (session !== null) {
      void load();
    }
  });

  // The live clock for the frame-age line. No IPC, so it costs nothing
  // on the audit chain — and it stops while disconnected, when there is
  // no frame whose age could be ticking.
  $effect(() => {
    if (!daemon.status.connected) return;
    const t = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(t);
  });

  /** What a posture MEANS, kept short enough that the facts grid stays one
   * line per row. SSH admission's deliberately different off behavior is
   * stated here and expanded once below the grid. */
  function postureGloss(posture: string): string {
    switch (posture) {
      case "off":
        return "inference verdicts are not computed; serving SSH still requires a covering grant";
      case "audit":
        return "verdicts are computed and recorded — evaluation may consume a use when a counted grant supplies the verdict, but nothing is refused";
      case "on":
        return "verdicts are honoured";
      default:
        // The vocabulary is append-only; a value this build does not know
        // gets no gloss rather than a guessed one.
        return "";
    }
  }

  function ceilingGloss(bound: string, declared: string | null): string {
    // `local` covers two different situations and the wire cannot tell them
    // apart — "this seat asked for something tighter" and "the signer asked
    // for nothing at all". Claiming the former when it is the latter states
    // a comparison that was never made.
    if (declared === null) {
      return "the signer declared no cadence, so this is entirely this seat's setting";
    }
    switch (bound) {
      case "signer":
        return "the signer's cadence is tighter";
      case "local":
        return "this seat's setting is tighter";
      default:
        return "both are equal, so both bind";
    }
  }

  function matchLabel(m: string, kind: "seat" | "subject"): string {
    switch (m) {
      case "matches":
        return kind === "seat" ? "this seat" : "this owner";
      case "different":
        return kind === "seat" ? "another seat" : "another owner";
      default:
        return kind === "seat" ? "seat unresolved" : "owner unresolved";
    }
  }

  function windowLabel(state: string): string {
    switch (state) {
      case "scheduled":
        return "scheduled";
      case "in_window":
        return "in window";
      default:
        return "expired";
    }
  }

  function bindingLabel(kind: string): string {
    switch (kind) {
      case "ssh_admission":
      case "ssh_signing":
      case "inference_egress":
        return "decoded";
      case "withheld":
        return "withheld";
      case "no_codec":
        return "no codec";
      case "unsupported":
        return "unsupported";
      case "inconsistent":
        return "inconsistent";
      default:
        return "malformed";
    }
  }

  /** An affirmative wildcard, or the members it stands in for. */
  function anyOr(any: boolean, members: string[]): string {
    return any ? "any" : members.join(", ");
  }

  /** When the set was signed, relative to the frame's own instant.
   *
   * Computed from the two timestamps rather than from `age_secs`, which
   * SATURATES to zero for anything dated in the future — including a set
   * inside the allowed clock skew, which would otherwise read "0s before
   * this read" when it was in fact stamped ahead of us. */
  function issuedLabel(issuedAt: string, evaluatedAt: string): string {
    try {
      const delta = BigInt(evaluatedAt) - BigInt(issuedAt);
      if (delta >= 0n) return `${durationLabel(delta.toString())} before this read`;
      return `${durationLabel((-delta).toString())} AFTER this read`;
    } catch {
      return "";
    }
  }

  /** What an ssh-signing grant actually authorizes as a destination.
   *
   * Three bits, and `any_destination` alone is NOT "anywhere": it covers a
   * request only when the client cryptographically PROVED the destination's
   * host key. A request that proves nothing is governed solely by
   * `allow_unbound_destination` — and the unproved case is the common one,
   * not the exotic one. Rendering a bare "any" would tell an operator their
   * grant is broader than it is. */
  function destinationLabel(b: {
    any_destination: boolean;
    dest_hostkey_fingerprints: string[];
    allow_unbound_destination: boolean;
  }): string {
    const parts: string[] = [];
    if (b.any_destination) {
      parts.push("any host the client can identify");
    } else if (b.dest_hostkey_fingerprints.length > 0) {
      parts.push(b.dest_hostkey_fingerprints.join(", "));
    }
    if (b.allow_unbound_destination) {
      parts.push("hosts the client cannot identify");
    }
    return parts.join(", plus ");
  }
</script>

<!-- A human-in-the-loop record's mark (D5, ruled 2026-10-13): the words
     plus this seat's posture word from the matrix, and the same conditional
     gloss as that matrix cell plus the inventory sentence. An unknown
     posture gets the words alone, never a guessed one. -->
{#snippet hilBadge()}
  {@const cell = frame ? hilCell(frame.posture) : null}
  <span class="hil-mark">
    <span class="badge hil">human in the loop</span>
    {#if cell}
      <span class="badge {cell.tone}">{cell.word}</span>
    {/if}
    <Info text={cell?.info ? `${cell.info} ${HIL_INVENTORY_NOTE}` : HIL_INVENTORY_NOTE} />
  </span>
{/snippet}

<div class="pane-head">
  <h1>Grants</h1>
  {#if daemon.status.connected}
    <div class="head-actions">
      <button class="btn" disabled={loading} onclick={() => load()}>
        Refresh
      </button>
    </div>
  {/if}
</div>

<PaneLede
  pane="Grants"
  lede="Installed here, read back exactly as signed on your phone."
>
  <p>
    A <strong>grant set</strong> is a bundle of authorizations you sign on
    your phone. You put it on one of your machines as a file, and the others
    take it from there. This pane reads the
    installed set back so you can check it before arming enforcement. It is
    an <strong>inventory of what is installed</strong>, not a list of what is
    authorized here: a set signed for the whole fleet carries other
    seats' grants too, and they are shown exactly as signed. Nothing on
    this pane changes anything — grants are approved on the signing device,
    never here.
  </p>
</PaneLede>

<div class="status-slot">
  {#if !daemon.status.connected}
    <p class="muted">Not connected to the daemon.</p>
    <button class="btn primary" disabled={daemon.busy} onclick={() => connect()}>
      Connect
    </button>
  {:else if frame}
    <dl class="facts">
      <dt>Enforcement</dt>
      <dd>
        <span class="badge posture {frame.posture}">{frame.posture}</span>
        {#if postureGloss(frame.posture)}
          <span class="muted">— {postureGloss(frame.posture)}</span>
        {/if}
      </dd>
      <dt>Seat owner</dt>
      <dd>
        {#if frame.latched_subject_user}
          <span class="mono" title={frame.latched_subject_user}>
            {shortId(frame.latched_subject_user)}
          </span>
        {:else}
          <span class="muted">
            no sole owner — no record's subject can be matched against this
            seat
          </span>
        {/if}
      </dd>
      <dt>This seat</dt>
      <dd>
        {#if frame.local_device_uuid}
          <span class="mono" title={frame.local_device_uuid}>
            {shortId(frame.local_device_uuid)}
          </span>
        {:else}
          <span class="muted">
            unresolved — no membership snapshot names this seat uniquely
          </span>
        {/if}
      </dd>
      <dt>Freshness limit</dt>
      <dd>{durationLabel(frame.configured_staleness_secs)} (this seat's setting)</dd>
      <dt>Read at</dt>
      <dd>
        {unixTime(frame.evaluated_at_unix)}
        <span class="muted">
          — {BigInt(frameAgeSecs) < 60n ? "just now" : `${durationLabel(frameAgeSecs)} ago`}
        </span>
      </dd>
    </dl>
  {:else}
    <p class="muted">{error ? "Couldn't read the grant plane." : "Loading…"}</p>
  {/if}
</div>

<!-- Always mounted, never conditional: gating it on a loaded frame would
     shift everything below it the moment the first read lands, so it is
     hidden (not removed) until a frame arrives. The matrix (PRD ux.md D5,
     ruled 2026-10-13) carries every claim of the 109-word enforcement
     string it replaced (gortyn/6.3, the operator's 2026-10-05 sentence),
     read positively: what a covering grant IS at each posture. Two claims
     live only in the human-in-the-loop cells' (i)s, so those are not
     optional. Factor-neutral by ruling: no platform or factor is named. -->
<div class="matrix-slot" class:invisible={!(daemon.status.connected && frame)}>
  <table class="data policy">
    <caption>A covering grant is …</caption>
    <thead>
      <tr>
        <td></td>
        {#each POSTURES as p (p)}
          <th scope="col" class:here={frame?.posture === p}>
            {p}{#if frame?.posture === p}<span class="here-tag">&nbsp;· this seat</span>{/if}
          </th>
        {/each}
      </tr>
    </thead>
    <tbody>
      {#each POLICY_ROWS as row (row.label)}
        <tr>
          <th scope="row">
            {row.label}{#if row.info}<Info text={row.info} />{/if}
          </th>
          {#each POSTURES as p (p)}
            {@const cell = row.cells[p]}
            <td class:here={frame?.posture === p}>
              <span class="badge {cell.tone}">{cell.word}</span>{#if cell.info}<Info
                  text={cell.info}
                />{/if}
            </td>
          {/each}
        </tr>
      {/each}
    </tbody>
  </table>
  <p class="note legend">
    <span class="badge off">allowed</span> goes through; the grant plays no part ·
    <span class="badge audit">logged only</span> checked and recorded, never blocks ·
    <span class="badge on">required</span> no grant, no service.
  </p>
  <p class="note">The set read back here is what those seats enforce.</p>
</div>

<!-- Reserved lines (no-CLS: each always occupies its row). -->
<p class="error error-slot" title={error ?? ""}>{error ?? ""}</p>
<p class="note stale-slot">
  {staleFrame && frame
    ? `Refresh failed — showing the set as read ${durationLabel(frameAgeSecs)} ago.`
    : ""}
</p>

{#if daemon.status.connected && frame}
  <!-- After a revocation "who has it?" comes first (future/0102). From proxd's memory:
       this read asks no other machine. -->
  <h2 aria-labelledby="{uid}-machines">
    <span id="{uid}-machines">Other machines</span><Info
      text="What each machine of your mesh said when it last answered this one. A machine that somebody took over can say something untrue about itself."
    />
  </h2>
  <p>{confirmedLine(frame.members, frame.local_device_uuid, set !== null)}</p>
  {#if lookHereFirst(frame.members)}
    <p>{lookHereFirst(frame.members)}</p>
  {/if}
  {#if frame.members.length > 0}
    <table class="data machines">
      <thead>
        <tr>
          <th>Machine</th>
          <th>Connected</th>
          <th>Member list</th>
          <th>Grant set</th>
          <th>Last heard</th>
        </tr>
      </thead>
      <tbody>
        {#each frame.members as m (m.device_uuid)}
          <tr>
            <td>
              <span title={m.device_uuid}>{machineName(m)}</span>
              {#each notes(m) as text (text)}
                <div class="muted">{text}</div>
              {/each}
            </td>
            <td>{m.connected ? "yes" : "no"}</td>
            {#each ["list", "set"] as const as file (file)}
              {@const [word, ...small] = cells(m)[file]}
              <td>
                {word}
                {#each small as text, n (n)}
                  <div class="muted">{text}</div>
                {/each}
              </td>
            {/each}
            <td class="muted">{lastHeardText(m, frame.evaluated_at_unix)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
{/if}

{#if daemon.status.connected && frame && set}
  <!-- At the top of the set (D11, ruled placement). -->
  <h2 aria-labelledby="{uid}-keys">
    <span id="{uid}-keys">Signing keys</span><Info
      text="Only keys named by decoded signing records are listed. Scheduled, expired or unsupported bindings cannot identify keys here. Missing keys may still sign: this inventory is not an authorization check, and at off a key can sign with no covering record. The app does not read the agent's key list or spent uses."
    />
  </h2>
  {#if keys.length === 0}
    <p class="muted">No decoded signing record names a key.</p>
  {:else}
    <table class="data keys">
      <thead>
        <tr>
          <th>Key</th>
          <th>Records</th>
          <th>Covers</th>
          <th aria-labelledby="{uid}-ask">
            <span id="{uid}-ask">Would it ask here?</span><Info
              text="Posture policy from the Grants matrix, not a per-key verdict or factor-readiness check. Each record keeps its own constraints and seat and subject match."
            />
          </th>
        </tr>
      </thead>
      {#each keys as k (k.fingerprint)}
        <tbody>
          {#each k.records as { record: r, binding: b }, i (r.grant_id)}
            <tr>
              {#if i === 0}
                <td class="key-cell" rowspan={k.records.length}>
                  <span class="mono fp">{chunked(k.fingerprint)}</span>
                  <CopyButton value={k.fingerprint} name="key fingerprint" />
                </td>
              {/if}
              <td>
                <div>
                  {r.human_in_loop ? "allowance" : "standing"} · {windowLabel(r.window_state)}
                </div>
                {#if r.use_limit !== null}
                  <div class="muted">Signed limit: {r.use_limit} {r.use_limit === 1 ? "use" : "uses"}</div>
                {/if}
                <button class="link" onclick={() => viewRecord(r.grant_id)}>View record</button>
              </td>
              <td>
                {#each coversLines(b) as line (line)}
                  <div class="cover-line">{line}</div>
                {/each}
              </td>
              <td>
                {#if r.human_in_loop}
                  {@render hilBadge()}
                {:else}
                  Standing: no ask
                {/if}
                <div class="muted">
                  posture {frame.posture} · {matchLabel(r.seat_match, "seat")} · {matchLabel(r.subject_match, "subject")}
                </div>
              </td>
            </tr>
          {/each}
        </tbody>
      {/each}
    </table>
  {/if}
{/if}

{#if daemon.status.connected && frame}
  <h2>Installed set</h2>
  {#if !set}
    <p class="muted">
      Nothing is installed. That is a state, not a failure — a set may never
      have been delivered, may be waiting for a membership snapshot before it
      can be checked against this seat, or may have been refused. The
      facts above still describe the plane, which exists on every seat
      including one with no mesh configured.
    </p>
  {:else}
    <dl class="facts">
      <dt>Sequence</dt>
      <dd class="mono">{set.seq}</dd>
      <dt>Signed</dt>
      <dd>
        {unixTime(set.issued_at_unix)}
        <span class="muted">
          <!-- Always against the frame's own instant, never `age_secs`:
               age SATURATES to 0 for any future-dated set, including one
               inside the allowed clock skew, so rendering it would say
               "0s before this read" for a set stamped a minute from now. -->
          — {issuedLabel(set.issued_at_unix, frame.evaluated_at_unix)}
        </span>
        {#if set.stale}
          <span class="badge stale">stale</span>
        {/if}
        {#if set.forward_dated_beyond_skew}
          <span class="badge impossible">dated in the future</span>
        {/if}
      </dd>
      <dt>Effective limit</dt>
      <dd>
        {durationLabel(set.effective_staleness_secs)}
        <span class="muted">
          — {ceilingGloss(set.ceiling_bound, set.refresh_interval_secs)}
        </span>
      </dd>
      <dt>Refresh cadence</dt>
      <dd>
        {#if set.refresh_interval_secs}
          {durationLabel(set.refresh_interval_secs)} asked by the signer
        {:else}
          <span class="muted">none declared by the signer</span>
        {/if}
      </dd>
      <dt>Scope</dt>
      <dd>
        {#if set.scope_device_uuid}
          <span class="mono" title={set.scope_device_uuid}>
            {shortId(set.scope_device_uuid)}
          </span>
          <span class="muted">— complete for that seat alone</span>
        {:else}
          <span class="muted">fleet-wide</span>
        {/if}
      </dd>
      <dt>Format</dt>
      <dd class="muted">version {set.set_format_version}</dd>
    </dl>

    {#if set.stale}
      <p class="warn">
        This set is past its freshness limit. Once enforcement is armed, a
        stale set authorizes nothing at all — every grant-gated operation is
        refused, whatever the individual records below say — until a newer
        set is delivered. Operations that consult no grant are unaffected.
      </p>
    {/if}
    {#if set.dropped_unverifiable > 0}
      <p class="warn">
        {set.dropped_unverifiable} record{set.dropped_unverifiable === 1 ? "" : "s"}
        in this set could not be verified and {set.dropped_unverifiable === 1
          ? "was"
          : "were"} dropped. A grant you believe you issued will never be
        honoured here.
      </p>
    {/if}
    {#if set.dropped_duplicate_ids.length > 0}
      <p class="warn">
        These grant ids appeared more than once, so every copy of each was
        dropped: <span class="mono">{set.dropped_duplicate_ids.join(", ")}</span>.
      </p>
    {/if}

    <h2 aria-labelledby="{uid}-records">
      <span id="{uid}-records">Records</span><Info
        text="Every record in the set, in the order it was signed. Times are measured against the moment this set was read, not the current clock. In window means only that — whether a grant actually authorizes anything additionally depends on the seat, the owner, the class, fleet membership, the binding, the posture above, freshness and any remaining budget."
      />
    </h2>
    <label class="filter">
      <input
        type="checkbox"
        bind:checked={thisSeatOnly}
        disabled={!canFilterBySeat}
      />
      Show only records naming this seat
      {#if !canFilterBySeat}
        <span class="muted">
          — unavailable: this seat has not resolved its own identity, so no
          record can be matched against it
        </span>
      {:else if thisSeatOnly}
        <span class="muted">
          — hiding {set.records.length - visibleRecords.length} of
          {set.records.length}
        </span>
      {/if}
    </label>

    {#if set.records.length === 0}
      <p class="muted">The set is signed but carries no records.</p>
    {:else if visibleRecords.length === 0}
      <p class="muted">
        No record in this set names this seat. The set has
        {set.records.length}
        {set.records.length === 1 ? "record" : "records"}; clear the filter
        above to see {set.records.length === 1 ? "it" : "them"}.
      </p>
    {:else}
      <table class="data">
        <thead>
          <tr>
            <th>Grant</th>
            <th>Class</th>
            <th>Seat</th>
            <th>Owner</th>
            <th>Window</th>
            <th>Uses</th>
            <th>Binding</th>
          </tr>
        </thead>
        <tbody>
          {#each visibleRecords as r (r.grant_id)}
            <tr id="{uid}-row-{r.grant_id}">
              <td>
                <!-- Whole, never shortened: two ids sharing an 8-char prefix
                     rendered identically on the real fleet (M2.4 finding 10). -->
                <span class="mono id-whole" title={r.grant_id}>{r.grant_id}</span>
              </td>
              <td>
                {#if r.grant_class}
                  <span class="badge class {r.grant_class}">{r.grant_class}</span>
                {:else}
                  <span class="badge" title="this build cannot name this class">
                    class {r.class_discriminant}
                  </span>
                {/if}
                {#if r.class_window_exceeded}
                  <span
                    class="badge over-ceiling"
                    title="The signed window is longer than this class will ever honour, so enforcement refuses this record even while it looks current."
                  >
                    over class limit
                  </span>
                {/if}
              </td>
              <!-- The identifier rides beside the label whenever the record
                   names something OTHER than this machine or owner: a
                   fleet-wide set otherwise renders twenty identical
                   "another seat" cells, and telling them apart is exactly
                   the mis-scoping this pane exists to surface. -->
              <td class="muted" title={r.seat_device_uuid}>
                {matchLabel(r.seat_match, "seat")}
                {#if r.seat_match !== "matches"}
                  <span class="mono">{shortId(r.seat_device_uuid)}</span>
                {/if}
              </td>
              <td class="muted" title={r.subject_user}>
                {matchLabel(r.subject_match, "subject")}
                {#if r.subject_match !== "matches"}
                  <span class="mono">{shortId(r.subject_user)}</span>
                {/if}
              </td>
              <td>
                <span class="badge window {r.window_state}">
                  {windowLabel(r.window_state)}
                </span>
                <span class="muted" title={unixTime(r.expires_at_unix)}>
                  {r.window_state === "scheduled"
                    ? `starts ${relUnix(r.not_before_unix, frame.evaluated_at_unix)}`
                    : `ends ${relUnix(r.expires_at_unix, frame.evaluated_at_unix)}`}
                </span>
              </td>
              <td class="muted">
                {#if r.use_limit === null}
                  uncounted
                {:else}
                  limit {r.use_limit}
                {/if}
              </td>
              <td>
                <span class="badge binding {r.binding.kind}">
                  {bindingLabel(r.binding.kind)}
                </span>
                {#if r.human_in_loop}
                  {@render hilBadge()}
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
      <p class="muted counts">
        Uses shows each grant's <em>limit</em>. How many have been spent is not
        available to this read.
      </p>
    {/if}

    {#if visibleRecords.length > 0}
      <!-- The section header and its explanation render whenever there are
           records, NOT only when some are in window: a set that is entirely
           scheduled or entirely expired is an ordinary state, and it is
           precisely the one where an operator needs to be told why no
           bindings are shown. -->
      <h2 aria-labelledby="{uid}-bindings">
        <span id="{uid}-bindings">Decoded binding constraints</span><Info
          text="The binding is the part of a grant that names what it was signed to cover: which seats, which keys, which providers. These are the signed constraints, not a verdict. A record can be perfectly readable here and still authorize nothing: its window can exceed what its class will honour, or the set above can be stale. A human-in-the-loop record authorizes only through an ask, as the matrix above describes. Bindings are only carried for records inside their validity window, so scheduled and expired records are absent: the daemon hands out a binding only together with proof the record is current."
        />
      </h2>
      {#if bindingRecords.length === 0}
        <p class="muted">
          None of these records was inside its validity window at this read,
          so none of their bindings was carried. Their windows are in the
          table above.
        </p>
      {/if}
      {#each shownCards as r (r.grant_id)}
        <div class="binding-card" id="{uid}-card-{r.grant_id}">
          <h3>
            <span class="mono id-whole" title={r.grant_id}>{r.grant_id}</span>
            <span class="muted">{r.grant_class ?? `class ${r.class_discriminant}`}</span>
            <!-- The human-in-the-loop mark is ON the card, not only in the
                 table: it names what this seat's posture does with such a
                 record (D5's ruled words), never whether this seat can
                 ask — no read reports that. -->
            {#if r.human_in_loop}
              {@render hilBadge()}
            {/if}
            {#if r.class_window_exceeded}
              <span class="badge over-ceiling">over class limit — inert</span>
            {/if}
          </h3>
          {#if r.class_window_exceeded}
            <p class="warn">
              These constraints are what the signer wrote, but this record
              cannot authorize anything as it stands: its signed window is
              longer than its class will ever honour, so every check against
              it is refused.
            </p>
          {/if}
          {#if r.binding.kind === "ssh_admission"}
            <dl class="facts">
              <dt>Seats that may connect in</dt>
              <dd class="mono">{r.binding.dialer_device_uuids.join(", ")}</dd>
              <dt>Services they may reach</dt>
              <dd>{r.binding.target_services.join(", ")}</dd>
            </dl>
          {:else if r.binding.kind === "ssh_signing"}
            <dl class="facts">
              <dt>Who may ask for a signature</dt>
              <dd>
                {#if r.binding.allow_self_requester}
                  this seat{r.binding.requester_device_uuids.length > 0 ? ", " : ""}
                {/if}
                <span class="mono">{r.binding.requester_device_uuids.join(", ")}</span>
              </dd>
              <dt>Keys</dt>
              <dd class="mono">{r.binding.key_fingerprints.join(", ")}</dd>
              <dt>Signature kinds</dt>
              <dd>{r.binding.kinds.join(", ")}</dd>
              <!-- The user and destination dimensions govern `userauth`
                   only. On an sshsig-only grant the format REQUIRES them
                   empty, so rendering them would show two blank rows that
                   read as "nothing authorized" rather than "not
                   applicable to this grant". -->
              {#if r.binding.kinds.includes("userauth")}
                <dt>Remote users</dt>
                <dd>{anyOr(r.binding.any_user, r.binding.users)}</dd>
                <dt>Destinations</dt>
                <dd>{destinationLabel(r.binding)}</dd>
              {/if}
              {#if r.binding.sshsig_namespaces.length > 0}
                <dt>sshsig namespaces</dt>
                <dd>{r.binding.sshsig_namespaces.join(", ")}</dd>
              {/if}
            </dl>
          {:else if r.binding.kind === "inference_egress"}
            <dl class="facts">
              <dt>Request classes</dt>
              <dd>
                {anyOr(r.binding.any_request_class, r.binding.request_classes)}
                <span class="muted">
                  — resolved against this seat's live model class table at
                  request time
                </span>
              </dd>
            </dl>
            <table class="data">
              <thead>
                <tr><th>Provider</th><th>Endpoint</th><th>Models</th></tr>
              </thead>
              <tbody>
                {#each expandedScopes.includes(r.grant_id) ? r.binding.scopes : r.binding.scopes.slice(0, SCOPE_ROWS) as s, i (`${r.grant_id}-${i}`)}
                  <tr>
                    <td>{s.provider}</td>
                    <td>{s.any_endpoint_host ? "any" : s.endpoint_host}</td>
                    <td>{anyOr(s.any_model, s.models)}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
            {#if r.binding.scopes.length > SCOPE_ROWS && !expandedScopes.includes(r.grant_id)}
              <button
                class="btn"
                onclick={() => (expandedScopes = [...expandedScopes, r.grant_id])}
              >
                Show the other {r.binding.scopes.length - SCOPE_ROWS} provider
                {r.binding.scopes.length - SCOPE_ROWS === 1 ? "scope" : "scopes"}
              </button>
            {/if}
          {:else if r.binding.kind === "no_codec"}
            <p class="muted">
              This class is registered but nothing in this build can act on it:
              it has no binding format and no enforcement point. It authorizes
              nothing, by design.
            </p>
          {:else if r.binding.kind === "unsupported"}
            <p class="warn">
              This app cannot read this grant's binding: its class and format
              version are not a pair this build knows. That is usually a
              newer signer than this app, but it can equally be a grant class
              this build has never heard of. Updating the app is the first
              thing to try.
              <span class="muted">({r.binding.error})</span>
            </p>
          {:else if r.binding.kind === "inconsistent"}
            <p class="warn">
              This record contradicts itself, so it has not been interpreted.
              That is a fault in what the daemon sent, not in the grant as
              signed. <span class="muted">({r.binding.detail})</span>
            </p>
          {:else if r.binding.kind === "malformed"}
            <p class="warn">
              This grant's binding is present but does not decode as a valid
              binding for its class, so it authorizes nothing.
              <span class="muted">({r.binding.error})</span>
            </p>
          {/if}
        </div>
      {/each}
      {#if bindingRecords.length > cardLimit}
        <button class="btn" onclick={() => (cardLimit += CARD_PAGE)}>
          Show more — {bindingRecords.length - cardLimit} still hidden
        </button>
      {/if}
    {/if}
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

  /* Reserved for the plane facts. Sized against the TALLEST WRAPPED state,
     not the shortest and not the unwrapped one (finding P26).
     Arithmetic: five rows at a 1.5 line-height, `gap: 6px` between them and
     a 12px bottom margin is ~141px with every row on one line. The three
     rows that can wrap at this pane's width — the `audit` posture gloss and
     the two unresolved-identity strings — add ~21px each, so the worst case
     is ~204px. Reserved at 220px rather than trimmed to fit, because a slot
     that is too small shifts the whole page the moment a seat turns out to
     be unresolved. */
  .status-slot {
    min-height: 220px;
  }

  .facts {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 6px 22px;
    margin: 0 0 12px;
    max-width: 760px;
  }

  .facts dt {
    color: var(--fg-muted);
  }

  .facts dd {
    margin: 0;
  }

  .note {
    font-size: 12px;
    color: var(--fg-muted);
    margin: 0;
  }

  /* Reserved lines, in `em` so they track their own font-size (the house
     idiom — FleetPane reserves `1.5em` in six places). TWO lines each,
     not one: a daemon error string is arbitrary length and wraps at this
     pane's width, and a slot measured against the short copy is exactly
     the P26 defect — everything below jumps the moment the state flips. */
  .error-slot,
  .stale-slot {
    min-height: 3em;
    margin: 0 0 4px;
  }

  /* A grant id renders whole; it breaks inside the word rather than
     widening its cell, so a long id never shifts the columns beside it. */
  .id-whole {
    overflow-wrap: anywhere;
  }

  /* proxd's reason words are long; whole, the longest push the table past a narrow
     window. So a word may break, but the two answers' columns keep a width: for every
     word in a wide window, for the usual ones ("not_confirmed") in a narrow one. */
  .machines td .muted {
    font-size: 12px;
    overflow-wrap: anywhere;
  }

  .machines td:nth-child(3),
  .machines td:nth-child(4) {
    min-width: 100px;
  }

  @media (min-width: 1000px) {
    .machines td:nth-child(3),
    .machines td:nth-child(4) {
      min-width: 200px;
    }

    .machines td:last-child {
      min-width: 110px;
    }
  }

  /* Always mounted above the whole set, hidden until a frame lands, so
     its height is the same in every state (no-CLS). */
  .matrix-slot {
    max-width: 760px;
    margin: 0 0 10px;
  }

  .invisible {
    visibility: hidden;
  }

  .policy {
    margin: 0 0 6px;
  }

  .policy caption {
    text-align: left;
    font-size: 13px;
    color: var(--fg-muted);
    padding: 0 0 4px;
  }

  .policy th[scope="row"] {
    font-weight: normal;
    text-align: left;
  }

  /* This seat's posture column. A wash, not a colour of its own: the
     cells keep their posture-badge tones. */
  .policy .here {
    background: var(--brand-wash);
  }

  .here-tag {
    font-weight: normal;
    color: var(--fg-muted);
  }

  .legend {
    margin: 0 0 2px;
  }

  .legend .badge {
    font-size: 11px;
  }

  .hil-mark {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }

  /* Errors come from the daemon and are arbitrary length, so the slot is
     reserved AND capped: `min-height` alone reserves without clamping, and
     `overflow` alone does nothing to an auto-height block. Two lines, hard,
     with the full text in `title`. */
  .error-slot {
    max-height: 3em;
    overflow: hidden;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .warn {
    max-width: 760px;
    font-size: 13px;
    color: var(--warn);
    margin: 8px 0;
  }

  .filter {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    margin: 8px 0;
  }

  .counts {
    font-size: 12px;
    margin: 6px 0 0;
  }

  .keys,
  .machines {
    max-width: 1000px;
  }

  .keys td,
  .machines td {
    vertical-align: top;
  }

  .key-cell {
    max-width: 18rem;
  }

  /* The chunked fingerprint wraps between chunks, never mid-chunk where it
     can help it, and never widens the column. */
  .fp {
    display: block;
    overflow-wrap: anywhere;
    margin-bottom: 4px;
  }

  .cover-line {
    overflow-wrap: anywhere;
  }

  .binding-card {
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 10px 14px;
    margin: 10px 0;
    max-width: 860px;
  }

  /* A wrapping row (D5): one line when wide, the badges reflow below the
     whole grant id when narrow, nothing overflows. */
  .binding-card h3 {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 10px;
    align-items: baseline;
    font-size: 13px;
    margin: 0 0 8px;
  }

  .binding-card .facts {
    margin-bottom: 0;
  }
</style>
