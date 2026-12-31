<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The recipes pane (v1.0/8.5): list/edit/disable over the recipe
     RPCs, async launch via the 8.2 submit door (job-changed events
     drive progress), and the sandbox status section joined through
     the recipe.launched audit stream. Edit/disable is ONE in-place
     update (tag 104, release-readiness T13) that keeps the recipe's id, a
     compare-and-swap on the revision the editor loaded; the form is
     validated into a domain value BEFORE any mutation, Rust-side. -->
<script lang="ts">
  // Per-instance ids for the aria-labelledby pairs below (headings named
  // by their text alone, so an (i) inside never joins the name).
  const uid = $props.id();
  import { onDestroy, untrack } from "svelte";
  import CopyButton from "../CopyButton.svelte";
  import Info from "../Info.svelte";
  import PrefsFault from "../PrefsFault.svelte";
  import {
    entrypointOf,
    noWorkspaceLine,
    startingLine,
    unknownRoleRefusal,
    unknownScratchNotes,
  } from "../launchPlan";
  import Icon from "../icons/Icon.svelte";
  import { tick } from "svelte";
  import { errors } from "../launchErrors.svelte";
  import { NewestRead } from "../newestRead";
  import PaneLede from "../PaneLede.svelte";
  import { open as pickFolder } from "@tauri-apps/plugin-dialog";
  import { attach } from "../attach.svelte";
  import { connect, daemon } from "../daemon.svelte";
  import { launchesEnded, launchRows, newestFirst } from "../jobs.svelte";
  import {
    checkAndLaunch,
    launch,
    showTerminal,
    type LaunchOutcome,
    type LaunchPress,
  } from "../launch";
  import { changeRecipe, recipeChange } from "../recipeChange.svelte";
  import { settings } from "../settings.svelte";
  import {
    credentialsList,
    describeError,
    egressGroupPresence,
    egressGroupToggle,
    egressGroups,
    hostOs,
    prefsGet,
    prefsSetWorkspace,
    recipeCpuLadder,
    recipeLaunchPlan,
    recipeLaunchesRecent,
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
    type EgressGroupToggleView,
    type EgressGroupView,
    type LaunchPlanView,
    type MemoryOvercommit,
    type RecipeLaunchEvent,
    type RecipeView,
    type RecipeWriteCheck,
    type RowMembershipView,
    type SandboxView,
  } from "../ipc";
  import { relTime } from "../format";
  import { offersPrivateBox, setPrivateOptIn } from "../privateOptIn";
  import { argvField, clearedField, recipeToSave, type ArgvField } from "../recipeDraft";
  import { builtInLine } from "../setup";
  import { instructionsDraft, instructionsProblem, instructionsToSave } from "../agentInstructions";
  import AgentInstructionsPart from "../AgentInstructionsPart.svelte";
  import InstructionsMark from "../InstructionsMark.svelte";
  import { launchInstructions, instructionsRead } from "../launchInstructions.svelte";

  let recipes: RecipeView[] = $state([]);
  /** Whether an empty list means that there is nothing: no read of the lists
   * runs, and the last one ended well. */
  let listsRead = $state(false);
  const reads = new NewestRead();
  /** The person has left this page. What still runs here may read on, but the
   * error line is the next page's: the person can have come back to a new one. */
  let left = false;
  let sandboxes: SandboxView[] = $state([]);
  /** The first read of the lists has ended. Until then a sandbox that is not
   * among `sandboxes` may still be there. */
  let listed = $state(false);
  let launches: RecipeLaunchEvent[] = $state([]);
  let credentials: CredentialView[] = $state([]);
  /** The egress-group catalog (static per app build) — read-only
   * vocabulary; a recipe stores hosts, never a group. Each recipe's own
   * presence arrives in its view (`egress_presence`). */
  let groups: EgressGroupView[] = $state([]);
  /** The remove sheet's recipe, and the harness home it names (D6, the
   * operator's 2026-10-13 ruling: the ruled sentence plus the path). */
  let removeEl: HTMLDialogElement | undefined;
  let removing: RecipeView | null = $state(null);
  let removeHome: string | null = $state(null);
  let confirmDestroy: string | null = $state(null);
  let now = $state(Date.now());

  // ---- The editor (one dialog, create + edit) ----
  let editorEl: HTMLDialogElement | undefined;
  let editing: RecipeView | null = $state(null);
  let editingIsNew = $state(false);
  /** The two commands, each in a one-line field (recipeDraft.ts). */
  let entrypoint = $state(argvField([]));
  let setup = $state(argvField([]));
  /** The connected daemon's default agent instructions; `null` = it is older
   * than they are. */
  let defaultInstructions: string | null = $state(null);
  let instructions = $state(instructionsDraft(null));
  let instructionsOpen = $state(false);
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
  let listSession: string | null = $state(null);
  /** Whether the lists on screen are the connected session's. A new recipe waits
   * for that: before it, the default agent instructions are nobody's or those of
   * the daemon before this one. */
  const listCurrent = $derived(
    listSession !== null && daemon.status.connected && listSession === daemon.status.session_id,
  );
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
  /** Per row, its catalog membership from the SAME core read as
   * `editNotes` (D6): tags and the summary only ever describe one draft. */
  let editMembership: RowMembershipView[] = $state([]);
  /** Per host text, whether the Private address box is offered (not on
   * `.mesh`). Keyed by the text it was read for, not by row: an edit
   * elsewhere never makes a box blink, and a host with no read yet (just
   * opened, just typed, or a failed read) is not offered one, so a `.mesh`
   * row never is. */
  let editPrivateApplies: Map<string, boolean> = $state(new Map());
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
  /** A recipe is being changed (recipeChange.svelte.ts). What must wait for it
   * is `aria-disabled`, not `disabled`: a button that is disabled loses the
   * keyboard focus, and cannot take it back when a dialog closes. */
  const busy = $derived(recipeChange.running);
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
  /** Its own, not the editor's: a save can still run when it is open. */
  let launchBusy = $state(false);
  let launchError: string | null = $state(null);
  /** The app core's plan for `launching` (PRD ux.md D6): each role's
   * realization, the app-supplied harness home or why there is none, and
   * the remembered workspace. `null` while it is read. */
  let plan: LaunchPlanView | null = $state(null);
  /** The one picker's folder: the workspace. */
  let workspacePath: string | null = $state(null);
  /** The operator pressed Clear in this dialog: only that forgets the
   * remembered folder (a remembered folder that is merely missing today is
   * kept, #632 F1 + pre-check). */
  let workspaceCleared = $state(false);
  /** Why the app-local preferences could not be read, if they could not
   * (the folder is then not remembered until Start fresh). */
  let prefsUnreadable: string | null = $state(null);
  /** Bumped when the dialog opens and when it closes, so what an earlier one
   * asked for (its plan, a folder, a launch) does nothing to a later one. */
  let planSeq = 0;
  /** The over-budget warning, a second modal over the launch dialog: the
   * pre-launch check's numbers and the press of the button that asked. */
  let overEl: HTMLDialogElement | undefined;
  let overcommit: { over: MemoryOvercommit; press: LaunchPress } | null =
    $state.raw(null);
  /** The app host's OS (`"linux"` / `"macos"` / `"windows"`) — the
   * platform half of the tier-aware launch skip; fetched once (it
   * cannot change under a running app). */
  let hostPlatform = $state("");
  void hostOs().then((os) => (hostPlatform = os));

  const sandboxRecipeName = $derived(
    new Map(launches.map((l) => [l.sandbox_id, l.recipe_name])),
  );
  const sandboxRecipeId = $derived(
    new Map(launches.map((l) => [l.sandbox_id, l.recipe_id])),
  );
  const liveSandboxes = $derived(sandboxes.filter((s) => s.terminated_at === null));
  /** The launches that run, and those that failed. */
  const launchList = $derived(launchRows());
  const runningRows = $derived(newestFirst(launchList, liveSandboxes));
  const anyLaunchRuns = $derived(launchList.some((l) => l.reason === null));

  /** Re-read the list; `true` when the recipes now on screen came from the
   * session `listSession` names. A failed read leaves the previous list AND
   * its session, so nothing older is ever written against a newer session. It
   * leaves the page's other errors alone: a launch's end reads the list too. */
  function load(): Promise<boolean> {
    return reads.run(async (isNewest) => {
      const session = daemon.status.connected ? (daemon.status.session_id ?? null) : null;
      listsRead = false;
      try {
        const [list, running, launched, found] = await Promise.all([
          recipesList(),
          sandboxesList(false),
          recipeLaunchesRecent(),
          // Editor-only: a failure here should not blank the pane. Read with the
          // lists, so that no editor opens with another daemon's.
          credentialsList().catch(() => []),
        ]);
        if (!isNewest()) return false;
        recipes = list.recipes;
        defaultInstructions = list.default_agent_instructions;
        sandboxes = running;
        launches = launched;
        credentials = found;
        instructionsRead(launched, list.recipes.map((r) => r.id));
        listSession = session;
        listsRead = true;
        listed = true;
        if (!left) errors.read = null;
        // Egress groups are a reading aid: a failure leaves the column empty.
        if (groups.length === 0) groups = await egressGroups().catch(() => []);
        return true;
      } catch (e) {
        if (!isNewest()) return false;
        if (!left) errors.read = describeError(e);
        listed = true;
        return false;
      }
    });
  }

  $effect(() => {
    const session = daemon.status.connected ? (daemon.status.session_id ?? null) : null;
    // With a session, the read below overtakes what still runs.
    if (session === null) reads.drop();
    // Another daemon's rows, or nobody's: no control on the page may act on them.
    // "Connect" can go from one daemon to the next without a disconnect.
    if (session === null || session !== untrack(() => listSession)) {
      recipes = [];
      listsRead = false;
      sandboxes = [];
      launches = [];
      listed = false;
      listSession = null;
    }
    if (session !== null) void load();
  });

  // Relative-time clock, paced by the operator's auto-refresh setting
  // (Off = freeze the "x ago" labels until a manual reload).
  $effect(() => {
    const ms = settings.refreshMs;
    if (ms <= 0) return;
    const t = setInterval(() => (now = Date.now()), ms);
    return () => clearInterval(t);
  });

  /** The running launches' clock: a second a step, only while one runs. */
  let launchClock = $state(Date.now());
  $effect(() => {
    if (!anyLaunchRuns) return;
    launchClock = Date.now();
    const t = setInterval(() => (launchClock = Date.now()), 1000);
    return () => clearInterval(t);
  });

  /** The area of the running sandboxes. It shows the row in question when a
   * launch begins, when one fails, and when the terminal that a launch was to
   * open does not open. Not after Attach in a row: the person looks at that
   * row. */
  let runningEl: HTMLElement | undefined = $state();
  /** Brings the row of a launch or a sandbox into the area, below its heading
   * row. A row in sight moves nothing, and the page itself never scrolls, as it
   * would with `scrollIntoView`. */
  async function showRow(id: string) {
    await tick();
    const head = runningEl?.querySelector("th");
    const row = runningEl?.querySelector(`[data-row="${CSS.escape(id)}"]`);
    if (!runningEl || !head || !row) return;
    const { top, bottom } = row.getBoundingClientRect();
    const edge = runningEl.getBoundingClientRect().top + runningEl.clientHeight;
    const above = top - head.getBoundingClientRect().bottom;
    // A row higher than the area shows its top.
    if (above < 0) runningEl.scrollTop += above;
    else if (bottom > edge) runningEl.scrollTop += Math.min(above, bottom - edge);
  }
  let newestLaunch = 0;
  $effect(() => {
    const newest = launchList.at(0);
    if (!newest || newest.startedAt <= newestLaunch) return;
    newestLaunch = newest.startedAt;
    void showRow(newest.jobId);
  });
  const hasSetup = (id: string | null) =>
    (recipes.find((r) => r.id === id)?.setup_command ?? []).length > 0;

  /** Asked of the document: what a terminal waits for can outlast this page,
   * and the person may have come back to a new one. */
  const dialogOpen = () => document.querySelector("dialog[open]") !== null;

  /** The person has just come to the page: the effect below has not run yet. */
  let returning = true;

  // A launch job reaching a terminal state, also while another page was open:
  // drop its tracking, re-read the sandbox/launch lists (the new sandbox
  // appears, or the launch's row says why it failed), and — for
  // launch-and-attach — open the terminal on the provisioned sandbox.
  $effect(() => {
    const ended = launchesEnded({
      returning,
      dialogOpen: dialogOpen(),
      terminalOpen: attach.sessions.some((s) => s.status === "open"),
    });
    returning = false;
    if (ended.failed) void showRow(ended.failed);
    const terminal = ended.attach;
    if (terminal) {
      void showTerminal(terminal, { dialogOpen, reload: load }).then((opened) => {
        if (!opened) void showRow(terminal.sandboxId);
      });
    }
    if (ended.any) void load();
  });

  function blankRecipe(): RecipeView {
    return {
      id: "",
      content_hash: "",
      name: "",
      recipe_version: "0.1.0",
      setup_command: null,
      entrypoint: [],
      kind_requested: "native_vm",
      limits: {
        memory_bytes: 4 * 1024 ** 3,
        cpu_millicores: 2000,
        pids_max: 4096,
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
      // A new recipe has no agent instructions.
      agent_instructions: null,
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

  // The box behind "Agent instructions not installed" asks for a recipe's
  // section, also from the Terminal page. It waits for this page's first read of
  // the lists and for a change that still runs (recipeChange.svelte.ts), and for
  // nothing else: an editor that opens much later would surprise the person.
  $effect(() => {
    const id = launchInstructions.toEdit;
    const connected = daemon.status.connected;
    if (id === null || recipeChange.running || (connected && !listed)) return;
    launchInstructions.toEdit = null;
    const asked = connected && recipes.find((r) => r.id === id);
    if (asked) untrack(() => openEditor(asked, true));
  });
  onDestroy(() => {
    left = true;
    launchInstructions.toEdit = null;
  });

  function openEditor(r: RecipeView | null, atInstructions = false) {
    if (busy) return;
    editingIsNew = r === null;
    editing = r ? structuredClone($state.snapshot(r)) : blankRecipe();
    editPresence = r ? r.egress_presence : [];
    // Read once on open even when presence is known: the per-row wildcard
    // notes come only from the app core's read.
    presenceKey = "";
    editNotes = [];
    editMembership = [];
    editPrivateApplies = new Map();
    notesKey = "";
    openNote = null;
    presenceFailed = false;
    entrypoint = argvField(editing.entrypoint);
    setup = argvField(editing.setup_command ?? []);
    instructions = instructionsDraft(editing.agent_instructions);
    instructionsOpen = atInstructions;
    dialogError = null;
    adoptSession();
    // Reload re-opens over the open dialog; showModal on an open modal throws
    // on older WebKit.
    if (!editorEl?.open) editorEl?.showModal();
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
   * new, unsaved draft has no stored side to go stale, so it is kept. The
   * lists are read for it too: its section shows the daemon's own text. */
  async function reloadEditing() {
    const draft = editing;
    if (!draft || busy) return;
    const isNew = editingIsNew;
    const id = draft.id;
    const name = draft.name;
    errors.page = null;
    const read = await load();
    // The person has closed the editor meanwhile, or opened another.
    if (editing !== draft || !editorEl?.open) return;
    // Without a good re-read the draft is still the OLD session's: adopting the
    // new one over it would bless exactly the stale snapshot this guards.
    if (!read || !listCurrent) {
      dialogError = isNew
        ? "The lists could not be read from the connected daemon. Try Reload again."
        : "This recipe could not be re-read from the connected daemon. Try Reload again.";
      return;
    }
    if (isNew) {
      dialogError = null;
      adoptSession();
      return;
    }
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

  /** The person can close the editor while the save runs: its error then stands
   * on the page. */
  async function saveEditing() {
    const draft = editing;
    if (!draft || !canWrite) return;
    const problem = defaultInstructions === null ? null : instructionsProblem(instructions);
    if (problem) {
      instructionsOpen = true;
      dialogError = `Agent instructions: ${problem}`;
      return;
    }
    dialogError = null;
    errors.page = null;
    const before = $state.snapshot(draft) as RecipeView;
    const r = {
      ...recipeToSave(before, $state.snapshot(entrypoint), $state.snapshot(setup)),
      agent_instructions: instructionsToSave($state.snapshot(instructions), before.agent_instructions, defaultInstructions),
    };
    try {
      await recipeSave(r, editorSession ?? "");
      editorEl?.close();
      editing = null;
      await load();
    } catch (e) {
      if (editorEl?.open) {
        dialogError = describeError(e);
        // The daemon's own check names the field.
        if (dialogError.includes("agent_instructions")) instructionsOpen = true;
      } else {
        errors.page = `${r.name} was not saved: ${describeError(e)}`;
      }
    }
  }

  async function toggleEnabled(r: RecipeView) {
    errors.page = null;
    try {
      await recipeSetEnabled(r.id, !r.enabled, listSession ?? "");
      await load();
    } catch (e) {
      errors.page = describeError(e);
    }
  }

  /** Open the remove sheet; the harness home it names comes from the same
   * core plan the launch dialog reads (a read, nothing is created). */
  function removeRecipe(r: RecipeView) {
    if (busy) return;
    removing = r;
    removeHome = null;
    removeEl?.showModal();
    recipeLaunchPlan(r.id)
      .then((p) => {
        if (removing?.id === r.id) removeHome = p.kept_home;
      })
      .catch(() => {});
  }

  async function confirmRemoveRecipe() {
    const r = removing;
    if (!r) return;
    removeEl?.close();
    errors.page = null;
    try {
      await recipeRemove(r.id);
      await load();
      // Retention per the data inventory: removal through the app forgets
      // the remembered workspace. The memory is keyed by the recipe's id
      // (release-readiness T13), which a removal ends for good. The harness
      // home itself is kept.
      await prefsSetWorkspace(r.id, null).catch((e) => {
        errors.page = `the remembered workspace was not cleared: ${describeError(e)}`;
      });
    } catch (e) {
      errors.page = describeError(e);
    }
  }

  function openLaunch(r: RecipeView) {
    if (busy) return;
    launching = r;
    plan = null;
    workspacePath = null;
    workspaceCleared = false;
    prefsUnreadable = null;
    launchError = null;
    launchBusy = false;
    const seq = ++planSeq;
    launchEl?.showModal();
    recipeLaunchPlan(r.id)
      .then((p) => {
        if (seq !== planSeq) return;
        plan = p;
        workspacePath = p.remembered_workspace;
      })
      .catch((e) => {
        if (seq === planSeq) launchError = describeError(e);
      });
    prefsGet()
      .then((p) => {
        if (seq === planSeq) prefsUnreadable = p.unreadable;
      })
      .catch((e) => {
        if (seq === planSeq) prefsUnreadable = describeError(e);
      });
  }

  /** The launch dialog closes, by a button, by Escape or because its launch
   * began. What it still waits for comes too late from here on. */
  function closeLaunch() {
    planSeq++;
    launching = null;
    launchBusy = false;
    overEl?.close();
    launchEl?.close();
  }

  async function pickWorkspace() {
    const seq = planSeq;
    const picked = await pickFolder({ directory: true, multiple: false });
    if (typeof picked === "string" && seq === planSeq) workspacePath = picked;
  }

  // `$derived.by`: closures see the declared `LaunchPlanView | null`.
  const workspaceRole = $derived.by(() => {
    const p: LaunchPlanView | null = plan;
    return p?.roles.find((r) => r.pickable) ?? null;
  });
  const harnessRole = $derived.by(() => {
    const p: LaunchPlanView | null = plan;
    return p?.roles.find((r) => r.role === "harness") ?? null;
  });
  /** The reserved path line (D6): a refused harness home, else the empty
   * picker's line. */
  const pathLine = $derived.by(() => {
    const p: LaunchPlanView | null = plan;
    if (!p) return "";
    const unknown = unknownRoleRefusal(p.roles);
    if (unknown) return unknown;
    if (!workspaceRole || workspacePath) return "";
    return noWorkspaceLine(p, workspaceRole.required, workspaceCleared);
  });
  /** A remembered folder that is not filled in can be cleared too, or its line
   * would come back at every launch. */
  const clearable = $derived.by(() => {
    const p: LaunchPlanView | null = plan;
    if (workspacePath) return true;
    return !workspaceCleared && !!p && (p.remembered_missing || p.remembered_link);
  });
  /** Whether the launch has the folders it needs. An optional workspace that is
   * not chosen has a line at most, and does not hold the launch. */
  const launchReady = $derived.by(() => {
    const p: LaunchPlanView | null = plan;
    if (!p || unknownRoleRefusal(p.roles)) return false;
    return !workspaceRole?.required || workspacePath !== null;
  });
  /** A live sandbox of the same recipe (by its id, which keys the harness
   * folder), from the launch history and the sandbox list already loaded;
   * only where the home is shared. A missing observation is not a claim
   * that the folder is free. */
  const sharingSandbox = $derived.by(() => {
    if (!launching || !harnessRole?.managed) return null;
    const id = launching.id;
    return liveSandboxes.find((s) => sandboxRecipeId.get(s.id) === id) ?? null;
  });
  /** The dialog title's (i): only the roles this recipe actually realizes. */
  const launchInfo = $derived.by(() => {
    const p: LaunchPlanView | null = plan;
    if (!p) return "";
    const parts: string[] = [];
    const ws = workspaceRole;
    const h = harnessRole;
    if (ws) {
      parts.push(
        ws.temporary
          ? `A chosen folder is shared at ${ws.guest_path}; without one the sandbox gets an empty folder there, lost when it ends.`
          : `The chosen folder is shared at ${ws.guest_path}.`,
      );
    }
    if (h?.managed && p.harness_home) {
      parts.push(
        `The harness home is also shared, at ${h.guest_path}. Its tools, caches and logins are kept at ${p.harness_home} between launches; the CLI can launch with a different one.`,
      );
    } else if (h?.image) {
      parts.push(
        `The harness home at ${h.guest_path} is this recipe's harness image: its tools, caches and logins are kept between launches in one file Proxenos manages. A host harness folder is refused.`,
      );
    } else if (h?.temporary) {
      parts.push(
        "For this recipe, the harness home is temporary inside the sandbox. A host harness folder is refused; installed tools and logins are not kept between launches.",
      );
    }
    parts.push(...unknownScratchNotes(p.roles));
    return parts.join(" ");
  });

  /** Over the host's memory budget the launch waits: warn, and let the
   * operator decide. */
  async function submitLaunch(thenAttach: boolean) {
    if (!launching) return;
    const seq = planSeq;
    // The workspace is the only folder sent: the app core supplies the
    // harness home itself, and refuses one sent from here.
    const ws = workspaceRole;
    const press: LaunchPress = {
      recipe: $state.snapshot(launching) as RecipeView,
      mounts: ws && workspacePath ? [{ role: ws.role, host_path: workspacePath }] : [],
      // Remember the folder this launch used; forget it only after an
      // explicit Clear (a cleared folder is never re-proposed, #632 F1),
      // never because a remembered folder is missing today.
      remember: ws && (workspacePath !== null || workspaceCleared) ? workspacePath : undefined,
      thenAttach,
      // Escape closes the dialog before the event that calls closeLaunch.
      open: () => seq === planSeq && launchEl?.open === true,
    };
    await follow(press, checkAndLaunch);
  }

  async function launchAnyway() {
    const press = overcommit?.press;
    overEl?.close();
    if (press) await follow(press, launch);
  }

  /** Shows in the dialog what became of a press of its button. */
  async function follow(
    press: LaunchPress,
    go: (press: LaunchPress) => Promise<LaunchOutcome>,
  ) {
    launchBusy = true;
    launchError = null;
    const { over, error } = await go(press);
    if (!press.open()) return;
    launchBusy = false;
    if (over) {
      overcommit = { over, press };
      overEl?.showModal();
    } else if (error !== undefined) {
      launchError = error;
    } else {
      closeLaunch();
    }
  }

  /** Whole GB to one decimal: the budget and Linux totals are not round. */
  function gbText(bytes: number): string {
    return `${Math.round((bytes / 1024 ** 3) * 10) / 10} GB`;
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
    errors.page = null;
    try {
      await sandboxDestroy(s.id, "destroyed from the control plane");
      errors.destroyed(s.id);
      await load();
    } catch (e) {
      errors.page = describeError(e);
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
            editMembership = p.row_membership;
            editPrivateApplies = privateAppliesByHost(p);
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

  /** A group's name without its tool list: "Node.js (npm, …)" → "Node.js". */
  function shortGroupLabel(id: string): string {
    return groupLabel(id).split(" (")[0];
  }

  /** A row's tag (D6): the group(s) listing its exact host, "not in any
   * group", or "check host"; empty until the core's read matches the rows
   * on screen, so a tag never describes an older draft. */
  function memberTag(i: number): { text: string; outside: boolean } {
    if (!notesFresh) return { text: "", outside: false };
    const m = editMembership[i];
    if (!m) return { text: "", outside: false };
    switch (m.kind) {
      case "member":
        return { text: m.groups.map(shortGroupLabel).join(", "), outside: false };
      case "outside":
        return { text: "not in any group", outside: true };
      default:
        return { text: "check host", outside: true };
    }
  }

  /** The summary under the group bars, from the same read as the tags. */
  const membershipSummary = $derived.by(() => {
    if (!editing) return "";
    if (!notesFresh) {
      return presenceFailed ? "Group membership unavailable." : "Checking the hosts below…";
    }
    if (groups.length === 0) return "Group membership unavailable.";
    const outside = editMembership.filter((m) => m.kind === "outside").length;
    const invalid = editMembership.filter((m) => m.kind === "invalid").length;
    const parts: string[] = [];
    if (outside > 0) {
      parts.push(
        `${outside} ${outside === 1 ? "host below is" : "hosts below are"} in no provided group`,
      );
    }
    if (invalid > 0) {
      parts.push(`${invalid} ${invalid === 1 ? "row needs" : "rows need"} checking`);
    }
    if (parts.length === 0) {
      return editMembership.length > 0 ? "Every host below is in a provided group." : "";
    }
    return `${parts.join("; ")}.`;
  });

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
      editMembership = next.row_membership;
      editPrivateApplies = privateAppliesByHost(next);
      notesKey = presenceKey;
      presenceFailed = false;
    } catch (e) {
      if (editing === target) dialogError = describeError(e);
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
   * default (22), which the daemon expands. A part that is not a whole
   * number is refused here and the box reverts: `NaN` would cross the IPC
   * as `null`, which the core's `u32` cannot even deserialize, so neither
   * the save nor the live group read could name it. The core still
   * range-checks what passes. */
  function setPorts(d: AllowedDestinationView, input: HTMLInputElement) {
    const parts = input.value.split(",").map((p) => p.trim()).filter(Boolean);
    if (!parts.every((p) => /^\d{1,5}$/.test(p))) {
      dialogError = `Ports are whole numbers separated by commas: ${input.value}`;
      input.value = d.ports.join(",");
      return;
    }
    // A corrected box clears its own refusal, and only that one.
    if (dialogError?.startsWith("Ports are whole numbers")) dialogError = null;
    d.ports = parts.map((p) => Number(p));
  }

  function credentialLabel(id: string): string {
    const c = credentials.find((c) => c.id === id);
    return c ? `${c.provider}/${c.label}` : id.slice(0, 8);
  }

  function gb(bytes: number): number {
    return bytes / 1024 ** 3;
  }

  function removeDestination(i: number) {
    openNote = null;
    editing?.allowed_destinations.splice(i, 1);
  }

  /** A core read's `private_opt_in_applies`, by the host text of its row. */
  function privateAppliesByHost(read: EgressGroupToggleView): Map<string, boolean> {
    return new Map(
      read.destinations.map((d, i) => [d.pattern, read.private_opt_in_applies[i]]),
    );
  }

  /** Words the operator approved (2026-12-22), in both lists' (i) and on
   * the row. */
  const PRIVATE_HELP =
    "Private address: turn it on only for a host on your own network. A private address is one used inside a home, office or VPN network, such as 192.168.x.x or 10.x.x.x, and not on the internet. While it is off, a row that is itself a private address is refused, and so is a host name that leads to one. On a *. row it covers every name the row matches. This computer itself (loopback) and link-local addresses stay refused either way.";
  const PRIVATE_WARNING =
    "This can let the sandbox reach devices on your local network. Loopback and link-local addresses stay refused.";

  /** The (i) of Allow SSH-agent brokering, by what this computer can run: the
   * Windows backend refuses a sandbox that has it on. Until the platform is
   * known, the Mac text, which names no tier. */
  const brokeringHelp = $derived(
    "Makes the operator's agent available through the daemon's signing policy. " +
      (hostPlatform === "windows"
        ? "Not available on Windows: a recipe with this on will not launch there."
        : hostPlatform === "linux"
          ? "Works on every Unix tier and needs a configured upstream agent."
          : "Needs a configured upstream agent."),
  );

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
      <button
        class="btn"
        onclick={() => {
          errors.startAfresh();
          void load();
        }}
      >
        Refresh
      </button>
      <button
        class="btn primary"
        aria-disabled={busy || !listCurrent}
        onclick={() => {
          if (listCurrent) openEditor(null);
        }}
      >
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
    given. The built-in recipes use your local models. Setup says how long a
    model's context must be.
  </p>
</PaneLede>

{#if !daemon.status.connected}
  <p class="muted">Not connected to the daemon.</p>
  <button class="btn primary" disabled={daemon.busy} onclick={() => connect()}>
    Connect
  </button>
{:else}
  {#if errors.read}
    <p class="error">{errors.read}</p>
  {/if}
  {#if errors.page}
    <p class="error">{errors.page}</p>
  {/if}
  <!-- A failed launch, and a terminal that did not open, say so in their row
       below, if they have one. -->
  {#each errors.withoutRow(listed ? liveSandboxes.map((s) => s.id) : null) as text}
    <p class="error">{text}</p>
  {/each}

  <h2 aria-labelledby="{uid}-h1">
    <span id="{uid}-h1">Running sandboxes</span><Info
      text="Live sandboxes launched from recipes (or by hand via the CLI). A destroyed sandbox shuts down gracefully, then hard-stops after a grace period."
    />
  </h2>
  <!-- As high with nothing in it as with three sandboxes, and it scrolls inside
       itself, so the recipes below never move. The keyboard scrolls it too. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    class="running"
    role="region"
    aria-labelledby="{uid}-h1"
    tabindex="0"
    bind:this={runningEl}
  >
  {#if runningRows.length === 0}
    <p class="muted" class:unread={!listsRead}>
      No sandbox is running. Launch a recipe below.
    </p>
  {:else}
    <table class="data sandboxes">
      <thead>
        <tr>
          <th>Recipe</th>
          <th>Sandbox</th>
          <th>Created</th>
          <th>Memory</th>
          <th>CPU</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each runningRows as row (row.id)}
        {#if row.launch}
          {@const l = row.launch}
          <tr data-row={l.jobId}>
            <td class="mono">{l.name}</td>
            {#if l.reason === null}
              <td class="muted" colspan="4">
                {startingLine(launchClock - l.startedAt, hasSetup(l.recipeId))}
              </td>
            {:else}
              <td class="error" colspan="4">{l.reason}</td>
            {/if}
            <td></td>
          </tr>
        {:else}
          {@const s = row.sandbox}
          {@const attachError = errors.launch.find((e) => e.sandbox === s.id)}
          <tr data-row={s.id}>
            <td class="mono">{sandboxRecipeName.get(s.id) ?? "—"}</td>
            <td>
              <span class="mono" title={s.id}>{s.name || s.id.slice(0, 8)}</span>
              <InstructionsMark sandboxId={s.id} />
            </td>
            {#if attachError}
              <td class="error" colspan="3">{attachError.text}</td>
            {:else}
              <td>{relTime(s.created_at, now)}</td>
              <td>{gb(s.memory_bytes).toFixed(0)} GB</td>
              <td>{(s.cpu_millicores / 1000).toFixed(1)} cores</td>
            {/if}
            <td class="row-actions">
              <button
                class="btn small primary"
                title="Open a terminal in this sandbox (the recipe's harness, or a shell)"
                onclick={() => {
                  errors.startAfresh();
                  void showTerminal(
                    {
                      sandboxId: s.id,
                      title: sandboxRecipeName.get(s.id) ?? (s.name || s.id.slice(0, 8)),
                      argv: entrypointOf(sandboxRecipeId.get(s.id), recipes),
                    },
                    { dialogOpen, reload: load },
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
        {/if}
        {/each}
      </tbody>
    </table>
  {/if}
  </div>

  <h2>Recipes</h2>
  {#if recipes.length === 0}
    <p class="muted" class:unread={!listsRead}>
      No recipes. The built-in ones were removed, and they do not come back
      by themselves. Use New recipe to make one.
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
          {@const line = builtInLine(r.id, r.endpoint_config.base_url)}
          <tr class:disabled-row={!r.enabled} class:has-line={line}>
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
                aria-disabled={busy}
                onclick={(e) => busy && e.preventDefault()}
                onchange={() => changeRecipe(() => toggleEnabled(r))}
              />
            </td>
            <td class="row-actions">
              <button
                class="btn small primary"
                disabled={!r.enabled}
                aria-disabled={busy}
                onclick={() => openLaunch(r)}
              >
                Launch
              </button>
              <button class="btn small" aria-disabled={busy} onclick={() => openEditor(r)}>
                Edit
              </button>
              <button class="btn small" aria-disabled={busy} onclick={() => removeRecipe(r)}>
                Remove
              </button>
            </td>
          </tr>
          {#if line}
            <!-- Over the whole width: in the name's cell it made the row high
                 in a narrow window. -->
            <tr class:disabled-row={!r.enabled}>
              <td class="built-in" colspan="8">{line}</td>
            </tr>
          {/if}
        {/each}
      </tbody>
    </table>
  {/if}
{/if}

<dialog
  bind:this={launchEl}
  class="editor"
  onclose={() => {
    // The event comes late: the dialog may be open again.
    if (!launchEl?.open) closeLaunch();
  }}
>
  {#if launching}
    <h3 aria-labelledby="{uid}-launch">
      <span id="{uid}-launch">Launch <span class="mono">{launching.name}</span></span>{#if launchInfo}<Info
          text={launchInfo}
        />{/if}
    </h3>
    <!-- One picker (D6): the workspace. The harness home is never a field;
         the app core supplies it where that role binds. -->
    <div class="fields">
      {#if workspaceRole}
        {@const ws = workspaceRole}
        <div class="pick-row">
          <span class="mono guest">{ws.guest_path}</span><Info
            text={ws.temporary
              ? "Optional on this tier. Choose a folder and the sandbox works on it in place; leave it unchosen and the sandbox gets its own empty folder, lost when the sandbox ends."
              : `The folder the agent works on, shared with the sandbox at ${ws.guest_path}. Remembered from your last launch of this recipe; stored by the app, never in the recipe.`}
          />
          <span class="arrow" aria-hidden="true">←</span>
          <span class="mono picked">{workspacePath ?? "no folder chosen"}</span>
          <button class="btn small" onclick={() => pickWorkspace()}>Choose…</button>
          <button
            class="btn small"
            disabled={!clearable}
            onclick={() => {
              workspacePath = null;
              workspaceCleared = true;
            }}
          >
            Clear
          </button>
        </div>
      {:else if plan}
        <p class="muted">This recipe takes no folder from you.</p>
      {:else}
        <p class="muted">Reading the launch plan…</p>
      {/if}
    </div>
    <!-- Reserved lines (no-CLS), each always occupying its row. -->
    <p class="warn-line path-line" title={pathLine}>{pathLine}</p>
    <p class="warn-line">
      {sharingSandbox
        ? `${sharingSandbox.name || sharingSandbox.id.slice(0, 8)} is running and already uses this harness folder.`
        : ""}
    </p>
    <p class="warn-line prefs-line">
      <PrefsFault
        unreadable={prefsUnreadable}
        message="The app's preferences can't be read, so this folder won't be remembered."
        onfresh={(p) => (prefsUnreadable = p.unreadable)}
      />
    </p>
    {#if launchError}
      <p class="error">{launchError}</p>
    {/if}
    <div class="actions">
      <button class="btn" onclick={closeLaunch}>Cancel</button>
      <button
        class="btn"
        disabled={launchBusy || !launchReady}
        onclick={() => submitLaunch(false)}
      >
        Launch
      </button>
      <button
        class="btn primary"
        disabled={launchBusy || !launchReady}
        title="Launch, then open the harness in the Terminal pane"
        onclick={() => submitLaunch(true)}
      >
        {launchBusy ? "Submitting…" : "Launch & attach"}
      </button>
    </div>
  {/if}
</dialog>

<!-- The remove sheet (D6 + the operator's 2026-10-13 ruling): out of flow,
     the ruled sentence plus the harness home's full path, copyable. No
     delete option: T4 never deletes a home. -->
<dialog bind:this={removeEl} class="editor" onclose={() => (removing = null)}>
  {#if removing}
    <h3>Remove <span class="mono">{removing.name}</span>?</h3>
    <p>The recipe is removed from this daemon. This cannot be undone.</p>
    {#if removeHome}
      <p>The harness home is kept on disk.</p>
      <div class="pick-row">
        <span class="mono home-path">{removeHome}</span>
        <CopyButton value={removeHome} name="harness folder path" />
      </div>
    {/if}
    <div class="actions">
      <button class="btn" onclick={() => removeEl?.close()}>Cancel</button>
      <button class="btn danger" onclick={() => changeRecipe(confirmRemoveRecipe)}>Remove</button>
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

<!-- A row's membership tag (D6, 0236): a fixed-width slot on every row so
     the host inputs stay one width (no-CLS). -->
{#snippet rowTag(i: number)}
  {@const tag = memberTag(i)}
  <span class="member-tag" class:outside={tag.outside} title={tag.text}>{tag.text}</span>
{/snippet}

<!-- The wildcard warning (D6, #596): a bare warn triangle in the reserved
     badge slot, ALWAYS rendered and hidden (not removed) on a row with no
     warning. Its hover and screen-reader text are the core's whole
     `wildcard_note`; a click opens the same text out of flow, anchored to
     the row, so nothing below moves (no-CLS). Never a TS rule. -->
{#snippet wildcardBadge(i: number, note: string | null)}
  <button
    class="btn small wildcard"
    class:invisible={!note}
    disabled={!note}
    title={note ?? ""}
    aria-label={note ? `Wildcard warning: ${note}` : "No wildcard warning"}
    aria-expanded={openNote === i && note !== null}
    onclick={() => (openNote = openNote === i ? null : i)}
  >
    <Icon name="warning" size={14} />
  </button>
  {#if openNote === i && note}
    <span class="wildcard-pop" role="note">{note}</span>
  {/if}
{/snippet}

<!-- The private-address opt-in (t13/27): the box and, only while it is on,
     its warning. Both ALWAYS mounted in fixed slots (no-CLS). A `.mesh` row
     has no box, unless it already carries the opt-in: then it can be seen
     and turned off. A host the core has not read yet has none either. -->
{#snippet privateBox(d: AllowedDestinationView)}
  {@const on = d.allow_private_addresses === true}
  {@const offered = offersPrivateBox(d, editPrivateApplies)}
  <label class="check" class:invisible={!offered}>
    <input
      type="checkbox"
      checked={on}
      disabled={!offered}
      onchange={(e) => setPrivateOptIn(d, e.currentTarget.checked)}
    />
    Private address
  </label>
  <span class:invisible={!on}>
    <Info text={PRIVATE_WARNING} glyph="warning" />
  </span>
{/snippet}

<!-- Decided when the editor opens: only the person's own Clear takes it away,
     and then its place stays until the editor opens again (no-CLS).
     Clear is how such a command is removed, or another typed in its place. -->
{#snippet notEditable(field: ArgvField, clear: () => void)}
  {#if !field.editable || field.cleared}
    <span class="hint tight" class:invisible={field.cleared}>
      This command has an argument with spaces in it, so it can't be edited here.
      Saving keeps it as it is.
      <button class="btn small" disabled={field.cleared} onclick={clear}>Clear</button>
    </span>
  {/if}
{/snippet}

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
    <p class="hint tight">Do not enter passwords or keys in the entrypoint, the setup command or the agent instructions. Proxenos saves them as plain text.</p>
    <div class="grid2">
      <label>
        Entrypoint <span class="optional">(arguments split on spaces)</span>
        <input
          class="mono"
          bind:value={entrypoint.text}
          disabled={!entrypoint.editable}
          placeholder="claude"
        />
        {@render notEditable(entrypoint, () => (entrypoint = clearedField()))}
      </label>
      <label>
        Setup command <span class="optional">(optional, runs at every launch; arguments split on spaces)</span>
        <input
          class="mono"
          bind:value={setup.text}
          disabled={!setup.editable}
          placeholder="npm install -g @anthropic-ai/claude-code"
        />
        {@render notEditable(setup, () => (setup = clearedField()))}
      </label>
    </div>
    <AgentInstructionsPart bind:draft={instructions} bind:open={instructionsOpen} defaultText={defaultInstructions} />

    <label class="check">
      <input
        type="checkbox"
        bind:checked={editing.agent_brokering}
        onchange={onBrokeringChange}
      />
      Allow SSH-agent brokering<Info
        text={brokeringHelp}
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

    <!-- PRD ux.md W-A (0142, the CLI-only controls). ALWAYS mounted; an
         unavailable combination is disabled and explained in its (i). -->
    <div class="grid2 request-row">
      <label>
        <span>
          Signing approval<Info
            text="Ask at this seat needs SSH-agent brokering on and no forward target. The daemon still applies the signing policy; this control does not report whether this seat can ask."
          />
        </span>
        <!-- PRD W-A: an unavailable combination is explained, never silently
             rewritten. With a forward target only the Ask option is
             disabled, so a stored `prompt` stays visible and the operator
             can still choose Refuse; the save names the conflict. -->
        <select bind:value={editing.agent_approval} disabled={!editing.agent_brokering}>
          <option value="deny">Refuse</option>
          <option value="prompt" disabled={editing.agent_forward_target !== null}>
            Ask at this seat
          </option>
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
        text="The host folders shared with the sandbox; the recipe stores the guest side. By convention /workspace is the project the harness works on, chosen at launch, and /harness is the harness's own home: its config, caches and installed tools. Where the harness role binds, Proxenos keeps that home in one folder for each recipe."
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

    <h4 aria-labelledby="{uid}-h-groups">
      <span id="{uid}-h-groups">Host groups</span><Info
        text="Curated, measured sets of the hosts a toolchain needs. The bar counts the group's own hosts allowed below; a group shows dark once those and any group it requires are all allowed. Click a group to add what is missing; click a dark group to remove its hosts. The recipe saves the hosts, never the group. Bars count reachability; the tags below compare exact host names with the catalog, and a full bar does not vet the whole allow-list."
      />
    </h4>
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
    <!-- Reserved (no-CLS): the outside-any-group summary (0236, ruled (c)). -->
    <p class="hint tight member-summary">
      {membershipSummary}{#if membershipSummary}<Info
          text="Hosts not in the provided catalog. The row tags and this count describe the same current draft. Group membership alone does not vet a different protocol or port."
        />{/if}
    </p>

    <h4 aria-labelledby="{uid}-h-hosts">
      <span id="{uid}-h-hosts">Allowed hosts</span><Info
        text={`Everything else is unreachable; DNS fails closed. *.example.com matches subdomains, never the apex; declare both if both are needed. Each row keeps its own protocols and ports. A *. row admits more hosts than any exact catalog entry, so prefer exact hosts or a host group; its triangle shows the app core's warning. A group tag says the catalog lists that host name, not that the whole destination is vetted. ${PRIVATE_HELP}`}
      />
    </h4>
    {#each editing.allowed_destinations as d, i (i)}
      {@const note = notesFresh ? (editNotes[i] ?? null) : null}
      {#if !isSshRow(d)}
      <div class="row-line egress-row">
        <input
          class="mono host-input"
          bind:value={d.pattern}
          placeholder="api.example.com or *.example.com"
          aria-label="Allowed host"
        />
        {@render rowTag(i)}
        <span class="muted small-note proto">{describeDestination(d)}</span>
        {@render privateBox(d)}
        {@render wildcardBadge(i, note)}
        <button class="btn small" onclick={() => removeDestination(i)}>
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
        text={`Hosts the sandbox may reach over SSH, each with its port. A fleet seat is written as its device ID followed by .mesh. ${PRIVATE_HELP}`}
      />
    </h4>
    {#each editing.allowed_destinations as d, i (i)}
      {#if isSshRow(d)}
        <div class="row-line egress-row">
          <input
            class="mono host-input"
            bind:value={d.pattern}
            placeholder="git.example.com"
            aria-label="SSH host"
          />
          {@render rowTag(i)}
          <input
            class="mono port-input"
            value={d.ports.join(",")}
            placeholder="22"
            aria-label="SSH port"
            onchange={(e) => setPorts(d, e.currentTarget)}
          />
          {@render privateBox(d)}
          {@render wildcardBadge(i, notesFresh ? (editNotes[i] ?? null) : null)}
          <button class="btn small" onclick={() => removeDestination(i)}>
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
    <p class="hint tight">Do not enter passwords or keys here. This is saved as plain text.</p>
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
          <!-- Not while it saves: a reload would take the save's error away. -->
          <button class="btn small" aria-disabled={busy} onclick={() => reloadEditing()}>Reload</button>
        {:else if writeCheck && !writeCheck.allowed}.
          <span class="write-refused">{writeCheck.line}</span>
        {/if}
      </p>
      <p class="hint tight">
        {editingIsNew
          ? "Registering gives this recipe its id."
          : "Saving keeps this recipe's id and its harness data: the harness folder or harness image its earlier launches wrote, installed tools and logins included, which the edited recipe uses as is. If the recipe changed since you opened it, the save is refused: reload it and edit again."}
      </p>
    </div>
    <div class="actions">
      <button class="btn" onclick={() => editorEl?.close()}>Cancel</button>
      <button
        class="btn primary"
        disabled={!editing.name.trim() || !entrypoint.text.trim()}
        aria-disabled={busy || !canWrite}
        onclick={() => changeRecipe(saveEditing)}
      >
        {busy ? "Saving…" : editingIsNew ? "Register" : "Save"}
      </button>
    </div>
  {/if}
</dialog>

<style>
  .has-line td {
    border-bottom: none;
  }

  .recipes .built-in {
    padding-top: 0;
    color: var(--fg-muted);
    font-size: 12px;
  }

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

  .recipes,
  .sandboxes {
    max-width: 1000px;
  }

  .disabled-row td {
    opacity: 0.55;
  }

  /* Measured (scratch harness, Chromium, 900 and 1100 px): the heading row is
     29 px and a row 37 px, so three rows take 140 px. The rest shows the edge
     of a fourth one: there is more. */
  .running {
    height: 150px;
    max-width: 1000px;
    overflow-y: auto;
    /* The heading row stays at the top: a row that gets the focus stops below
       it. */
    scroll-padding-top: 29px;
  }

  .running th {
    position: sticky;
    top: 0;
    background: var(--bg);
  }

  /* Neither seen nor read out, but its space stays: the page does not move
     when the lists are read again. A line that is there goes only when the read
     takes longer, or it would blink at every change. */
  .unread {
    visibility: hidden;
    transition: visibility 0s 200ms;
  }

  /* A table cell, no flex box: the buttons stand in line with their row. In a
     narrow window they wrap, or the last one is cut off. */
  .row-actions {
    white-space: nowrap;
  }

  .row-actions .btn {
    margin: 1px 2px 1px 0;
  }

  @media (max-width: 1040px) {
    .row-actions {
      white-space: normal;
    }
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

  /* Wide enough that a destination row's fixed slots leave its host input
     room for a whole host name. */
  .editor.wide {
    max-width: 800px;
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
    color: var(--warn);
    padding: 2px 6px;
  }

  /* Equal-width host inputs (D6): every other slot on a row is fixed, so
     the input takes the same remainder on every row. */
  .host-input {
    flex: 1 1 0;
    min-width: 0;
  }

  .member-tag {
    flex: 0 0 8.5rem;
    font-size: 11px;
    color: var(--fg-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .member-tag.outside {
    color: var(--warn);
  }

  .proto {
    flex: 0 0 6.5rem;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .member-summary {
    min-height: 1.5em;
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

  .guest {
    font-size: 12px;
    font-weight: 600;
  }

  .arrow {
    color: var(--fg-muted);
  }

  /* Reserved (no-CLS): one line each, empty or not; a long refusal is cut
     to the line and carried whole in `title`. */
  .warn-line {
    min-height: 1.5em;
    margin: 4px 0 0;
    font-size: 12px;
    color: var(--warn);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* A refusal names its way out, so it gets three lines, clamped: the
     longest refusal fits the 480 px dialog in three (measured, Chromium). */
  .path-line {
    min-height: 4.5em;
    white-space: normal;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  .prefs-line {
    display: flex;
    gap: 8px;
    align-items: center;
  }

  /* The kept path, selectable whole for copying. */
  .home-path {
    flex: 1;
    font-size: 12px;
    user-select: all;
    overflow-wrap: anywhere;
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
    flex: 0 0 6.5rem;
    min-width: 0;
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
