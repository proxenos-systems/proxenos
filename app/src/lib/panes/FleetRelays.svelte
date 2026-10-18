<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The Fleet pane's Relays section: the relay-selection workflow
     (release-readiness T4 E, PRD ux.md §E and its "E implementation
     contract"; scenes ux/relay-compare.html). Review, then commit: ticking
     a box writes nothing; the reserved slot under the table lists the
     draft with per-change Undo, then Save and restart now / Save, restart
     later / Discard changes. The write is the app's one mesh write,
     `[mesh].relay_selection` in the CONNECTED daemon's config.toml, through
     the app core's guarded writer (config_write.rs).

     State lives in relays.svelte.ts (draft D, saved S, running echo R and
     their freshness), because this section unmounts on navigation and the
     Fleet nav dot and the close prompt read it from any pane. This file
     renders it and feeds it the parent's observations.

     The typed seam (what FleetPane passes):

     - `status: MeshStatusView` — the parent's LAST-GOOD tag-98 frame. The
       parent mounts this section only while connected with mesh enabled.
       It is input to the module only (`noteReload`): everything rendered
       here reads the module's frame, so one frame feeds one table.
     - `reload: RelayReload` — `{ seq, quiet, fresh, sessionId }`, bumped
       after EVERY tag-98 read; `fresh` = that read succeeded, `sessionId`
       = the session it was made under. A success re-reads S beside it; a
       failure marks R unavailable, so a last-good frame is never labelled
       current; a frame from another session (a reconnect, a poll that
       outlived its session) is dropped.

     Columns: Use · Relay · Status · Health. One Status badge per row
     (relayModel.ts `rowStatus`); Health is the daemon's byzantion/10.5a
     classification only, never derived from D or S. Pending badges use
     the warn colour; red stays for Health faults and the no-relay line in
     the restart dialog. -->
<script lang="ts" module>
  /** The parent's refresh signal (see the header). */
  export type RelayReload = {
    seq: number;
    quiet: boolean;
    fresh: boolean;
    /** The session the read was made under. */
    sessionId: string | null;
  };
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import Info from "../Info.svelte";
  import type { MeshRelaysView, MeshStatusView, RelayGateClass } from "../ipc";
  import {
    changeLabel,
    draftChangeLabel,
    draftHeadline,
    rowNames,
    rowStatus,
    savedSummary,
    selects,
    shownSelection,
  } from "../relayModel";
  import {
    cancelConfirm,
    discard,
    noteReload,
    proceed,
    relays,
    relayView,
    reloadAndReview,
    removeUnknown,
    requestRestart,
    retry,
    saveOnly,
    toggle,
    undoChange,
    undoSaved,
  } from "../relays.svelte";

  let {
    status,
    reload,
  }: {
    status: MeshStatusView;
    reload: RelayReload;
  } = $props();

  const v = $derived(relayView());

  // Every parent tag-98 read lands here, and only a read: a session change
  // alone is not an observation (the parent's frame is still the old
  // daemon's until its next read). Untracked so the module state
  // noteReload writes never re-runs this effect.
  $effect(() => {
    const r = reload;
    untrack(() => noteReload(status, r.sessionId, r.fresh));
  });

  /** The ONE frame everything here renders: the module's current echo,
   * or an empty one before the current session's first read lands (the
   * single null guard). */
  const NO_FRAME: MeshRelaysView = {
    authorized: [],
    selection: null,
    effective: [],
    bootstrap_active: false,
    staged_rebind: false,
    bootstrap: [],
  };
  const frame = $derived(relays.status?.relays ?? NO_FRAME);

  /** The authorized ceiling rows by name (region / URL for the Relay cell). */
  const authorizedByName = $derived(
    new Map(frame.authorized.map((a) => [a.name, a])),
  );
  /** ceremony name -> its effective row: byzantion/10.5a's entitlement
   * health on the row the operator is reading. Only effective relays have
   * health; an unselected relay has no connection to report on. */
  const effectiveByName = $derived(
    new Map(frame.effective.map((e) => [e.name, e])),
  );
  /** The relays gated on ENTITLEMENT — the only class that may suggest
   * subscribing (contract resolution 3). Both lists feed the banner: an
   * effective row and a bootstrap row carry the same classified gate. */
  const gatedRelays = $derived([
    ...frame.effective
      .filter((e) => e.gate_class === "entitlement")
      .map((e) => ({ label: e.name })),
    ...frame.bootstrap
      .filter((b) => b.gate_class === "entitlement")
      .map((b) => ({ label: b.url })),
  ]);
  /** Short Health-cell text per deny class; the sentence and the relay's
   * own (untrusted) text ride the tooltip, so a long refusal never wraps
   * the cell and shifts the table. */
  function gateBadge(cls: RelayGateClass): string {
    if (cls === "entitlement") return "not subscribed";
    if (cls === "unauthorized") return "not admitted";
    if (cls === "transient") return "unreachable";
    return "";
  }

  const rows = $derived.by(() => {
    const facts = v.facts;
    const running = v.running;
    if (!facts || running === undefined) return [];
    const shown = shownSelection(v.draft, v.saved, running);
    return rowNames(facts, v.draft, v.saved, running).map((name) => ({
      name,
      inList: facts.authorized.includes(name),
      status: rowStatus(name, facts, v.draft, v.saved, running),
      ticked: selects(shown, name, facts.authorized),
      /** Whether the draft (or, without one, the file) still names it. */
      inBase: (v.draft !== undefined ? v.draft : v.saved)?.includes(name) ?? false,
    }));
  });

  /** The file-level refusals (no write possible on this file at all). */
  const fileRefusal = $derived.by(() => {
    const s = relays.saved;
    if (!s || relays.savedError) return "";
    if (s.parse_error) {
      return `The config file did not parse, so nothing can be saved: ${s.parse_error}`;
    }
    if (!s.mesh_present) {
      return `No [mesh] table in ${s.config_path}; the running daemon read a different config.`;
    }
    return "";
  });

  type Notice = {
    tone: "warn" | "err";
    text: string;
    retry?: "restart" | "observe";
    detail?: string;
  };
  /** The reserved notice line: the last outcome, then what is unavailable. */
  const notice = $derived.by((): Notice | null => {
    if (relays.outcome) return relays.outcome;
    if (v.stale) {
      return {
        tone: "warn",
        text: "The connection changed. Reload and review this draft before saving.",
      };
    }
    if (v.fileMoved) {
      return { tone: "warn", text: "File changed — review the current selection before saving." };
    }
    if (relays.savedError) {
      return { tone: "err", text: "Saved selection unavailable.", retry: "observe" };
    }
    if (!v.echoUsable) {
      return { tone: "err", text: "Running selection unavailable.", retry: "observe" };
    }
    if (fileRefusal) return { tone: "err", text: fileRefusal };
    return null;
  });

  /** The caution line: the no-relay consequence in warn, else the
   * unmanaged daemon's instruction. */
  const caution = $derived.by((): { warn: boolean; text: string } | null => {
    if (v.noRelay && (v.hasDraft || v.savedPending)) {
      return {
        warn: true,
        text: "After restart this seat uses no relay — seats outside your local network cannot reach it.",
      };
    }
    if ((v.hasDraft || v.restartOwed) && !v.restartOffered) {
      return {
        warn: false,
        text: "This app cannot restart this daemon. Restart it with the service or command that started it.",
      };
    }
    return null;
  });

  /** A policy flip is listed with its own Undo only when it is the whole
   * draft; beside row changes it is named, and their Undo reverts it. */
  const policyOnlyDraft = $derived(
    v.draftChanges.length === 1 && v.draftChanges[0].kind === "policy",
  );
  const draftPolicy = $derived(v.draftChanges.find((c) => c.kind === "policy"));
  const listedChanges = $derived(
    v.draftChanges.filter((c) => c.kind !== "policy" || policyOnlyDraft),
  );
  const busy = $derived(relays.busy !== null);

  // The restart-cost review: a modal while a review is pending.
  let confirmEl: HTMLDialogElement | undefined = $state();
  $effect(() => {
    if (relays.confirm && confirmEl && !confirmEl.open) confirmEl.showModal();
    if (!relays.confirm && confirmEl?.open) confirmEl.close();
  });
</script>

<h2>Relays</h2>
<!-- Reserved line (no-CLS): the bootstrap posture. -->
<p class="warn-slot">
  {frame.bootstrap_active
    ? "Bootstrap window: no relay ceiling is installed — config relay_urls is in force."
    : ""}
</p>
<!-- The subscribe banner (byzantion/10.5a). Always-mounted reserved slot
     (no-CLS), and reached ONLY by the entitlement class: an operator whose
     real problem is a stale snapshot must not be told to go buy a
     subscription, and one seeing a rate-limit blip must not be told they
     are unsubscribed. Both of those render in the relay's Health cell. -->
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
{#if frame.bootstrap.length > 0}
  <!-- byzantion/10.5a as-built: the bootstrap-window rows — the config
       relays this seat is ACTUALLY homed on before any ceiling installs. A
       separate table because they are a separate thing: nothing here is
       ceremony-derived, so nothing here may sit among the signed rows. -->
  <table class="data relays">
    <thead>
      <tr>
        <th>Bootstrap relay</th>
        <th>Status</th>
        <th>Health</th>
      </tr>
    </thead>
    <tbody>
      {#each frame.bootstrap as b (b.url)}
        <tr>
          <td class="relay"><span class="where">{b.url}</span></td>
          <td>
            <span class="badge st-ok">In use</span><Info
              text="From this seat's config; no relay list is installed yet."
            />
          </td>
          <td>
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
            {#if !b.tier && b.gate_class === "none"}<span class="muted">—</span>{/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}
{#if rows.length === 0}
  <!-- Empty until the current session's first read lands: no claim about
       a relay list this section has not observed. -->
  <p class="muted">{v.facts ? "No authorized relays in the installed ceiling." : ""}</p>
{:else}
  <table class="data relays">
    <thead>
      <tr>
        <th>Use</th>
        <th>Relay</th>
        <th>Status</th>
        <th>Health</th>
      </tr>
    </thead>
    <tbody>
      {#each rows as row (row.name)}
        {@const a = authorizedByName.get(row.name)}
        <!-- undefined for a relay outside the effective set: it has no
             connection, so it has no health to report (byzantion/10 P25:
             gate on PRESENCE, never on a field comparison). -->
        {@const eff = effectiveByName.get(row.name)}
        <tr>
          <td>
            {#if row.inList}
              <input
                type="checkbox"
                aria-label="Use {row.name}"
                disabled={!v.editable}
                checked={row.ticked}
                onchange={(e) => toggle(row.name, e.currentTarget.checked)}
              />
            {:else if frame.bootstrap_active}
              <input type="checkbox" aria-label="Use {row.name}" checked={row.ticked} disabled />
            {:else if row.inBase}
              <button
                class="btn small"
                disabled={!v.canWrite}
                onclick={() => removeUnknown(row.name)}
              >Remove</button>
            {/if}
          </td>
          <td class="relay">
            <span class="name">{row.name}</span>
            {#if a}
              <span class="muted where">{a.region ? `${a.region} · ${a.url}` : a.url}</span>
            {/if}
          </td>
          <td>
            <span class="badge st-{row.status.tone}">{row.status.label}</span><Info
              text={v.echoUsable ? row.status.info : `Last observed. ${row.status.info}`}
            />
          </td>
          <td>
            <!-- byzantion/10.5a. `gate_label` is project-authored copy;
                 the relay's own text is secondary detail in `title=` only
                 — remote-authored, never the headline (hardening H8). -->
            {#if eff && eff.tier}
              <span
                class="badge tier"
                title={eff.tier_expiry
                  ? `subscription voucher valid until ${eff.tier_expiry}`
                  : "subscription voucher presented to this relay"}
              >subscribed</span>
            {/if}
            {#if eff && eff.gate_class !== "none"}
              <span
                class="badge {eff.gate_class}"
                title={[eff.gate_label, eff.gate_detail].filter(Boolean).join(" — ")}
              >{gateBadge(eff.gate_class)}</span>
            {/if}
            {#if !eff || (!eff.tier && eff.gate_class === "none")}<span class="muted">—</span>{/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}

<!-- The review slot (no-CLS): every line is always mounted at a reserved
     height; only its contents change. -->
<div class="review" aria-live="polite">
  <div class="line">
    {#if v.hasDraft}
      <b>{draftHeadline(v.draftChanges)}</b>
      {#each listedChanges as c, i (i)}
        <span class="sep">·</span>
        <span>{draftChangeLabel(c, v.running ?? null, v.facts?.authorized ?? [])}</span>
        <button class="btn small" disabled={busy} onclick={() => undoChange(c)}>Undo</button>
      {/each}
      {#if draftPolicy && !policyOnlyDraft}
        <span class="sep">·</span><span>{changeLabel(draftPolicy)}</span>
      {/if}
    {:else if !v.restartOwed}
      <span class="muted">No relay changes pending.</span>
    {/if}
  </div>
  <div class="line">
    {#if v.savedPending}
      <span class="badge st-pend">Relay changes pending</span>
      <span>{savedSummary(v.savedChanges)}</span>
    {:else if v.restartOwed}
      <span class="badge st-pend">Pending restart</span>
      <span>The installed relay list takes effect at the next restart.</span>
    {/if}
  </div>
  <div class="line">
    {#if notice}
      <span class={notice.tone === "err" ? "err-text" : "warn-text"}>{notice.text}</span>
      {#if notice.detail}<Info text={notice.detail} />{/if}
      {#if notice.retry}
        {@const kind = notice.retry}
        <button class="btn small" disabled={busy} onclick={() => retry(kind)}>
          {kind === "restart" ? "Retry restart" : "Retry"}
        </button>
      {/if}
    {/if}
  </div>
  <div class="line">
    {#if caution}
      <span class:warn-text={caution.warn}>{caution.text}</span>
    {/if}
  </div>
  <div class="line bottom">
    {#if v.needsReview && v.hasDraft}
      <button class="btn small" disabled={busy} onclick={() => reloadAndReview()}>
        Reload and review
      </button>
      <button class="btn small" disabled={busy} onclick={() => discard()}>Discard draft</button>
    {:else if v.hasDraft}
      {#if v.restartOffered}
        <button
          class="btn small primary"
          disabled={!v.canWrite}
          onclick={() => requestRestart("save-restart")}
        >{relays.busy === "restart" ? "Restarting…" : "Save and restart now"}</button>
      {/if}
      <button class="btn small" disabled={!v.canWrite} onclick={() => saveOnly()}>
        {relays.busy === "save" ? "Saving…" : "Save, restart later"}
      </button>
      <button class="btn small" disabled={busy} onclick={() => discard()}>Discard changes</button>
      {#if v.savedPending}
        <button class="btn small" disabled title="Save or discard the unsaved changes first">
          Undo saved changes
        </button>
      {/if}
    {:else if v.restartOwed}
      {#if v.restartOffered && relays.outcome?.retry !== "restart"}
        <button
          class="btn small primary"
          disabled={busy || !v.echoUsable}
          onclick={() => requestRestart("restart")}
        >{relays.busy === "restart" ? "Restarting…" : "Restart now"}</button>
      {/if}
      {#if v.savedPending}
        <button class="btn small" disabled={!v.canUndoSaved} onclick={() => undoSaved()}>
          {relays.busy === "undo" ? "Undoing…" : "Undo saved changes"}
        </button>
      {/if}
    {:else if relays.busy === "restart"}
      <span class="muted">Restarting…</span>
    {/if}
  </div>
  <div class="line cost">Restarting ends every running sandbox and terminal on this seat.</div>
</div>

<dialog bind:this={confirmEl} class="confirm" oncancel={() => cancelConfirm()}>
  {#if relays.confirm}
    {@const c = relays.confirm}
    <h3>
      {c.action === "save-restart"
        ? "Save changes and restart this daemon?"
        : "Restart this daemon?"}
    </h3>
    {#if c.changes.length > 0}
      <p>{c.changes.join(" · ")}.</p>
    {/if}
    <p>
      Restarting ends every running sandbox and terminal on this seat. Work outside mounted
      folders is lost.
    </p>
    {#if c.noRelay}
      <p class="err-text">
        The saved selection leaves no relay. Seats outside your local network cannot reach this
        seat after restart.
      </p>
    {/if}
    <div class="dialog-actions">
      <button class="btn" onclick={() => cancelConfirm()}>Cancel</button>
      <button class="btn danger" onclick={() => proceed()}>
        {c.action === "save-restart" ? "Save and restart now" : "Restart now"}
      </button>
    </div>
  {/if}
</dialog>

<style>
  /* Reserved line (no-CLS): the bootstrap posture. */
  .warn-slot {
    min-height: 1.5em;
    margin: 0 0 4px;
    max-width: 760px;
    color: var(--warn);
    font-size: 13px;
  }

  .relays {
    max-width: 860px;
  }

  /* The bootstrap table and the relay table are separate things. */
  .relays + .relays {
    margin-top: 14px;
  }

  .relay .name {
    display: block;
  }

  .relay .where {
    display: block;
    font-family: ui-monospace, Menlo, monospace;
    font-size: 12px;
    overflow-wrap: anywhere;
  }

  /* The one Status badge: warn for pending, green for in use, neutral
     otherwise. Never the error colour. */
  .badge.st-pend {
    background: var(--warn-tint);
    color: var(--warn);
  }

  .badge.st-ok {
    background: var(--ok-tint);
    color: var(--ok);
  }

  .badge.st-neutral {
    background: var(--neutral-tint);
    color: var(--fg-muted);
  }

  /* byzantion/10.5a relay-health badges. `entitlement` is the billing
     class and reads as an error; an unauthorized deny or a transport blip
     is not a payment problem and must not look like one. */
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

  /* The review slot: six reserved lines plus room for two wrapped ones,
     so the draft, an outcome or a button row appearing never moves
     anything below. The buttons and the cost line sit at the slot's
     bottom; a line that wraps at a narrow width (a long draft, the
     no-relay line) takes the spare room above them. Measured in Chromium
     at 900 and 1600 px wide: one line is 28px, the slot 186px with no
     wraps. A draft listing more changes than two extra lines hold still
     grows the slot (the residual: realistic fleets list a handful of
     relays). */
  .review {
    display: flex;
    flex-direction: column;
    min-height: 242px;
    box-sizing: border-box;
    max-width: 860px;
    margin: 10px 0 0;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 13px;
  }

  .review .bottom {
    margin-top: auto;
  }

  /* A row keeps its height when its Use cell loses a Remove button. */
  .relays td {
    height: 36px;
  }

  .review .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 8px;
    min-height: 28px;
  }

  .review .sep {
    color: var(--fg-muted);
  }

  .review .cost {
    color: var(--fg-muted);
    font-size: 12px;
  }

  .btn.small {
    padding: 2px 10px;
    font-size: 12px;
  }

  .btn.danger {
    background: var(--err-tint);
    border-color: var(--err-edge);
    color: var(--err);
  }

  .warn-text {
    color: var(--warn);
  }

  .err-text {
    color: var(--err);
  }

  .confirm {
    max-width: 520px;
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 16px 18px;
    font-size: 13px;
  }

  .confirm h3 {
    margin: 0 0 10px;
    font-size: 15px;
  }

  .dialog-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 14px;
  }

  /* Reserved slot (no-CLS): the subscribe banner appears and disappears
     with the entitlement gate, so the table below must not move when it
     does. Measured in a WKWebView at the configured 1100x720 window (the
     pane content box is 836px, the banner wraps at 814px): WebKit lays the
     13px/1.45 text on an 18px line box, so a banner is 18n + 18 px — 36 /
     54 / 72 for one, two and three lines. The fixed copy already wraps to
     two lines; a SECOND gated relay takes it to three. 76px covers three
     with slack, and the 74.55px an engine that does not round the line box
     down would produce. The affected list is unbounded, so three lines is
     where the realistic cases stop (byzantion/10 audit P26). */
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
