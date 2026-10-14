<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     Onboarding / Setup (v1.0/8.6): the first-run flow that turns a
     fresh daemon into a usable node — the oMLX coexistence framing
     (tenet 3), detect-and-register a running oMLX (tenet 4), an
     optional hosted provider, and the hand-off to the seeded recipe.
     No engine management anywhere (tenet 1): the only engine touch is
     the "Manage in oMLX" deep-link out. -->
<script lang="ts">
  // Per-instance ids for the aria-labelledby pairs below (headings named
  // by their text alone, so an (i) inside never joins the name).
  const uid = $props.id();
  import Info from "../Info.svelte";
  import PaneLede from "../PaneLede.svelte";
  import Icon from "../icons/Icon.svelte";
  import { connect, daemon } from "../daemon.svelte";
  import {
    backendsList,
    describeError,
    hostedRegister,
    localEngineProbe,
    localEngineRegister,
    omlxDetect,
    omlxOpen,
    poolsList,
    type BackendView,
    type LocalEngineProbe,
  } from "../ipc";
  import { markOnboarded, ui } from "../ui.svelte";

  // ---- local engines (oMLX + LM Studio): one detect-and-offer flow ----
  type EngineKey = "mlx" | "lm_studio";
  type EngineDef = { key: EngineKey; label: string; defaultHost: string };
  const LOCAL_ENGINES: EngineDef[] = [
    { key: "mlx", label: "oMLX", defaultHost: "127.0.0.1:8000" },
    { key: "lm_studio", label: "LM Studio", defaultHost: "127.0.0.1:1234" },
  ];

  type EngineState = {
    probe: LocalEngineProbe | null;
    probing: boolean;
    registering: boolean;
    error: string | null;
    /** Custom endpoint (advanced); empty = the engine's default. */
    endpoint: string;
  };
  const blankEngine = (): EngineState => ({
    probe: null,
    probing: false,
    registering: false,
    error: null,
    endpoint: "",
  });
  let engines = $state<Record<EngineKey, EngineState>>({
    mlx: blankEngine(),
    lm_studio: blankEngine(),
  });

  // ---- registered-backend facts (drive the "already done" states) ----
  let backends: BackendView[] = $state([]);
  let poolCount = $state(0);
  const HOSTED_KINDS = ["anthropic", "openai_compatible", "openai", "google"];
  const registeredKinds = $derived(new Set(backends.map((b) => b.kind)));
  const anyLocalRegistered = $derived(
    LOCAL_ENGINES.some((e) => registeredKinds.has(e.key)),
  );
  const hostedRegistered = $derived(
    backends.some((b) => HOSTED_KINDS.includes(b.kind)),
  );

  // ---- hosted provider (optional) ----
  let provider = $state("anthropic");
  let apiKey = $state("");
  let modelFilter = $state("");
  let hostedBusy = $state(false);
  let hostedError: string | null = $state(null);
  let hostedSkipped = $state(false);
  /** The session the skip was made on: a skip is a choice for THAT daemon,
   * so a dropped connection or a different daemon/state dir (a new
   * session) asks again. */
  let skipSession: string | null = $state(null);
  const skippedHere = $derived(
    hostedSkipped && daemon.status.connected && skipSession === daemon.status.session_id,
  );

  // The rail (PRD ux.md D8): each step is done, the current one, or still
  // ahead. The current step is the first one not done; "You're ready" is
  // never "done" — it is where the rail ends.
  const stepDone = $derived([
    daemon.status.connected,
    anyLocalRegistered,
    // Gated like steps 1-2: a skip made before a disconnect is not "done"
    // while no daemon is connected.
    daemon.status.connected && (hostedRegistered || skippedHere),
    false,
  ]);
  const currentStep = $derived(stepDone.findIndex((d) => !d));

  // oMLX.app presence drives the deep-link affordance only (tenet 1).
  let omlxAppPresent = $state(false);

  // The subscription-token refusal, surfaced kindly before submit (the
  // daemon is the gate; this mirrors the broker's trimmed-prefix rule).
  const oatRefused = $derived(
    provider === "anthropic" && apiKey.trimStart().startsWith("sk-ant-oat"),
  );

  async function refreshBackends() {
    if (!daemon.status.connected) {
      backends = [];
      poolCount = 0;
      return;
    }
    try {
      backends = await backendsList();
      poolCount = (await poolsList()).length;
    } catch {
      // Best-effort; the pane still works for fresh registration.
    }
  }

  async function runProbe(key: EngineKey) {
    const e = engines[key];
    e.probing = true;
    e.error = null;
    try {
      e.probe = await localEngineProbe(key, e.endpoint.trim() || undefined);
    } finally {
      e.probing = false;
    }
  }

  async function registerEngine(key: EngineKey) {
    const e = engines[key];
    e.registering = true;
    e.error = null;
    try {
      await localEngineRegister(key, e.endpoint.trim() || undefined);
      await refreshBackends();
    } catch (err) {
      e.error = describeError(err);
    } finally {
      e.registering = false;
    }
  }

  async function addHosted() {
    if (oatRefused) return;
    hostedBusy = true;
    hostedError = null;
    try {
      await hostedRegister({
        provider,
        apiKey,
        modelFilter: modelFilter
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
      });
      apiKey = "";
      modelFilter = "";
      await refreshBackends();
    } catch (e) {
      hostedError = describeError(e);
    } finally {
      hostedBusy = false;
    }
  }

  function goToRecipes() {
    markOnboarded();
    ui.active = "Sandboxes";
  }

  function finish() {
    markOnboarded();
    ui.active = "Status";
  }

  // On connect: probe both local engines and read what's already
  // registered, so a revisit shows the true state rather than re-prompting.
  $effect(() => {
    if (daemon.status.connected) {
      for (const e of LOCAL_ENGINES) void runProbe(e.key);
      void refreshBackends();
    }
  });

  $effect(() => {
    void omlxDetect().then((v) => (omlxAppPresent = v));
  });
</script>

<div class="onboard">
  <h1>Welcome to Proxenos</h1>
  <PaneLede
    pane="Setup"
    lede="Connect the daemon, register an engine, and you're ready."
  >
    <p>
      Proxenos is the control plane for your local AI fleet: it brokers
      inference, runs harnesses in sandboxes, and keeps an audited
      boundary around everything that touches a model or the network.
      This takes a couple of minutes.
    </p>
    <h3>How Proxenos works alongside your engine</h3>
    <p>
      <strong>A local engine serves the models</strong> — oMLX on Apple
      Silicon, or LM Studio on any platform. <strong>Proxenos is the
      fleet</strong> around it: routing, sandboxing, credentials, and
      audit. They're complementary, not competing — every engine
      improvement shows up in your Proxenos pools.
    </p>
    <ul>
      <li>
        The engine's own launcher is the quick, trusted, unsandboxed way
        to run a tool against the local model.
      </li>
      <li>
        A Proxenos launch is the <em>contained</em> way — policy-bounded
        egress, brokered credentials, full audit, any backend.
      </li>
      <li>
        Routing here governs <em>brokered</em> traffic across your
        pools, whichever engines serve them. Several engines can run at
        once.
      </li>
    </ul>
  </PaneLede>

  <ol class="rail">
  <!-- Step 1: connection -->
  <li class="step" class:done={stepDone[0]} class:now={currentStep === 0}>
    {@render marker(0)}
    <div class="body">
      <h2 aria-labelledby="{uid}-h1">
        <span id="{uid}-h1">Connect the daemon</span><Info
          text="The Proxenos daemon (proxd) runs in the background and owns all the authority — this app is just its control surface."
        />
      </h2>
      <!-- One fixed-height state block (no-CLS): connected and disconnected
           take the same space, and the error line is always reserved, so a
           failed Connect or a dropped session never moves steps 2-4. -->
      <div class="step1-state">
      {#if daemon.status.connected}
        <p class="ok-line">
          <span class="glyph-ok"><Icon name="done" label="done" /></span> Connected to <span class="mono">proxd</span>
          {#if daemon.status.daemon_version}
            <span class="muted">v{daemon.status.daemon_version}</span>
          {/if}
          as <span class="mono">{daemon.status.user_handle}</span>.
        </p>
      {:else}
        <p class="muted">Not connected yet.</p>
        <button class="btn primary" disabled={daemon.busy} onclick={() => connect()}>
          {daemon.busy ? "Connecting…" : "Connect"}
        </button>
      {/if}
      <p
        class="error error-slot"
        title={daemon.status.connected ? "" : (daemon.error ?? "")}
      >
        {daemon.status.connected ? "" : (daemon.error ?? "")}
      </p>
      </div>
    </div>
  </li>

  <!-- Step 2: local engines (the main event) -->
  <li class="step" class:done={stepDone[1]} class:now={currentStep === 1}>
    {@render marker(1)}
    <div class="body">
      <h2 aria-labelledby="{uid}-h2">
        <span id="{uid}-h2">Register a local engine</span><Info
          text="Proxenos talks to a local engine as a registered backend. It looks for ones serving on this seat and offers to add them — it never starts, stops, or configures an engine itself. oMLX runs on Apple Silicon; LM Studio runs on any platform. Engine management stays in the engine: LM Studio in the LM Studio app or its lms CLI, oMLX in its own app — Proxenos only registers and routes to them."
        />
      </h2>

      {#if !daemon.status.connected}
        <p class="muted">Connect to the daemon first (step 1).</p>
      {:else}
        <div class="engines">
          {#each LOCAL_ENGINES as eng (eng.key)}
            {@const st = engines[eng.key]}
            {@const registered = registeredKinds.has(eng.key)}
            <div class="engine-card">
              <h3>{eng.label}</h3>
              {#if registered}
                <p class="ok-line">
                  <span class="glyph-ok"><Icon name="done" label="done" /></span> {eng.label} is registered. {#if poolCount > 0}
                    <span class="muted"
                      >{poolCount} pool{poolCount === 1 ? "" : "s"} across your
                      backends.</span
                    >
                  {:else}
                    <span class="muted"
                      >Pools appear within a few seconds as the probe runs.</span
                    >
                  {/if}
                </p>
                <div class="row">
                  <button
                    class="btn"
                    disabled={st.registering}
                    onclick={() => refreshBackends()}
                  >
                    Refresh
                  </button>
                  {#if eng.key === "mlx" && omlxAppPresent}
                    <button class="btn" onclick={() => omlxOpen()}>
                      Manage in oMLX <Icon name="external" label="opens in another app" />
                    </button>
                  {/if}
                </div>
              {:else if st.probing}
                <p class="muted">
                  Looking on
                  <span class="mono">{st.endpoint.trim() || eng.defaultHost}</span
                  >…
                </p>
              {:else if st.probe?.serving}
                <div class="found">
                  <p class="ok-line">
                    <span class="glyph-ok"><Icon name="done" label="done" /></span> Found at <span class="mono">{st.probe.endpoint}</span>
                    serving {st.probe.model_count} model{st.probe.model_count ===
                    1
                      ? ""
                      : "s"}:
                  </p>
                  <p class="models mono">
                    {st.probe.models.join(", ")}{st.probe.model_count >
                    st.probe.models.length
                      ? `, +${st.probe.model_count - st.probe.models.length} more`
                      : ""}
                  </p>
                  <button
                    class="btn primary"
                    disabled={st.registering}
                    onclick={() => registerEngine(eng.key)}
                  >
                    {st.registering ? "Registering…" : `Register ${eng.label}`}
                  </button>
                </div>
              {:else}
                <p class="muted">
                  Not detected on
                  <span class="mono">{st.endpoint.trim() || eng.defaultHost}</span
                  >{#if st.probe?.error}<span class="muted">
                      — {st.probe.error}</span
                    >{/if}.
                </p>
                <div class="row">
                  <button
                    class="btn"
                    disabled={st.probing}
                    onclick={() => runProbe(eng.key)}
                  >
                    Re-check
                  </button>
                  {#if eng.key === "mlx" && omlxAppPresent}
                    <button class="btn" onclick={() => omlxOpen()}>
                      Open oMLX <Icon name="external" label="opens in another app" />
                    </button>
                  {/if}
                </div>
              {/if}

              <details class="advanced">
                <summary>Different address</summary>
                <input
                  class="mono"
                  placeholder={`http://${eng.defaultHost}`}
                  bind:value={engines[eng.key].endpoint}
                />
                <button
                  class="btn"
                  disabled={st.probing}
                  onclick={() => runProbe(eng.key)}
                >
                  Check
                </button>
              </details>

              {#if st.error}
                <p class="error">{st.error}</p>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </li>

  <!-- Step 3: hosted (optional) -->
  <li class="step" class:done={stepDone[2]} class:now={currentStep === 2}>
    {@render marker(2)}
    <div class="body">
      <h2 aria-labelledby="{uid}-h3">
        <span id="{uid}-h3">Add a hosted provider <span class="muted">(optional)</span></span><Info
          text="Want to route to cloud models too? Add an API key for Anthropic or OpenRouter. The broker stores the key on this seat; brokered inference uses it on the host. You can always do this later in Credentials."
        />
      </h2>

      {#if !daemon.status.connected}
        <p class="muted">Connect to the daemon first (step 1).</p>
      {:else if hostedRegistered}
        <p class="ok-line"><span class="glyph-ok"><Icon name="done" label="done" /></span> A hosted provider is registered.</p>
      {:else if skippedHere}
        <p class="muted">Skipped — add one anytime from Credentials.</p>
        <button class="btn" onclick={() => (hostedSkipped = false)}>
          Add one after all
        </button>
      {:else}
        <div class="hosted-form">
          <label>
            Provider
            <select bind:value={provider}>
              <option value="anthropic">Anthropic</option>
              <option value="openrouter">OpenRouter</option>
            </select>
          </label>
          <label>
            API key
            <input
              type="password"
              placeholder={provider === "anthropic" ? "sk-ant-api…" : "sk-or-…"}
              bind:value={apiKey}
            />
          </label>
          <!-- A div, not a <label>: see the Routing alias editor's Target
               kind (the (i) must not join the input's name). -->
          <div class="field">
            <span>
              <span id="{uid}-hosted-models-label"
                >Models <span class="muted">(comma-separated prefixes)</span></span
              ><Info
                text="Only models matching a prefix become pools. Recommended for OpenRouter — its catalog is huge. Leave blank for all."
              />
            </span>
            <input
              class="mono"
              aria-labelledby="{uid}-hosted-models-label"
              placeholder={provider === "anthropic"
                ? "claude-haiku-4-5"
                : "anthropic/, openai/"}
              bind:value={modelFilter}
            />
          </div>
        </div>

        {#if oatRefused}
          <div class="callout">
            That looks like a Claude <strong>subscription</strong> token
            (<span class="mono">sk-ant-oat…</span>). The broker only stores
            API keys (<span class="mono">sk-ant-api…</span>). Subscription
            auth stays with Claude Code via the
            <span class="mono">claude-code-subscription</span> mount
            pattern — interactive use only, never automation.
          </div>
        {/if}

        <div class="row">
          <button
            class="btn primary"
            disabled={hostedBusy || !apiKey.trim() || oatRefused}
            onclick={() => addHosted()}
          >
            {hostedBusy ? "Adding…" : "Add provider"}
          </button>
          <button class="btn" disabled={hostedBusy} onclick={() => {
              hostedSkipped = true;
              skipSession = daemon.status.session_id;
            }}>
            Skip
          </button>
        </div>

        {#if hostedError}
          <div class="callout">{hostedError}</div>
        {/if}
      {/if}
    </div>
  </li>

  <!-- Step 4: ready -->
  <li class="step" class:done={stepDone[3]} class:now={currentStep === 3}>
    {@render marker(3)}
    <div class="body">
      <h2 aria-labelledby="{uid}-h4">
        <span id="{uid}-h4">You're ready</span><Info
          text="The seeded claude-code recipe is ready to run — Claude Code in a sandbox, attached to a terminal, routed to your fleet. Launch it from Sandboxes."
        />
      </h2>
      <p class="muted">Launch a recipe from Sandboxes.</p>
      <div class="row">
        <button
          class="btn primary"
          disabled={!daemon.status.connected}
          onclick={() => goToRecipes()}
        >
          Go to Sandboxes →
        </button>
        <button class="btn" onclick={() => finish()}>Finish setup</button>
      </div>
    </div>
  </li>
  </ol>
</div>

<!-- One rail step's marker: a check when done, its number otherwise (the
     current step is emphasized by its <li>), plus the state in words for a
     screen reader. -->
{#snippet marker(i: number)}
  <span class="dot" aria-hidden="true">
    {#if stepDone[i]}<Icon name="done" />{:else}{i + 1}{/if}
  </span>
  <span class="sr-only">
    {stepDone[i] ? "Done:" : i === currentStep ? "Current step:" : "Later step:"}
  </span>
{/snippet}

<style>
  .onboard {
    max-width: 680px;
  }

  /* The rail (D8): numbered markers joined by a line; the current step's
     marker is filled, a done step's is a check. */
  .rail {
    list-style: none;
    margin: 8px 0 0;
    padding: 0;
  }

  .step {
    position: relative;
    display: grid;
    grid-template-columns: 34px 1fr;
    gap: 14px;
    padding: 0 0 26px;
  }

  .step:not(:last-child)::before {
    content: "";
    position: absolute;
    left: 13px;
    top: 32px;
    bottom: 4px;
    width: 2px;
    background: var(--border);
  }

  .step.done:not(:last-child)::before {
    background: var(--ok-tint);
  }

  .dot {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 1px solid var(--border);
    color: var(--fg-muted);
    font-weight: 600;
    font-size: 13px;
  }

  .step.done .dot {
    background: var(--ok-tint);
    border-color: transparent;
    color: var(--ok);
  }

  .step.now .dot {
    background: var(--brand);
    border-color: var(--brand);
    color: var(--on-brand);
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .body h2 {
    margin: 2px 0 8px;
  }

  .body p {
    margin: 0 0 10px;
  }

  .ok-line {
    color: var(--fg);
  }

  /* flow-root keeps the last line's margin inside, so both forms are
     measured alike. Measured (scratch harness, Chromium, 900 and 1600 px):
     the disconnected form — the state line, the Connect button and the
     empty reserved error line — is 97 px; the connected form is 62.5 px.
     A connect error longer than one line still grows it (the residual, as
     for Fleet's subscribe slot). */
  .step1-state {
    display: flow-root;
    min-height: 97px;
  }

  .error-slot {
    margin: 6px 0 0;
  }

  .glyph-ok {
    color: var(--ok);
  }

  .models {
    color: var(--fg-muted);
    overflow-wrap: anywhere;
  }

  .row {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }

  .found {
    display: flex;
    flex-direction: column;
    gap: 8px;
    align-items: flex-start;
  }

  .engines {
    display: flex;
    flex-direction: column;
    gap: 14px;
    margin-bottom: 10px;
  }

  .engine-card {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 12px 14px;
  }

  .engine-card h3 {
    margin: 0 0 8px;
    font-size: 14px;
  }

  .engine-card p {
    margin: 0 0 8px;
  }

  .advanced {
    margin-top: 12px;
  }

  .advanced summary {
    cursor: pointer;
    color: var(--fg-muted);
    font-size: 13px;
  }

  .advanced input {
    width: 280px;
    margin: 8px 8px 0 0;
    padding: 5px 8px;
  }

  .hosted-form {
    display: flex;
    flex-direction: column;
    gap: 12px;
    max-width: 420px;
    margin-bottom: 12px;
  }

  .hosted-form label,
  .hosted-form .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 13px;
    font-weight: 600;
  }

  .hosted-form input,
  .hosted-form select {
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    font: inherit;
    font-weight: 400;
  }

  .callout {
    max-width: 480px;
    margin: 4px 0 12px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-left: 3px solid var(--warn);
    border-radius: 6px;
    background: var(--warn-wash);
    color: var(--fg);
    font-size: 13px;
  }
</style>
