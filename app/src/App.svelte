<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The control-plane shell: sidebar nav + pane area. Panes live in
     src/lib/panes/ and share the daemon-connection state module
     (src/lib/daemon.svelte.ts); stubs land with their phase-8
     milestones. -->
<script lang="ts">
  import { untrack } from "svelte";
  import Symbolon from "./lib/Symbolon.svelte";
  import Icon, { type IconName } from "./lib/icons/Icon.svelte";
  import { initAttachEvents } from "./lib/attach.svelte";
  import { connectAtOpen, daemon, initDaemonEvents } from "./lib/daemon.svelte";
  import { initJobEvents, jobsForSession } from "./lib/jobs.svelte";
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
  import { NAV_GROUPS, ui, type PaneName } from "./lib/ui.svelte";
  import RelayCloseDialog from "./lib/RelayCloseDialog.svelte";
  import { initRelays } from "./lib/relays.svelte";
  import { initProxdRefresh } from "./lib/proxdRefresh.svelte";
  import { initReleaseAge } from "./lib/releaseAge.svelte";
  import { settings } from "./lib/settings.svelte";

  // Each nav entry's icon (D2). The Critic is dev-only and has none.
  const NAV_ICONS: Partial<Record<PaneName, IconName>> = {
    Sandboxes: "sandboxes",
    Terminal: "terminal",
    Pools: "pools",
    Routing: "routing",
    Fleet: "fleet",
    Grants: "grants",
    Credentials: "credentials",
    Status: "status",
    Settings: "settings",
  };

  // First paint reflects reality, not an assumed "disconnected".
  $effect(() => {
    // Untracked: it reads the state-dir override, and an edit of that in
    // Settings must not connect again as if the app had just opened.
    untrack(() => void connectAtOpen());
    void initJobEvents();
    void initAttachEvents();
    void initDaemonEvents();
    // The relay workflow's shell-wide half: the Fleet nav dot and the
    // close prompt for an unsaved draft (release-readiness T4 E).
    initRelays();
    // The offer to refresh an older daemon, and its dot on Settings.
    initProxdRefresh();
    // The age of this release, and its dot on Settings.
    initReleaseAge();
  });

  // Jobs are session-scoped daemon-side: with another session, every job
  // of the last one died — mirror that here. (Terminal sessions ride their
  // own connections; their pumps report their own deaths.)
  $effect(() => {
    jobsForSession(
      daemon.status.connected ? daemon.status.session_id : null,
      settings.stateDir,
    );
  });

  // The Critic pane is dev-only: loaded lazily and ONLY in a dev build,
  // so its code (and marked/dompurify) is dropped from the production
  // bundle — `import.meta.env.DEV` is a build-time-false constant in
  // prod, so Rollup prunes the dynamic import entirely. The nav already
  // hides it (NAV_GROUPS in ui.svelte.ts); this keeps it out of the bytes.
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
      {#each NAV_GROUPS as group (group.label)}
        <div class="nav-group">{group.label}</div>
        {#each group.panes as pane (pane)}
          <button
            class="nav-item"
            class:active={ui.active === pane}
            aria-current={ui.active === pane ? "page" : undefined}
            onclick={() => (ui.active = pane)}
          >
            <span class="nav-icon">
              {#if NAV_ICONS[pane]}<Icon name={NAV_ICONS[pane]} />{/if}
            </span>
            <span class="nav-label">{pane}</span>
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
      {/each}
    </nav>
    <!-- The rail's bottom slot (D2b): a prominent Setup button while no
         daemon connection exists, the connection dot once one does. One
         fixed-height slot, so the swap never moves the nav above. -->
    <div class="rail-bottom">
      {#if daemon.status.connected}
        <div class="conn-dot up">connected</div>
      {:else}
        <button
          class="btn primary setup-btn"
          class:current={ui.active === "Setup"}
          onclick={() => (ui.active = "Setup")}
        >
          Setup
        </button>
      {/if}
    </div>
  </aside>

  <main class="pane">
    {#if ui.active === "Setup"}
      <OnboardingPane />
    {:else if ui.active === "Status"}
      <StatusPane />
    {:else if ui.active === "Sandboxes"}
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
<RelayCloseDialog />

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
    min-height: 0;
    overflow-y: auto;
  }

  .nav-group {
    padding: 10px 10px 3px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.3px;
    text-transform: uppercase;
    color: var(--fg-muted);
  }

  .nav-group:first-child {
    padding-top: 0;
  }

  .nav-item {
    display: flex;
    align-items: center;
    gap: 9px;
    text-align: left;
    padding: 6px 10px;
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

  .nav-icon {
    display: inline-flex;
    width: 16px;
    flex: none;
  }

  .nav-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Fixed height: the Setup button and the connection dot swap in place. */
  .rail-bottom {
    margin-top: auto;
    min-height: 34px;
    display: flex;
    align-items: center;
  }

  .setup-btn {
    width: 100%;
    font-weight: 600;
  }

  .setup-btn.current {
    outline: 2px solid var(--brand-active);
    outline-offset: 2px;
  }

  .conn-dot {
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
