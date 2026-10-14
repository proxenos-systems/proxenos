<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The routing pane (v1.0/8.4): the alias editor (the operator-
     editable named-target layer, CRUD over tags 87-90) and the
     dry-run explain view (tag 85) — target + flags in, the ranked
     chain with per-candidate six-factor breakdowns out. The explain
     view IS the policy live preview: it re-runs debounced on every
     form change and after every alias edit. The daemon default preset
     is displayed, never set, here: it is boot configuration
     (--route-policy / PROXENOS_ROUTE_POLICY); the editable layer is
     the alias table, per the phase-6 design. -->
<script lang="ts">
  // Per-instance ids for the aria-labelledby pairs below (headings named
  // by their text alone, so an (i) inside never joins the name).
  const uid = $props.id();
  import Info from "../Info.svelte";
  import PaneLede from "../PaneLede.svelte";
  import { connect, daemon } from "../daemon.svelte";
  import {
    describeError,
    poolsList,
    routeAliasRemove,
    routeAliasesList,
    routeAliasSet,
    routeDryRun,
    type DryRunOutcome,
    type PoolView,
    type RouteAlias,
  } from "../ipc";

  const PRESETS = [
    "prefer_local",
    "prefer_fastest",
    "prefer_cheapest",
    "prefer_largest_model",
  ] as const;
  const CLASSES = ["small", "mid", "large", "frontier"] as const;

  const FACTORS = [
    { key: "residency", color: "var(--factor-residency)" },
    { key: "locality", color: "var(--factor-locality)" },
    // byzantion/4.1: the locality split's second half — beside locality so
    // the sovereignty + distance pair reads together.
    { key: "network_distance", color: "var(--factor-network)" },
    { key: "cost", color: "var(--factor-cost)" },
    { key: "throughput", color: "var(--factor-throughput)" },
    { key: "headroom", color: "var(--factor-headroom)" },
    { key: "capability", color: "var(--factor-capability)" },
  ] as const;

  let aliases: RouteAlias[] = $state([]);
  let pools: PoolView[] = $state([]);
  let error: string | null = $state(null);
  /** The effective daemon default preset, probed via a dry-run on a
   * policy-less alias (the response preset is always concrete). */
  let daemonDefault: string | null = $state(null);

  // ---- The alias editor (one dialog, create + edit) ----
  let dialogEl: HTMLDialogElement | undefined;
  let editing: RouteAlias | null = $state(null);
  let editingIsNew = $state(false);
  /** Alias name armed for the two-click remove. */
  let confirmRemove: string | null = $state(null);

  // ---- The dry-run form ----
  let target = $state("proxenos/default");
  let allowHosted = $state(false);
  let minContext = $state(0);
  let modality = $state("");
  let policyOverride = $state("");
  let outcome: DryRunOutcome | null = $state(null);
  let running = $state(false);
  /** The local pool catalog FROZEN with the displayed run (PRD ux.md
   * D10): taken when the run was submitted — or, when no catalog had been
   * read on that session yet, from the first one read on it afterwards — so
   * a later poll or reconnect never rewrites the run on screen.
   * `null` = no matching snapshot existed (never read on this session, or
   * the read failed): the comparison is unavailable, not empty. */
  let runCatalog: PoolView[] | null = $state(null);
  /** The session whose read `pools` holds; null = no successful read yet. */
  let poolsSession: string | null = $state(null);
  /** The session the displayed run was made on. */
  let runSession: string | null = null;
  /** Catalog reads are numbered; a run submitted while one was in flight
   * may take THAT read's catalog when it lands, and no later one (D10:
   * the catalog is taken with the run, so a failed read stays failed). */
  let loadSeq = 0;
  let loadInFlight: number | null = null;
  /** The read the latest catalog-less run awaits, and that read's catalog
   * once it succeeds — kept by its number, so a later or earlier read
   * finishing in between never stands in for it. */
  let awaitedSeq: number | null = null;
  let awaitedCatalog: { seq: number; session: string | null; pools: PoolView[] } | null =
    null;
  let runAwaitsLoad: number | null = null;
  /** The session whose daemon default preset is known. The preset is boot
   * configuration (--route-policy / PROXENOS_ROUTE_POLICY, this pane's
   * header), constant for a daemon session, and each probe is an AUDITED
   * dry run — so it is probed once per session, not on every Refresh. */
  let probedSession: string | null = null;
  /** A probe in flight for this session: a Refresh or an alias save meanwhile
   * must not start a second audited probe. */
  let probingSession: string | null = null;
  /** Stale-response guard: only the latest submitted run lands. */
  let runSeq = 0;

  const modelByPoolId = $derived(
    new Map(pools.map((p) => [p.id, p.model_variant_id])),
  );
  const modelIds = $derived([
    ...new Set(pools.map((p) => p.model_variant_id)),
  ]);

  async function load() {
    error = null;
    const mySeq = ++loadSeq;
    loadInFlight = mySeq;
    try {
      const session = daemon.status.session_id;
      [aliases, pools] = await Promise.all([routeAliasesList(), poolsList()]);
      poolsSession = session;
      if (mySeq === awaitedSeq) {
        awaitedCatalog = { seq: mySeq, session, pools: $state.snapshot(pools) };
      }
      // A run submitted while THIS read was in flight takes its catalog —
      // instead of a second run: dry runs are audited like real decisions,
      // so one form state makes ONE run. No other read back-fills a run.
      if (
        session !== null &&
        outcome !== null &&
        runCatalog === null &&
        runSession === session &&
        runAwaitsLoad === mySeq
      ) {
        runCatalog = $state.snapshot(pools);
        runAwaitsLoad = null;
      }
      await probeDaemonDefault();
    } catch (e) {
      error = describeError(e);
    } finally {
      if (loadInFlight === mySeq) loadInFlight = null;
    }
  }

  /** Read the daemon default off a policy-less alias's dry-run: both
   * decided and no-eligible outcomes carry the concrete preset. */
  async function probeDaemonDefault() {
    const session = daemon.status.session_id;
    if (session !== null && (probedSession === session || probingSession === session)) {
      return;
    }
    const probe = aliases.find((a) => a.policy === null);
    if (!probe) {
      daemonDefault = null;
      return;
    }
    probingSession = session;
    try {
      const o = await routeDryRun({
        target: probe.name,
        allowHosted: false,
        minContext: 0,
        requiredModality: null,
        policyOverride: null,
      });
      daemonDefault = o.outcome === "unresolved" ? null : o.preset;
      if (daemonDefault !== null && daemon.status.session_id === session) {
        probedSession = session;
      }
    } catch {
      daemonDefault = null;
    } finally {
      if (probingSession === session) probingSession = null;
    }
  }

  async function runDryRun() {
    if (!target.trim()) {
      // Supersede any in-flight run, or it would land over the cleared form.
      ++runSeq;
      running = false;
      outcome = null;
      runCatalog = null;
      return;
    }
    running = true;
    const seq = ++runSeq;
    const session = daemon.status.session_id;
    const catalog =
      session !== null && poolsSession === session ? $state.snapshot(pools) : null;
    // No catalog yet: this run may take only the read in flight right now.
    const awaits = catalog === null ? loadInFlight : null;
    if (awaits !== null) {
      awaitedSeq = awaits;
      awaitedCatalog = null;
    }
    try {
      const o = await routeDryRun({
        target: target.trim(),
        allowHosted,
        minContext,
        requiredModality: modality || null,
        policyOverride: policyOverride || null,
      });
      if (seq !== runSeq || daemon.status.session_id !== session) return;
      outcome = o;
      runSession = session;
      // Submitted while this session's first catalog read was in flight:
      // take that read if it has since succeeded (and is the latest one);
      // otherwise wait for it in load(). A failed read stays failed.
      if (catalog !== null) {
        runCatalog = catalog;
        runAwaitsLoad = null;
      } else if (
        awaits !== null &&
        awaitedCatalog !== null &&
        awaitedCatalog.seq === awaits &&
        awaitedCatalog.session === session
      ) {
        runCatalog = awaitedCatalog.pools;
        runAwaitsLoad = null;
      } else {
        runCatalog = null;
        runAwaitsLoad = awaits;
      }
    } catch (e) {
      // The same guard as the success path: a run that failed because its
      // session died must not paint a banner over the next session.
      if (seq !== runSeq || daemon.status.session_id !== session) return;
      outcome = null;
      runCatalog = null;
      error = describeError(e);
    } finally {
      if (seq === runSeq) running = false;
    }
  }

  // The live preview: re-run debounced on any form change.
  $effect(() => {
    // Register the form fields as dependencies.
    void [target, allowHosted, minContext, modality, policyOverride];
    if (!daemon.status.connected) return;
    const t = setTimeout(() => void runDryRun(), 350);
    return () => clearTimeout(t);
  });

  $effect(() => {
    if (daemon.status.connected) {
      void load();
    } else {
      aliases = [];
      pools = [];
      poolsSession = null;
      runSession = null;
      runAwaitsLoad = null;
      awaitedSeq = null;
      awaitedCatalog = null;
      probedSession = null;
      probingSession = null;
      // Supersede any in-flight run: it belongs to the session that ended.
      ++runSeq;
      running = false;
      outcome = null;
      runCatalog = null;
      daemonDefault = null;
    }
  });

  function openEditor(a: RouteAlias | null) {
    editingIsNew = a === null;
    editing = a
      ? { ...a }
      : {
          name: "",
          target_kind: "class",
          target_value: "mid",
          policy: null,
          allow_hosted: false,
        };
    dialogEl?.showModal();
  }

  function closeEditor() {
    dialogEl?.close();
    editing = null;
  }

  function onKindChange(kind: string) {
    if (!editing) return;
    editing.target_kind = kind;
    editing.target_value = kind === "class" ? "mid" : "";
  }

  async function saveAlias() {
    if (!editing) return;
    const a = editing;
    closeEditor();
    error = null;
    try {
      await routeAliasSet(a);
      aliases = await routeAliasesList();
      await probeDaemonDefault();
      // The live preview: an edit to the dry-run's current target
      // re-explains immediately.
      if (target.trim() === a.name) void runDryRun();
    } catch (e) {
      error = describeError(e);
    }
  }

  async function removeAlias(name: string) {
    if (confirmRemove !== name) {
      confirmRemove = name;
      setTimeout(() => {
        if (confirmRemove === name) confirmRemove = null;
      }, 3000);
      return;
    }
    confirmRemove = null;
    error = null;
    try {
      await routeAliasRemove(name);
      aliases = await routeAliasesList();
      if (target.trim() === name) void runDryRun();
    } catch (e) {
      error = describeError(e);
    }
  }

  function targetLabel(a: RouteAlias): string {
    if (a.target_kind === "any") return "any (policy target)";
    return `${a.target_kind}: ${a.target_value}`;
  }

  const runModelByPoolId = $derived.by(
    () => new Map((runCatalog ?? []).map((p: PoolView) => [p.id, p.model_variant_id])),
  );

  function poolName(id: string): string {
    return (
      runModelByPoolId.get(id) ??
      modelByPoolId.get(id) ??
      id.slice(0, 8)
    );
  }

  /** Stage 1 of the funnel: the frozen catalog's pools for this run's
   * target. Narrowed ONLY on an exact-model resolution (model_variant_id
   * equality — the one comparison that needs no re-implemented filter);
   * an alias resolution keeps the whole catalog. Not the engine's input:
   * the catalog includes disabled pools and omits remote ones. */
  const knownForTarget = $derived.by((): PoolView[] | null => {
    if (runCatalog === null || outcome === null || outcome.outcome === "unresolved") {
      return null;
    }
    const o = outcome;
    return o.resolution_kind === "model"
      ? runCatalog.filter((p) => p.model_variant_id === o.resolution_value)
      : runCatalog;
  });

  /** Stage 2 on a DECIDED run: stage 1 minus the returned chain, by pool
   * identity, names only. A comparison with a catalog, not the run's
   * elimination set (CX-Q08) — a decided reply carries no eliminations. */
  const otherKnown = $derived.by((): PoolView[] | null => {
    if (knownForTarget === null || outcome?.outcome !== "decided") return null;
    const ranked = new Set(outcome.chain.map((c) => c.pool_id));
    return knownForTarget.filter((p) => !ranked.has(p.id));
  });

  const OTHER_KNOWN_NOTE =
    "A comparison with this app’s last local catalog, not the run’s elimination set. Disabled or stale entries can appear; remote pools can be absent.";

  const STAGE_LABELS: Record<string, string> = {
    target_match: "doesn't serve the target",
    context_window: "context window too small",
    modality: "missing the required modality",
    hosted_gate: "hosted — not allowed for this request",
    flavor: "wrong API flavor",
  };

  function stageLabel(s: string): string {
    return STAGE_LABELS[s] ?? s;
  }
</script>

<div class="pane-head">
  <h1>Routing</h1>
  {#if daemon.status.connected}
    <div class="head-actions">
      <button class="btn" onclick={() => load()}>Refresh</button>
    </div>
  {/if}
</div>
<PaneLede pane="Routing" lede="Aliases map a requested model name to real pools.">
  <p>
    An alias is a model name clients can request — put it in a
    request's <span class="mono">model</span> field and the engine
    resolves it to real pools. Its target is a capability class
    (a <em>floor</em>: <span class="mono">mid</span> means mid or
    better), one exact model, or any pool (a policy-only name). An
    alias may carry its own scoring preset; otherwise the daemon
    default applies. Hosted pools are excluded unless the alias (or
    the request) opts in.
  </p>
</PaneLede>

{#if !daemon.status.connected}
  <p class="muted">Not connected to the daemon.</p>
  <button class="btn primary" disabled={daemon.busy} onclick={() => connect()}>
    Connect
  </button>
{:else}
  {#if error}
    <p class="error">{error}</p>
  {/if}

  <p class="default-line">
    Daemon default preset:
    <span class="mono">{daemonDefault ?? "—"}</span><Info
      text="Set at daemon start (--route-policy); per-alias and per-request presets override it."
    />
  </p>

  <h2 class="sec-head">
    Aliases
    <button class="btn small" onclick={() => openEditor(null)}>
      New alias
    </button>
  </h2>
  {#if aliases.length === 0}
    <p class="muted">No aliases.</p>
  {:else}
    <table class="data aliases">
      <thead>
        <tr>
          <th>Name</th>
          <th>Target</th>
          <th>Preset</th>
          <th>Hosted</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each aliases as a (a.name)}
          <tr>
            <td>
              <button
                class="linkish mono"
                title="Explain this alias below"
                onclick={() => (target = a.name)}
              >
                {a.name}
              </button>
            </td>
            <td class="mono">{targetLabel(a)}</td>
            <td>{a.policy ?? "daemon default"}</td>
            <td>{a.allow_hosted ? "allowed" : "—"}</td>
            <td class="row-actions">
              <button class="btn small" onclick={() => openEditor(a)}>
                Edit
              </button>
              <button
                class="btn small"
                class:danger={confirmRemove === a.name}
                onclick={() => removeAlias(a.name)}
              >
                {confirmRemove === a.name ? "Confirm remove" : "Remove"}
              </button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}

  <h2 aria-labelledby="{uid}-h1">
    <span id="{uid}-h1">Dry-run explain</span><Info
      text="What would a request do? Enter the model a client would send: the engine shows the chain it would try — each candidate scored by six weighted factors — or why every pool was filtered out. Dry-runs send no traffic but are audited like real decisions."
    />
  </h2>
  <div class="dry-form">
    <label>
      Target
      <input
        class="mono"
        list="dry-targets"
        bind:value={target}
        placeholder="alias name or model id"
      />
      <datalist id="dry-targets">
        {#each aliases as a (a.name)}<option value={a.name}></option>{/each}
        {#each modelIds as m (m)}<option value={m}></option>{/each}
      </datalist>
    </label>
    <label>
      Preset override
      <select bind:value={policyOverride} title="prefer_local: on-box + already-loaded first · prefer_fastest: throughput · prefer_cheapest: price · prefer_largest_model: capability">
        <option value="">from alias / daemon default</option>
        {#each PRESETS as p (p)}<option value={p}>{p}</option>{/each}
      </select>
    </label>
    <label>
      Min context
      <select bind:value={minContext}>
        <option value={0}>any</option>
        <option value={8192}>8k</option>
        <option value={16384}>16k</option>
        <option value={32768}>32k</option>
        <option value={65536}>64k</option>
        <option value={131072}>128k</option>
        <option value={262144}>256k</option>
        <option value={524288}>512k</option>
        <option value={1048576}>1M</option>
      </select>
    </label>
    <label>
      Modality
      <select bind:value={modality}>
        <option value="">any</option>
        <option value="text">text</option>
        <option value="vision">vision</option>
        <option value="audio">audio</option>
      </select>
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={allowHosted} />
      allow hosted
    </label>
  </div>

  {#if outcome === null}
    <p class="muted">{running ? "Explaining…" : "Enter a target to explain."}</p>
  {:else}
    <!-- One reserved verdict block (no-CLS): every outcome kind's verdict
         fits the same height, so the funnel below never moves as the live
         preview lands a different kind of run. -->
    <div class="verdict-slot">
    {#if outcome.outcome === "decided"}
      <p class="verdict">
        Resolved as <span class="mono">{outcome.resolution_kind}</span>
        <span class="mono clip" title={outcome.resolution_value}>{outcome.resolution_value}</span> · scored with
        <span class="mono">{outcome.preset}</span> ·
        {outcome.chain.length} candidate{outcome.chain.length === 1 ? "" : "s"}
      </p>
    {:else if outcome.outcome === "no_eligible"}
      <p class="verdict">
        Resolved as <span class="mono">{outcome.resolution_kind}</span>
        <span class="mono clip" title={outcome.resolution_value}>{outcome.resolution_value}</span> — but
        <strong>no pool survived the hard filters</strong> (preset
        <span class="mono">{outcome.preset}</span> never got to score).
      </p>
    {:else}
      <p class="verdict">
        <span class="mono clip" title={outcome.target}>{outcome.target}</span> is neither an alias nor a
        known model id.
      </p>
      <p
        class="muted known-aliases"
        title={aliases.map((a) => a.name).join(", ")}
      >
        Known aliases: {aliases.map((a) => a.name).join(", ") || "none"}.
      </p>
    {/if}
    </div>

    <!-- The funnel (PRD ux.md D10): three stages, ALWAYS rendered once a
         run is on screen. Neither stage 1 nor stage 2 claims to be the
         engine's input or its eliminations on a decided run — the decided
         reply carries none; only no_eligible returns near misses. -->
    <div class="funnel">
      <section class="stage">
        <h3>Known local pools</h3>
        {#if knownForTarget === null}
          <p class="muted">
            {outcome.outcome === "unresolved"
              ? "Unavailable — the target did not resolve."
              : "Unavailable — no pool catalog was read on this connection."}
          </p>
        {:else}
          <p>
            <span class="count">{knownForTarget.length}</span>
            <span class="muted">in the catalog snapshot taken with this run</span>
          </p>
        {/if}
      </section>

      <section class="stage">
        {#if outcome.outcome === "no_eligible"}
          <h3>Reported near misses</h3>
          <div class="stage-body">
          {#if outcome.near_misses.length === 0}
            <p class="muted">No candidates at all serve this target.</p>
          {:else}
            <table class="data near">
              <thead>
                <tr><th>Pool</th><th>Eliminated because</th></tr>
              </thead>
              <tbody>
                {#each outcome.near_misses as m, i (m.pool_id + i)}
                  <tr>
                    <td class="mono">{poolName(m.pool_id)}</td>
                    <td>{stageLabel(m.eliminated_by)}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          {/if}
          </div>
        {:else}
          <h3 aria-labelledby="{uid}-h2"><span id="{uid}-h2">Other known pools, not ranked</span><Info text={OTHER_KNOWN_NOTE} /></h3>
          <div class="stage-body">
          {#if otherKnown === null}
            <p class="muted">
              {outcome.outcome === "unresolved"
                ? "Unavailable — the target did not resolve."
                : "Comparison unavailable — no pool catalog was read on this connection."}
            </p>
          {:else if otherKnown.length === 0}
            <p class="muted">None.</p>
          {:else}
            <ul class="names">
              {#each otherKnown as p (p.id)}
                <li class="mono" title={p.id}>{p.model_variant_id}</li>
              {/each}
            </ul>
          {/if}
          </div>
        {/if}
      </section>

      <section class="stage">
        {#if outcome.outcome === "decided"}
          <h3>Ranked <span class="muted mono">({outcome.preset})</span></h3>
          <div class="legend">
            {#each FACTORS as f (f.key)}
              <span class="legend-item">
                <span class="swatch" style:background={f.color}></span>{f.key}
              </span>
            {/each}
          </div>
          <ol class="chain">
            {#each outcome.chain as c, i (c.pool_id)}
              <li class="candidate" class:winner={i === 0}>
                <div class="cand-head">
                  <span class="rank">#{i + 1}</span>
                  <span class="mono name">{poolName(c.pool_id)}</span>
                  <span class="score">{c.score.toFixed(3)}</span>
                </div>
                {#if c.factors}
                  <div class="bar" title="total {c.factors.total.toFixed(3)}">
                    {#each FACTORS as f (f.key)}
                      <div
                        class="seg"
                        style:width="{Math.max(0, c.factors[f.key]) * 100}%"
                        style:background={f.color}
                        title="{f.key} {c.factors[f.key].toFixed(3)}"
                      ></div>
                    {/each}
                  </div>
                {/if}
              </li>
            {/each}
          </ol>
        {:else if outcome.outcome === "no_eligible"}
          <h3>Ranked</h3>
          <p class="muted">None — no pool reached scoring.</p>
        {:else}
          <h3>Ranked</h3>
          <p class="muted">Unavailable — the target did not resolve.</p>
        {/if}
      </section>
    </div>
  {/if}
{/if}

<dialog bind:this={dialogEl} class="editor">
  {#if editing}
    <h3>{editingIsNew ? "New alias" : `Edit ${editing.name}`}</h3>
    <div class="fields">
      <label>
        Name
        <input
          class="mono"
          bind:value={editing.name}
          disabled={!editingIsNew}
          placeholder="e.g. team/coder"
        />
      </label>
      <!-- A div, not a <label>: a focusable (i) inside a label would join
           the select's accessible name and a click on it would focus the
           select. The select is named by the text span alone. -->
      <div class="field">
        <span>
          <span id="{uid}-alias-kind-label">Target kind</span><Info
            text={editing.target_kind === "class"
              ? `A floor: ${editing.target_value || "mid"} admits that class or better. Unclassified models never qualify for a class target.`
              : editing.target_kind === "model"
                ? "Exactly this model id, on whichever pools serve it."
                : "No target constraint — the alias only carries policy (preset / hosted opt-in). Like the seeded proxenos/default."}
          />
        </span>
        <select
          aria-labelledby="{uid}-alias-kind-label"
          value={editing.target_kind}
          onchange={(e) => onKindChange(e.currentTarget.value)}
        >
          <option value="class">class (floor)</option>
          <option value="model">model</option>
          <option value="any">any (policy only)</option>
        </select>
      </div>
      {#if editing.target_kind === "class"}
        <label>
          Class
          <select bind:value={editing.target_value}>
            {#each CLASSES as c (c)}<option value={c}>{c}</option>{/each}
          </select>
        </label>
      {:else if editing.target_kind === "model"}
        <label>
          Model
          <input
            class="mono"
            list="dry-targets-models"
            bind:value={editing.target_value}
            placeholder="model_variant_id"
          />
          <datalist id="dry-targets-models">
            {#each modelIds as m (m)}<option value={m}></option>{/each}
          </datalist>
        </label>
      {/if}
      <label>
        Preset
        <select
          value={editing.policy ?? ""}
          title="prefer_local: on-box + already-loaded first · prefer_fastest: throughput · prefer_cheapest: price · prefer_largest_model: capability"
          onchange={(e) => {
            if (editing) editing.policy = e.currentTarget.value || null;
          }}
        >
          <option value="">daemon default</option>
          {#each PRESETS as p (p)}<option value={p}>{p}</option>{/each}
        </select>
      </label>
      <label class="check">
        <input type="checkbox" bind:checked={editing.allow_hosted} />
        allow hosted pools
      </label>
    </div>
    <div class="actions">
      <button class="btn" onclick={() => closeEditor()}>Cancel</button>
      <button
        class="btn primary"
        disabled={!editing.name.trim() ||
          (editing.target_kind !== "any" && !editing.target_value.trim())}
        onclick={() => saveAlias()}
      >
        Save
      </button>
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

  .sec-head {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .default-line {
    max-width: 880px;
  }

  .aliases {
    max-width: 880px;
  }

  .linkish {
    border: none;
    background: transparent;
    padding: 0;
    font: inherit;
    color: var(--brand-text);
    cursor: pointer;
  }

  .linkish:hover {
    text-decoration: underline;
  }

  .row-actions {
    display: flex;
    gap: 6px;
  }

  .btn.small {
    padding: 2px 10px;
    font-size: 12px;
  }

  .btn.danger {
    border-color: var(--err);
    color: var(--err);
  }

  .dry-form {
    display: flex;
    flex-wrap: wrap;
    gap: 14px;
    align-items: flex-end;
    max-width: 880px;
    margin-bottom: 14px;
  }

  .dry-form label {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12px;
    color: var(--fg-muted);
  }

  .dry-form label.check {
    flex-direction: row;
    align-items: center;
    gap: 6px;
    color: var(--fg);
    padding-bottom: 6px;
  }

  .dry-form input,
  .dry-form select {
    font: inherit;
    font-size: 13px;
    padding: 4px 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
  }

  .dry-form input[list] {
    min-width: 280px;
  }


  .verdict {
    max-width: 880px;
  }

  /* Measured (scratch harness, Chromium, 900/1100/1600 px): the tallest
     verdict is an unresolved run's two lines, 54.5 px (no_eligible wraps to
     48.5 px at 900 px; a decided verdict is 27.5 px). flow-root keeps the
     last line's margin inside, so every kind is measured alike. */
  .verdict-slot {
    display: flow-root;
    max-width: 880px;
    min-height: 54.5px;
  }

  .verdict-slot p {
    margin: 0 0 6px;
  }

  /* The verdict lines interpolate unbounded values (a typed target, a
     model id): each is cut to one bounded run with the full value on hover,
     so a long one never wraps the verdict past its reserved height. */
  .clip {
    display: inline-block;
    max-width: 26ch;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    vertical-align: bottom;
  }

  /* One line, the full list on hover: an alias list is unbounded. */
  .known-aliases {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .funnel {
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-width: 880px;
  }

  .stage {
    padding: 10px 14px;
    border: 1px solid var(--border);
    border-radius: 8px;
  }

  .stage h3 {
    margin: 0 0 6px;
    font-size: 13px;
  }

  .stage p {
    margin: 0;
  }

  /* Stage 2's body is a FIXED-height region (no-CLS): its content varies
     with every run the live preview lands (a names list, a near-miss
     table, a one-line state), and the ranked chain below must not move
     when it does. Longer content scrolls inside it. */
  .stage-body {
    height: 7.5em;
    overflow-y: auto;
  }

  .count {
    font-size: 17px;
    /* The body line's height, so stage 1 is as tall with a count as with
       its "unavailable" line (the larger digit set a 4.5 px taller line). */
    line-height: 21px;
    font-weight: 600;
    margin-right: 6px;
    font-variant-numeric: tabular-nums;
  }

  .names {
    margin: 0;
    padding-left: 18px;
    color: var(--fg-muted);
  }

  .legend {
    display: flex;
    gap: 14px;
    font-size: 12px;
    color: var(--fg-muted);
    margin-bottom: 8px;
  }

  .legend-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .swatch {
    width: 10px;
    height: 10px;
    border-radius: 2px;
    display: inline-block;
  }

  .chain {
    list-style: none;
    margin: 0;
    padding: 0;
    max-width: 880px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .candidate {
    padding: 8px 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
  }

  .candidate.winner {
    border-color: var(--brand-text);
    background: var(--brand-wash);
  }

  .cand-head {
    display: flex;
    align-items: baseline;
    gap: 10px;
    margin-bottom: 6px;
  }

  .rank {
    color: var(--fg-muted);
    font-size: 12px;
  }

  .candidate.winner .rank {
    color: var(--brand-text);
    font-weight: 700;
  }

  .name {
    margin-right: auto;
  }

  .score {
    font-variant-numeric: tabular-nums;
    font-weight: 600;
  }

  /* The score bar maps 0..1 across the full width; each segment is one
     factor's weighted contribution, so the filled length IS the total
     score and candidates compare visually down the chain. */
  .bar {
    display: flex;
    height: 12px;
    border-radius: 6px;
    background: var(--bg-sidebar);
    overflow: hidden;
  }

  .seg {
    height: 100%;
  }

  .editor {
    max-width: 420px;
    padding: 20px 24px;
    border: 1px solid var(--border);
    border-radius: 10px;
  }

  .editor::backdrop {
    background: var(--backdrop);
  }

  .editor h3 {
    margin: 0 0 14px;
    font-size: 15px;
  }

  .fields {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .fields label,
  .fields .field {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12px;
    color: var(--fg-muted);
  }

  .fields label.check {
    flex-direction: row;
    align-items: center;
    gap: 6px;
    color: var(--fg);
  }

  .fields input,
  .fields select {
    font: inherit;
    font-size: 13px;
    padding: 4px 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
  }

  .editor .actions {
    margin: 18px 0 0;
    justify-content: flex-end;
  }
</style>
