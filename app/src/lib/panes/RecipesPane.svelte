<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The recipes pane (v1.0/8.5): list/edit/disable over the recipe
     RPCs, async launch via the 8.2 submit door (job-changed events
     drive progress), and the sandbox status section joined through
     the recipe.launched audit stream. Edit/disable is remove+register
     daemon-side (no update RPC exists); the form is validated into a
     domain value BEFORE any mutation, Rust-side. -->
<script lang="ts">
  // Per-instance ids for the aria-labelledby pairs below (headings named
  // by their text alone, so an (i) inside never joins the name).
  const uid = $props.id();
  import Info from "../Info.svelte";
  import PaneLede from "../PaneLede.svelte";
  import { open as pickFolder } from "@tauri-apps/plugin-dialog";
  import { openTerminal } from "../attach.svelte";
  import { connect, daemon } from "../daemon.svelte";
  import { jobs, trackLaunch, untrackLaunch } from "../jobs.svelte";
  import { settings } from "../settings.svelte";
  import { ui } from "../ui.svelte";
  import {
    credentialsList,
    describeError,
    egressGroupPresence,
    egressGroupToggle,
    egressGroups,
    hostOs,
    recipeCpuLadder,
    recipeLaunchMemoryCheck,
    recipeLaunchesRecent,
    recipeLaunchSubmit,
    recipeMemoryLadder,
    recipeRemove,
    recipeSave,
    recipesList,
    recipeSetEnabled,
    recipeWriteCheck,
    sandboxDestroy,
    sandboxesList,
    type AllowedDestinationView,
    type CredentialView,
    type EgressGroupPresenceView,
    type EgressGroupView,
    type LaunchMountArg,
    type MemoryOvercommit,
    type RecipeLaunchEvent,
    type RecipeView,
    type RecipeWriteCheck,
    type SandboxView,
  } from "../ipc";
  import { relTime } from "../format";

  let recipes: RecipeView[] = $state([]);
  let sandboxes: SandboxView[] = $state([]);
  let launches: RecipeLaunchEvent[] = $state([]);
  let credentials: CredentialView[] = $state([]);
  /** The egress-group catalog (static per app build) — read-only
   * vocabulary; a recipe stores hosts, never a group. Each recipe's own
   * presence arrives in its view (`egress_presence`). */
  let groups: EgressGroupView[] = $state([]);
  let error: string | null = $state(null);
  let confirmRemove: string | null = $state(null);
  let confirmDestroy: string | null = $state(null);
  let now = $state(Date.now());

  // ---- The editor (one dialog, create + edit) ----
  let editorEl: HTMLDialogElement | undefined;
  let editing: RecipeView | null = $state(null);
  let editingIsNew = $state(false);
  /** argv fields edited as space-joined strings (split on spaces —
   * fine for every shipped recipe; quoted arguments need the CLI). */
  let entrypointText = $state("");
  let setupText = $state("");
  let dialogError: string | null = $state(null);
  /** The session the editor's snapshot was taken under (PRD ux.md 0142
   * option C): a reconnect or daemon switch makes the draft stale — it
   * stays visible, Save is disabled and Reload is offered. The app core
   * refuses a write naming any other session too. */
  let editorSession: string | null = $state(null);
  /** The app core's version verdict for the editor's session. */
  let writeCheck: RecipeWriteCheck | null = $state(null);
  const editorStale = $derived(
    editing !== null &&
      !(daemon.status.connected && daemon.status.session_id === editorSession),
  );
  // `$derived.by`: a closure sees the declared type, where the inline form
  // flow-narrows `writeCheck` to its `null` initializer.
  const canWrite = $derived.by(() => {
    const c: RecipeWriteCheck | null = writeCheck;
    return c?.allowed === true && !editorStale;
  });
  /** The session the recipe LIST was read under; the table's
   * Enabled toggle writes against it. */
  let listSession: string | null = null;
  /** How much of each egress group the draft allow-list reaches, re-read
   * from the app core on every edit of it. */
  let editPresence: EgressGroupPresenceView[] = $state([]);
  /** The rows `editPresence` describes (JSON), so a known state is not
   * re-read. Plain variable: it gates the effect, never renders. */
  let presenceKey = "";
  /** The last re-read failed: the groups are shown stale, and the read is
   * retried (`presenceRetry` ticks) until one succeeds or the rows change. */
  let presenceFailed = $state(false);
  let presenceRetry = $state(0);
  /** Per row, the wildcard warning from the app core (the text proxd's
   * startup WARN logs), and the rows (JSON) it was read for. */
  let editNotes: (string | null)[] = $state([]);
  let notesKey = $state("");
  /** The row whose wildcard warning is expanded, if any. */
  let openNote: number | null = $state(null);
  /** Whether `editNotes` was read for the rows as they are now; a badge
   * (and its open text) shows only then, so a stale note never sits on the
   * wrong row. */
  let notesFresh = $derived.by(() => {
    const e: RecipeView | null = editing;
    if (!e) return false;
    return (
      notesKey ===
      draftKey(
        $state.snapshot(e.allowed_destinations) as AllowedDestinationView[],
        e.allow_http,
      )
    );
  });
  let groupToggling = $state(false);
  let busy = $state(false);
  /** The CPU dropdown's millicore choices: 1 core, then every even
   * count up to this host's CPU count (built Rust-side, where its unit
   * tests live); fetched once on mount, like `hostPlatform`. */
  let cpuLadder: number[] = $state([]);
  void recipeCpuLadder().then((l) => (cpuLadder = l));
  /** The memory dropdown's byte choices: 1, 2, 4, 8, 12, 16, 24, 32,
   * 48, 64, … GB up to this host's memory less a reserve for the host
   * (64 GB when unreadable), built Rust-side like `cpuLadder`. */
  let memoryLadder: number[] = $state([]);
  void recipeMemoryLadder().then((l) => (memoryLadder = l));

  // ---- The launch dialog ----
  let launchEl: HTMLDialogElement | undefined;
  let launching: RecipeView | null = $state(null);
  /** role -> picked host path. */
  let launchPaths: Record<string, string> = $state({});
  /** The over-budget warning, a second modal over the launch dialog: the
   * pre-launch check's numbers and which launch button asked. */
  let overEl: HTMLDialogElement | undefined;
  let overcommit: { over: MemoryOvercommit; thenAttach: boolean } | null =
    $state(null);
  /** The app host's OS (`"linux"` / `"macos"` / `"windows"`) — the
   * platform half of the tier-aware launch skip; fetched once (it
   * cannot change under a running app). */
  let hostPlatform = $state("");
  void hostOs().then((os) => (hostPlatform = os));

  const sandboxRecipeName = $derived(
    new Map(launches.map((l) => [l.sandbox_id, l.recipe_name])),
  );
  const liveSandboxes = $derived(
    sandboxes.filter((s) => s.terminated_at === null),
  );
  /** Launch jobs still running, with their submit-time recipe names. */
  const runningLaunches = $derived(
    Object.entries(jobs.launchingRecipe)
      .map(([jobId, t]) => ({ jobId, job: jobs.byId[jobId], ...t }))
      .filter((e) => !e.job || e.job.state === "running"),
  );

  async function load() {
    error = null;
    listSession = daemon.status.connected ? (daemon.status.session_id ?? null) : null;
    try {
      [recipes, sandboxes, launches] = await Promise.all([
        recipesList(),
        sandboxesList(false),
        recipeLaunchesRecent(),
      ]);
      // The credential dropdown is editor-only; a failure there should
      // not blank the pane.
      credentials = await credentialsList().catch(() => []);
      // Egress groups are a reading aid: a failure leaves the column empty.
      if (groups.length === 0) groups = await egressGroups().catch(() => []);
    } catch (e) {
      error = describeError(e);
    }
  }

  $effect(() => {
    if (daemon.status.connected) {
      void load();
    } else {
      recipes = [];
      sandboxes = [];
      launches = [];
    }
  });

  // Relative-time clock, paced by the operator's auto-refresh setting
  // (Off = freeze the "x ago" labels until a manual reload).
  $effect(() => {
    const ms = settings.refreshMs;
    if (ms <= 0) return;
    const t = setInterval(() => (now = Date.now()), ms);
    return () => clearInterval(t);
  });

  /** Launch jobs that should auto-attach on completion (the
   * launch-and-attach flow). Plain Set: the effect below re-runs on
   * job-map changes anyway. */
  const attachAfter = new Set<string>();

  // A launch job reaching a terminal state: drop its tracking,
  // re-read the sandbox/launch lists (the new sandbox appears, or the
  // failure surfaces in the banner), and — for launch-and-attach —
  // open the terminal on the provisioned sandbox.
  $effect(() => {
    for (const [jobId, t] of Object.entries(jobs.launchingRecipe)) {
      const job = jobs.byId[jobId];
      if (!job || job.state === "running") continue;
      untrackLaunch(jobId);
      if (job.state === "failed") {
        attachAfter.delete(jobId);
        error = `launch of ${t.name} failed: ${job.error_message ?? "unknown"} (${job.error_code ?? "?"})`;
      } else if (
        attachAfter.delete(jobId) &&
        job.result?.kind === "recipe_launch"
      ) {
        const sandboxId = job.result.sandbox_id;
        const entrypoint =
          recipes.find((r) => r.id === t.recipeId)?.entrypoint ?? [];
        void attachTo(sandboxId, t.name, entrypoint);
      }
      void load();
    }
  });

  async function attachTo(sandboxId: string, title: string, argv: string[]) {
    error = null;
    try {
      await openTerminal(
        sandboxId,
        title,
        argv.length > 0 ? argv : ["/bin/sh"],
      );
      ui.active = "Terminal";
    } catch (e) {
      error = `attach failed: ${describeError(e)}`;
    }
  }

  function blankRecipe(): RecipeView {
    return {
      id: "",
      name: "",
      recipe_version: "0.1.0",
      setup_command: null,
      entrypoint: [],
      kind_requested: "native",
      limits: {
        memory_bytes: 4 * 1024 ** 3,
        cpu_millicores: 2000,
        pids_max: 1024,
        wall_time_ms: 4 * 3600_000,
      },
      // /harness is the one convention for the harness-role default (the
      // seeded recipes' Harness mount since v1.0/8.6): /workspace is the
      // project the harness works ON; /harness is the harness's own
      // home (config, caches, installed tools). Both are pre-baked guest
      // mountpoints in the AVF *and* Firecracker images (a hard
      // requirement — the rootdisk is RO, so nothing can mkdir one at
      // boot; they are also where 9p shares land on the VM tier since
      // byzantion/9.5. /scratch is the third baked path.)
      mount_spec: [
        { role: "workspace", guest_path: "/workspace", read_write: true },
        { role: "harness", guest_path: "/harness", read_write: true },
      ],
      allowed_destinations: [
        // Explicit `[443]`, not the empty list: an app-authored row means
        // "HTTPS on 443", and the empty form leans on the daemon's
        // scheme-default expansion for a value the editor already knows.
        // `defaults.rs` writes `vec![443]` for the same reason.
        { pattern: "registry.npmjs.org", ports: [443], protocols: ["https"] },
      ],
      allow_http: false,
      bandwidth_cap_bps: null,
      credential_handles: [],
      agent_brokering: false,
      // gortyn/4.3: a new recipe forwards nowhere (the editor's forward box).
      agent_forward_target: null,
      // gortyn/phase-6: a new recipe never asks a human (the editor's Signing
      // approval control, PRD ux.md W-A).
      agent_approval: "deny",
      // Output only (the core computes it); a save ignores it.
      egress_presence: [],
      endpoint_config: {
        base_url: "proxenos://broker",
        api_flavor: "anthropic",
        model_override: "proxenos/default",
      },
      lifetime: "session",
      extra_env: [],
      enabled: true,
    };
  }

  /// Turning brokering off leaves no socket to forward and no door to ask
  /// through, and the daemon refuses a recipe that names a target, or the
  /// `prompt` rung, without it — so both go with the checkbox rather than
  /// becoming a save-time error the operator cannot see the cause of.
  function onBrokeringChange() {
    if (editing && !editing.agent_brokering) {
      editing.agent_forward_target = null;
      editing.agent_approval = "deny";
    }
  }

  /// An emptied box means "this computer's own agent", which is `null`, not
  /// the empty string: the daemon reads a present-but-empty target as a
  /// malformed device id and refuses the save.
  function onForwardTargetInput(event: Event) {
    if (!editing) return;
    const typed = (event.currentTarget as HTMLInputElement).value.trim();
    editing.agent_forward_target = typed === "" ? null : typed;
  }

  function openEditor(r: RecipeView | null) {
    editingIsNew = r === null;
    editing = r ? structuredClone($state.snapshot(r)) : blankRecipe();
    editPresence = r ? r.egress_presence : [];
    // Read once on open even when presence is known: the per-row wildcard
    // notes come only from the app core's read.
    presenceKey = "";
    editNotes = [];
    notesKey = "";
    openNote = null;
    presenceFailed = false;
    entrypointText = editing.entrypoint.join(" ");
    setupText = editing.setup_command?.join(" ") ?? "";
    dialogError = null;
    adoptSession();
    editorEl?.showModal();
  }

  /** Take the CURRENT session as the editor's and ask the core whether it
   * may write on it. */
  function adoptSession() {
    const session = daemon.status.connected ? (daemon.status.session_id ?? null) : null;
    editorSession = session;
    writeCheck = null;
    if (session === null) return;
    recipeWriteCheck(session)
      .then((c) => {
        if (editorSession === session) writeCheck = c;
      })
      .catch((e) => {
        if (editorSession === session) dialogError = describeError(e);
      });
  }

  /** Reload after a connection change: an existing recipe is re-read from
   * the new session (by id, else by name) and replaces the stale draft; a
   * new, unsaved draft has no stored side to go stale, so it is kept. */
  async function reloadEditing() {
    if (!editing) return;
    if (editingIsNew) {
      adoptSession();
      return;
    }
    const id = editing.id;
    const name = editing.name;
    await load();
    const fresh =
      recipes.find((r) => r.id === id) ??
      recipes.find((r) => r.name === name && r.enabled);
    if (fresh) {
      openEditor(fresh);
    } else {
      dialogError = "This recipe is not on the connected daemon any more.";
      adoptSession();
    }
  }

  async function saveEditing() {
    if (!editing) return;
    busy = true;
    dialogError = null;
    const r = $state.snapshot(editing) as RecipeView;
    r.entrypoint = entrypointText.trim().split(/\s+/).filter(Boolean);
    const setup = setupText.trim().split(/\s+/).filter(Boolean);
    r.setup_command = setup.length > 0 ? setup : null;
    // Keep operation in lockstep with env_name for the common
    // env-inject rows; a hand-set non-inject operation rides verbatim.
    for (const c of r.credential_handles) {
      if (c.operation === "" || c.operation.startsWith("env_inject:")) {
        c.operation = `env_inject:${c.env_name}`;
      }
    }
    try {
      await recipeSave(r, editorSession ?? "");
      editorEl?.close();
      editing = null;
      await load();
    } catch (e) {
      dialogError = describeError(e);
    } finally {
      busy = false;
    }
  }

  async function toggleEnabled(r: RecipeView) {
    error = null;
    try {
      await recipeSetEnabled(r.id, !r.enabled, listSession ?? "");
      await load();
    } catch (e) {
      error = describeError(e);
    }
  }

  async function removeRecipe(r: RecipeView) {
    if (confirmRemove !== r.id) {
      confirmRemove = r.id;
      setTimeout(() => {
        if (confirmRemove === r.id) confirmRemove = null;
      }, 3000);
      return;
    }
    confirmRemove = null;
    error = null;
    try {
      await recipeRemove(r.id);
      await load();
    } catch (e) {
      error = describeError(e);
    }
  }

  function openLaunch(r: RecipeView) {
    launching = r;
    launchPaths = {};
    dialogError = null;
    launchEl?.showModal();
  }

  async function pickPath(role: string) {
    const picked = await pickFolder({ directory: true, multiple: false });
    if (typeof picked === "string") {
      launchPaths[role] = picked;
    }
  }

  function clearPath(role: string) {
    delete launchPaths[role];
  }

  const launchRoles: string[] = $derived.by(() =>
    launching
      ? Array.from(new Set(launching.mount_spec.map((m) => m.role)))
      : [],
  );
  /** The Linux micro-VM tier (byzantion/8.4b, reshaped at 9.5). There the
   * harness role is ALWAYS VM-private scratch — its provisioning writes
   * symlinks, which the tier's 9p share plane refuses — so only the
   * workspace folder can be shared, and even that is optional. Everywhere
   * else host Bind mounts are the only shape and every role needs a
   * folder. Mirrors the kernel's `launch_realization` in
   * `proxenos-kernel/src/recipe_launch.rs`. */
  const vmTier = $derived.by(
    () => hostPlatform === "linux" && launching?.kind_requested === "native_vm",
  );
  /** Roles the operator can actually pick a folder for. */
  const pickableRoles = $derived(
    vmTier ? launchRoles.filter((r) => r !== "harness") : launchRoles,
  );
  /** Off-tier the rule is all-or-nothing, mirroring `resolve_launch`; on the
   * VM tier the one pickable folder is simply optional. */
  const launchReady = $derived(
    vmTier || (launchRoles.length > 0 && launchRoles.every((r) => launchPaths[r])),
  );

  /** Check the host's memory budget first (Rust-side,
   * `memory_budget_check`); over it, warn and let the operator decide.
   * The check is advisory, so a failed check launches as before: the
   * launch reports its own errors. */
  async function submitLaunch(thenAttach: boolean) {
    if (!launching) return;
    busy = true;
    dialogError = null;
    const over = await recipeLaunchMemoryCheck(
      launching.limits.memory_bytes,
    ).catch(() => null);
    if (over) {
      busy = false;
      overcommit = { over, thenAttach };
      overEl?.showModal();
      return;
    }
    await launchNow(thenAttach);
  }

  function launchAnyway() {
    const thenAttach = overcommit?.thenAttach ?? false;
    overEl?.close();
    void launchNow(thenAttach);
  }

  /** Whole GB to one decimal: the budget and Linux totals are not round. */
  function gbText(bytes: number): string {
    return `${Math.round((bytes / 1024 ** 3) * 10) / 10} GB`;
  }

  async function launchNow(thenAttach: boolean) {
    if (!launching) return;
    busy = true;
    dialogError = null;
    // Only ever send paths for pickable roles: a harness path on the VM tier
    // is a daemon-side `bad_request`, so the surface must not offer one.
    const mounts: LaunchMountArg[] = pickableRoles
      .filter((role) => launchPaths[role])
      .map((role) => ({ role, host_path: launchPaths[role] }));
    try {
      const jobId = await recipeLaunchSubmit(launching.id, mounts);
      trackLaunch(jobId, launching.id, launching.name);
      if (thenAttach) attachAfter.add(jobId);
      launchEl?.close();
      launching = null;
    } catch (e) {
      dialogError = describeError(e);
    } finally {
      busy = false;
    }
  }

  async function destroySandbox(s: SandboxView) {
    if (confirmDestroy !== s.id) {
      confirmDestroy = s.id;
      setTimeout(() => {
        if (confirmDestroy === s.id) confirmDestroy = null;
      }, 3000);
      return;
    }
    confirmDestroy = null;
    error = null;
    try {
      await sandboxDestroy(s.id, "destroyed from the control plane");
      await load();
    } catch (e) {
      error = describeError(e);
    }
  }

  /** One draft's identity for presence: its rows and its allow_http. */
  function draftKey(
    dests: AllowedDestinationView[],
    allowHttp: boolean,
  ): string {
    return JSON.stringify([dests, allowHttp]);
  }

  // An open wildcard text closes once its row has no current note (typed
  // away, re-read pending, or gone), so it never reopens on its own.
  $effect(() => {
    if (openNote !== null && !(notesFresh && editNotes[openNote])) {
      openNote = null;
    }
  });

  // Hand edits to the rows re-read presence once typing pauses, not per
  // keystroke. Rows whose presence is already known (just opened, or just
  // returned by a group click) are not re-read.
  // A failed read is never silent: the groups show stale and the read is
  // retried every 2 s (or at the next edit) until it succeeds.
  $effect(() => {
    if (!editing) return;
    void presenceRetry;
    const dests = $state.snapshot(
      editing.allowed_destinations,
    ) as AllowedDestinationView[];
    const allowHttp = editing.allow_http;
    const key = draftKey(dests, allowHttp);
    if (key === presenceKey) {
      // Already read for these rows (a group click, or edited back).
      presenceFailed = false;
      return;
    }
    let stale = false;
    let retry: ReturnType<typeof setTimeout> | undefined;
    const t = setTimeout(() => {
      egressGroupPresence(dests, allowHttp)
        .then((p) => {
          if (!stale) {
            editPresence = p.presence;
            editNotes = p.wildcard_notes;
            notesKey = key;
            presenceKey = key;
            presenceFailed = false;
          }
        })
        .catch(() => {
          if (!stale) {
            presenceFailed = true;
            retry = setTimeout(() => presenceRetry++, 2000);
          }
        });
    }, 300);
    return () => {
      stale = true;
      clearTimeout(t);
      clearTimeout(retry);
    };
  });

  function groupCount(
    presence: EgressGroupPresenceView[] | undefined,
    g: EgressGroupView,
  ): { included: number; total: number; full: boolean; httpOnly: number } {
    const p = presence?.find((x) => x.id === g.id);
    return {
      included: p?.included ?? 0,
      total: p?.total ?? g.hosts.length,
      full: p?.full ?? false,
      httpOnly: p?.http_only ?? 0,
    };
  }

  function groupLabel(id: string): string {
    return groups.find((g) => g.id === id)?.label ?? id;
  }

  /** The labels of the groups that require `id`. */
  function requiredBy(id: string): string[] {
    return groups.filter((g) => g.requires.includes(id)).map((g) => g.label);
  }

  /** Click a group: the app core decides on these rows — a group the draft
   * does not fully reach is synced to full, a full one's own HTTPS:443 rows
   * are removed, or its typed refusal shows below. The rows are what the
   * recipe saves. */
  async function toggleGroup(g: EgressGroupView) {
    if (!editing || groupToggling) return;
    groupToggling = true;
    dialogError = null;
    const target = editing;
    const dests = $state.snapshot(
      target.allowed_destinations,
    ) as AllowedDestinationView[];
    const allowHttp = target.allow_http;
    const before = draftKey(dests, allowHttp);
    try {
      const next = await egressGroupToggle(dests, allowHttp, g.id);
      // Apply only to the draft this was computed from, unchanged since —
      // rows and allow_http alike: the editor may have closed or moved to
      // another recipe, or the draft been edited, while the call was in
      // flight.
      if (editing !== target) return;
      if (
        draftKey(
          $state.snapshot(
            target.allowed_destinations,
          ) as AllowedDestinationView[],
          target.allow_http,
        ) !== before
      ) {
        dialogError =
          "The hosts changed while the group was applied; click it again.";
        return;
      }
      presenceKey = draftKey(next.destinations, allowHttp);
      openNote = null;
      target.allowed_destinations = next.destinations;
      editPresence = next.presence;
      editNotes = next.wildcard_notes;
      notesKey = presenceKey;
      presenceFailed = false;
    } catch (e) {
      dialogError = describeError(e);
    } finally {
      groupToggling = false;
    }
  }

  /** The table's compact read: a chip for every group a launch can reach
   * (the core's `reached`), plain-HTTP-only hosts marked, never hidden. */
  function groupSummary(
    r: RecipeView,
  ): { label: string; full: boolean; http: boolean }[] {
    return groups.flatMap((g) => {
      const p = r.egress_presence.find((x) => x.id === g.id);
      if (!p?.reached) return [];
      const http = p.http_only > 0 ? ` +${p.http_only} http` : "";
      return [
        {
          label: `${g.label.split(" (")[0]} ${p.included}/${p.total}${http}`,
          full: p.full,
          http: p.http_only > 0,
        },
      ];
    });
  }

  function endpointLabel(r: RecipeView): string {
    return r.endpoint_config.base_url === "proxenos://broker"
      ? "brokered"
      : r.endpoint_config.base_url;
  }

  /** The one isolation fact the sandboxes table shows (PRD ux.md D4: the
   * Kind column is removed everywhere). Only a Linux container sandbox
   * (`native_linux`, a kind no other host produces) carries it; it states
   * what the row knows — a container-pinned recipe on a KVM host is a
   * choice, not a missing /dev/kvm. Wording ruled 2026-10-13. */
  const CONTAINER_NOTE =
    "Runs as a container on this seat: it shares the seat's kernel rather than running virtualized.";

  /** The port a protocol admits when a destination declares NO explicit
   * ports — the daemon's `default_port` (`capabilities/src/policy.rs`).
   * `tcp` is deliberately absent: it has no scheme default, so a `tcp` row
   * with an empty port list admits nothing at all. Keep in step with that
   * function if a protocol is ever added. */
  const DEFAULT_PORTS: Record<string, number> = {
    https: 443,
    http: 80,
    ssh: 22,
  };

  /** How one egress row actually reads. Explicit ports apply to every
   * protocol the row declares; an empty list means each protocol's own
   * scheme default, which is why this cannot be the hard-coded "443" it
   * used to be — that literal rendered "443" for a CLI-authored `["http"]`
   * row that means 80, and for a `["tcp"]` row that in fact admits nothing.
   * The editor only creates explicit-`[443]` HTTPS rows; existing rows from
   * any author are carried verbatim and must render honestly. */
  function describeDestination(d: AllowedDestinationView): string {
    if (d.ports.length > 0) {
      return `${d.ports.join(",")}/${d.protocols.join(",")}`;
    }
    return d.protocols
      .map((p) => `${DEFAULT_PORTS[p] ?? "no port"}/${p}`)
      .join(" ");
  }

  /** A row the SSH destinations list owns: ssh and nothing else. */
  function isSshRow(d: AllowedDestinationView): boolean {
    return d.protocols.length === 1 && d.protocols[0] === "ssh";
  }

  /** The port box: comma-separated ports; an empty box means the scheme
   * default (22), which the daemon expands. A non-number is left for the
   * core's validation to name at save. */
  function setPorts(d: AllowedDestinationView, text: string) {
    const parts = text.split(",").map((p) => p.trim()).filter(Boolean);
    d.ports = parts.map((p) => Number(p));
  }

  function credentialLabel(id: string): string {
    const c = credentials.find((c) => c.id === id);
    return c ? `${c.provider}/${c.label}` : id.slice(0, 8);
  }

  function gb(bytes: number): number {
    return bytes / 1024 ** 3;
  }

  /** Dropdown options for a numeric field: the realistic ladder plus
   * the current value (so an off-ladder recipe renders honestly). */
  function withCurrent(ladder: number[], current: number): number[] {
    return ladder.includes(current)
      ? ladder
      : [...ladder, current].sort((a, b) => a - b);
  }

  const WALL_LADDER = [
    15 * 60_000,
    3600_000,
    4 * 3600_000,
    12 * 3600_000,
    24 * 3600_000,
  ];

  function wallLabel(ms: number): string {
    if (ms < 3600_000) return `${Math.round(ms / 60_000)} min`;
    return `${ms / 3600_000} h`;
  }
</script>

<div class="pane-head">
  <h1>Sandboxes</h1>
  {#if daemon.status.connected}
    <div class="head-actions">
      <button class="btn" onclick={() => load()}>Refresh</button>
      <button class="btn primary" onclick={() => openEditor(null)}>
        New recipe
      </button>
    </div>
  {/if}
</div>

<PaneLede
  pane="Sandboxes"
  lede="Everything a sandboxed agent gets: folders, hosts, inference, credentials."
>
  <p>
    A recipe is everything needed to launch a coding agent in a
    sandbox: which folders it sees, which hosts it may reach, where its
    inference goes, and which credentials it gets handles to. Launching
    creates the sandbox, runs the recipe's setup, and injects
    everything — the agent starts contained, with nothing it wasn't
    given. The seeded <span class="mono">claude-code</span> routes
    through the broker out of the box.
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

  {#if recipes.length === 0}
    <p class="muted">
      No recipes. The daemon seeds <span class="mono">claude-code</span>
      (brokered — routes to your local models automatically) on a fresh
      state dir; removed seeds stay removed.
    </p>
  {:else}
    <table class="data recipes">
      <thead>
        <tr>
          <th>Name</th>
          <th>Version</th>
          <th>Inference</th>
          <th>Model</th>
          <th title="Named host groups the recipe's egress allow-list reaches (hosts included / in the group)">Egress</th>
          <th>Lifetime</th>
          <th>Enabled</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each recipes as r (r.id)}
          <tr class:disabled-row={!r.enabled}>
            <td class="mono">{r.name}</td>
            <td class="mono">{r.recipe_version}</td>
            <td class="mono">{endpointLabel(r)}</td>
            <td class="mono">{r.endpoint_config.model_override ?? "—"}</td>
            <td class="egress-summary">
              {#each groupSummary(r) as s (s.label)}
                <span
                  class="eg-chip"
                  class:full={s.full}
                  class:eg-chip-http={s.http}
                  title={s.http
                    ? "Some hosts are reachable only through plain-HTTP rows"
                    : undefined}>{s.label}</span
                >
              {:else}
                <span class="muted">—</span>
              {/each}
            </td>
            <td>{r.lifetime === "one_shot" ? "one-shot" : "session"}</td>
            <td>
              <input
                type="checkbox"
                checked={r.enabled}
                title={r.enabled
                  ? "Disable: not launchable, name freed"
                  : "Enable"}
                onchange={() => toggleEnabled(r)}
              />
            </td>
            <td class="row-actions">
              <button
                class="btn small primary"
                disabled={!r.enabled}
                onclick={() => openLaunch(r)}
              >
                Launch
              </button>
              <button class="btn small" onclick={() => openEditor(r)}>
                Edit
              </button>
              <button
                class="btn small"
                class:danger={confirmRemove === r.id}
                onclick={() => removeRecipe(r)}
              >
                {confirmRemove === r.id ? "Confirm remove" : "Remove"}
              </button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}

  <h2 aria-labelledby="{uid}-h1">
    <span id="{uid}-h1">Running sandboxes</span><Info
      text="Live sandboxes launched from recipes (or by hand via the CLI). A destroyed sandbox shuts down gracefully, then hard-stops after a grace period."
    />
  </h2>
  {#if runningLaunches.length === 0 && liveSandboxes.length === 0}
    <p class="muted">Nothing running. Launch a recipe above.</p>
  {:else}
    <table class="data sandboxes">
      <thead>
        <tr>
          <th>Recipe</th>
          <th>Sandbox</th>
          <th class="note-col"></th>
          <th>Created</th>
          <th>Memory</th>
          <th>CPU</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each runningLaunches as l (l.jobId)}
          <tr>
            <td class="mono">{l.name}</td>
            <td class="muted" colspan="5">
              launching — creating the sandbox and running setup (a VM
              boot plus npm install can take a minute)…
            </td>
            <td></td>
          </tr>
        {/each}
        {#each liveSandboxes as s (s.id)}
          <tr>
            <td class="mono">{sandboxRecipeName.get(s.id) ?? "—"}</td>
            <td class="mono" title={s.id}>{s.name || s.id.slice(0, 8)}</td>
            <!-- Reserved slot (no-CLS): the same width on every row. -->
            <td class="note-col">
              {#if s.kind === "native_linux"}
                <Info text={CONTAINER_NOTE} glyph="warning" />
              {/if}
            </td>
            <td>{relTime(s.created_at, now)}</td>
            <td>{gb(s.memory_bytes).toFixed(0)} GB</td>
            <td>{(s.cpu_millicores / 1000).toFixed(1)} cores</td>
            <td class="row-actions">
              <button
                class="btn small primary"
                title="Open a terminal in this sandbox (the recipe's harness, or a shell)"
                onclick={() => {
                  const recipeName = sandboxRecipeName.get(s.id);
                  const entrypoint =
                    recipes.find((r) => r.name === recipeName)?.entrypoint ??
                    [];
                  void attachTo(
                    s.id,
                    recipeName ?? (s.name || s.id.slice(0, 8)),
                    entrypoint,
                  );
                }}
              >
                Attach
              </button>
              <button
                class="btn small"
                class:danger={confirmDestroy === s.id}
                onclick={() => destroySandbox(s)}
              >
                {confirmDestroy === s.id ? "Confirm destroy" : "Destroy"}
              </button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
{/if}

<dialog bind:this={launchEl} class="editor">
  {#if launching}
    <h3>Launch <span class="mono">{launching.name}</span></h3>
    {#if vmTier}
      <p class="hint">
        This recipe runs virtualized. Sharing a
        <span class="mono">workspace</span> folder is optional — pick one and
        the sandbox edits those files in place; leave it empty and it gets
        scratch private to the sandbox that starts empty and is freed when
        the sandbox is destroyed. The harness's own home is always private
        to the sandbox here, so its tools are reinstalled per launch (a few seconds) and
        nothing of it lands on this seat.
      </p>
    {:else}
      <p class="hint">
        Pick a host folder for each mount the recipe declares. The
        sandbox sees them at the recipe's guest paths; nothing else on
        this seat is visible to it. <span class="mono">workspace</span>
        is the folder the harness works on;
        <span class="mono">harness</span> holds the harness's own home —
        config, caches, installed tools — and persists between launches.
      </p>
    {/if}
    <div class="fields">
      {#each launchRoles as role (role)}
        {@const mount = launching.mount_spec.find((m) => m.role === role)}
        <div class="mount-pick">
          <span class="mount-label">
            {role}
            <span class="muted">
              → {mount?.guest_path}
              {mount?.read_write ? "" : " (read-only)"}
            </span>
          </span>
          <div class="pick-row">
            <span class="mono picked">
              {launchPaths[role] ??
                (vmTier ? "starts empty" : "no folder chosen")}
            </span>
            <!-- Both buttons are ALWAYS rendered (no-CLS) and disabled where
                 they do not apply: a role the tier pins to scratch cannot be
                 picked, and without a Clear a VM-tier user who picks a
                 workspace folder has no way back to the scratch launch. -->
            <button
              class="btn small"
              disabled={!pickableRoles.includes(role)}
              title={pickableRoles.includes(role)
                ? "Share a host folder with the sandbox"
                : "Always private to the sandbox here"}
              onclick={() => pickPath(role)}
            >
              Choose…
            </button>
            <button
              class="btn small"
              disabled={!launchPaths[role]}
              onclick={() => clearPath(role)}
            >
              Clear
            </button>
          </div>
        </div>
      {/each}
    </div>
    {#if dialogError}
      <p class="error">{dialogError}</p>
    {/if}
    <div class="actions">
      <button class="btn" onclick={() => launchEl?.close()}>Cancel</button>
      <button
        class="btn"
        disabled={busy || !launchReady}
        onclick={() => submitLaunch(false)}
      >
        Launch
      </button>
      <button
        class="btn primary"
        disabled={busy || !launchReady}
        title="Launch, then open the harness in the Terminal pane"
        onclick={() => submitLaunch(true)}
      >
        {busy ? "Submitting…" : "Launch & attach"}
      </button>
    </div>
  {/if}
</dialog>

<!-- Out of flow (a modal over the launch dialog), so nothing on screen
     shifts when the warning appears (no-CLS). -->
<dialog
  bind:this={overEl}
  class="editor"
  onclose={() => (overcommit = null)}
>
  {#if overcommit && launching}
    {@const o = overcommit.over}
    {@const host = hostPlatform === "macos" ? "Mac" : "computer"}
    <h3>Over this {host}'s memory budget</h3>
    <p>
      Launching <span class="mono">{launching.name}</span>
      ({gbText(o.new_bytes)}) would bring running sandboxes to
      {gbText(o.total_bytes)} — over this {host}'s {gbText(o.budget_bytes)}
      budget ({gbText(o.host_bytes)} − {gbText(o.reserve_bytes)} reserve).
      {#if o.running_count === 0}
        No other sandboxes are running.
      {:else}
        {o.running_count}
        {o.running_count === 1 ? "sandbox is" : "sandboxes are"} using
        {gbText(o.running_bytes)}.
      {/if}
    </p>
    <p class="hint">
      A sandbox takes memory only as it uses it, so this can work. If the
      sandboxes fill what they were given, this {host} runs short of memory.
    </p>
    <div class="actions">
      <button class="btn" onclick={() => overEl?.close()}>Cancel</button>
      <button class="btn primary" onclick={launchAnyway}>Launch anyway</button>
    </div>
  {/if}
</dialog>

<dialog bind:this={editorEl} class="editor wide">
  {#if editing}
    <h3>{editingIsNew ? "New recipe" : `Edit ${editing.name}`}</h3>

    <h4>Identity</h4>
    <div class="grid2">
      <label>
        Name
        <input class="mono" bind:value={editing.name} placeholder="my-agent" />
      </label>
      <label>
        Version
        <input class="mono" bind:value={editing.recipe_version} />
      </label>
    </div>

    <h4>Harness</h4>
    <div class="grid2">
      <label>
        Entrypoint <span class="optional">(arguments split on spaces)</span>
        <input class="mono" bind:value={entrypointText} placeholder="claude" />
      </label>
      <label>
        Setup command <span class="optional">(optional, runs once)</span>
        <input
          class="mono"
          bind:value={setupText}
          placeholder="npm install -g @anthropic-ai/claude-code"
        />
      </label>
    </div>

    <label class="check">
      <input
        type="checkbox"
        bind:checked={editing.agent_brokering}
        onchange={onBrokeringChange}
      />
      Allow SSH-agent brokering<Info
        text="Makes the operator's agent available through the daemon's signing policy. Works on every Unix tier (container and VM) and needs a configured upstream agent."
      />
    </label>

    <!-- no-CLS (app-distribution.md; invariants.md): state never mounts or
         unmounts a control — this field is ALWAYS rendered and only
         `disabled` until brokering is on; turning brokering off clears the
         target (onBrokeringChange). Do not wrap it in an {#if}. -->
    <label>
      <span>
        Forward signing to another device <span class="optional">(optional)</span><Info
          text="Forward SSH signing to another of your devices (needs SSH-agent brokering). With this set, the sandbox's signing requests travel over your mesh to that device, which holds the keys and decides each request for itself — nothing signs here. Copy the device's full ID from its row in the Fleet pane's peer list; leave it empty to sign with this computer's own agent."
        />
      </span>
      <input
        class="mono"
        placeholder="leave empty to use this computer's own agent"
        disabled={!editing.agent_brokering}
        value={editing.agent_forward_target ?? ''}
        oninput={onForwardTargetInput}
      />
    </label>

    <!-- PRD ux.md W-A (0142, the CLI-only controls). Both ALWAYS mounted;
         an unavailable combination is disabled and explained in its (i),
         never silently rewritten. -->
    <div class="grid2 request-row">
      <label class="check">
        <input
          type="checkbox"
          checked={editing.kind_requested === "native_vm"}
          disabled={editing.kind_requested === "wasm"}
          onchange={(e) => {
            if (editing && editing.kind_requested !== "wasm")
              editing.kind_requested = e.currentTarget.checked ? "native_vm" : "native";
          }}
        />
        Require virtualized<Info
          text={editing.kind_requested === "wasm"
            ? "This recipe requests the WASM host, which was set outside this editor and is kept as stored."
            : "Requests a virtualized sandbox. When off, the seat's default applies, and it can also run virtualized. This is a request; it does not name the backend."}
        />
      </label>
      <label>
        <span>
          Signing approval<Info
            text="Ask at this seat needs SSH-agent brokering on and no forward target. The daemon still applies the signing policy; this control does not report whether this seat can ask."
          />
        </span>
        <select
          bind:value={editing.agent_approval}
          disabled={!editing.agent_brokering || editing.agent_forward_target !== null}
        >
          <option value="deny">Refuse</option>
          <option value="prompt">Ask at this seat</option>
        </select>
      </label>
    </div>

    <h4 aria-labelledby="{uid}-h-inference">
      <span id="{uid}-h-inference">Inference endpoint</span><Info
        text="Where the harness's API calls go. proxenos://broker (the default) routes through this daemon to your local models — any backend, any port, no endpoint needed; pools, aliases, and routing policy apply. A direct URL bypasses the broker (advanced; an in-sandbox harness can't reach a host-local plain-HTTP backend — see the docs)."
      />
    </h4>
    <div class="grid3">
      <label>
        Base URL
        <input
          class="mono"
          list="base-urls"
          bind:value={editing.endpoint_config.base_url}
        />
        <datalist id="base-urls">
          <option value="proxenos://broker"></option>
        </datalist>
      </label>
      <label>
        API flavor
        <select bind:value={editing.endpoint_config.api_flavor}>
          <option value="anthropic">Anthropic</option>
          <option value="openai_compatible">OpenAI-compatible</option>
        </select>
      </label>
      <label>
        Model
        <input
          class="mono"
          value={editing.endpoint_config.model_override ?? ""}
          placeholder="harness default"
          onchange={(e) => {
            if (editing)
              editing.endpoint_config.model_override =
                e.currentTarget.value.trim() || null;
          }}
        />
      </label>
    </div>

    <h4 aria-labelledby="{uid}-h-mounts">
      <span id="{uid}-h-mounts">Mounts</span><Info
        text="The only host folders the sandbox sees; the recipe stores the guest side. By convention /workspace is the project the harness works on, chosen at launch, and /harness is the harness's own home: its config, caches and installed tools. Where the harness role binds, the app keeps that home in one folder per recipe name."
      />
    </h4>
    {#each editing.mount_spec as m, i (i)}
      <div class="row-line">
        <select bind:value={m.role}>
          <option value="workspace">workspace</option>
          <option value="harness">harness</option>
        </select>
        <input class="mono grow" bind:value={m.guest_path} />
        <label class="check">
          <input type="checkbox" bind:checked={m.read_write} /> writable
        </label>
        <button
          class="btn small"
          onclick={() => editing?.mount_spec.splice(i, 1)}
        >
          ✕
        </button>
      </div>
    {/each}
    <button
      class="btn small"
      onclick={() =>
        editing?.mount_spec.push({
          role: "harness",
          guest_path: "/harness",
          read_write: true,
        })}
    >
      Add mount
    </button>

    <h4>Host groups</h4>
    <p class="hint tight">
      Curated, measured sets of the hosts a toolchain needs. The bar counts
      the group's own hosts allowed below; a group shows dark once those and
      any group it requires are all allowed. Click a group to add what is
      missing; click a dark group to remove its hosts. The recipe saves the
      hosts, never the group.
    </p>
    <!-- no-CLS: the stale line is ALWAYS rendered, hidden while fresh. -->
    <p class="hint tight stale-note" class:invisible={!presenceFailed}>
      Couldn't re-read the groups for the hosts below; retrying. The bars
      may be out of date.
    </p>
    <div class="egress-groups" class:stale={presenceFailed}>
      {#each groups as g (g.id)}
        {@const c = groupCount(editPresence, g)}
        {@const full = c.full}
        {@const needs = requiredBy(g.id)}
        <button
          class="eg-toggle"
          class:full
          class:partial={c.included > 0 && !full}
          disabled={groupToggling}
          title={full
            ? "Remove this group's hosts"
            : c.included === c.total
              ? `Add what this group requires: ${g.requires.map(groupLabel).join(", ")}`
              : "Add this group's missing hosts"}
          onclick={() => toggleGroup(g)}
        >
          <span class="eg-label">{g.label}</span>
          <span
            class="eg-meter"
            style:--fill={`${(100 * c.included) / Math.max(c.total, 1)}%`}
          ></span>
          <span class="eg-count mono">{c.included}/{c.total}</span>
        </button>
        <div class="eg-detail">
          <span>{g.why}</span>
          <span class="mono">{g.hosts.join(" · ")}</span>
          <!-- Always rendered (no-CLS): hidden, not removed, at zero. -->
          <span class="eg-http" class:eg-hidden={c.httpOnly === 0}
            >{Math.max(c.httpOnly, 1)} more reachable through plain-HTTP rows
            below (not counted; they stop working if plain HTTP is turned
            off).</span
          >
          {#if g.requires.length > 0}
            <span class="muted"
              >Also adds {g.requires.map(groupLabel).join(", ")}.</span
            >
          {/if}
          {#if needs.length > 0}
            <span class="muted">Required by {needs.join(", ")}.</span>
          {/if}
        </div>
      {/each}
    </div>

    <h4>Allowed hosts (egress)</h4>
    <p class="hint tight">
      Everything else is unreachable — DNS fails closed.
      <span class="mono">*.example.com</span> matches subdomains, never
      the apex; declare both if both are needed. HTTPS only in v1.0.
      A <span class="mono">*.</span> row also admits names you never meant
      to allow, so prefer exact hosts or a host group; click a row's
      <strong>⚠ wildcard</strong> to see what it admits.
    </p>
    {#each editing.allowed_destinations as d, i (i)}
      {@const note = notesFresh ? (editNotes[i] ?? null) : null}
      {#if !isSshRow(d)}
      <div class="row-line egress-row">
        <input
          class="mono grow"
          bind:value={d.pattern}
          placeholder="api.example.com or *.example.com"
        />
        <span class="muted small-note">{describeDestination(d)}</span>
        <!-- no-CLS: the badge is ALWAYS rendered, hidden (not removed) on a
             row with no warning; its text opens out of flow, anchored to
             the badge, so nothing below moves when it opens, changes or
             closes. The text is only ever the core's, for these rows. -->
        <button
          class="btn small wildcard"
          class:invisible={!note}
          disabled={!note}
          title={note ?? ""}
          aria-expanded={openNote === i && note !== null}
          onclick={() => (openNote = openNote === i ? null : i)}
        >
          ⚠ wildcard
        </button>
        {#if openNote === i && note}
          <!-- Spans the row, never wider than the dialog. -->
          <span class="wildcard-pop" role="note">{note}</span>
        {/if}
        <button
          class="btn small"
          onclick={() => {
            openNote = null;
            editing?.allowed_destinations.splice(i, 1);
          }}
        >
          ✕
        </button>
      </div>
      {/if}
    {/each}
    <button
      class="btn small"
      onclick={() =>
        editing?.allowed_destinations.push({
          pattern: "",
          ports: [443],
          protocols: ["https"],
        })}
    >
      Add host
    </button>

    <!-- PRD ux.md W-A: the ssh rows the CLI could always write, edited
         here as host + port. Only pure-ssh rows live in this list; HTTPS
         and mixed rows stay in the hosts list above, verbatim. -->
    <h4 aria-labelledby="{uid}-h-ssh">
      <span id="{uid}-h-ssh">SSH destinations</span><Info
        text="Hosts the sandbox may reach over SSH, each with its port. A fleet seat is written as its device ID followed by .mesh."
      />
    </h4>
    {#each editing.allowed_destinations as d, i (i)}
      {#if isSshRow(d)}
        <div class="row-line">
          <input
            class="mono grow host-input"
            bind:value={d.pattern}
            placeholder="git.example.com"
            aria-label="SSH host"
          />
          <input
            class="mono port-input"
            value={d.ports.join(",")}
            placeholder="22"
            aria-label="SSH port"
            onchange={(e) => setPorts(d, e.currentTarget.value)}
          />
          <button
            class="btn small"
            onclick={() => {
              openNote = null;
              editing?.allowed_destinations.splice(i, 1);
            }}
          >
            Remove
          </button>
        </div>
      {/if}
    {/each}
    <button
      class="btn small"
      onclick={() =>
        editing?.allowed_destinations.push({
          pattern: "",
          ports: [22],
          protocols: ["ssh"],
        })}
    >
      Add destination
    </button>

    <h4 aria-labelledby="{uid}-h-credentials">
      <span id="{uid}-h-credentials">Credentials</span><Info
        text="Each entry injects a brokered secret as an env var at launch — the recipe stores the credential's id, never the bytes. Enroll credentials on the Credentials pane first."
      />
    </h4>
    {#each editing.credential_handles as c, i (i)}
      <div class="row-line">
        <select class="grow" bind:value={c.credential_id}>
          <option value="">— pick a credential —</option>
          {#each credentials.filter((cr) => !cr.revoked) as cr (cr.id)}
            <option value={cr.id}>{cr.provider}/{cr.label}</option>
          {/each}
        </select>
        <input
          class="mono grow"
          bind:value={c.env_name}
          placeholder="ANTHROPIC_API_KEY"
        />
        <button
          class="btn small"
          onclick={() => editing?.credential_handles.splice(i, 1)}
        >
          ✕
        </button>
      </div>
    {/each}
    <button
      class="btn small"
      onclick={() =>
        editing?.credential_handles.push({
          credential_id: "",
          operation: "",
          env_name: "",
        })}
    >
      Add credential
    </button>

    <h4>Resources</h4>
    <div class="grid3">
      <label>
        Memory
        <select bind:value={editing.limits.memory_bytes}>
          {#each withCurrent(memoryLadder, editing.limits.memory_bytes) as b (b)}
            <option value={b}>{gb(b)} GB</option>
          {/each}
        </select>
      </label>
      <label>
        CPU
        <select bind:value={editing.limits.cpu_millicores}>
          {#each withCurrent(cpuLadder, editing.limits.cpu_millicores) as c (c)}
            <option value={c}>{c / 1000} core{c === 1000 ? "" : "s"}</option>
          {/each}
        </select>
      </label>
      <label>
        Max runtime
        <select bind:value={editing.limits.wall_time_ms}>
          {#each withCurrent(WALL_LADDER, editing.limits.wall_time_ms) as w (w)}
            <option value={w}>{wallLabel(w)}</option>
          {/each}
        </select>
      </label>
      <label>
        Lifetime
        <select
          bind:value={editing.lifetime}
          title="session: the sandbox lives with your connection · one-shot: independent task"
        >
          <option value="session">session</option>
          <option value="one_shot">one-shot</option>
        </select>
      </label>
    </div>

    <h4>Extra environment</h4>
    {#each editing.extra_env as e, i (i)}
      <div class="row-line">
        <input class="mono" bind:value={e.name} placeholder="NAME" />
        <input class="mono grow" bind:value={e.value} placeholder="value" />
        <button
          class="btn small"
          onclick={() => editing?.extra_env.splice(i, 1)}
        >
          ✕
        </button>
      </div>
    {/each}
    <button
      class="btn small"
      onclick={() => editing?.extra_env.push({ name: "", value: "" })}
    >
      Add variable
    </button>

    {#if dialogError}
      <p class="error">{dialogError}</p>
    {/if}
    <!-- Reserved (no-CLS): both versions, then what blocks a write or what
         a save does. Two lines always, whichever state it is in. -->
    <div class="write-slot">
      <p class="versions">
        App {writeCheck?.app_version ?? "…"} · daemon {writeCheck
          ? (writeCheck.daemon_version ?? "unknown")
          : "…"}{#if editorStale}.
          <span class="write-refused">Connection changed. Reload this recipe before saving.</span>
          <button class="btn small" onclick={() => reloadEditing()}>Reload</button>
        {:else if writeCheck && !writeCheck.allowed}.
          <span class="write-refused">{writeCheck.line}</span>
        {/if}
      </p>
      <p class="hint tight">
        {editingIsNew
          ? "Registering gives this recipe its id."
          : "Saving re-registers this recipe under a new id. Anything changed from the CLI since you opened this is replaced by what you see here."}
      </p>
    </div>
    <div class="actions">
      <button class="btn" onclick={() => editorEl?.close()}>Cancel</button>
      <button
        class="btn primary"
        disabled={busy || !canWrite || !editing.name.trim() || !entrypointText.trim()}
        onclick={() => saveEditing()}
      >
        {busy ? "Saving…" : editingIsNew ? "Register" : "Save"}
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

  .head-actions {
    display: flex;
    gap: 8px;
  }

  .hint {
    max-width: 760px;
    color: var(--fg-muted);
    font-size: 13px;
    margin: 2px 0 12px;
  }

  .hint.tight {
    margin: 0 0 8px;
    font-size: 12px;
  }

  .note-col {
    width: 22px;
    padding-right: 6px;
  }

  .recipes,
  .sandboxes {
    max-width: 1000px;
  }

  .disabled-row td {
    opacity: 0.55;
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

  .editor {
    max-width: 480px;
    padding: 20px 24px;
    border: 1px solid var(--border);
    border-radius: 10px;
  }

  .editor.wide {
    max-width: 660px;
    width: 90vw;
  }

  .editor::backdrop {
    background: var(--backdrop);
  }

  .editor h3 {
    margin: 0 0 10px;
    font-size: 15px;
  }

  .editor h4 {
    margin: 16px 0 4px;
    font-size: 13px;
    color: var(--fg-muted);
    text-transform: uppercase;
    letter-spacing: 0.4px;
  }

  .fields {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .grid2,
  .grid3 {
    display: grid;
    gap: 10px;
  }

  .grid2 {
    grid-template-columns: 1fr 1fr;
  }

  .grid3 {
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
  }

  .editor label {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12px;
    color: var(--fg-muted);
  }

  .editor label.check {
    flex-direction: row;
    align-items: center;
    gap: 5px;
    white-space: nowrap;
  }

  .optional {
    font-weight: 400;
  }

  .editor input,
  .editor select {
    font: inherit;
    font-size: 13px;
    padding: 4px 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
  }

  .egress-groups {
    display: grid;
    grid-template-columns: 15rem 1fr;
    gap: 6px 10px;
    margin-bottom: 8px;
    align-items: start;
  }

  .eg-toggle {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 3px 6px;
    padding: 5px 8px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg);
    color: var(--fg);
    text-align: left;
    cursor: pointer;
    font-size: 12px;
  }

  .eg-toggle.full {
    background: var(--brand);
    border-color: var(--brand-text);
    color: var(--on-brand);
  }

  .eg-toggle.partial {
    border-color: var(--brand-dim);
  }

  .eg-toggle:disabled {
    cursor: not-allowed;
    opacity: 0.75;
  }

  .eg-label {
    grid-column: 1 / -1;
  }

  .eg-meter {
    align-self: center;
    height: 4px;
    border-radius: 2px;
    background: linear-gradient(
      to right,
      var(--brand) var(--fill),
      var(--border) var(--fill)
    );
  }

  .eg-toggle.full .eg-meter {
    background: var(--on-brand);
  }

  .eg-count {
    font-size: 11px;
  }

  .eg-detail {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 11px;
    color: var(--fg-muted);
  }

  .eg-http {
    color: var(--warn);
  }

  .eg-hidden {
    visibility: hidden;
  }

  .egress-summary {
    font-size: 11px;
  }

  .eg-chip {
    display: inline-block;
    margin: 1px 4px 1px 0;
    padding: 0 5px;
    border: 1px solid var(--brand-dim);
    border-radius: 3px;
    white-space: nowrap;
  }

  .eg-chip-http {
    border-color: var(--warn);
  }

  .eg-chip.full {
    background: var(--brand);
    border-color: var(--brand-text);
    color: var(--on-brand);
  }

  .row-line {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-bottom: 6px;
  }

  .grow {
    flex: 1;
  }

  .small-note {
    font-size: 11px;
    white-space: nowrap;
  }

  .wildcard {
    white-space: nowrap;
  }

  .invisible {
    visibility: hidden;
  }

  .stale-note {
    color: var(--warn);
  }

  .egress-groups.stale {
    opacity: 0.45;
  }

  .egress-row {
    position: relative;
  }

  .wildcard-pop {
    position: absolute;
    top: calc(100% + 4px);
    left: 0;
    right: 0;
    z-index: 10;
    padding: 8px 10px;
    font-size: 12px;
    white-space: normal;
    color: var(--warn);
    background: var(--bg);
    border: 1px solid var(--warn);
    border-radius: 6px;
    box-shadow: 0 4px 12px var(--shadow);
  }

  .mount-pick {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .mount-label {
    font-size: 12px;
    color: var(--fg);
    font-weight: 600;
  }

  .pick-row {
    display: flex;
    gap: 8px;
    align-items: center;
  }

  .picked {
    flex: 1;
    font-size: 12px;
    color: var(--fg-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .request-row {
    margin: 8px 0 0;
    align-items: end;
  }

  .port-input {
    width: 6rem;
  }

  .write-slot {
    margin: 14px 0 0;
    min-height: 3.6em;
  }

  .versions {
    margin: 0 0 2px;
    font-size: 12px;
    color: var(--fg-muted);
  }

  .write-refused {
    color: var(--warn);
  }

  .editor .actions {
    margin: 18px 0 0;
    justify-content: flex-end;
  }
</style>
