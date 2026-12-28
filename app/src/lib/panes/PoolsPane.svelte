<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     Pool/backend status (v1.0/8.4): the backends table with advisory
     reachability, the sortable pools table (residency / class /
     throughput / enablement — the three orthogonal axes visible, never
     conflated), the per-model class-override editor, and the tenet-1
     "Manage in oMLX" deep-link (engine-shaped intent links out; no
     engine management here, ever). -->
<script lang="ts">
  import PaneLede from "../PaneLede.svelte";
  import Icon from "../icons/Icon.svelte";
  import { connect, daemon } from "../daemon.svelte";
  import {
    backendKindLabel,
    contextLabel,
    relTime,
    requestorLabel,
    throughputLabel,
    usdPerMtok,
  } from "../format";
  import {
    backendsList,
    calibrateSubmit,
    classOverrideSet,
    describeError,
    hostMemoryTotal,
    omlxDetect,
    omlxOpen,
    poolSetEnablement,
    poolsList,
    routeDecisionsRecent,
    type BackendView,
    type PoolView,
    type RouteDecision,
  } from "../ipc";
  import { jobs, trackCalibrate, untrackCalibrate } from "../jobs.svelte";
  import { settings } from "../settings.svelte";
  import PoolsMemoryView from "./PoolsMemoryView.svelte";

  let backends: BackendView[] = $state([]);
  let pools: PoolView[] = $state([]);
  let loading = $state(false);
  let error: string | null = $state(null);
  let omlxPresent = $state(false);
  /** Host physical memory (single-node v1.0: every local backend's
   * machine total) — the memory map's reserved-segment input. */
  let hostTotal: number | null = $state(null);
  /** Pool id (or model id, for class edits) with an in-flight write. */
  let rowBusy: string | null = $state(null);
  /** The Memory section's representation of the loaded set: compact
   * list or the proportional map (same data, two shapes). */
  let memView: "list" | "map" = $state("list");

  // ---- Calibrate-as-job (8.2's submit door behind the fault-in
  // consequence dialog) ----
  let calibrateTarget: PoolView | null = $state(null);
  let dialogEl: HTMLDialogElement | undefined;

  /** Pools with a calibrate job currently running. */
  const calibratingPools = $derived(
    new Set(
      Object.entries(jobs.calibratingPool)
        .filter(([jid]) => (jobs.byId[jid]?.state ?? "running") === "running")
        .map(([, pid]) => pid),
    ),
  );

  function openCalibrate(p: PoolView) {
    calibrateTarget = p;
    dialogEl?.showModal();
  }

  function closeCalibrate() {
    dialogEl?.close();
    calibrateTarget = null;
  }

  async function confirmCalibrate() {
    const p = calibrateTarget;
    closeCalibrate();
    if (!p) return;
    error = null;
    try {
      trackCalibrate(await calibrateSubmit(p.id), p.id);
    } catch (e) {
      error = describeError(e);
    }
  }

  // Fold terminal calibrate jobs back into the pane: drop tracking,
  // surface failures, reload (the sample/residency changed). Converges
  // because untrack removes the entry this effect keyed on.
  $effect(() => {
    for (const [jid] of Object.entries(jobs.calibratingPool)) {
      const j = jobs.byId[jid];
      if (j && j.state !== "running") {
        untrackCalibrate(jid);
        if (j.state === "failed") {
          error = `Calibration failed: ${j.error_message ?? j.error_code ?? "unknown"}`;
        }
        void load();
      }
    }
  });

  // ---- The route.decided feed (the audit-browser down-payment) ----
  let feed: RouteDecision[] = $state([]);
  // Poll cursor (not rendered; deliberately not reactive).
  let feedCursor = 0;
  const FEED_PAGE = 500;
  const FEED_SHOW = 50;
  /** Re-render clock for relative times (ticks with the feed poll). */
  let nowTick = $state(Date.now());

  const modelByPoolId = $derived(
    new Map(pools.map((p) => [p.id, p.model_variant_id])),
  );

  async function pollFeed() {
    try {
      // Catch-up loop: a full page means more pages remain. A page that the
      // daemon ended earlier, by size, is read on at the next tick.
      for (;;) {
        const page = await routeDecisionsRecent(feedCursor, FEED_PAGE);
        if (page.length > 0) {
          feedCursor = page[page.length - 1].sequence;
          feed = [...page.reverse(), ...feed].slice(0, FEED_SHOW);
        }
        if (page.length < FEED_PAGE) break;
      }
    } catch {
      // Best-effort: the next tick retries; a transient poll failure
      // surfaced as a pane error would be noise.
    }
  }

  $effect(() => {
    if (!daemon.status.connected) {
      feed = [];
      feedCursor = 0;
      return;
    }
    void pollFeed();
    const t = setInterval(() => {
      nowTick = Date.now();
      void pollFeed();
    }, 2500);
    return () => clearInterval(t);
  });

  const CLASSES = ["small", "mid", "large", "frontier"] as const;

  type SortKey =
    | "model"
    | "backend"
    | "class"
    | "residency"
    | "throughput"
    | "context"
    | "enabled"
    | "probed";
  let sortKey: SortKey = $state("model");
  let sortAsc = $state(true);

  const backendById = $derived(new Map(backends.map((b) => [b.id, b])));

  const sortedPools = $derived.by(() => {
    const dir = sortAsc ? 1 : -1;
    const classRank = (c: string | null) =>
      c === null ? -1 : CLASSES.indexOf(c as (typeof CLASSES)[number]);
    const key = (p: PoolView): string | number => {
      switch (sortKey) {
        case "model":
          return p.model_variant_id;
        case "backend":
          return backendKindLabel(backendById.get(p.backend_instance)?.kind ?? "");
        case "class":
          return classRank(p.class);
        case "residency":
          return p.residency;
        case "throughput":
          return p.effective_throughput?.tok_per_s ?? -1;
        case "context":
          return p.context_window ?? -1;
        case "enabled":
          return p.enabled ? 1 : 0;
        case "probed":
          return p.last_probed_at ?? "";
      }
    };
    return [...pools].sort((a, b) => {
      const ka = key(a);
      const kb = key(b);
      return ka < kb ? -dir : ka > kb ? dir : 0;
    });
  });

  function sortBy(k: SortKey) {
    if (sortKey === k) {
      sortAsc = !sortAsc;
    } else {
      sortKey = k;
      sortAsc = true;
    }
  }

  async function load() {
    loading = true;
    error = null;
    try {
      [backends, pools] = await Promise.all([backendsList(), poolsList()]);
    } catch (e) {
      error = describeError(e);
    } finally {
      loading = false;
    }
  }

  /** Background refresh: residency/reachability are advisory
   * probe-written facts; the pane re-reads them silently (no spinner,
   * no error-banner churn; the next tick retries). 15 s halves the
   * worst-case probe+refresh staleness without chatty polling — the
   * pane can never be fresher than the probe interval itself. */
  async function loadQuiet() {
    try {
      [backends, pools] = await Promise.all([backendsList(), poolsList()]);
    } catch {
      // Transient; surfaced only if a user-initiated load also fails.
    }
  }

  $effect(() => {
    if (!daemon.status.connected) return;
    const ms = settings.refreshMs;
    if (ms <= 0) return; // Off: the operator reloads with the Refresh button.
    const t = setInterval(() => void loadQuiet(), ms);
    return () => clearInterval(t);
  });

  async function setEnabled(p: PoolView, enabled: boolean) {
    rowBusy = p.id;
    error = null;
    try {
      await poolSetEnablement(p.id, enabled);
      pools = await poolsList();
    } catch (e) {
      error = describeError(e);
    } finally {
      rowBusy = null;
    }
  }

  async function setClass(p: PoolView, value: string) {
    // Per-model, not per-pool: every pool serving the model reloads.
    rowBusy = p.id;
    error = null;
    try {
      await classOverrideSet(p.model_variant_id, value === "" ? null : value);
      pools = await poolsList();
    } catch (e) {
      error = describeError(e);
    } finally {
      rowBusy = null;
    }
  }

  // (Re)load whenever a session is (re)established; clear when it ends.
  $effect(() => {
    if (daemon.status.connected) {
      void load();
    } else {
      backends = [];
      pools = [];
    }
  });

  $effect(() => {
    void omlxDetect().then((v) => (omlxPresent = v));
    void hostMemoryTotal().then((v) => (hostTotal = v));
  });
</script>

<div class="pane-head">
  <h1>Pools</h1>
  {#if daemon.status.connected}
    <div class="head-actions">
      {#if omlxPresent}
        <button
          class="btn"
          title="Engine management (models, quantization, pinning) lives in oMLX"
          onclick={() => omlxOpen()}
        >
          Manage in oMLX <Icon name="external" label="opens in another app" />
        </button>
      {/if}
      <button class="btn" disabled={loading} onclick={() => load()}>
        Refresh
      </button>
    </div>
  {/if}
</div>
<PaneLede
  pane="Pools"
  lede="The model pools this seat can route to, and where they run."
/>

{#if !daemon.status.connected}
  <p class="muted">Not connected to the daemon.</p>
  <button class="btn primary" disabled={daemon.busy} onclick={() => connect()}>
    Connect
  </button>
{:else}
  {#if error}
    <p class="error">{error}</p>
  {/if}

  <h2>Backends</h2>
  {#if backends.length === 0}
    <p class="muted">
      No backends registered yet{loading ? "…" : "."}
    </p>
  {:else}
    <table class="data">
      <thead>
        <tr>
          <th>Backend</th>
          <th>Endpoint</th>
          <th>Reachability</th>
          <th>Version</th>
          <th>Paging</th>
          <th>Probed</th>
        </tr>
      </thead>
      <tbody>
        {#each backends as b (b.id)}
          <tr>
            <td>{backendKindLabel(b.kind)}</td>
            <td class="mono">{b.endpoint_url}</td>
            <td>
              <span class="badge {b.reachability}">{b.reachability}</span>
            </td>
            <td>{b.backend_version ?? "—"}</td>
            <td>{b.paging_policy}</td>
            <td class="muted" title={b.last_probed_at}>
              {relTime(b.last_probed_at, nowTick)}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}

  {#if backends.length > 0}
    <h2 class="sec-head">
      Memory
      <span class="seg" role="group" aria-label="memory representation">
        <button class:on={memView === "list"} onclick={() => (memView = "list")}>
          List
        </button>
        <button class:on={memView === "map"} onclick={() => (memView = "map")}>
          Map
        </button>
      </span>
    </h2>
    <PoolsMemoryView {backends} {pools} mode={memView} hostTotalBytes={hostTotal} />
  {/if}

  <h2>
    Pools {#if pools.length > 0}<span class="count">({pools.length})</span>{/if}
  </h2>
  {#if pools.length === 0}
    <p class="muted">
      No pools discovered yet{loading
        ? "…"
        : " — the periodic probe writes them from reachable backends."}
    </p>
  {:else}
    <table class="data pools">
      <thead>
        <tr>
          <th><button class="sort" onclick={() => sortBy("model")}>Model</button></th>
          <th><button class="sort" onclick={() => sortBy("backend")}>Backend</button></th>
          <th><button class="sort" onclick={() => sortBy("class")}>Class</button></th>
          <th><button class="sort" onclick={() => sortBy("residency")}>Residency</button></th>
          <th>
            <button class="sort" onclick={() => sortBy("throughput")}>
              Throughput <span class="unit">(tok/s @concurrency)</span>
            </button>
          </th>
          <th><button class="sort" onclick={() => sortBy("context")}>Context</button></th>
          <th>Cost/Mtok</th>
          <th><button class="sort" onclick={() => sortBy("enabled")}>On</button></th>
          <th><button class="sort" onclick={() => sortBy("probed")}>Probed</button></th>
        </tr>
      </thead>
      <tbody>
        {#each sortedPools as p (p.id)}
          <tr class:disabled={!p.enabled}>
            <td class="mono">
              {p.model_variant_id}{#if p.serving_variant}<span class="muted">
                  · {p.serving_variant}</span>{/if}
            </td>
            <td title={backendById.get(p.backend_instance)?.endpoint_url}>
              {backendKindLabel(backendById.get(p.backend_instance)?.kind ?? "?")}
            </td>
            <td>
              <select
                class="class-select"
                disabled={rowBusy !== null}
                value={p.class_overridden ? p.class : ""}
                title="Operator class override for this model; “auto” derives from model facts"
                onchange={(e) => setClass(p, e.currentTarget.value)}
              >
                <option value="">
                  auto{p.class && !p.class_overridden ? ` (${p.class})` : ""}
                </option>
                {#each CLASSES as c (c)}
                  <option value={c}>{c}</option>
                {/each}
              </select>
            </td>
            <td><span class="badge {p.residency}">{p.residency}</span></td>
            <td>
              {#if calibratingPools.has(p.id)}
                <span class="calibrating">calibrating…</span>
              {:else}
                <span
                  title={p.effective_throughput
                    ? `measured at concurrency ${p.effective_throughput.measured_at_concurrency} (1 = idle calibration); samples compare within one concurrency level only`
                    : "not yet calibrated — bench to measure"}
                >{throughputLabel(p.effective_throughput)}</span>
                <button
                  class="cal"
                  title="Calibrate: benchmark this pool (faults the model in if not resident)"
                  disabled={rowBusy !== null}
                  onclick={() => openCalibrate(p)}
                >
                  bench
                </button>
              {/if}
            </td>
            <td>{contextLabel(p.context_window)}</td>
            <td>
              {#if p.cost}
                <span
                  title="input / output, USD per million tokens"
                >${usdPerMtok(p.cost.input_usd_per_mtok)} / ${usdPerMtok(
                    p.cost.output_usd_per_mtok,
                  )}</span>
              {:else}
                <span class="muted">—</span>
              {/if}
            </td>
            <td>
              <input
                type="checkbox"
                checked={p.enabled}
                disabled={rowBusy !== null}
                title="Routing enablement (a disabled pool is never routed to)"
                onchange={(e) => setEnabled(p, e.currentTarget.checked)}
              />
            </td>
            <td class="muted" title={p.last_probed_at}>
              {relTime(p.last_probed_at, nowTick)}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}

  <h2>Recent routing decisions</h2>
  {#if feed.length === 0}
    <p class="muted">
      None yet — decisions appear here as the endpoint routes (and as
      dry-runs run).
    </p>
  {:else}
    <table class="data">
      <thead>
        <tr>
          <th>When</th>
          <th>Target</th>
          <th>Outcome</th>
          <th>Pool</th>
          <th>Preset</th>
          <th>From</th>
        </tr>
      </thead>
      <tbody>
        {#each feed as d (d.sequence)}
          <tr>
            <td class="muted" title={d.timestamp}>
              {relTime(d.timestamp, nowTick)}
            </td>
            <td class="mono">{d.target}</td>
            <td><span class="badge {d.outcome}">{d.outcome}</span></td>
            <td class="mono">
              {#if d.selected_pool_id}
                {modelByPoolId.get(d.selected_pool_id) ??
                  d.selected_pool_id.slice(0, 8)}
              {:else}
                —
              {/if}
            </td>
            <td>{d.preset ?? "—"}</td>
            <td>{requestorLabel(d.requestor_context)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
{/if}

<dialog bind:this={dialogEl} class="confirm">
  <h3>Calibrate {calibrateTarget?.model_variant_id}?</h3>
  <p>
    Calibration runs a short idle benchmark against this pool and
    records its effective throughput (this is throughput's only
    writer — the periodic probe never measures).
  </p>
  <p class="consequence">
    If the model is not resident, the backend will <strong>fault it
      in</strong> — loading it into memory, possibly evicting other
    models while the benchmark runs.
  </p>
  <p class="muted">
    The bench load is transient: oMLX unloads the model again when the
    run completes. Only real inference keeps a model loaded.
  </p>
  <div class="actions">
    <button class="btn" onclick={() => closeCalibrate()}>Cancel</button>
    <button class="btn primary" onclick={() => confirmCalibrate()}>
      Calibrate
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

  .count {
    color: var(--fg-muted);
    font-weight: 400;
    font-size: 13px;
  }

  th .sort {
    border: none;
    background: transparent;
    padding: 0;
    font: inherit;
    color: inherit;
    cursor: pointer;
  }

  th .sort:hover {
    color: var(--brand-text);
  }

  .pools tr.disabled td {
    opacity: 0.55;
  }

  .class-select {
    font: inherit;
    font-size: 13px;
  }

  .unit {
    font-weight: 400;
    text-transform: none;
  }

  .sec-head {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .seg {
    display: inline-flex;
    border: 1px solid var(--border);
    border-radius: 6px;
    overflow: hidden;
  }

  .seg button {
    border: none;
    background: var(--bg);
    color: var(--fg-muted);
    font: inherit;
    font-size: 12px;
    padding: 2px 10px;
    cursor: pointer;
  }

  .seg button.on {
    background: var(--brand-active);
    color: var(--brand-text);
    font-weight: 600;
  }

  .cal {
    margin-left: 8px;
    padding: 0 7px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: transparent;
    color: var(--fg-muted);
    font-size: 11px;
    cursor: pointer;
  }

  .cal:hover:not(:disabled) {
    color: var(--brand-text);
    border-color: var(--brand-text);
  }

  .cal:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .calibrating {
    color: var(--brand-text);
    font-style: italic;
  }

  .confirm {
    max-width: 440px;
    padding: 20px 24px;
    border: 1px solid var(--border);
    border-radius: 10px;
  }

  .confirm::backdrop {
    background: var(--backdrop);
  }

  .confirm h3 {
    margin: 0 0 10px;
    font-size: 15px;
    overflow-wrap: anywhere;
  }

  .confirm .consequence {
    color: var(--warn);
  }

  .confirm .actions {
    margin: 18px 0 0;
    justify-content: flex-end;
  }
</style>
