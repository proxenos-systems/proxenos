<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     Onboarding / Setup (v1.0/8.6): the first-run flow that turns a
     fresh daemon into a usable node: start the daemon, add a model
     server that runs here, an optional hosted provider, and the hand-off
     to the built-in recipes. No engine management anywhere (tenet 1).
     The texts that depend on a state are in ../setup.ts. -->
<script lang="ts">
  // Per-instance ids for the aria-labelledby pairs below (headings named
  // by their text alone, so an (i) inside never joins the name).
  const uid = $props.id();
  import Info from "../Info.svelte";
  import PaneLede from "../PaneLede.svelte";
  import Icon from "../icons/Icon.svelte";
  import { untrack } from "svelte";
  import { connect, connectWithin, daemon } from "../daemon.svelte";
  import {
    backendsList,
    describeError,
    hostedRegister,
    hostOs,
    localEngineRegister,
    modelServerLook,
    poolsList,
    routeAliasesList,
    routeAliasSet,
    type BackendView,
    type ModelServerLook,
    type PoolView,
    type RouteAlias,
  } from "../ipc";
  import { proxdRefresh, readLoginItem, setLoginItem } from "../proxdRefresh.svelte";
  import { settings } from "../settings.svelte";
  import {
    AGENTS_ROUTE,
    CONTEXT_LINE,
    FIRST_MODELS_MS,
    NO_SANDBOX_REMEDY,
    afterRead,
    hasHostedModel,
    hasLocalModel,
    hostedLine,
    isAdded,
    isHosted,
    isModelServer,
    noSandboxLine,
    noServerLine,
    nothingSaid,
    providerLine,
    readEvery,
    saidAfter,
    servesAgents,
    serverRows,
    stepFour,
    stepOne,
    unreadLists,
    whatIsKnown,
    withHosted,
  } from "../setup";
  import { markOnboarded, ui } from "../ui.svelte";

  // ---- step 1: the daemon ----
  /** Whether this app starts the daemon it connects to: an installed app
   * with a daemon of its own, on the default state folder. */
  const ownDaemon = $derived(
    proxdRefresh.loginItem?.available === true &&
      proxdRefresh.loginItem.default_dir &&
      !settings.stateDir,
  );
  /** The system, `null` until it is known: the steps wait for it, since step 1
   * is higher on Linux and would move the others. */
  let os: string | null = $state(null);
  void hostOs()
    .catch(() => "")
    .then((name) => (os = name));
  /** Why no sandbox can start here. Only a daemon on Linux says it. */
  const noSandbox = $derived(daemon.status.sandbox_unavailable_reason);

  let starting = $state(false);
  let startProblem: string | null = $state(null);

  /** Step 1 while nothing is connected. While the button starts the daemon,
   * its line stays as it was: the login service has it before it answers. */
  const first = $derived(
    stepOne(
      ownDaemon,
      starting ? { nobody: true, error: "" } : daemon.connectFailure,
      {
        running: proxdRefresh.loginItem?.running === true && !starting,
        notice: proxdRefresh.loginItem?.notice ?? null,
      },
      daemon.error ?? "",
    ),
  );

  async function tryToConnect() {
    startProblem = null;
    await connect();
    // The daemon may have been stopped, or started, since the last read.
    await readLoginItem();
  }

  async function startDaemon() {
    starting = true;
    startProblem = null;
    try {
      // Afresh: turning the login item on would restart a daemon that runs.
      await readLoginItem();
      // Right before the start: a daemon started by hand may run by now, here
      // or with another folder, and the login item would start one beside it.
      await connect();
      if (daemon.status.connected) return;
      // The line above the button then says so, and why it does not connect.
      if (!daemon.connectFailure?.nobody || proxdRefresh.loginItem?.running) return;
      await setLoginItem(true);
      if (proxdRefresh.switchError) {
        startProblem = `The daemon did not start: ${proxdRefresh.switchError}`;
        return;
      }
      if (!(await connectWithin(8))) {
        // It listens, but refuses this app: step 1 then says why.
        if (daemon.connectFailure?.nobody) {
          startProblem = "The daemon was started, but it does not answer yet.";
        }
        // It may have ended since it was started.
        await readLoginItem();
      }
    } finally {
      starting = false;
    }
  }

  // ---- step 2: model servers on this computer ----
  let backends: BackendView[] = $state([]);
  let pools: PoolView[] = $state([]);
  let looks: ModelServerLook[] = $state([]);
  let looking = $state(false);
  let looked = $state(false);
  let adding: string | null = $state(null);
  /** The address field, and the one the last look was for. */
  let typed = $state("");
  let lookedFor = $state("");
  let addedAt: Record<string, number> = $state({});
  let now = $state(Date.now());

  /** Which of the lists below were read on this connection, and which failed. */
  let lists = $state(unreadLists());
  /** What actions said in steps 2 and 3. A read takes it away in `saidAfter`
   * alone, the person and a new connection in `forget`. */
  let said = $state(nothingSaid());

  const rows = $derived(
    serverRows(
      backends,
      lists.pools.read ? pools : null,
      { backends: lists.backends.error !== null, pools: lists.pools.error !== null },
      looks,
      addedAt,
      now,
    ),
  );
  const localModel = $derived(hasLocalModel(backends, pools));

  // ---- registered-backend facts (drive the "already done" states) ----
  const hostedBackends = $derived(backends.filter(isHosted));
  const hostedRegistered = $derived(hostedBackends.length > 0);
  const agentsCanUseHosted = $derived(hostedBackends.some(servesAgents));

  // ---- hosted provider (optional) ----
  let provider = $state("anthropic");
  let apiKey = $state("");
  let modelFilter = $state("");
  let hostedBusy = $state(false);
  let hostedError: string | null = $state(null);
  /** The route the built-in recipes ask for; `null` when there is none. */
  let agentsRoute: RouteAlias | null = $state(null);
  const known = $derived(whatIsKnown(lists, localModel, agentsCanUseHosted));
  // `$derived.by`: a closure sees the route's declared type.
  const ready = $derived.by(() =>
    stepFour(
      daemon.status.connected,
      known.launch,
      localModel,
      hasHostedModel(backends, pools) && (agentsRoute?.allow_hosted ?? false),
      noSandbox !== null,
    ),
  );
  let routeBusy = $state(false);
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
    daemon.status.connected && localModel,
    // Gated like steps 1-2: a skip made before a disconnect is not "done"
    // while no daemon is connected.
    daemon.status.connected && (hostedRegistered || skippedHere),
    false,
  ]);
  const currentStep = $derived(stepDone.findIndex((d) => !d));

  const stepOneError = $derived(
    daemon.status.connected || starting ? "" : (startProblem ?? first.error),
  );

  // The subscription-token refusal, surfaced kindly before submit (the
  // daemon is the gate; this mirrors the broker's trimmed-prefix rule).
  const oatRefused = $derived(
    provider === "anthropic" && apiKey.trimStart().startsWith("sk-ant-oat"),
  );

  /** Counts the reads of what the daemon holds, so an answer that comes after
   * a newer read, or after a change of the route, is dropped. */
  let readCount = 0;
  let reading = false;

  async function refreshBackends() {
    const mine = ++readCount;
    if (!daemon.status.connected) {
      reading = false;
      lists = unreadLists();
      backends = [];
      pools = [];
      agentsRoute = null;
      return;
    }
    reading = true;
    // Each for itself: one that fails does not hide what the others say.
    const [b, p, r] = await Promise.allSettled([
      backendsList(),
      poolsList(),
      routeAliasesList(),
    ]);
    if (mine !== readCount) return;
    reading = false;
    if (b.status === "fulfilled") backends = b.value;
    if (p.status === "fulfilled") pools = p.value;
    if (r.status === "fulfilled") {
      agentsRoute = r.value.find((route) => route.name === AGENTS_ROUTE) ?? null;
    }
    const why = (list: PromiseSettledResult<unknown>) =>
      list.status === "rejected" ? describeError(list.reason) : null;
    const next = {
      backends: afterRead(lists.backends, why(b)),
      pools: afterRead(lists.pools, why(p)),
      routes: afterRead(lists.routes, why(r)),
    };
    said = saidAfter(said, mine, lists, next, agentsRoute);
    lists = next;
    now = Date.now();
  }

  /** What actions said before is old: the person asks for the lists anew, or
   * the connection is another one. */
  function forget() {
    said = nothingSaid();
  }

  function refresh() {
    forget();
    void refreshBackends();
  }

  /** Counts the looks, so only the newest one's answer is kept: a new
   * connection starts one while another may still run. */
  let lookCount = 0;

  /** Look for model servers at the typed address, or at the default ones, and
   * read what the daemon holds: an added server may be off by now. */
  async function look() {
    const mine = ++lookCount;
    refresh();
    looking = true;
    const address = typed;
    try {
      const found = await modelServerLook(address.trim() || undefined);
      if (mine !== lookCount) return;
      looks = found;
      lookedFor = address;
      looked = true;
    } catch (e) {
      if (mine === lookCount) said.stepTwo = { why: describeError(e), read: readCount };
    } finally {
      if (mine === lookCount) looking = false;
    }
  }

  async function addServer(address: string, engine: string) {
    const session = daemon.status.session_id;
    adding = address;
    said.stepTwo = null;
    try {
      // It may have been added elsewhere, or the page could not read what is
      // added: a second one could not be removed here.
      if (isAdded(await backendsList(), address)) {
        await refreshBackends();
        return;
      }
      // Another server may have taken the address since the last look, and
      // one added as the wrong kind cannot be removed here.
      const [again] = await modelServerLook(address);
      if (again.engine !== engine) {
        looks = looks.map((l) => (l.address === address ? again : l));
        return;
      }
      // Not to another daemon: what was read above is the earlier one's.
      if (session !== daemon.status.session_id) return;
      await localEngineRegister(engine, address);
      addedAt[address] = Date.now();
      await refreshBackends();
    } catch (e) {
      // Not what an earlier daemon said.
      if (session === daemon.status.session_id) {
        said.stepTwo = { why: describeError(e), read: readCount };
      }
    } finally {
      adding = null;
    }
  }

  /** Set the route as the box says. The box then shows what the daemon
   * holds: after a refused change it would stay as it was clicked. */
  async function allowHosted(box: HTMLInputElement) {
    const allowed = box.checked;
    const session = daemon.status.session_id;
    routeBusy = true;
    said.stepThree = null;
    readCount++;
    reading = false;
    try {
      // The set replaces the whole route, so it starts from the one the
      // daemon holds now: the rest may have changed since the page read it.
      const held = (await routeAliasesList()).find((r) => r.name === AGENTS_ROUTE);
      if (held) {
        const route = withHosted(held, allowed);
        // As in `addServer`.
        if (session !== daemon.status.session_id) return;
        await routeAliasSet(route);
        // Kept even if the read below fails.
        agentsRoute = route;
      }
    } catch (e) {
      if (session === daemon.status.session_id) {
        // The read below belongs to the change.
        said.stepThree = { asked: allowed, why: describeError(e), read: readCount + 1 };
      }
    } finally {
      await refreshBackends();
      box.checked = agentsRoute?.allow_hosted ?? false;
      routeBusy = false;
    }
  }

  async function addHosted() {
    if (oatRefused) return;
    hostedBusy = true;
    hostedError = null;
    said.stepThree = null;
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
      // Its models come as a model server's do: ask again until then.
      addedAt[provider] = Date.now();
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

  // On connect: look for model servers and read what is already
  // registered, so a revisit shows the true state rather than re-prompting.
  $effect(() => {
    if (daemon.status.connected) {
      untrack(() => {
        // What an earlier start said is no longer so.
        startProblem = null;
        void look();
      });
    } else {
      // The next daemon may hold something else.
      untrack(() => refresh());
    }
  });

  // Whether the daemon runs is read again as the connection comes or goes, or
  // fails: the page says it while there is none.
  const connected = $derived(daemon.status.connected);
  const connectFailed = $derived(daemon.connectFailure !== null);
  $effect(() => {
    void connected;
    void connectFailed;
    void readLoginItem();
  });

  // What the daemon holds is read again while the page is open, so a server
  // that is turned off does not keep its check mark.
  const waiting = $derived(
    Object.values(addedAt).some((at) => now - at < FIRST_MODELS_MS),
  );
  $effect(() => {
    const ms = readEvery(waiting, settings.refreshMs);
    if (!connected || !ms) return;
    const t = setInterval(() => {
      now = Date.now();
      // Not over a slow read, nor while the box in step 3 is being set.
      if (!reading && !routeBusy) void refreshBackends();
    }, ms);
    return () => clearInterval(t);
  });
</script>

<div class="onboard">
  <h1>Welcome to Proxenos</h1>
  <PaneLede
    pane="Setup"
    lede="Start the daemon, add a model, and launch an agent."
  >
    <p>
      Proxenos is the control plane for your local AI fleet: it brokers
      inference, runs harnesses in sandboxes, and keeps an audited
      boundary around everything that touches a model or the network.
      This takes a couple of minutes.
    </p>
    <h3>How Proxenos works alongside your engine</h3>
    <p>
      <strong>A model server serves the models.</strong> <strong>Proxenos is the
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

  {#if os !== null}
  <ol class="rail">
  <!-- Step 1: connection -->
  <li class="step" class:done={stepDone[0]} class:now={currentStep === 0}>
    {@render marker(0)}
    <div class="body">
      <h2 aria-labelledby="{uid}-h1">
        <span id="{uid}-h1">Start the daemon</span><Info
          text="The Proxenos daemon (proxd) runs in the background and owns all the authority — this app is just its control surface."
        />
      </h2>
      <!-- One fixed-height state block (no-CLS): connected and disconnected
           take the same space, with room for the error line, so a failed
           Connect or a dropped session never moves step 2. On Linux it also
           has room for why no sandbox can start. -->
      <div class="step1-state" class:tall={os === "linux"}>
      {#if daemon.status.connected}
        <p class="ok-line">
          <span class="glyph-ok"><Icon name="done" label="done" /></span> Connected to <span class="mono">proxd</span>
          {#if daemon.status.daemon_version}
            <span class="muted">v{daemon.status.daemon_version}</span>
          {/if}
          as <span class="mono">{daemon.status.user_handle}</span>.
        </p>
        {#if noSandbox !== null}
          <!-- The Tab key reaches it, or nobody without a mouse could scroll. -->
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <p class="muted reason" tabindex="0">{noSandboxLine(noSandbox)}</p>
          <p class="muted">{NO_SANDBOX_REMEDY}</p>
        {/if}
      {:else}
        <p class="muted">{first.line}</p>
        {#if first.starts}
          <div class="row">
            <button class="btn primary" disabled={starting || daemon.busy} onclick={() => startDaemon()}>
              {starting ? "Starting…" : first.button}
            </button>
            <p class="muted beside">
              It will also start when you log in. You can turn that off in Settings.
            </p>
          </div>
        {:else}
          <button class="btn primary" disabled={daemon.busy} onclick={() => tryToConnect()}>
            {daemon.busy ? "Connecting…" : first.button}
          </button>
        {/if}
      {/if}
      <!-- Empty while the app is connected: the reason takes its place. -->
      {#if noSandbox === null}
        <p class="error error-slot" title={stepOneError}>{stepOneError}</p>
      {/if}
      </div>
    </div>
  </li>

  <!-- Step 2: a model server on this computer (the main event) -->
  <li class="step" class:done={stepDone[1]} class:now={currentStep === 1}>
    {@render marker(1)}
    <div class="body">
      <h2 aria-labelledby="{uid}-h2">
        <span id="{uid}-h2">Add a local model</span><Info
          text="Proxenos uses the models of a model server on this computer. It looks for one at the usual addresses and offers to add it. You can add others with Proxenos's command line tool, which comes with the proxd download. Proxenos never starts or stops a model server, but it may ask it to load a model. You manage the server itself."
        />
      </h2>

      {#if !daemon.status.connected}
        <p class="muted">Start the daemon first (step 1).</p>
      {:else}
        <p class="muted">Proxenos uses the models of a model server on this computer.</p>
        {#each known.providers ? rows : [] as row (row.key)}
          <div class="server">
            <div class="stack">
              {#if row.place}<p class="muted unsaid">{row.place}</p>{/if}
              <p class={row.ok ? "ok-line" : "muted"}>
                {#if row.ok}<span class="glyph-ok"><Icon name="done" label="done" /></span>{/if}
                {row.text}
              </p>
            </div>
            {#if row.add}
              <button
                class="btn primary"
                aria-label="Add this server, {row.address}"
                disabled={adding !== null}
                onclick={() => addServer(row.address, row.add ?? "")}
              >
                {adding === row.address ? "Adding…" : "Add this server"}
              </button>
            {:else if row.refresh}
              <button
                class="btn"
                aria-label="Refresh, {row.address}"
                onclick={() => refresh()}
              >
                Refresh
              </button>
            {/if}
          </div>
        {/each}
        {#if known.providers && looked && looks.every((l) => !l.answers) && (!backends.some(isModelServer) || lookedFor.trim())}
          <p class="muted">{noServerLine(lookedFor)}</p>
        {/if}
        <div class="row">
          <button class="btn" disabled={looking} onclick={() => look()}>Re-check</button>
        </div>
        <details class="advanced">
          <summary>Different address</summary>
          <input class="mono" placeholder="http://127.0.0.1:8000" bind:value={typed} />
          <button class="btn" disabled={looking} onclick={() => look()}>Check</button>
        </details>
        {@render errorLine(said.stepTwo?.why ?? known.stepTwoError)}
      {/if}
    </div>
  </li>

  <!-- Step 3: hosted (optional) -->
  <li class="step" class:done={stepDone[2]} class:now={currentStep === 2}>
    {@render marker(2)}
    <div class="body">
      <h2 aria-labelledby="{uid}-h3">
        <span id="{uid}-h3">Add a hosted provider <span class="muted">(optional)</span></span><Info
          text="Want to route to cloud models too? Add an API key for Anthropic or OpenRouter. The broker stores the key on this seat; brokered inference uses it on the host. You can always do this later, on this page."
        />
      </h2>

      {#if !daemon.status.connected}
        <p class="muted">Start the daemon first (step 1).</p>
      {:else if hostedRegistered}
        <p class="ok-line">
          <span class="glyph-ok"><Icon name="done" label="done" /></span>
          {hostedLine(hostedBackends)}
        </p>
        {#if agentsCanUseHosted && agentsRoute}
          <label class="check">
            <input
              type="checkbox"
              checked={agentsRoute.allow_hosted}
              disabled={routeBusy}
              onchange={(e) => allowHosted(e.currentTarget)}
            />
            Let agents use hosted models
          </label>
          <p class="muted">
            When this is on, prompts leave this computer. Proxenos may send
            what an agent reads and writes, your files included, to any hosted
            provider you have added, even when a local model is there. The
            provider may charge you for it.
          </p>
          <p class="muted">
            It also applies to your own recipes and programs that use the
            route <span class="mono">{AGENTS_ROUTE}</span>. You can change it
            here or in Routing.
          </p>
        {/if}
      {:else if !known.providers}
        <!-- What is added is not known yet. -->
      {:else if skippedHere}
        <p class="muted">Skipped. You can add one here at any time.</p>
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

        <p class="muted">{providerLine(provider)}</p>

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
      {#if daemon.status.connected}
        {@render errorLine(
          said.stepThree
            ? `The setting was not changed: ${said.stepThree.why}`
            : known.stepThreeError,
        )}
      {/if}
    </div>
  </li>

  <!-- Step 4: ready -->
  <li class="step" class:done={stepDone[3]} class:now={currentStep === 3}>
    {@render marker(3)}
    <div class="body">
      <h2 aria-labelledby="{uid}-h4">
        <span id="{uid}-h4">Launch an agent</span><Info
          text="Each built-in recipe runs one agent in a sandbox and opens it in a terminal. All three use your models. The first answer can take several minutes, for example on a computer without a graphics card."
        />
      </h2>
      <p class="muted" class:unsaid={!ready.said}>{ready.text}</p>
      {#if daemon.status.connected}
        <p class="muted" class:unsaid={noSandbox !== null}>{CONTEXT_LINE}</p>
      {/if}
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
  {/if}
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

<!-- A step's error, one line as in step 1. The line is there without one too,
     and a long one is cut at the pane's edge, so that no error moves the steps
     below. -->
{#snippet errorLine(text: string)}
  <p class="error error-slot" title={text}>{text}</p>
{/snippet}

<style>
  /* The column is 680 px wide, 632 px beside the rail. The error lines alone
     run on to the pane's edge: a wider window shows more of a long one, as
     app.css says. */
  .onboard > :global(:not(.rail)) {
    max-width: 680px;
  }

  .body > *,
  .step1-state > * {
    max-width: 632px;
  }

  .body > .step1-state,
  .body .error-slot {
    max-width: none;
  }

  /* One line is all that shows: it is filled up to the edge, and a long word
     does not widen the column. */
  .body .error-slot {
    word-break: break-all;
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
     the disconnected form without a daemon of the app's own — the state
     line, the Connect button and the empty reserved error line — is 97 px,
     and so is the one with a line beside its button, but 104 px at 880 px
     and less, where that line takes two rows; the connected form is
     62.5 px. A longer error is cut to its line. */
  .step1-state {
    display: flow-root;
    min-height: 104px;
  }

  /* Room for five and a half lines of the reason, so that a longer one is seen
     to go on: it scrolls. The one for no KVM takes four, measured at the
     window's 1100 px. */
  .step1-state.tall {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    height: 188px;
  }

  .tall > * {
    flex: none;
  }

  .tall > .reason {
    flex: 0 1 auto;
    min-height: 0;
    overflow-y: auto;
    overflow-wrap: anywhere;
    /* Room between the letters and the focus frame; the text stays in line. */
    margin-inline: -6px;
    padding-inline: 6px;
  }

  .tall > .error-slot {
    align-self: stretch;
  }

  .body p.beside {
    flex: 1 1 240px;
    margin: 0;
  }

  .error-slot {
    margin: 6px 0 0;
  }

  .glyph-ok {
    color: var(--ok);
  }

  .row {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }

  .server {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 12px 14px;
    margin-bottom: 10px;
  }

  .server p {
    margin: 0 0 8px;
    overflow-wrap: anywhere;
  }

  /* Neither seen nor read out, but its space stays: a failed read moves
     nothing. */
  .unsaid {
    visibility: hidden;
  }

  /* All in one place, as high as the highest of them. */
  .stack {
    display: grid;
  }

  .stack > p {
    grid-area: 1 / 1;
  }

  .check {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-bottom: 6px;
    font-weight: 600;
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
