<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The Critic pane (dev-only — gated out of the shipped bundle in
     ui.svelte.ts). An experimentation surface for "locking in" a preferred
     model:

       Phase 1 — run one task across a chosen model set + optional Claude
       reference(s); responses stream into a sortable table as each completes.
       Phase 2 — run a critic (a Claude subscription model OR a local model)
       over the existing responses; its per-candidate scores merge into the
       table and you can swap the critic + re-run freely without regenerating
       any output (handy for spotting self-preference bias).

     Click a row to read that response's markdown + full metrics in the panel
     below. Promote the winner to a route alias.

     It shells out (stage_responses / run_critic) to the in-repo
     tools/offload/offload — reusing that tool's orchestration. The only
     daemon-touching action is "Promote" (the existing audited route_alias_set);
     metrics are joined client-side from the pools/backends inventory. -->
<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { open as pickFolder } from "@tauri-apps/plugin-dialog";
  import { marked } from "marked";
  import DOMPurify from "dompurify";
  import { connect, daemon } from "../daemon.svelte";
  import {
    runCritic,
    stageGitContext,
    stageResponses,
    backendsList,
    describeError,
    poolsList,
    routeAliasSet,
    type StageResponse,
    type CriticResult,
    type BackendView,
    type PoolView,
  } from "../ipc";

  const TASKS = ["draft-commit", "draft-pr", "summarize"] as const;
  // Curated current Claude IDs — exact versions only (the bare aliases are
  // omitted: redundant with the explicit version and ambiguous in a
  // comparison). Free text accepts anything; `claude-*` models the daemon
  // knows are merged in live (modelChoices).
  const MODEL_SUGGESTIONS = [
    "claude-fable-5",
    "claude-opus-4-8",
    "claude-opus-4-7",
    "claude-opus-4-6",
    "claude-sonnet-4-6",
    "claude-haiku-4-5",
  ] as const;

  type SortKey = "default" | "model" | "latency" | "tokps" | "memory" | "score";

  // ---- Phase-1 controls ----
  let task = $state<(typeof TASKS)[number]>("draft-commit");
  let selectedModels = $state<string[]>([]);
  let referenceMode = $state<"claude-cli" | "none" | "alias">("claude-cli");
  let referenceAlias = $state("");
  let referenceModelsText = $state("claude-sonnet-4-6");
  let input = $state("");

  // Git-input loader:
  let workDir = $state("");
  let prBase = $state("main");
  let loadingInput = $state(false);
  let loadError = $state<string | null>(null); // load-specific; shown at the Load button

  // ---- Phase-2 critic ----
  let criticSource = $state<"subscription" | "local">("subscription");
  let criticModel = $state("claude-opus-4-8");
  let criticRunning = $state(false);
  let criticQueued = $state(false); // armed mid-stage; fires when staging ends
  let criticResult = $state<CriticResult | null>(null);

  // ---- Inventory (model picker + metrics join) ----
  let pools = $state<PoolView[]>([]);
  let backends = $state<BackendView[]>([]);

  // ---- Run state ----
  let running = $state(false);
  let progress = $state<string[]>([]);
  let liveResponses = $state<StageResponse[]>([]);
  let result = $state<import("../ipc").StageResult | null>(null);
  let focusedLabel = $state<string | null>(null);
  let error = $state<string | null>(null);

  // ---- Table sort ----
  let sortKey = $state<SortKey>("default");
  let sortDir = $state<"asc" | "desc">("desc");

  // ---- Promote dialog ----
  let promoteEl: HTMLDialogElement | undefined;
  let promoteResponse = $state<StageResponse | null>(null);
  let promoteAlias = $state("local/draft");
  let promoteBusy = $state(false);
  let promoteDone = $state<string | null>(null);

  const availableModels = $derived([
    ...new Set(pools.map((p) => p.model_variant_id)),
  ]);
  const modelChoices = $derived([
    ...new Set([
      ...MODEL_SUGGESTIONS,
      ...pools
        .map((p) => p.model_variant_id)
        .filter((id) => /^claude-(opus|sonnet|haiku|fable|mythos)/i.test(id)),
    ]),
  ]);
  // Critic quick-picks: Claude versions for the subscription source, local
  // models for the local source.
  const criticPicks = $derived(
    criticSource === "local" ? availableModels : modelChoices,
  );

  const responses = $derived<StageResponse[]>(
    result?.responses ?? liveResponses,
  );

  // Critic verdict, indexed by response label.
  const criticByLabel = $derived(
    new Map((criticResult?.rankings ?? []).map((r) => [r.model, r])),
  );
  // Rank (1 = best) by score, independent of the table's current sort.
  // Competition ranking: tied scores share a place (1, 1, 3), so a top tie
  // reads as #1 for both rows instead of bumping one down to a lower number.
  const rankByLabel = $derived.by(() => {
    const ranked = [...(criticResult?.rankings ?? [])].sort(
      (a, b) => b.score - a.score,
    );
    const map = new Map<string, number>();
    let prevScore: number | null = null;
    let prevRank = 0;
    ranked.forEach((r, i) => {
      const rank =
        prevScore !== null && r.score === prevScore ? prevRank : i + 1;
      map.set(r.model, rank);
      prevScore = r.score;
      prevRank = rank;
    });
    return map;
  });
  const winnerLabel = $derived(criticResult?.winner ?? null);

  const sortedResponses = $derived.by(() => {
    const arr = [...responses];
    if (sortKey === "default") return arr;
    arr.sort((a, b) => {
      const va = sortVal(a, sortKey);
      const vb = sortVal(b, sortKey);
      if (typeof va === "string" || typeof vb === "string") {
        const c = String(va).localeCompare(String(vb));
        return sortDir === "asc" ? c : -c;
      }
      return sortDir === "asc" ? va - vb : vb - va;
    });
    return arr;
  });
  const focused = $derived(
    responses.find((c) => c.label === focusedLabel) ?? responses[0] ?? null,
  );
  const nonErrorCount = $derived(responses.filter((c) => !c.error).length);
  // A critic source is usable once it has something to run: the subscription
  // always is; a local critic needs a chosen model.
  const criticModelValid = $derived(
    criticSource === "subscription" || criticModel.trim() !== "",
  );
  const canCritic = $derived(
    nonErrorCount > 0 && !criticRunning && !running && criticModelValid,
  );

  const inputCmd = $derived(
    task === "draft-commit"
      ? "tools/offload/git-context"
      : task === "draft-pr"
        ? "tools/offload/git-context main"
        : "cat notes.md",
  );
  const inputPlaceholder = $derived(
    task === "summarize"
      ? "Paste the text or document to summarize…"
      : "Paste a git diff — or use the Load button / command below…",
  );

  async function loadInventory() {
    try {
      [pools, backends] = await Promise.all([poolsList(), backendsList()]);
    } catch (e) {
      error = describeError(e);
    }
  }

  $effect(() => {
    if (daemon.status.connected) {
      void loadInventory();
    } else {
      pools = [];
      backends = [];
    }
  });

  // Live feed: a stderr progress line + a structured response per model as it
  // completes (both stage_responses and run_critic emit progress).
  $effect(() => {
    let offProgress: (() => void) | undefined;
    let offResponse: (() => void) | undefined;
    void listen<string>("critic-progress", (e) => {
      if (running || criticRunning) progress = [...progress, e.payload];
    }).then((u) => (offProgress = u));
    void listen<StageResponse>("critic-response", (e) => {
      if (running) liveResponses = [...liveResponses, e.payload];
    }).then((u) => (offResponse = u));
    return () => {
      offProgress?.();
      offResponse?.();
    };
  });

  function toggle(list: string[], value: string): string[] {
    return list.includes(value)
      ? list.filter((v) => v !== value)
      : [...list, value];
  }
  function parseList(s: string): string[] {
    return s.split(",").map((x) => x.trim()).filter(Boolean);
  }
  function refModelActive(m: string): boolean {
    return parseList(referenceModelsText).includes(m);
  }
  function toggleRefModel(m: string) {
    const list = parseList(referenceModelsText);
    referenceModelsText = (
      list.includes(m) ? list.filter((x) => x !== m) : [...list, m]
    ).join(", ");
  }

  // Switching critic source picks a sensible default model for it.
  function onCriticSource(src: "subscription" | "local") {
    criticSource = src;
    if (src === "subscription" && !/^claude-/i.test(criticModel)) {
      criticModel = "claude-opus-4-8";
    } else if (src === "local") {
      criticModel = availableModels.includes(criticModel)
        ? criticModel
        : (availableModels[0] ?? "");
    }
  }

  async function stage() {
    if (!input.trim() || running) return;
    running = true;
    error = null;
    result = null;
    criticResult = null;
    liveResponses = [];
    progress = [];
    focusedLabel = null;
    sortKey = "default";
    criticQueued = false;
    try {
      result = await stageResponses({
        task,
        models: selectedModels,
        reference_mode:
          referenceMode === "alias" ? referenceAlias.trim() : referenceMode,
        reference_models:
          referenceMode === "claude-cli" ? parseList(referenceModelsText) : [],
        // The critic is a separate phase now — never run it during generation.
        critic: false,
        critic_model: null,
        input,
      });
    } catch (e) {
      error = describeError(e);
    } finally {
      running = false;
    }
    // If a critic was queued mid-run, fire it now that staging has settled.
    if (criticQueued) {
      criticQueued = false;
      if (canCritic) void critique();
    }
  }

  async function critique() {
    if (!canCritic) return;
    criticRunning = true;
    error = null;
    progress = [];
    try {
      criticResult = await runCritic({
        task,
        critic_model: criticModel.trim() || null,
        critic_via: criticSource === "local" ? "proxenos" : "claude-cli",
        input,
        candidates: responses
          .filter((c) => !c.error)
          .map((c) => ({ label: c.label, text: c.text })),
      });
      // Auto-sort by the critic's score when it lands.
      if (criticResult.rankings.length > 0) {
        sortKey = "score";
        sortDir = "desc";
      }
    } catch (e) {
      error = describeError(e);
    } finally {
      criticRunning = false;
    }
  }

  // The critic button doubles as a queue control while staging runs: pressing
  // it mid-run arms the critic to fire the instant staging finishes, so you
  // don't have to wait around to kick it off.
  function onCriticButton() {
    if (running) {
      criticQueued = !criticQueued;
    } else {
      void critique();
    }
  }

  async function browseDir() {
    const picked = await pickFolder({ directory: true, multiple: false });
    if (typeof picked === "string") workDir = picked;
  }
  async function loadFromGit() {
    loadingInput = true;
    loadError = null;
    try {
      input = await stageGitContext(workDir, task === "draft-pr" ? prBase : null);
    } catch (e) {
      const m = describeError(e);
      loadError = /nothing staged/i.test(m)
        ? "Nothing staged — stage a change or paste a diff."
        : /no diff between/i.test(m)
          ? `No diff vs ${prBase || "main"} to describe.`
          : m;
    } finally {
      loadingInput = false;
    }
  }

  // ---- Metrics join: response → pool → backend ----
  function poolFor(c: StageResponse): PoolView | undefined {
    if (!c.resolved_model) return undefined;
    return pools.find((p) => p.model_variant_id === c.resolved_model);
  }
  function backendFor(p: PoolView | undefined): BackendView | undefined {
    if (!p) return undefined;
    return backends.find((b) => b.id === p.backend_instance);
  }
  function runTokPerSec(c: StageResponse): number | null {
    if (c.output_tokens == null || c.latency_ms == null || c.latency_ms === 0) {
      return null;
    }
    return c.output_tokens / (c.latency_ms / 1000);
  }
  function scoreOf(c: StageResponse): number | null {
    return criticByLabel.get(c.label)?.score ?? null;
  }

  function sortVal(c: StageResponse, key: SortKey): string | number {
    switch (key) {
      case "model":
        return (c.resolved_model ?? c.label).toLowerCase();
      case "latency":
        return c.latency_ms ?? Number.POSITIVE_INFINITY;
      case "tokps":
        return runTokPerSec(c) ?? Number.NEGATIVE_INFINITY;
      case "memory":
        return poolFor(c)?.size_bytes ?? Number.NEGATIVE_INFINITY;
      case "score":
        return scoreOf(c) ?? Number.NEGATIVE_INFINITY;
      default:
        return 0;
    }
  }
  function sortBy(key: SortKey) {
    if (sortKey === key) {
      sortDir = sortDir === "asc" ? "desc" : "asc";
    } else {
      sortKey = key;
      // Strings ascend by default; metrics descend (best-first).
      sortDir = key === "model" ? "asc" : "desc";
    }
  }
  function sortArrow(key: SortKey): string {
    if (sortKey !== key) return "";
    return sortDir === "asc" ? " ↑" : " ↓";
  }

  function fmtGb(bytes: number | null | undefined): string {
    if (bytes == null) return "—";
    return `${(bytes / 1e9).toFixed(1)} GB`;
  }
  function fmtInt(n: number | null | undefined): string {
    return n == null ? "—" : n.toLocaleString();
  }
  function md(src: string): string {
    return DOMPurify.sanitize(marked.parse(src, { async: false }) as string);
  }
  function isWinner(c: StageResponse): boolean {
    if (!winnerLabel) return false;
    return c.label === winnerLabel || c.resolved_model === winnerLabel;
  }

  function openPromote(c: StageResponse) {
    promoteResponse = c;
    promoteAlias = "local/draft";
    promoteDone = null;
    promoteEl?.showModal();
  }
  function closePromote() {
    promoteEl?.close();
    promoteResponse = null;
  }
  async function doPromote() {
    if (!promoteResponse?.resolved_model || !promoteAlias.trim()) return;
    promoteBusy = true;
    error = null;
    try {
      await routeAliasSet({
        name: promoteAlias.trim(),
        target_kind: "model",
        target_value: promoteResponse.resolved_model,
        policy: null,
        allow_hosted: false,
      });
      promoteDone = `${promoteAlias.trim()} → ${promoteResponse.resolved_model}`;
      closePromote();
    } catch (e) {
      error = describeError(e);
    } finally {
      promoteBusy = false;
    }
  }

  function onKey(e: KeyboardEvent) {
    if (sortedResponses.length < 2) return;
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    const i = sortedResponses.findIndex((c) => c.label === focused?.label);
    const n = sortedResponses.length;
    if (e.key === "ArrowRight") {
      focusedLabel = sortedResponses[(i + 1) % n].label;
    } else if (e.key === "ArrowLeft") {
      focusedLabel = sortedResponses[(i - 1 + n) % n].label;
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="pane-head">
  <h1>Critic</h1>
  <span class="dev-badge" title="Dev-only: shells out to tools/offload; absent from the shipped build">dev</span>
  {#if daemon.status.connected}
    <div class="head-actions">
      <button class="btn" onclick={() => loadInventory()}>Refresh models</button>
    </div>
  {/if}
</div>

<p class="hint">
  Compare how several models draft the <em>same</em> task, then lock in the one
  you prefer. Run the models (Phase 1), then run a critic over them (Phase 2) —
  swap the critic and re-run as much as you like without regenerating outputs.
  Click a row to read its output + metrics; <strong>Promote</strong> the winner
  to a route alias.
</p>

{#if !daemon.status.connected}
  <p class="muted">Not connected to the daemon.</p>
  <button class="btn primary" disabled={daemon.busy} onclick={() => connect()}>
    Connect
  </button>
{:else}
  {#if error}<p class="error">{error}</p>{/if}
  {#if promoteDone}
    <p class="ok-line">Promoted: <span class="mono">{promoteDone}</span></p>
  {/if}

  <div class="studio">
    <!-- Left rail: Phase-1 setup. -->
    <section class="setup">
      <label class="ctrl">
        Task
        <select bind:value={task}>
          {#each TASKS as t (t)}<option value={t}>{t}</option>{/each}
        </select>
      </label>

      <div class="ctrl">
        <span class="ctrl-label">
          Models to compare
          <span class="muted">({selectedModels.length || "none"} — none = default set)</span>
        </span>
        <div class="checklist">
          {#each availableModels as m (m)}
            <label class="check">
              <input
                type="checkbox"
                checked={selectedModels.includes(m)}
                onchange={() => (selectedModels = toggle(selectedModels, m))}
              />
              <span class="mono">{m}</span>
            </label>
          {:else}
            <p class="muted">No local models yet — register a backend first.</p>
          {/each}
        </div>
      </div>

      <label class="ctrl">
        Reference
        <select bind:value={referenceMode}>
          <option value="claude-cli">Claude subscription (claude -p)</option>
          <option value="alias">Proxenos alias / model</option>
          <option value="none">none</option>
        </select>
      </label>
      {#if referenceMode === "claude-cli"}
        <div class="ctrl">
          <span class="ctrl-label">Reference models</span>
          <input class="mono" bind:value={referenceModelsText} placeholder="claude-opus-4-8, claude-opus-4-7" />
          <div class="picks">
            {#each modelChoices as m (m)}
              <button type="button" class="pick" class:on={refModelActive(m)} onclick={() => toggleRefModel(m)}>{m}</button>
            {/each}
          </div>
          <span class="sub-hint">click to add/remove · compare exact versions · free text ok</span>
        </div>
      {:else if referenceMode === "alias"}
        <label class="ctrl">
          Reference alias / model
          <input class="mono" bind:value={referenceAlias} placeholder="e.g. proxenos/frontier" />
        </label>
      {/if}

      {#if task !== "summarize"}
        <div class="ctrl">
          <span class="ctrl-label">Load input from a repo</span>
          <div class="dir-row">
            <input class="mono" bind:value={workDir} placeholder="Proxenos repo (default)" />
            <button class="btn small" onclick={() => browseDir()}>Browse…</button>
          </div>
          {#if task === "draft-pr"}
            <label class="inline-field">
              Base
              <input class="mono base-input" bind:value={prBase} placeholder="main" />
            </label>
          {/if}
          <button class="btn" disabled={loadingInput} onclick={() => loadFromGit()}>
            {loadingInput ? "Loading…" : task === "draft-pr" ? `Load diff vs ${prBase || "main"}` : "Load staged diff"}
          </button>
          <!-- Reserved slot: a load failure shows here, at the button, without
               reflowing the input below (invariants.md "No layout-shifting UI"). -->
          <p class="load-error">{loadError ?? ""}</p>
        </div>
      {/if}

      <div class="run-row">
        <button class="btn primary" disabled={running || !input.trim()} onclick={() => stage()}>
          {running ? "Running…" : "Stage responses"}
        </button>
      </div>

      <label class="ctrl">
        Input
        <textarea bind:value={input} rows="7" placeholder={inputPlaceholder}></textarea>
      </label>
      <p class="input-hint">
        {#if task !== "summarize"}
          <strong>Load</strong> runs <code class="mono">{inputCmd}</code> for you — or run it and paste.
        {:else}
          Paste any text or document to summarize.
        {/if}
      </p>
    </section>

    <!-- Right column: results table + critic + focused response. -->
    <section class="results-area">
      {#if running}
        <div class="run-banner">
          <span class="spinner"></span>
          Running — locals run one at a time. {responses.length} done so far.
        </div>
      {/if}

      {#if running || responses.length > 0}
        <!-- Phase-2 critic bar. Shown during a run too, so you can queue the
             critic to fire the moment staging finishes — no waiting around. -->
        <div class="critic-bar">
          <div class="critic-row">
            <span class="critic-label">Critic</span>
            <select
              value={criticSource}
              onchange={(e) => onCriticSource(e.currentTarget.value as "subscription" | "local")}
            >
              <option value="subscription">Claude subscription</option>
              <option value="local">Local model</option>
            </select>
            <select class="mono critic-select" bind:value={criticModel}>
              {#each criticPicks as m (m)}
                <option value={m}>{m}</option>
              {:else}
                <option value="" disabled>(no local models registered)</option>
              {/each}
            </select>
            <button
              class="btn primary"
              disabled={running ? !criticModelValid : !canCritic}
              onclick={() => onCriticButton()}
            >
              {criticRunning
                ? "Judging…"
                : running
                  ? criticQueued
                    ? "Queued ✓"
                    : "Queue critic"
                  : criticResult
                    ? "Re-run critic"
                    : "Run critic"}
            </button>
            {#if criticRunning}<span class="spinner"></span>{/if}
            {#if winnerLabel}<span class="winner-tag">★ {winnerLabel}</span>{/if}
          </div>
          {#if running && criticQueued}
            <span class="sub-hint">Critic will run when staging finishes — click "Queued ✓" to cancel.</span>
          {/if}
          {#if criticResult && criticResult.rankings.length === 0 && !criticRunning}
            <span class="sub-hint">Couldn't parse the critic's response — raw verdict below.</span>
          {/if}
        </div>
      {/if}

      {#if responses.length > 0}
        <!-- Response table: rows stream in; rank/score fill in place when the
             critic runs (no reflow). Click a header to sort. -->
        <table class="data critic-table">
          <thead>
            <tr>
              <th class="num">#</th>
              <th class="sortable" onclick={() => sortBy("model")}>Model{sortArrow("model")}</th>
              <th>kind</th>
              <th class="sortable num" onclick={() => sortBy("latency")}>Latency{sortArrow("latency")}</th>
              <th class="sortable num" onclick={() => sortBy("tokps")}>tok/s{sortArrow("tokps")}</th>
              <th class="sortable num" onclick={() => sortBy("memory")}>Memory{sortArrow("memory")}</th>
              <th class="sortable num" onclick={() => sortBy("score")}>Score{sortArrow("score")}</th>
            </tr>
          </thead>
          <tbody>
            {#each sortedResponses as c (c.label)}
              <tr
                class:active={c.label === focused?.label}
                class:winner={isWinner(c)}
                class:errored={c.error}
                onclick={() => (focusedLabel = c.label)}
              >
                <td class="num">{rankByLabel.get(c.label) ?? "—"}</td>
                <td class="mono name" title={c.resolved_model ?? c.label}>
                  {c.resolved_model ?? c.label}
                  {#if isWinner(c)}<span class="inline-badge">★</span>{/if}
                  {#if c.error}<span class="inline-badge err">err</span>{/if}
                </td>
                <td>{c.kind}</td>
                <td class="num">{c.latency_ms == null ? "—" : `${(c.latency_ms / 1000).toFixed(1)}s`}</td>
                <td class="num">{runTokPerSec(c) == null ? "—" : runTokPerSec(c)!.toFixed(1)}</td>
                <td class="num">{poolFor(c)?.size_bytes != null ? fmtGb(poolFor(c)?.size_bytes) : "—"}</td>
                <td class="num score" title={criticByLabel.get(c.label)?.rationale ?? ""}>
                  {scoreOf(c) == null ? "—" : scoreOf(c)!.toFixed(1)}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>

        {#if focused}
          {@const pool = poolFor(focused)}
          {@const backend = backendFor(pool)}
          {@const ranking = criticByLabel.get(focused.label)}
          <div class="focused">
            <div class="cand-title">
              <span class="mono">{focused.resolved_model ?? focused.label}</span>
              {#if isWinner(focused)}<span class="badge win">critic winner</span>{/if}
              {#if focused.error}<span class="badge err">error</span>{/if}
              {#if focused.truncated}<span class="badge warn">truncated</span>{/if}
            </div>

            <div class="metrics">
              <div class="metric">
                <span class="ml">Where it ran</span>
                <span class="mv">
                  {#if backend}
                    <span class="mono">{backend.kind}</span> · {backend.reachability}{#if pool} · {pool.residency}{/if}
                  {:else if focused.kind === "reference"}
                    Claude subscription
                  {:else}
                    <span class="muted">—</span>
                  {/if}
                </span>
              </div>
              <div class="metric">
                <span class="ml">Latency</span>
                <span class="mv">
                  {focused.latency_ms == null ? "—" : `${(focused.latency_ms / 1000).toFixed(2)} s`}
                  {#if runTokPerSec(focused) != null}<span class="muted">· {runTokPerSec(focused)!.toFixed(1)} tok/s</span>{/if}
                </span>
              </div>
              <div class="metric">
                <span class="ml">Memory</span>
                <span class="mv">
                  {#if pool && pool.size_bytes != null}
                    {fmtGb(pool.size_bytes)}{#if backend?.memory_ceiling_bytes != null}<span class="muted"> · of {fmtGb(backend.memory_ceiling_bytes)}</span>{/if}
                  {:else}
                    <span class="muted">N/A{focused.kind === "reference" ? " — hosted" : ""}</span>
                  {/if}
                </span>
              </div>
              <div class="metric">
                <span class="ml">Throughput</span>
                <span class="mv">
                  {#if pool?.effective_throughput}
                    {pool.effective_throughput.tok_per_s.toFixed(1)} tok/s
                  {:else}
                    <span class="muted">— (uncalibrated)</span>
                  {/if}
                </span>
              </div>
              <div class="metric">
                <span class="ml">Tokens</span>
                <span class="mv">in {fmtInt(focused.input_tokens)} · out {fmtInt(focused.output_tokens)}</span>
              </div>
              <div class="metric">
                <span class="ml">Class</span>
                <span class="mv">{pool?.class ?? "—"}{pool?.class_overridden ? " (override)" : ""}</span>
              </div>
              <div class="metric">
                <span class="ml">Context</span>
                <span class="mv">{pool?.context_window ? fmtInt(pool.context_window) : "—"}</span>
              </div>
              {#if pool?.cost}
                <div class="metric">
                  <span class="ml">Cost / Mtok</span>
                  <span class="mv">in ${pool.cost.input_usd_per_mtok} · out ${pool.cost.output_usd_per_mtok}</span>
                </div>
              {/if}
            </div>

            {#if ranking}
              <p class="critic-rationale">
                <span class="ml">Critic</span> {ranking.score.toFixed(1)}/10 — {ranking.rationale}
              </p>
            {/if}

            {#if focused.lint}
              <div class="lint">
                {#each focused.lint as l (l.name)}
                  <span class="lint-item" class:bad={!l.ok}>{l.ok ? "✓" : "✗"} {l.name}</span>
                {/each}
              </div>
            {/if}

            <!-- eslint-disable-next-line svelte/no-at-html-tags — sanitized via DOMPurify -->
            <div class="markdown">{@html md(focused.text)}</div>

            {#if focused.resolved_model}
              <button class="btn" onclick={() => openPromote(focused)}>Promote to alias…</button>
            {:else}
              <p class="muted small">A subscription reference can't be promoted to a local alias.</p>
            {/if}
          </div>
        {/if}

        <!-- Parse-failure fallback only: the raw critic verdict, in place. -->
        {#if criticResult && criticResult.rankings.length === 0 && criticResult.text}
          <div class="raw-critic">
            <span class="ml">Critic (unparsed)</span>
            <!-- eslint-disable-next-line svelte/no-at-html-tags — sanitized via DOMPurify -->
            <div class="markdown">{@html md(criticResult.text)}</div>
          </div>
        {/if}
      {:else if !running}
        <p class="muted placeholder">Stage responses — they appear here as a table as each model finishes.</p>
      {/if}
    </section>
  </div>
{/if}

<dialog bind:this={promoteEl} class="editor">
  {#if promoteResponse}
    <h3>Promote to alias</h3>
    <p class="hint">
      Point an alias at <span class="mono">{promoteResponse.resolved_model}</span>.
      Clients requesting the alias will route here. Upserts by name (audited).
    </p>
    <label class="ctrl">
      Alias name
      <input class="mono" bind:value={promoteAlias} placeholder="e.g. local/draft" />
    </label>
    <div class="actions">
      <button class="btn" onclick={() => closePromote()}>Cancel</button>
      <button class="btn primary" disabled={promoteBusy || !promoteAlias.trim()} onclick={() => doPromote()}>
        {promoteBusy ? "Saving…" : "Promote"}
      </button>
    </div>
  {/if}
</dialog>

<style>
  .pane-head {
    display: flex;
    align-items: baseline;
    gap: 10px;
  }
  .pane-head h1 {
    margin-right: auto;
  }
  .dev-badge {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.5px;
    color: var(--fg-muted);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 1px 6px;
    align-self: center;
  }
  .hint {
    max-width: 900px;
    color: var(--fg-muted);
    font-size: 13px;
    margin: 2px 0 16px;
  }

  .studio {
    display: grid;
    grid-template-columns: minmax(320px, 380px) 1fr;
    gap: 26px;
    align-items: start;
    max-width: 1500px;
  }
  @media (max-width: 920px) {
    .studio {
      grid-template-columns: 1fr;
    }
  }

  .setup {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .ctrl {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .ctrl-label {
    font-size: 12px;
    color: var(--fg-muted);
  }
  .sub-hint {
    font-size: 11px;
    color: var(--fg-muted);
  }
  .picks {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-top: 2px;
  }
  .pick {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 11px;
    padding: 2px 8px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--bg);
    color: var(--fg-muted);
    cursor: pointer;
  }
  .pick:hover {
    border-color: var(--brand);
    color: var(--fg);
  }
  .pick.on {
    border-color: var(--brand);
    background: rgba(0, 123, 167, 0.12);
    color: var(--brand);
  }
  .ctrl select,
  .ctrl input,
  .inline-field input,
  .critic-bar select {
    font: inherit;
    font-size: 13px;
    padding: 4px 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
  }
  .checklist {
    max-height: 156px;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 6px 10px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    background: var(--bg);
  }
  .check {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--fg);
    font-size: 13px;
  }
  .dir-row {
    display: flex;
    gap: 6px;
  }
  .dir-row input {
    flex: 1;
    min-width: 0;
  }
  .inline-field {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .base-input {
    width: 120px;
  }
  textarea {
    font: inherit;
    font-size: 13px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    resize: vertical;
  }
  .input-hint {
    font-size: 11px;
    color: var(--fg-muted);
    margin: 0;
  }
  .input-hint code {
    background: var(--bg-sidebar);
    padding: 1px 5px;
    border-radius: 4px;
  }
  /* Reserved slot — always occupies its line so a load error never shifts the
     input/Stage below it (invariants.md "No layout-shifting UI"). */
  .load-error {
    min-height: 1.3em;
    margin: 2px 0 0;
    font-size: 11px;
    line-height: 1.3;
    color: var(--err);
  }
  .run-row {
    margin-top: 4px;
  }

  .results-area {
    min-width: 0;
  }
  .placeholder {
    padding: 40px 0;
  }
  .run-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--fg-muted);
    margin-bottom: 12px;
  }
  .spinner {
    width: 11px;
    height: 11px;
    border: 2px solid var(--border);
    border-top-color: var(--brand);
    border-radius: 50%;
    animation: spin 0.7s linear infinite;
    flex: none;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  .critic-bar {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 14px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-sidebar);
    margin-bottom: 14px;
  }
  .critic-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }
  .critic-label {
    font-weight: 600;
  }
  .critic-select {
    min-width: 180px;
    max-width: 260px;
  }
  .winner-tag {
    font-size: 12px;
    color: var(--ok);
    font-weight: 600;
  }

  .critic-table {
    width: 100%;
    border-collapse: collapse;
    margin-bottom: 16px;
    font-size: 13px;
  }
  .critic-table th,
  .critic-table td {
    text-align: left;
    padding: 5px 10px;
    border-bottom: 1px solid var(--border);
  }
  .critic-table th {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.4px;
    color: var(--fg-muted);
    font-weight: 600;
  }
  .critic-table th.sortable {
    cursor: pointer;
    user-select: none;
  }
  .critic-table th.sortable:hover {
    color: var(--fg);
  }
  .critic-table td.num,
  .critic-table th.num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .critic-table tbody tr {
    cursor: pointer;
  }
  .critic-table tbody tr:hover {
    background: rgba(0, 123, 167, 0.05);
  }
  .critic-table tr.active {
    background: rgba(0, 123, 167, 0.12);
  }
  .critic-table tr.winner td.score {
    color: var(--ok);
    font-weight: 700;
  }
  .critic-table tr.errored .name {
    color: var(--err);
  }
  .critic-table .name {
    max-width: 280px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .inline-badge {
    font-size: 10px;
    color: var(--ok);
  }
  .inline-badge.err {
    color: var(--err);
  }

  .focused {
    min-width: 0;
  }
  .cand-title {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 10px;
  }
  .badge {
    font-size: 11px;
    padding: 1px 7px;
    border-radius: 4px;
  }
  .badge.win {
    background: rgba(46, 125, 50, 0.14);
    color: var(--ok);
  }
  .badge.err {
    background: rgba(198, 40, 40, 0.14);
    color: var(--err);
  }
  .badge.warn {
    background: rgba(154, 103, 0, 0.14);
    color: #9a6700;
  }
  .metrics {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 18px;
    padding: 10px 14px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-sidebar);
    margin-bottom: 10px;
  }
  .metric {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .ml {
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.4px;
    color: var(--fg-muted);
  }
  .mv {
    font-size: 13px;
  }
  .critic-rationale {
    font-size: 13px;
    margin: 0 0 10px;
    max-width: 900px;
  }
  .lint {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    font-size: 12px;
    color: var(--ok);
    margin-bottom: 10px;
  }
  .lint-item.bad {
    color: var(--err);
  }
  .markdown {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 4px 16px;
    background: var(--bg);
    overflow-x: auto;
    margin-bottom: 12px;
  }
  .markdown :global(pre) {
    background: var(--bg-sidebar);
    padding: 10px 12px;
    border-radius: 6px;
    overflow-x: auto;
  }
  .markdown :global(code) {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 12.5px;
  }
  .markdown :global(table) {
    border-collapse: collapse;
  }
  .markdown :global(th),
  .markdown :global(td) {
    border: 1px solid var(--border);
    padding: 4px 8px;
    text-align: left;
  }
  .raw-critic {
    margin-top: 14px;
  }
  .small {
    font-size: 11px;
  }

  .editor {
    max-width: 440px;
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
  .editor .actions {
    display: flex;
    gap: 8px;
    margin: 18px 0 0;
    justify-content: flex-end;
  }
  .ok-line {
    color: var(--ok);
  }
</style>
