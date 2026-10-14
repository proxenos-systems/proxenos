<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The control-plane shell: sidebar nav + pane area. Panes live in
     src/lib/panes/ and share the daemon-connection state module
     (src/lib/daemon.svelte.ts); stubs land with their phase-8
     milestones. -->
<script lang="ts">
  import Symbolon from "./lib/Symbolon.svelte";
  import { initAttachEvents } from "./lib/attach.svelte";
  import { daemon, initDaemonEvents, refresh } from "./lib/daemon.svelte";
  import { clearJobs, initJobEvents } from "./lib/jobs.svelte";
  import CredentialsPane from "./lib/panes/CredentialsPane.svelte";
  import FleetPane from "./lib/panes/FleetPane.svelte";
  import GrantsPane from "./lib/panes/GrantsPane.svelte";
  import OnboardingPane from "./lib/panes/OnboardingPane.svelte";
  import PoolsPane from "./lib/panes/PoolsPane.svelte";
  import RecipesPane from "./lib/panes/RecipesPane.svelte";
  import RoutingPane from "./lib/panes/RoutingPane.svelte";
  import SettingsPane from "./lib/panes/SettingsPane.svelte";
  import StatusPane from "./lib/panes/StatusPane.svelte";
  import TerminalPane from "./lib/panes/TerminalPane.svelte";
  import { PANES, ui } from "./lib/ui.svelte";

  // First paint reflects reality, not an assumed "disconnected".
  $effect(() => {
    void refresh();
    void initJobEvents();
    void initAttachEvents();
    void initDaemonEvents();
  });

  // Jobs are session-scoped daemon-side: when the session ends, every
  // job died with it — mirror that here. (Terminal sessions ride their
  // own connections; their pumps report their own deaths.)
  $effect(() => {
    if (!daemon.status.connected) clearJobs();
  });

  // The Critic pane is dev-only: loaded lazily and ONLY in a dev build,
  // so its code (and marked/dompurify) is dropped from the production
  // bundle — `import.meta.env.DEV` is a build-time-false constant in
  // prod, so Rollup prunes the dynamic import entirely. The nav already
  // hides it (PANES in ui.svelte.ts); this keeps it out of the bytes.
  type CriticPaneT = (typeof import("./lib/panes/CriticPane.svelte"))["default"];
  let CriticPane = $state<CriticPaneT | null>(null);
  $effect(() => {
    if (
      (import.meta.env.DEV || import.meta.env.VITE_PROXENOS_CRITIC === "1") &&
      ui.active === "Critic" &&
      !CriticPane
    ) {
      void import("./lib/panes/CriticPane.svelte").then((m) => (CriticPane = m.default));
    }
  });
</script>

<div class="shell">
  <aside class="sidebar">
    <div class="masthead">
      <span class="mark"><Symbolon size={26} /></span>
      <span class="title">Proxenos</span>
    </div>
    <nav>
      {#each PANES as pane (pane)}
        <button
          class="nav-item"
          class:active={ui.active === pane}
          onclick={() => (ui.active = pane)}
        >
          {pane}
          <!-- Reserved reminder slot (no-CLS): always the same width, a
               dot only when the owning pane set one (ui.reminders). -->
          <span class="reminder-slot">
            {#if ui.reminders[pane]}
              <span
                class="reminder {ui.reminders[pane]?.fill}"
                role="img"
                aria-label={ui.reminders[pane]?.label}
                title={ui.reminders[pane]?.label}
              ></span>
            {/if}
          </span>
        </button>
      {/each}
    </nav>
    <div class="conn-dot" class:up={daemon.status.connected}>
      {daemon.status.connected ? "connected" : "disconnected"}
    </div>
  </aside>

  <main class="pane">
    {#if ui.active === "Setup"}
      <OnboardingPane />
    {:else if ui.active === "Status"}
      <StatusPane />
    {:else if ui.active === "Sandbox Recipes"}
      <RecipesPane />
    {:else if ui.active === "Pools"}
      <PoolsPane />
    {:else if ui.active === "Routing"}
      <RoutingPane />
    {:else if ui.active === "Fleet"}
      <FleetPane />
    {:else if ui.active === "Grants"}
      <GrantsPane />
    {:else if ui.active === "Credentials"}
      <CredentialsPane />
    {:else if ui.active === "Settings"}
      <SettingsPane />
    {:else if ui.active === "Critic"}
      {#if CriticPane}<CriticPane />{/if}
    {/if}
    <!-- Always mounted, hidden when inactive: terminal sessions are
         app-level and a pane switch must never tear down (= hang up)
         a live PTY. -->
    <div class="terminal-keepalive" class:hidden={ui.active !== "Terminal"}>
      <TerminalPane />
    </div>
  </main>
</div>

<style>
  .shell {
    display: grid;
    grid-template-columns: 200px 1fr;
    height: 100vh;
  }

  .sidebar {
    display: flex;
    flex-direction: column;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border);
    padding: 14px 10px;
    gap: 14px;
  }

  .masthead {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 2px 8px;
    color: var(--brand);
  }

  .mark {
    display: flex;
  }

  .title {
    font-size: 16px;
    font-weight: 650;
    letter-spacing: 0.2px;
    color: var(--fg);
  }

  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .nav-item {
    text-align: left;
    padding: 7px 10px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--fg-muted);
    font: inherit;
    cursor: pointer;
  }

  .reminder-slot {
    display: inline-flex;
    width: 8px;
    height: 8px;
    margin-left: 6px;
    vertical-align: middle;
  }

  .reminder {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    border: 1.5px solid var(--warn);
  }

  .reminder.filled {
    background: var(--warn);
  }

  .nav-item:hover {
    background: var(--brand-hover);
  }

  .nav-item.active {
    background: var(--brand-active);
    color: var(--brand-text);
    font-weight: 600;
  }

  .conn-dot {
    margin-top: auto;
    padding: 4px 10px;
    font-size: 12px;
    color: var(--fg-muted);
  }

  .conn-dot::before {
    content: "";
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    margin-right: 7px;
    background: var(--fg-muted);
  }

  .conn-dot.up::before {
    background: var(--ok);
  }

  .pane {
    padding: 26px 32px;
    overflow-y: auto;
  }

  .terminal-keepalive.hidden {
    display: none;
  }
</style>
