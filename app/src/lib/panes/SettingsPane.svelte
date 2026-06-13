<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Dustin Douglas

     Settings (v1.0/8.6): operator preferences + app/daemon facts.
     Three sections — Connection (the state-dir override + Reconnect),
     Auto-refresh (the background data cadence), and read-only facts
     (versions with a skew callout, session, socket, state dir). The
     launch-at-login and check-for-updates controls land here with the
     distribution commits that back them. -->
<script lang="ts">
  import { open as pickFolder } from "@tauri-apps/plugin-dialog";
  import { connect, daemon, disconnect } from "../daemon.svelte";
  import { appVersion, defaultStateDir, describeError } from "../ipc";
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

  // App version is a build constant; the default state dir is a one-shot
  // resolve. Neither needs a connection.
  $effect(() => {
    void appVersion().then((v) => (appVer = v));
    void defaultStateDir().then((v) => (defaultDir = v));
  });

  const daemonVer = $derived(daemon.status.daemon_version);
  const versionSkew = $derived(
    appVer !== null && daemonVer != null && appVer !== daemonVer,
  );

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

<!-- Connection -->
<section>
  <h2>Connection</h2>
  <p class="hint">
    The app finds the daemon by reading the <span class="mono"
      >socket-path</span
    > file in a state directory. Leave this on the default unless you're
    pointing at a daemon that uses a different state dir (e.g. a dev
    build).
  </p>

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

<!-- Auto-refresh -->
<section>
  <h2>Auto-refresh</h2>
  <p class="hint">
    How often the live-data views (pools, credentials, recipes) re-read
    from the daemon in the background, and how often relative times tick.
    The routing-decision feed always streams live. Set to
    <em>Off</em> to refresh only with each pane's Refresh button.
  </p>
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
  <p class="hint">
    Launch at login and software updates arrive with the packaged
    release.
  </p>
</section>

<style>
  section {
    margin-bottom: 28px;
    max-width: 620px;
  }

  .hint {
    color: var(--fg-muted);
    max-width: 600px;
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

  .link {
    border: none;
    background: none;
    padding: 0;
    font: inherit;
    font-size: 12px;
    color: var(--brand);
    cursor: pointer;
    text-decoration: underline;
  }

  .callout {
    max-width: 600px;
    margin: 0 0 14px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-left: 3px solid var(--warn);
    border-radius: 6px;
    background: rgba(154, 103, 0, 0.06);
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
