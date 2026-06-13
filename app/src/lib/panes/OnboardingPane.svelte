<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Dustin Douglas

     Onboarding / Setup (v1.0/8.6): the first-run flow that turns a
     fresh daemon into a usable node — the oMLX coexistence framing
     (tenet 3), detect-and-register a running oMLX (tenet 4), an
     optional hosted provider, and the hand-off to the seeded recipe.
     No engine management anywhere (tenet 1): the only engine touch is
     the "Manage in oMLX" deep-link out. -->
<script lang="ts">
  import { connect, daemon } from "../daemon.svelte";
  import {
    backendsList,
    describeError,
    hostedRegister,
    omlxDetect,
    omlxOpen,
    omlxProbe,
    omlxRegister,
    poolsList,
    type BackendView,
    type OmlxProbe,
  } from "../ipc";
  import { markOnboarded, ui } from "../ui.svelte";

  // ---- local engine (oMLX) ----
  let probe: OmlxProbe | null = $state(null);
  let probing = $state(false);
  let registering = $state(false);
  let omlxError: string | null = $state(null);
  /** Custom endpoint (advanced); empty = the default :8000. */
  let endpoint = $state("");

  // ---- registered-backend facts (drive the "already done" states) ----
  let backends: BackendView[] = $state([]);
  let poolCount = $state(0);
  const HOSTED_KINDS = ["anthropic", "openai_compatible", "openai", "google"];
  const omlxRegistered = $derived(backends.some((b) => b.kind === "mlx"));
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

  async function runProbe() {
    probing = true;
    omlxError = null;
    try {
      probe = await omlxProbe(endpoint.trim() || undefined);
    } finally {
      probing = false;
    }
  }

  async function registerOmlx() {
    registering = true;
    omlxError = null;
    try {
      await omlxRegister(endpoint.trim() || undefined);
      await refreshBackends();
    } catch (e) {
      omlxError = describeError(e);
    } finally {
      registering = false;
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

  // On connect: probe the engine and read what's already registered, so
  // a revisit shows the true state rather than re-prompting.
  $effect(() => {
    if (daemon.status.connected) {
      void runProbe();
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
      <h2>How Proxenos works alongside oMLX</h2>
      <p>
        <strong>oMLX is the engine</strong> — it loads and serves models
        on this Mac. <strong>Proxenos is the fleet</strong> around it:
        routing, sandboxing, credentials, and audit. They're
        complementary, not competing — every oMLX improvement shows up
        in your Proxenos pools.
      </p>
      <ul class="plain">
        <li>
          oMLX's own launcher is the quick, trusted, unsandboxed way to
          run a tool against the local engine.
        </li>
        <li>
          A Proxenos launch is the <em>contained</em> way — policy-bounded
          egress, brokered credentials, full audit, any backend.
        </li>
        <li>
          Routing here governs <em>brokered</em> traffic across your
          pools; oMLX's own Cloud/Local toggle governs <em>its</em>
          launches. Both can run at once.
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
          ✓ Connected to <span class="mono">proxd</span>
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

  <!-- Step 3: local engine (the main event) -->
  <section class="step">
    <span class="num" class:done={omlxRegistered}>3</span>
    <div class="body">
      <h2>Register your local engine</h2>
      <p>
        Proxenos talks to oMLX as a registered backend. It looks for one
        serving on this machine and offers to add it — it never starts,
        stops, or configures the engine itself.
      </p>

      {#if !daemon.status.connected}
        <p class="muted">Connect to the daemon first (step 2).</p>
      {:else if omlxRegistered}
        <p class="ok-line">
          ✓ oMLX is registered. {#if poolCount > 0}
            <span class="muted"
              >{poolCount} pool{poolCount === 1 ? "" : "s"} discovered.</span
            >
          {:else}
            <span class="muted"
              >Pools appear within a few seconds as the probe runs.</span
            >
          {/if}
        </p>
        <div class="row">
          <button class="btn" disabled={registering} onclick={() => refreshBackends()}>
            Refresh
          </button>
          {#if omlxAppPresent}
            <button class="btn" onclick={() => omlxOpen()}>Manage in oMLX ↗</button>
          {/if}
        </div>
      {:else}
        {#if probing}
          <p class="muted">Looking for an engine on
            <span class="mono">{endpoint.trim() || "127.0.0.1:8000"}</span>…</p>
        {:else if probe?.serving}
          <div class="found">
            <p class="ok-line">
              ✓ Found an engine at <span class="mono">{probe.endpoint}</span>
              serving {probe.model_count} model{probe.model_count === 1
                ? ""
                : "s"}:
            </p>
            <p class="models mono">
              {probe.models.join(", ")}{probe.model_count > probe.models.length
                ? `, +${probe.model_count - probe.models.length} more`
                : ""}
            </p>
            <button
              class="btn primary"
              disabled={registering}
              onclick={() => registerOmlx()}
            >
              {registering ? "Registering…" : "Register this engine"}
            </button>
          </div>
        {:else}
          <p class="muted">
            No engine detected on
            <span class="mono">{endpoint.trim() || "127.0.0.1:8000"}</span>{#if probe?.error}
              <span class="muted"> — {probe.error}</span>
            {/if}. Start oMLX (or point at a different address below), then
            re-check.
          </p>
          <div class="row">
            <button class="btn" disabled={probing} onclick={() => runProbe()}>
              Re-check
            </button>
            {#if omlxAppPresent}
              <button class="btn" onclick={() => omlxOpen()}>Open oMLX ↗</button>
            {/if}
          </div>
        {/if}

        <details class="advanced">
          <summary>Different address</summary>
          <p class="hint">
            By default Proxenos checks oMLX's own serve port. Override it
            if your engine listens elsewhere.
          </p>
          <input
            class="mono"
            placeholder="http://127.0.0.1:8000"
            bind:value={endpoint}
          />
          <button class="btn" disabled={probing} onclick={() => runProbe()}>
            Check
          </button>
        </details>
      {/if}

      {#if omlxError}
        <p class="error">{omlxError}</p>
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
        <p class="ok-line">✓ A hosted provider is registered.</p>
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
    background: rgba(46, 125, 50, 0.12);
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
    background: rgba(154, 103, 0, 0.06);
    color: var(--fg);
    font-size: 13px;
  }
</style>
