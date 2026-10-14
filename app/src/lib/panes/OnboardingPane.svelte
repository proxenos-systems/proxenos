<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     Onboarding / Setup (v1.0/8.6): the first-run flow that turns a
     fresh daemon into a usable node — the oMLX coexistence framing
     (tenet 3), detect-and-register a running oMLX (tenet 4), an
     optional hosted provider, and the hand-off to the seeded recipe.
     No engine management anywhere (tenet 1): the only engine touch is
     the "Manage in oMLX" deep-link out. -->
<script lang="ts">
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
    ui.active = "Sandbox Recipes";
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
  <header>
    <h1>Welcome to Proxenos</h1>
    <p class="lede">
      Proxenos is the control plane for your local AI fleet: it brokers
      inference, runs harnesses in sandboxes, and keeps an audited
      boundary around everything that touches a model or the network.
      This takes a couple of minutes.
    </p>
  </header>

  <!-- Step 1: how this fits with oMLX (tenet 3 coexistence framing) -->
  <section class="step">
    <span class="num">1</span>
    <div class="body">
      <h2>How Proxenos works alongside your engine</h2>
      <p>
        <strong>A local engine serves the models</strong> — oMLX on Apple
        Silicon, or LM Studio on any platform. <strong>Proxenos is the
        fleet</strong> around it: routing, sandboxing, credentials, and
        audit. They're complementary, not competing — every engine
        improvement shows up in your Proxenos pools.
      </p>
      <ul class="plain">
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
    </div>
  </section>

  <!-- Step 2: connection -->
  <section class="step">
    <span class="num" class:done={daemon.status.connected}>2</span>
    <div class="body">
      <h2>Connect to your node</h2>
      {#if daemon.status.connected}
        <p class="ok-line">
          <span class="glyph-ok"><Icon name="done" label="done" /></span> Connected to <span class="mono">proxd</span>
          {#if daemon.status.daemon_version}
            <span class="muted">v{daemon.status.daemon_version}</span>
          {/if}
          as <span class="mono">{daemon.status.user_handle}</span>.
        </p>
      {:else}
        <p>
          The Proxenos daemon (<span class="mono">proxd</span>) isn't
          connected yet. It runs in the background and owns all the
          authority — this app is just its control surface.
        </p>
        <button class="btn primary" disabled={daemon.busy} onclick={() => connect()}>
          {daemon.busy ? "Connecting…" : "Connect"}
        </button>
        {#if daemon.error}
          <p class="error">{daemon.error}</p>
        {/if}
      {/if}
    </div>
  </section>

  <!-- Step 3: local engines (the main event) -->
  <section class="step">
    <span class="num" class:done={anyLocalRegistered}>3</span>
    <div class="body">
      <h2>Register a local engine</h2>
      <p>
        Proxenos talks to a local engine as a registered backend. It looks
        for ones serving on this machine and offers to add them — it never
        starts, stops, or configures an engine itself. oMLX runs on Apple
        Silicon; LM Studio runs on any platform.
      </p>

      {#if !daemon.status.connected}
        <p class="muted">Connect to the daemon first (step 2).</p>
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
        <p class="hint">
          Engine management stays in the engine: LM Studio in the LM Studio
          app or its <span class="mono">lms</span> CLI, oMLX in its own app —
          Proxenos only registers and routes to them.
        </p>
      {/if}
    </div>
  </section>

  <!-- Step 4: hosted (optional) -->
  <section class="step">
    <span class="num" class:done={hostedRegistered || hostedSkipped}>4</span>
    <div class="body">
      <h2>Add a hosted provider <span class="muted">(optional)</span></h2>
      <p>
        Want to route to cloud models too? Add an API key for Anthropic
        or OpenRouter. The key is stored in your Keychain by the broker;
        sandboxes only ever get a short-lived handle, never the key
        itself. You can always do this later in Credentials.
      </p>

      {#if !daemon.status.connected}
        <p class="muted">Connect to the daemon first (step 2).</p>
      {:else if hostedRegistered}
        <p class="ok-line"><span class="glyph-ok"><Icon name="done" label="done" /></span> A hosted provider is registered.</p>
      {:else if hostedSkipped}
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
          <label>
            Models <span class="muted">(comma-separated prefixes)</span>
            <input
              class="mono"
              placeholder={provider === "anthropic"
                ? "claude-haiku-4-5"
                : "anthropic/, openai/"}
              bind:value={modelFilter}
            />
            <span class="hint">
              Only models matching a prefix become pools. Recommended for
              OpenRouter — its catalog is huge. Leave blank for all.
            </span>
          </label>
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
          <button class="btn" disabled={hostedBusy} onclick={() => (hostedSkipped = true)}>
            Skip
          </button>
        </div>

        {#if hostedError}
          <div class="callout">{hostedError}</div>
        {/if}
      {/if}
    </div>
  </section>

  <!-- Step 5: ready -->
  <section class="step">
    <span class="num">5</span>
    <div class="body">
      <h2>You're ready</h2>
      <p>
        The seeded <span class="mono">claude-code</span> recipe is ready
        to run — Claude Code in a sandbox, attached to a terminal, routed
        to your fleet. Launch it from Sandbox Recipes.
      </p>
      <div class="row">
        <button
          class="btn primary"
          disabled={!daemon.status.connected}
          onclick={() => goToRecipes()}
        >
          Go to Sandbox Recipes →
        </button>
        <button class="btn" onclick={() => finish()}>Finish setup</button>
      </div>
    </div>
  </section>
</div>

<style>
  .onboard {
    max-width: 680px;
  }

  header {
    margin-bottom: 8px;
  }

  .lede {
    color: var(--fg-muted);
    max-width: 600px;
  }

  .step {
    display: grid;
    grid-template-columns: 34px 1fr;
    gap: 14px;
    padding: 20px 0;
    border-top: 1px solid var(--border);
  }

  .num {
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

  .num.done {
    background: var(--ok-tint);
    border-color: transparent;
    color: var(--ok);
  }

  .body h2 {
    margin: 2px 0 8px;
  }

  .body p {
    margin: 0 0 10px;
  }

  ul.plain {
    margin: 0 0 4px;
    padding-left: 18px;
    color: var(--fg-muted);
  }

  ul.plain li {
    margin-bottom: 5px;
  }

  .ok-line {
    color: var(--fg);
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

  .hint {
    display: block;
    color: var(--fg-muted);
    font-size: 12px;
    margin-top: 3px;
  }

  .hosted-form {
    display: flex;
    flex-direction: column;
    gap: 12px;
    max-width: 420px;
    margin-bottom: 12px;
  }

  .hosted-form label {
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
