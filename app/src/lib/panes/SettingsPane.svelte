<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     Settings (v1.0/8.6): operator preferences + app/daemon facts.
     Three sections — Connection (the state-dir override + Reconnect),
     Auto-refresh (the background data cadence), and read-only facts
     (versions with a skew callout, session, socket, state dir). The
     launch-at-login and check-for-updates controls land here with the
     distribution commits that back them. -->
<script lang="ts">
  // Per-instance ids for the aria-labelledby pairs below (headings named
  // by their text alone, so an (i) inside never joins the name).
  const uid = $props.id();
  import EndpointKey from "../EndpointKey.svelte";
  import Info from "../Info.svelte";
  import Switch from "../Switch.svelte";
  import PaneLede from "../PaneLede.svelte";
  import { open as pickFolder } from "@tauri-apps/plugin-dialog";
  import { check, type Update } from "@tauri-apps/plugin-updater";
  import { relaunch } from "@tauri-apps/plugin-process";
  import { connect, daemon, disconnect } from "../daemon.svelte";
  import {
    appVersion,
    defaultStateDir,
    describeError,
    endpointListenSet,
    endpointListenStatus,
    endpointRequireKeySet,
    launchAgentSet,
    launchAgentStatus,
    proxdRefresh,
    proxdRefreshStatus,
    type EndpointListenStatus,
    type LaunchAgentStatus,
    type ProxdRefreshState,
  } from "../ipc";
  import {
    REFRESH_OPTIONS,
    settings,
    setRefreshMs,
    setStateDir,
  } from "../settings.svelte";

  let appVer: string | null = $state(null);
  let defaultDir: string | null = $state(null);
  // The edit buffer for the override (committed on Save/Reconnect, so
  // typing doesn't thrash the live setting).
  let dirDraft = $state(settings.stateDir);
  let reconnecting = $state(false);
  let error: string | null = $state(null);

  // Launch-at-login (LaunchAgent) state — local to this machine, no
  // daemon connection needed.
  let launchAgent: LaunchAgentStatus | null = $state(null);
  let launchBusy = $state(false);
  let launchError: string | null = $state(null);

  // Daemon refresh (decision 4): on Linux the running user-service proxd can lag
  // the app's bundled copy after an app update; offer to redeploy + restart.
  // Always no-refresh-needed on macOS (the bundle update is atomic), so the
  // offer never shows there.
  let proxdRefreshState: ProxdRefreshState | null = $state(null);
  let refreshBusy = $state(false);
  let refreshError: string | null = $state(null);

  // Loopback inference-endpoint launch default — read from the CONNECTED
  // daemon's config.toml (v1.0/8r, Finding A; connection-scoped since the
  // R36 fix). `null` is "no answer": disconnected, or the read failed.
  let endpoint: EndpointListenStatus | null = $state(null);
  let endpointBusy = $state(false);
  let endpointError: string | null = $state(null);

  // App version is a build constant; the default state dir is a one-shot
  // resolve; the launch-agent status is a local probe. None need a
  // connection.
  $effect(() => {
    void appVersion().then((v) => (appVer = v));
    void defaultStateDir().then((v) => (defaultDir = v));
    void launchAgentStatus()
      .then((s) => (launchAgent = s))
      .catch(() => {});
  });

  // The endpoint launch default lives in the CONNECTED daemon's config.toml,
  // so its read is connection-scoped (the Fleet selection editor's shape):
  // re-read on every connect, and clear to `null` while disconnected so the
  // section renders its inert state instead of a stale other-daemon answer.
  $effect(() => {
    const sessionId = daemon.status.connected
      ? daemon.status.session_id
      : null;
    let cancelled = false;
    if (sessionId === null) {
      endpoint = null;
      endpointError = null;
      endpointBusy = false;
      return;
    }
    endpoint = null;
    endpointError = null;
    endpointBusy = false;
    void endpointListenStatus()
      .then((s) => {
        if (!cancelled && daemon.status.session_id === sessionId) endpoint = s;
      })
      .catch((e) => {
        if (!cancelled && daemon.status.session_id === sessionId) {
          endpoint = null;
          endpointError = describeError(e);
        }
      });
    return () => {
      cancelled = true;
    };
  });

  async function setLaunchAtLogin(enabled: boolean) {
    launchBusy = true;
    launchError = null;
    try {
      launchAgent = await launchAgentSet(enabled);
    } catch (e) {
      launchError = describeError(e);
    } finally {
      launchBusy = false;
    }
  }

  const setEndpoint = (enabled: boolean) =>
    changeEndpoint(() => endpointListenSet(enabled));
  const setRequireKey = (require: boolean) =>
    changeEndpoint(() => endpointRequireKeySet(require));

  async function changeEndpoint(write: () => Promise<EndpointListenStatus>) {
    const sessionId = daemon.status.connected
      ? daemon.status.session_id
      : null;
    if (sessionId === null) return;
    endpointBusy = true;
    endpointError = null;
    try {
      const updated = await write();
      if (daemon.status.session_id === sessionId) endpoint = updated;
    } catch (e) {
      if (daemon.status.session_id === sessionId) {
        endpointError = describeError(e);
      }
    } finally {
      if (daemon.status.session_id === sessionId) endpointBusy = false;
    }
  }

  // Software updates (tauri-plugin-updater). The plugin downloads +
  // signature-verifies in the Rust core; the WebView never fetches the
  // artifact. Inert until the production endpoint + pinned pubkey are
  // configured (a release step) — check() then errors, surfaced here.
  type UpdateState =
    | "idle"
    | "checking"
    | "available"
    | "uptodate"
    | "installing"
    | "error";
  let updateState: UpdateState = $state("idle");
  let pendingUpdate: Update | null = $state(null);
  let updateError: string | null = $state(null);

  async function checkForUpdates() {
    updateState = "checking";
    updateError = null;
    pendingUpdate = null;
    try {
      const update = await check();
      if (update) {
        pendingUpdate = update;
        updateState = "available";
      } else {
        updateState = "uptodate";
      }
    } catch (e) {
      updateState = "error";
      updateError = describeError(e);
    }
  }

  async function installUpdate() {
    if (!pendingUpdate) return;
    updateState = "installing";
    updateError = null;
    try {
      // Download + install in the core, then relaunch into the new
      // version (the bundled daemon updates alongside the app).
      await pendingUpdate.downloadAndInstall();
      await relaunch();
    } catch (e) {
      updateState = "error";
      updateError = describeError(e);
    }
  }

  const daemonVer = $derived(daemon.status.daemon_version);
  const versionSkew = $derived(
    appVer !== null && daemonVer != null && appVer !== daemonVer,
  );

  // Re-evaluate the daemon-refresh offer (decision 4) whenever the connected
  // daemon version changes. Passes the running version; the command compares it
  // to the proxd the app would (re)deploy and reports whether to offer a
  // refresh (never for an externally-managed proxd).
  $effect(() => {
    void proxdRefreshStatus(daemonVer)
      .then((s) => (proxdRefreshState = s))
      .catch(() => {});
  });

  async function doProxdRefresh() {
    refreshBusy = true;
    refreshError = null;
    try {
      launchAgent = await proxdRefresh();
      proxdRefreshState = await proxdRefreshStatus(daemonVer);
    } catch (e) {
      refreshError = describeError(e);
    } finally {
      refreshBusy = false;
    }
  }

  async function pickStateDir() {
    const picked = await pickFolder({ directory: true, multiple: false });
    if (typeof picked === "string") dirDraft = picked;
  }

  async function applyAndReconnect() {
    setStateDir(dirDraft);
    reconnecting = true;
    error = null;
    try {
      await connect();
      if (daemon.error) error = daemon.error;
    } catch (e) {
      error = describeError(e);
    } finally {
      reconnecting = false;
    }
  }

  function useDefault() {
    dirDraft = "";
    setStateDir("");
  }

  // The currently-effective state dir for display: the override, else
  // the resolved default.
  const effectiveDir = $derived(
    settings.stateDir || (defaultDir ?? "(resolving…)"),
  );
</script>

<h1>Settings</h1>
<PaneLede
  pane="Settings"
  lede="How the app finds the daemon, and what runs at login."
>
  <p>
    The app finds the daemon by reading the <span class="mono"
      >socket-path</span
    > file in a state directory. Leave this on the default unless you're
    pointing at a daemon that uses a different state dir (e.g. a dev
    build).
  </p>
</PaneLede>

<!-- Connection -->
<section>
  <h2>Connection</h2>

  <div class="field">
    <span class="label">State directory</span>
    <div class="row">
      <input
        class="mono grow"
        placeholder={defaultDir ?? "default"}
        bind:value={dirDraft}
      />
      <button class="btn" onclick={() => pickStateDir()}>Choose…</button>
    </div>
    <span class="sub">
      {#if settings.stateDir}
        Override active. <button class="link" onclick={() => useDefault()}>
          Use default
        </button>
      {:else}
        Using the default: <span class="mono">{defaultDir ?? "…"}</span>
      {/if}
    </span>
  </div>

  <div class="row">
    <button
      class="btn primary"
      disabled={reconnecting}
      onclick={() => applyAndReconnect()}
    >
      {reconnecting ? "Reconnecting…" : "Apply & reconnect"}
    </button>
    {#if daemon.status.connected}
      <button class="btn" disabled={reconnecting} onclick={() => disconnect()}>
        Disconnect
      </button>
    {:else}
      <span class="sub warn">Not connected.</span>
    {/if}
  </div>
  {#if error}
    <p class="error">{error}</p>
  {/if}
</section>

<!-- Launch at login -->
<section>
  <h2 aria-labelledby="{uid}-h1">
    <span id="{uid}-h1">Launch at login</span><Info
      text="Start the Proxenos daemon automatically when you log in, so the app and the proxenos CLI always find it — and the local inference endpoint stays available. This adds a per-user login item (a macOS LaunchAgent / a Linux systemd user service); turn it off any time."
    />
  </h2>
  {#if launchAgent && !launchAgent.available}
    <p class="sub warn">
      Available in the installed app only — you're running an unpackaged
      dev build.
    </p>
  {:else}
    <!-- The login preference (the switch) and whether the daemon runs
         right now (the state word's second half) are distinct facts. -->
    <Switch
      checked={launchAgent?.registered ?? false}
      disabled={launchBusy || launchAgent === null}
      label="Start the daemon at login"
      stateWord={launchAgent === null
        ? "…"
        : launchAgent.registered
          ? launchAgent.running
            ? "On · running now"
            : "On · not running now"
          : "Off"}
      onchange={(next) => setLaunchAtLogin(next)}
    />
    <!-- Reserved slot (no-CLS): the toggle's kept-daemon notice (Linux)
         arrives with the toggle's response; the old `{#if}` block INSERTED a
         line and pushed everything below it down (#665 delta). Always
         present, two lines tall: the sentence names a state-dir path and
         wraps. -->
    <p class="sub warn notice-slot">{launchAgent?.notice ?? ""}</p>
    {#if launchError}
      <p class="error">{launchError}</p>
    {/if}
  {/if}
  {#if proxdRefreshState?.refresh_available}
    <div class="sub warn">
      <span>
        The running daemon (v{proxdRefreshState.running_version}) is older than
        this app's bundled daemon (v{proxdRefreshState.resolved_version}).
        Refreshing restarts the service into the new version — this ends any
        in-progress sandbox sessions.
      </span>
      <button class="btn" disabled={refreshBusy} onclick={doProxdRefresh}>
        {refreshBusy ? "Refreshing…" : "Refresh daemon"}
      </button>
    </div>
  {/if}
  {#if refreshError}
    <p class="error">{refreshError}</p>
  {/if}
</section>

<!-- Local inference endpoint -->
<section>
  <h2 aria-labelledby="{uid}-h2">
    <span id="{uid}-h2">Local inference endpoint</span><Info
      text={`A small HTTP endpoint on localhost that a coding harness running on this Mac can point at (set its base URL to http://${endpoint?.address ?? "127.0.0.1:8645"}) to use Proxenos for inference. It listens on the loopback interface only and refuses browser requests, so other seats and web pages can't use it. An up-to-date daemon also asks for a key that only your account can read, so other accounts on this computer can't use it either, unless you turn that off below. A daemon from before this setting asks for no key until you update and restart it. It's on by default and safe to leave on.`}
    />
  </h2>
  <Switch
    checked={endpoint?.enabled ?? false}
    disabled={endpointBusy || endpoint === null}
    label="Local inference endpoint"
    stateWord={endpoint === null ? "—" : endpoint.enabled ? "On" : "Off"}
    onchange={(next) => setEndpoint(next)}
  />
  <!-- One always-present explainer slot, five branches. The slot is
       unconditional on purpose: `.sub` is `display: block`, so the old
       `{#if endpoint}` wrapper INSERTED a block the moment the read resolved
       and pushed everything below it down (no-CLS). Same class in every
       branch — `.sub.warn` would be a 5px shift of its own (margin-top 0 vs
       5px). -->
  <span class="sub">
    {#if endpoint === null && endpointError}
      {endpointError}
    {:else if endpoint === null}
      Connect to a daemon to read or change this — the switch edits the
      connected daemon's <span class="mono">config.toml</span>, never some
      other daemon's.
    {:else if endpoint.enabled && endpoint.address === null}
      The address in <span class="mono">config.toml</span> looks like a key, so
      it isn't shown, and the daemon won't start with it. Turn this off and on
      again to go back to the usual address.
    {:else if endpoint.enabled}
      The daemon listens on <span class="mono">{endpoint.address}</span>
      (loopback only; browser requests refused). Changes apply the next time the
      daemon starts.
    {:else}
      No local inference endpoint. Turn it on to point a host-side harness
      at Proxenos.
    {/if}
  </span>
  <Switch
    checked={endpoint?.require_key ?? false}
    disabled={endpointBusy || !endpoint?.enabled}
    label="Ask for a key"
    stateWord={endpoint === null ? "—" : endpoint.require_key ? "On" : "Off"}
    onchange={(next) => setRequireKey(next)}
  />
  <span class="sub">
    {#if endpoint?.require_key === false}
      Any account on this computer can use your models, and spend money on the
      hosted ones you allowed.
    {:else}
      Apps need this key. Copy it into each app that uses the endpoint.
    {/if}
  </span>
  <EndpointKey disabled={!endpoint?.enabled || !endpoint.require_key} />
  {#if endpoint !== null && endpointError}
    <p class="error">{endpointError}</p>
  {/if}
</section>

<!-- Software updates -->
<section>
  <h2 aria-labelledby="{uid}-h3">
    <span id="{uid}-h3">Software updates</span><Info
      text="Check for a newer Proxenos release and install it in place — the bundled daemon updates alongside the app, then Proxenos relaunches into the new version. The download is fetched and signature-verified by the app's core, never in the web view."
    />
  </h2>
  <p class="version-line">
    Proxenos <span class="mono">{appVer ?? "…"}</span>
  </p>
  <div class="row">
    <button
      class="btn"
      disabled={updateState === "checking" || updateState === "installing"}
      onclick={() => checkForUpdates()}
    >
      {updateState === "checking" ? "Checking…" : "Check for updates"}
    </button>
    {#if updateState === "available" || updateState === "installing"}
      <button
        class="btn primary"
        disabled={updateState === "installing"}
        onclick={() => installUpdate()}
      >
        {updateState === "installing"
          ? "Installing…"
          : `Install ${pendingUpdate?.version ?? ""}`}
      </button>
    {/if}
  </div>
  {#if updateState === "uptodate"}
    <span class="sub">You're on the latest version.</span>
  {:else if updateState === "available"}
    <span class="sub">
      Version {pendingUpdate?.version} is available.
    </span>
  {:else if updateState === "error"}
    <p class="error">{updateError}</p>
  {/if}
</section>

<!-- Auto-refresh -->
<section>
  <h2 aria-labelledby="{uid}-h4">
    <span id="{uid}-h4">Auto-refresh</span><Info
      text="How often the live-data views (pools, credentials, recipes) re-read from the daemon in the background, and how often relative times tick. The routing-decision feed always streams live. Set to Off to refresh only with each pane's Refresh button."
    />
  </h2>
  <div class="field">
    <span class="label">Refresh interval</span>
    <select
      value={settings.refreshMs}
      onchange={(e) => setRefreshMs(Number(e.currentTarget.value))}
    >
      {#each REFRESH_OPTIONS as o (o.ms)}
        <option value={o.ms}>{o.label}</option>
      {/each}
    </select>
  </div>
</section>

<!-- Facts -->
<section>
  <h2>About</h2>
  {#if versionSkew}
    <div class="callout">
      App version (<span class="mono">{appVer}</span>) differs from the
      daemon (<span class="mono">{daemonVer}</span>). They're meant to
      ship together — a mismatch usually means one was updated without the
      other.
    </div>
  {/if}
  <dl class="facts">
    <dt>App version</dt>
    <dd class="mono">{appVer ?? "…"}</dd>

    <dt>Daemon version</dt>
    <dd class="mono">{daemonVer ?? "— (not connected)"}</dd>

    <dt>State directory</dt>
    <dd class="mono">{effectiveDir}</dd>

    <dt>Daemon socket</dt>
    <dd class="mono">{daemon.status.socket_path ?? "—"}</dd>

    <dt>Session</dt>
    <dd class="mono">{daemon.status.session_id ?? "—"}</dd>

    <dt>Identity</dt>
    <dd class="mono">{daemon.status.user_handle ?? "—"}</dd>

    <dt>Capabilities issued</dt>
    <dd>{daemon.status.capabilities_issued ?? "—"}</dd>
  </dl>
</section>

<style>
  section {
    margin-bottom: 28px;
    max-width: 620px;
  }

  .field {
    margin: 12px 0;
  }

  .label {
    display: block;
    font-size: 13px;
    font-weight: 600;
    margin-bottom: 5px;
  }

  .row {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
    margin: 8px 0;
  }

  .grow {
    flex: 1;
    min-width: 240px;
  }

  input,
  select {
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    font: inherit;
  }

  .version-line {
    margin: 0 0 4px;
  }

  .sub {
    display: block;
    font-size: 12px;
    color: var(--fg-muted);
    margin-top: 5px;
  }

  .sub.warn {
    color: var(--warn);
    margin-top: 0;
  }

  /* Reserved slot (no-CLS): the launch-at-login notice. Two lines tall —
     a reserved slot that grows on first content is not a reserved slot. */
  .notice-slot {
    min-height: 3em;
  }

  .callout {
    max-width: 600px;
    margin: 0 0 14px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-left: 3px solid var(--warn);
    border-radius: 6px;
    background: var(--warn-wash);
    font-size: 13px;
  }

  .facts {
    display: grid;
    grid-template-columns: 180px 1fr;
    gap: 6px 16px;
    margin: 0;
  }

  .facts dt {
    color: var(--fg-muted);
    font-size: 13px;
  }

  .facts dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
</style>
