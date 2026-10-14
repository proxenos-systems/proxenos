<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The Fleet pane's Relays section (byzantion/6.3 + 10.5a): the
     authorized ceiling with selected / effective / health badges, the
     bootstrap-window rows, the subscribe banner, and the relay-selection
     editor — the app's ONE write surface on the mesh,
     `[mesh].relay_selection` in the CONNECTED daemon's config.toml.
     Extracted MECHANICALLY from FleetPane.svelte (release-readiness T4
     "system", PRD ux.md §Session plan) so the relay workflow (E) can be
     rebuilt here without touching members, identity or the ceremony
     composer, which stay in FleetPane. No behaviour changed in the move.

     The typed seam (what FleetPane passes; nothing else crosses it):

     - `status: MeshStatusView` — the parent's LAST-GOOD tag-98 frame. The
       parent mounts this section only while connected with mesh enabled,
       and unmounts it (discarding the file half, the draft and any save
       error) when the session ends.
     - `sessionId: string` — the connected session's id (the connection
       identity). The launch-agent probe re-runs when it changes.
     - `reload: RelayReload` — `{ seq, quiet }`, bumped by the parent after
       EVERY successful tag-98 read (its user `load()` → `quiet: false`;
       its 2.5 s poll → `quiet: true`). Each bump re-reads the file half
       (`fleetSelectionStatus`); a `quiet` failure keeps the last-good
       file half, a loud one clears it and names the error.
     - `onRestarted: () => Promise<void>` — the parent's `load()`, called
       once a restart has reconnected.
     PROVISIONAL for E: when the relay workflow lifts these observations
     into a shared runes module, it may replace the `reload` prop (and fold
     the module state below into that module).

     The nav reminder slot for E lives in the shell, not here:
     `ui.reminders` (ui.svelte.ts) renders a reserved dot on a nav item.

     `restartBusy` is module state on purpose: a restart drops the
     session, which unmounts this section until the reconnect remounts it;
     instance state would forget that a restart is still in flight. A
     restart failure is module state too, so it lands on whichever
     instance is mounted when it arrives — the one that started the
     restart, or one remounted by a reconnect that beat the failure — and
     a failure that arrives while unmounted shows on the next mount: where
     the pre-extraction pane showed it after Connect (its disconnect reset
     ran first, then the late failure set the pane's own error). An
     instance's destruction clears it, as that disconnect reset did. -->
<script lang="ts" module>
  /** The parent's refresh signal (see the header). */
  export type RelayReload = { seq: number; quiet: boolean };

  /** A restart in flight survives this section's unmount/remount. */
  let restartBusy = $state(false);
  /** The last restart failure, for whichever instance is mounted (see
   * the header). Cleared beside `saveError` and on destruction. */
  let restartError: string | null = $state(null);
</script>

<script lang="ts">
  import { connect, daemon } from "../daemon.svelte";
  import {
    describeError,
    fleetSelectionSet,
    fleetSelectionStatus,
    launchAgentStatus,
    proxdRestart,
    type FleetSelectionStatus,
    type LaunchAgentStatus,
    type MeshStatusView,
    type RelayGateClass,
  } from "../ipc";

  let {
    status,
    sessionId,
    reload,
    onRestarted,
  }: {
    status: MeshStatusView;
    sessionId: string;
    reload: RelayReload;
    onRestarted: () => Promise<void>;
  } = $props();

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
  let saveError: string | null = $state(null);
  // The session-end reset: a shown restart failure goes with the section.
  $effect(() => () => {
    restartError = null;
  });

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
    if (restartError) return restartError;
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
    restartError = null;
    try {
      if (!selStatus) return;
      selStatus = await fleetSelectionSet(draftSelection, selStatus);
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
    restartError = null;
    if (selStatus) seedDraft(selStatus);
  }

  /** One-click removal of a config name absent from the ceiling: an
   * immediate targeted write (the file's selection minus that name). */
  async function removeUnknown(name: string) {
    const current = selStatus?.selection;
    if (!current) return;
    saveBusy = true;
    saveError = null;
    restartError = null;
    try {
      selStatus = await fleetSelectionSet(
        current.filter((n) => n !== name),
        selStatus!,
      );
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
    restartError = null;
    try {
      await proxdRestart();
    } catch (e) {
      restartError = describeError(e);
      restartBusy = false;
      return;
    }
    for (let i = 0; i < 8; i++) {
      await new Promise((r) => setTimeout(r, 1000));
      await connect();
      if (daemon.status.connected) break;
    }
    if (daemon.status.connected) await onRestarted();
    restartBusy = false;
  }

  // The file half re-reads beside every successful tag-98 read (the
  // parent bumps `reload.seq`), as it did inside the parent's load paths.
  $effect(() => {
    const { seq, quiet } = reload;
    void seq;
    void loadSelection(quiet);
  });

  // Once per connect: whether the login service manages a daemon here (a
  // process spawn — not worth polling).
  $effect(() => {
    void sessionId;
    launchAgentStatus()
      .then((s) => (launchAgent = s))
      .catch(() => (launchAgent = null));
  });
</script>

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

<style>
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

  .selection-note {
    margin: 8px 0 0;
    font-size: 13px;
  }

  .relays {
    max-width: 860px;
  }

  /* Pane-derived posture badges (not wire discriminants — scoped). */
  .badge.selected {
    background: var(--brand-tint);
    color: var(--brand-text);
  }

  .badge.effective {
    background: var(--ok-tint);
    color: var(--ok);
  }

  .badge.bootstrap {
    background: var(--neutral-tint);
    color: var(--fg-muted);
  }
  .badge.staged {
    background: var(--warn-tint);
    color: var(--warn);
  }

  /* byzantion/10.5a relay-health badges. `gated` is the billing class and
     reads as an error; the other two are informational — an unauthorized
     deny or a transport blip is not a payment problem and must not look
     like one. */
  .badge.tier {
    background: var(--ok-tint);
    color: var(--ok);
  }

  .badge.entitlement {
    background: var(--err-tint);
    color: var(--err);
  }

  .badge.unauthorized,
  .badge.transient {
    background: var(--warn-tint);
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
    background: var(--err-wash);
    border: 1px solid var(--err-edge);
    font-size: 13px;
    line-height: 1.45;
  }
</style>
