# Harness recipes

The v1.0/phase-4 subsystem: a **`HarnessRecipe`** is the declarative spec for
launching an agentic harness (Claude Code, and later others) in a sandbox, and
**`recipe_launch`** is the server-side one-call that resolves a recipe into the
*existing* foundation create/exec machinery. Phase-4 is the integration phase —
it ties sandboxing (foundation/phase-4), credentials (foundation/phase-3),
network policy (v1.0/phase-3), and the guest images into "launch a harness",
and it closed v1.0/phase-3's last open item (tag-60,
`get_network_policy_for_recipe`).

The normative spec is the phase PRD
([`prds/v1.0/phase-4-harness-recipes.md`](../prds/v1.0/phase-4-harness-recipes.md))
with its empirical grounding in
[`phase-4-design-notes.md`](../prds/v1.0/phase-4-design-notes.md); this
document is the as-built cross-crate shape.

## The concept model

A recipe bundles what the foundation already made launchable, plus the
harness-specific bits:

| Field | What it carries |
|---|---|
| `name`, `recipe_version`, `enabled` | Identity + the operator kill-switch (`UNIQUE(name)` among enabled). |
| `kind_requested`, `limits` | The sandbox shape (`SandboxKindRequest`, `ResourceLimits`) — passed through to create. |
| `mount_spec` | Mount *structure* only: `(MountRole, guest_path, read_write)` triples. Roles (`Workspace`, `Harness`) are bound to host paths at **launch time** — the recipe never stores host paths. |
| `network_policy` | A full `NetworkPolicy` (the phase-3 type). The single source for both launches and tag-60. A destination may declare `Ssh` (ADR 0037): the dogfood recipe adds `{github.com, Ssh}` beside its `Https` entries; the seeds stay three `Https`/443 destinations, pinned by `harness_egress_policy_is_a_closed_setup_only_allowlist`. |
| `agent_brokering` (gortyn/3.2) | Explicit opt-in to the sandbox SSH-agent socket (recipe proto tag 25; old descriptors decode `false`). Existing recipes never opt in automatically. |
| `agent_approval` (gortyn/phase-6) | The agent door's approval rung, `deny` or `prompt` (recipe proto field 27; absent = `deny`): whether the sandbox may ask the seat's operator (Touch ID on a Mac, posture `on`) for a signature only a human-in-loop allowance covers, each ask spending one use. `prompt` requires `agent_brokering` and is refused beside `agent_forward_target`; `recipe_launch` pre-issues tag 28 at exactly this rung. |
| `setup_command` | Optional one-shot provisioning exec (the Claude Code default: `npm install -g @anthropic-ai/claude-code`). |
| `agent_instructions` (`future/0214`) | The agent instructions (recipe proto field 28; absent = none): a `command` that puts a text where this agent reads standing instructions, and an optional `text`. No `text` means the default text of the proxd that launches, `""` means none, anything else is the user's own. `off` means that a launch runs no install command, and the recipe keeps both. Command and text may have 16 KiB each. |
| `entrypoint` | The harness invocation, returned to the caller for a follow-up interactive exec — not persisted state. |
| `endpoint_config` | `(base_url, api_flavor, model_override)` — resolved into injected env per flavor (`ANTHROPIC_*` / `OPENAI_*`). |
| `credential_handles` | `CredentialHandleRef` entries (`credential_id`, `operation`, `env_name`): credentials the launch issues fresh session-bound handles for (v1.0/5.4). A recipe row names a credential's UUID — never key material; a `recipe get` dump never holds plaintext. |
| `lifetime` | `Session` (lives with the launching session) or `OneShot` (a fresh `owning_task`). |
| `extra_env` | Literal env merged AFTER the injected endpoint vars; **endpoint vars win** on a name collision. |

**The `/v1` suffix convention** (two fields, two conventions, both correct for
their consumers): `endpoint_config.base_url` **excludes** `/v1` — its consumer
is the harness's SDK, and the Anthropic SDK appends `/v1/messages` to whatever
`ANTHROPIC_BASE_URL` holds, so a recipe carrying the suffix produced a silent
`/v1/v1` 404 (4.7 fix #5; the seeded default is the host root
`http://127.0.0.1:8000`). v1.0/phase-2's `BackendInstance.endpoint_url`
**includes** `/v1` — its consumer is the adapter/router side, which treats it as
the complete OpenAI-compatible API root and joins relative paths under it
(`/v1/models/status`, …). The phase-7 endpoint translates between the two
exactly this way (its dispatch `inference_url` + the launch-time
`proxenos://broker` translation — the convention's third and fourth sites):
strip/join, never concatenate.

Persistence is the pool-registry shape: blob-authoritative prost descriptor in
migration `0005` (`recipes` table) with denormalized `name`/`enabled` filter
columns; `proxenos-recipes` mirrors `proxenos-pools` module-for-module
(`types`/`codec`/`store`/`registry`/`registry_impl`). The codec rejects
`*_UNSPECIFIED` enums and re-validates on decode.

## A tool can work on a Mac and fail on Linux

The Linux guest allows a fixed list of system calls; the guests on macOS and
Windows have no such list. A call that is not on it fails, nearly always with
"Operation not permitted", and a tool may then stop, or wait without end and say
nothing. So try a new recipe on Linux too, not only on a Mac
([future/0011](../future/0011-macos-security-probe-parity.md)).

A watcher in the Linux guest sees the changes that the guest itself makes. When
the host put a new file into a shared folder, the file appeared there, but the
watcher got no event for it.

## `resolve_launch`: the pure half

`proxenos_recipes::resolve_launch(recipe, params, realization) -> ResolvedLaunch`
is a pure function from a recipe + launch params + a caller-computed
[realization](#mount-realization) to a foundation `SandboxSpec` + `owning_task`:

- **Mounts** consult the realization PER ROLE, so one launch may mix the arms.
  A `HostBind` role needs exactly one absolute host path in the params and
  becomes a `Mount::Bind`; a duplicate, missing, or unreferenced role is
  `InvalidLaunchParams`. A `GuestTmpfs` role becomes a 1 GiB `Mount::Tmpfs` and
  accepts NO host path — one supplied for it is refused, never dropped (a
  read-only role refuses too; tmpfs has no ro arm). A `GuestImage` role becomes
  a `Mount::HarnessImage`: only the harness role can be one, it accepts no host
  path and is never read-only, and the kernel derives the image's path from the
  recipe id.
  After the role mounts, resolution appends `Mount::DaemonSocket` — the control
  channel is platform plumbing a recipe never declares. No backend mounts
  anything for it: every guest reaches the control channel over vsock (HvSocket
  on Windows).
  Iff the recipe declares `agent_brokering`, resolution also appends
  `Mount::AgentSocket { capability_id }` (gortyn/3.2) — the one channel a
  recipe DOES declare: the presence is recipe content, the path
  (`/run/proxenos/agent.sock`, `SSH_AUTH_SOCK`) is platform plumbing. The
  resolver emits an empty id; `recipe_launch` installs the pre-issued presence
  capability before create.
- **Env** is the injected endpoint set (per `api_flavor`; the keyless local
  placeholder for the key var) followed by non-colliding `extra_env`, then
  Claude Code's placeholder token where it applies (§"Interactive Claude Code
  without a key").
- **The credential slot** (v1.0/5.4): the flavor's API-key var is the
  *credential slot* — a `credential_handles` entry **frees** it during
  resolution (the keyless placeholder and any colliding `extra_env` literal
  are stripped; the kernel's issued handle becomes its sole source). The
  `*_BASE_URL`/`*_MODEL` vars stay endpoint-controlled — a credential entry
  targeting them, or a duplicate `env_name` within `credential_handles`, is
  a validation error. An `extra_env` literal can never carry a key past the
  placeholder: real keys go through the broker, by construction.
- **Networking** is always `DnsAllowList(recipe.network_policy)`.
- `Lifetime::OneShot` mints a fresh `TaskId`; `Session` leaves `owning_task`
  empty.

Being pure, the resolution is unit-tested exhaustively in
`proxenos-recipes/src/launch.rs` without any sandbox machinery.

### Mount realization

`MountRealization` is computed from the platform the CALLER passes — which is
why `proxenos-recipes` needs no `cfg!` and every arm tests on every CI lane.
This crate's `launch_realization(linux, windows, kind, role, path_supplied, writable_axis)`
decides it **per role** (byzantion/9.5 and 9.10, ADR 0026 decision 6 as
amended); the kernel's launch and the desktop app's launch plan both call it,
so the dialog cannot promise a different realization (#642). Only
the requested KIND and the host platform decide, never the backend's name.

| platform × tier | role | path supplied | realization | vehicle |
|---|---|---|---|---|
| Linux or Windows × `NativeVm` | workspace | yes | `HostBind` | 9p share (Firecracker, byzantion/9.3) / vp9fs share (HCS, 9.7) |
| Linux or Windows × `NativeVm` | workspace | no | `GuestTmpfs` | guest tmpfs, VM-ephemeral |
| Linux or Windows × `NativeVm` | harness | none (a supplied path is refused) | `GuestImage` | the recipe's harness image; guest tmpfs without `allow_writable_binds` |
| macOS × `NativeVm` | workspace | required | `HostBind` | virtio-fs share |
| macOS × `NativeVm` | harness | optional | `HostBind` | virtio-fs share; omitted ⇒ the managed harness folder |

So a seeded VM-floor recipe launches with zero configuration *and* accepts a
real host workspace when one is offered — the same recipe, two shapes, chosen at
launch.

Every builder requests `NativeVm`, and a recipe that names no kind means it. A recipe whose
kind does not exist is refused where it is registered, changed or launched
([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)). A **read-only bind** is
served on every platform, and the host refuses every change to it. Read-only holds for the
share, not for the folder ([`sandboxing.md`](sandboxing.md)).

**Why the harness role never shares on the micro-VM tier.** Historically this
was forced: provisioning writes symlinks — npm and bun both realize
`node_modules/.bin` entries as symlinks — and the 9p share plane refused
`TSYMLINK` outright, so a shared `/harness` was a `HOME` no package manager
could install into. As of ADR 0027 that forcing constraint is gone: the
vendored `p9` server creates symlinks under a target-containment policy, so a
package install onto a share now succeeds (proven live in
`live_fc_share_link_semantics_and_installers` — the same test that once
recorded the failure). The harness role still is no share: since 2026-10-20
it is the recipe's harness image, a disk that the guest mounts and that stays
for later launches (ADR 0026, decision 6 as amended). A supplied
`--harness` path is refused rather than dropped, because a dropped path means
the operator's directory silently fails to appear.

**The shared workspace, post-ADR-0027.** A project's own `npm install` in a
shared `/workspace` now works (proven live on Odin): the vendored server admits
a contained-relative `.bin` symlink and refuses absolute and root-escaping
targets and a `..` after a name (and `mknod`). npm is the supported installer.
bun's `file:`-dependency install failed on the share for a bun-specific reason (its
`.bin` link is relative-contained too, so it was NOT the policy refusing it;
measured 2026-07-21 on bun 1.3.14, and the pin was also seen on 1.4.2 in
PR #865's CI); on
bun 1.4.4 `-x` finds the `.bin` (not run through the share; `future/0049` §1).
A link stays at the depth where its target was judged, or deeper: `mv` of a
folder or a link to a place nearer to the share's root copies it where it can,
and `git mv` and `git worktree move` to one end with "Invalid cross-device link"
(ADR 0027, with what that leaves). The per-thread landlock refuses the server's own open through
a link that leads out. `future/0049` §1 records the decision;
§2 (the 9p performance ceiling) is the remaining open item on this tier.

Off the VM floor the **workspace** stays required: a forgotten folder must not
silently become a scratch workspace whose files vanish with the sandbox.

### The managed harness folder

Off the VM floor the **harness** path is optional (release-readiness
`future/0141` B-lite, 2026-10-13; ADR 0026 decision 6 as amended). An omitted
path realizes as the recipe's managed harness folder:

- **Where:** `<collection>/<recipe id>/harness`. The collection is
  `~/.proxenos/recipes` on Linux and macOS, and `%LOCALAPPDATA%\proxenos-recipes`
  on Windows (an unset `LOCALAPPDATA` refuses; the roaming profile is never
  used). The `recipes/` level keeps the folders out of `~/.proxenos` itself,
  which selfhost shares.
- **Keyed by the recipe id**, which is stable for the recipe's life (an edit is an
  in-place update). The per-recipe directory `<collection>/<recipe id>/` holds the
  recipe's harness data; a canonical UUID needs no name guard. A collection
  overlapping the daemon's actual state or runtime directory is refused before any
  capability is minted, naming the way out: an explicit `--harness`.
- **Kept:** created on first launch (`0700` on Unix; on Windows it inherits
  `%LOCALAPPDATA%`'s per-user ACL), adopted by every later launch, and kept when
  the recipe is removed. A removed recipe's folder is unreachable by any later
  recipe, except a re-seeded default, which carries the same fixed id. This is
  what lets a subscription login (`claude /login`) and the installed CLI persist
  between launches.
- **No-follow, private:** each of the three levels must be a real directory
  owned by the daemon's user with no group or other access (Unix). A level
  other users can reach is refused, never repaired: Proxenos creates every
  level `0700`, so a looser one means something outside Proxenos made or
  changed it, or a filesystem that does not keep modes (below). The refusal
  names the path, its mode and the way out (the operator's ruling,
  2026-10-13).
- **One sandbox per folder, per daemon.** A second launch is refused, naming
  the holder, while this daemon has a launch in flight on the folder or a
  sandbox on it whose row is not terminated. A sandbox whose setup command
  failed keeps running, so it keeps the folder: destroy it before relaunching.
  Not covered, by the operator's ruling (`future/0250`): a second daemon on
  the same account, sandboxes surviving a daemon restart, and a backend that
  fails after starting its sandbox.
- **Overrides:** an explicit `--harness` outside the collection is today's
  override, with no coordination. A host path supplied on a recipe launch for any role that is inside the collection, or that contains it, is refused (`bad_request`) unless it is the HARNESS role's path to this recipe's own folder. So a recipe launch cannot name another recipe's harness data, sign-in or installed tools through the collection, nor bind the whole collection through an ancestor such as a home-directory workspace (`~`, `~/.proxenos`, `/`; on Windows `%USERPROFILE%`, `%LOCALAPPDATA%`); the refusal names the fix: choose a folder that does not contain the collection. This is stricter than N12, which only warns on a bind that contains the state directory. The test is lexical. It runs against the configured, the bound and the canonical spelling of the collection, on the supplied path as given and as resolved, so a collection-side alias (`/home` ↔ `/var/home`) and a link on the supplied path are caught; an alias that is no link (a Windows short name, trailing dot or admin share, a non-ASCII case or normalization variant, the macOS `/System/Volumes/Data` firmlink spelling) is not. Raw create is not checked: the lifecycle capability already admits any host path, and the owner session holds both, so this guards a mistaken launch path and a future launch-only principal, not the session holder.
- **Filesystems that do not keep modes** (CIFS without unix extensions, WSL
  drvfs, FAT/exFAT), network or not: a level proxd just created `0700` reads
  back as the mount's mode (`dir_mode`, 0755 by default for CIFS), and the
  CIFS client enforces that mode locally (`fs/smb/client/cifsfs.c`
  `cifs_permission` → `generic_permission`; `noperm` is the exception, where
  the client checks nothing), so other users really can reach it: refused. On
  the launch that created the level the refusal says `chmod` cannot fix it and
  names the mount (private options; for CIFS `dir_mode=0700,file_mode=0600`)
  or an explicit `--harness` on a local filesystem. A later launch adopts the
  level and gets the `chmod` text, which also says what to do when the mode
  does not hold. Accepted for now (the operator, 2026-10-13): from the app,
  which has no harness picker once T4's managed path ships, such a home can
  launch no binding-tier recipe;
  the deferred `[recipes].homes_dir` (pointing the collection at a local
  disk) is the fix, and a user hitting this is its trigger.
- **Network homes:** a collection on a detected network filesystem whose
  mount keeps it private logs a WARN and proceeds. Detected: NFS, SMB/CIFS,
  AFS, 9p, Ceph, Lustre and FUSE on Linux (FUSE also hosts some local
  filesystems, an accepted false positive); NFS, SMB, AFP, WebDAV and
  macFUSE/osxfuse on macOS; a UNC path on Windows. Not detected: a Windows
  mapped drive letter or DFS-redirected profile (it needs `GetDriveTypeW`, new
  FFI for an advisory line; revisit once gortyn/phase-8 merges, which brings
  the `Win32_Storage_FileSystem` feature to `proxenos-ipc`), and a synced
  local folder (iCloud, OneDrive, Dropbox). The one-sandbox rule holds only
  for this daemon either way.
- **Managing a folder by hand:** with no sandbox using it, delete or rename its
  `harness/` directory (rename to keep a copy, e.g. `harness.2026-10-13`). The
  next launch creates a fresh one. There is no daemon command for this.

## `recipe_launch`: pre-issuance + the shared create core

The as-built foundation create path **checks** supplied capability ids — it
does not mint them. So `recipe_launch`
(`proxenos-kernel/src/recipe_launch.rs`), gated on `RecipeManage` at dispatch,
**pre-issues** before calling create:

1. `SandboxLifecycle` via direct scoped `issue`, pinned to EXACTLY the recipe's
   declared tier (`allowed_tiers: [tier_of(kind_requested)]`, byzantion/8.3;
   `recipe_launch.rs`), so a VM-floor recipe's holder cannot create under the
   floor and a wider supplied lifecycle capability cannot widen the launch.
2. `NetworkPolicy` via direct scoped `issue` whose grant is EXACTLY the
   recipe's declared policy — create's `requested ⊆ grant` lattice check then
   holds by construction; the caller cannot widen the policy beyond the
   recipe.
3. **Credential handles** (v1.0/5.4), mirroring the `NetworkPolicy` model:
   per declared `CredentialHandleRef`, a minimal `CredentialUse` capability
   (that credential + operation, no wider) is minted, checked, and spent on
   `issue_handle` — a session-bound handle (1h TTL; the supervisor resolves
   it ONCE post-handshake and zeroizes, foundation 4.9) whose
   `EnvValue::Credential` spec entry fills the credential slot. Zero new
   injection code; failures (credential missing/revoked/not owned) abort
   BEFORE create with an error naming the enroll step.
4. **`AgentBrokering`** (gortyn/3.2) iff the recipe declares
   `agent_brokering`: tag 28, its own `AgentBrokeringGrant` message since
   gortyn/phase-6 — presence PLUS the approval axis (`deny < prompt`),
   pre-issued at EXACTLY the recipe's `agent_approval` rung (field 27;
   `deny` when absent), so a `prompt` recipe's launch issues the power to
   raise a sheet and spend an allowance every `prompt` sandbox on the seat
   shares (`future/0168`). Minted, checked, and installed into the
   `AgentSocket` directive before create; never template-seeded; re-checked
   at every agent request, including requests on an existing connection,
   before any upstream contact or signing verdict. Revocation refuses that
   next request and closes its client connection — an ask already past its
   check can still spend one use and raise one sheet within one approval
   timeout (the gortyn/phase-6 security review's S7).
5. **`SshDial`** (gortyn/5.1 P5-1b) iff the recipe declares `<uuid>.mesh`
   fleet seats: ONE session-bound instance (tag 27) over exactly those seats,
   canonical and deduplicated. Its id reaches the sandbox's egress
   registration in-process, never through a spec or wire field, and the
   proxy's `.mesh` branch re-checks it per CONNECT (§"Declaring a fleet seat").
6. After create: `SandboxExec` scoped to the created sandbox's NAME, used for
   the setup command and returned for the interactive entrypoint exec.

This is the ADR-0007 scoped-minting pattern (the credential broker and the
per-sandbox `SandboxExec` precedents): a surface gate (`RecipeManage`)
authorizes issuance of exactly the recipe's declared grants, no more — the
agent presence grant included, declared and never ambient — not an
unbounded capability factory. The v2 refinement for non-owner launchers
(`attenuate`-from-held-parent) is recorded in the PRD, deliberately not built.

Create itself goes through `create_sandbox_in_process` — the same core
`handle_sandbox_create` uses (extracted at 4.3, behavior-preserving), so the
mitm-refusal gate, the policy lattice check, and `registry.create` are one
implementation with two callers.

**The setup exec waits out the control handshake.** A live backend's `exec_in`
reports `NotFound` until the in-sandbox entrypoint completes its
control-channel handshake (a VM boot on AVF takes ~5-7s). Right after a
successful create the id is known-good, so the launch path absorbs `NotFound`
with a bounded poll (30s) before failing. This was found by the 4.7 live AVF
e2e — the fake-registry kernel tests are ready instantly — and is pinned by
`setup_exec_waits_out_the_control_handshake`.

**Failure semantics** (deliberate, documented in the module):

- A launch that returns an error before it holds a sandbox (a pre-issue that
  fails, a caller gone before the create, or a failed create) first REVOKES
  every pre-issue it had made (the gortyn/5.3 security review's U2 for the
  failed create, `rr-core-plan-2` for the rest; both the operator's rulings).
  This is best effort: a revocation that fails is logged and the rest still
  run, a mint whose own `capability.issued` append failed gives the launch no
  id to revoke, and session close is the backstop for both. Pinned by
  `a_failed_create_revokes_the_launchs_pre_issues`,
  `a_failed_create_revokes_every_kind_of_pre_issue`,
  `a_refused_credential_handle_revokes_the_launchs_pre_issues` and
  `a_mint_that_fails_revokes_the_pre_issues_before_it`.
- A failed setup command leaves the CREATED sandbox behind: the error carries
  its id, the caller holds the lifecycle capability to destroy it, and the
  evidence is worth more than the tidiness.
- `recipe.launched` is emitted ONLY on a fully-provisioned launch. The failure
  record is the returned error plus the partial trail:
  - the `capability.issued` rows for the grants minted so far;
  - for a launch that failed before it held a sandbox, up to N
    `capability.revoked` rows for N pre-issues (best effort, attributed to
    the owner and the launching session; a revocation can fail, and its row
    is lost only under an audit-store fault (`future/0156`));
  - for a failed setup, `sandbox.created` and whichever later capability
    and exec rows were appended before the failure.

### The agent instructions

After the setup, a launch runs the install command as `/bin/sh -e -c <command>`,
for at most 60 seconds, with the sandbox's rights and no more. The text is in the
variable `PROXENOS_INSTRUCTIONS` of that one exec. It goes over the control channel
and not over the kernel command line, so it may hold spaces, quotes and line breaks.

- **A failed install command does not fail the launch.** The launch goes on after a
  non-zero exit code, a signal, the time limit, lost output, a fault of proxd's
  own store, or, in a recipe without a setup, a sandbox that is not ready within
  30 seconds. After the time limit or lost output the text may be in place all the
  same. The launch ends, as in the setup, if the sandbox has ended, its control
  channel is lost, the exec capability no longer holds, the caller is gone or
  proxd stops. A sandbox that ends, or whose channel is lost, in the few seconds in
  which a command is stopped at its time limit can still be reported as launched
  (`future/0341`).
  So can a sandbox whose end stops the command with a signal before its row closes,
  and one whose end proxd does not see, such as a guest reset on macOS and perhaps on
  Windows, at any time while the command runs.
- **Where it is reported.** `recipe.launched` holds a word (`ran`, `failed`,
  `wall_clock`) and the exit code. The launch's answer also has the last 1 KiB
  of the command's output, and `recipe launch` prints one line. The log and the
  audit row never hold the output, which can hold a secret.
- **In the app.** The recipe editor has one section "Agent instructions", the same in
  every recipe. It shows the text and the install command, and changes both.
  - "Default" stores no text, "Custom" stores the user's. Both need a command. For a
    recipe without one, copy it from a recipe for the same agent:
    `recipe register --harness <agent> --name <name>` makes one.
  - "Off" stores `off` and keeps the command and the custom text, which the editor shows
    grayed out. One button clears both at the next save. The recipe then has no agent
    instructions, and the app cannot bring the command back.
  - With "Off", instructions from an earlier launch stay in the agent's folder. To clear
    them with a shipped command, save an empty custom text, launch once, then select "Off".
- **The sign "Agent instructions not installed".** A running sandbox whose install
  command did not end well has this sign in the list and on its terminal's tab, also
  after a restart of the app and for a launch by another client: the word and the exit
  code come from `recipe.launched`. Only the app that launched shows the output, as plain
  text, until its session ends.
- **`ran` says that the command ended well.** It does not say that the agent
  reads the place.
- **The default text is not stored in a recipe.** A later proxd's text reaches
  every recipe that uses the default, and the recipe's content hash stays the
  same. The command is stored: a later one reaches a stored recipe only by an
  edit.
- **Hermes's command can be stopped at any step.** It puts the new text on the disk
  in a second file before it sets Hermes's value. So a value that it set is always
  one that a file of ours holds, and the next launch does not take it for the
  user's.
- **Windows.** A sandbox there has no `/run/proxenos`
  (`owed/release-readiness/t13/52`), and the default text's first line tells the
  agent to ignore the text then.
- The default text and the shipped commands are in
  `crates/proxenos-recipes/src/agent_instructions.rs`. `ListRecipes` sends both to
  clients; the app uses the text.

### Declaring a fleet seat (gortyn/phase-5)

A recipe can reach another fleet seat's sshd from inside its sandbox. The
bytes ride the ONE egress path (in-guest relay → the per-sandbox egress
proxy), and the proxy dials the seat over the mesh by MEMBERSHIP, never DNS.
The full argument is invariants.md §Sandboxing's byte-stream bullet; this
section is how to use it.

**Declare the seat, then log in with its typed name.** The destination is the
seat's device uuid under `.mesh`, declared for `ssh`. The shape rule allows
exactly one canonical uuid, protocol `ssh`, port 22 and no glob; a bad row
refuses at register. The login is `ssh user@<uuid>.mesh`: the injected
`ProxyCommand` carries it to the proxy, and the injected `known_hosts` holds
the seat's pinned host keys.

```bash
proxenos-test-client recipe register --name leg-a --agent-brokering \
  --ssh c41d6486-5f89-4b3e-9e51-357baef8e1da.mesh      # odin-dev
# inside the sandbox:
ssh dustin@c41d6486-5f89-4b3e-9e51-357baef8e1da.mesh 'hostname'
```

**What must already hold** (each has its own refusal, so a missing one is
named, not silent):
- **The dialing seat is armed `on`.** A recipe declaring a seat launches only
  there; at `off` or `audit` the launch refuses `bad_request` naming the
  posture (`docs/prds/gortyn/phase-1-grant-arming-runbook.md`).
- **The seat is pinned on the host.** Dial it once from the host
  (`ssh <uuid>.mesh`, which pins its host keys), then relaunch. An unpinned
  seat WARNs at create and its CONNECT refuses `403 mesh_seat_unpinned`; the
  branch never pins.
- **The grants exist.** On the dialing seat, an `ssh-signing` record binds
  the key, the user and the seat's host keys; the target holds an
  `ssh-admission` record for the dialing seat; and the key is in the user's
  `authorized_keys` there. Without the signing record the sign refuses
  `no_matching_grant` although sshd accepts the key.

**Launch from a session that stays open.** The pre-issued `NetworkPolicy` and
`SshDial` are bound to the launching session (`future/0073`). Use the app,
`recipe launch --exec` (one IPC session across every step), or launch and
attach from one process. A one-shot CLI launch leaves the sandbox up with
its egress refused `capability_revoked` and one WARN per capability.

**At most four `.mesh` streams at a time per sandbox.** A fifth is
`403 mesh_stream_limit` until one closes (`MESH_STREAM_LIMIT`; `remote-gate`
peaks at 1). All sandboxes of a seat together hold at most 16 to one target; the
next is `403 mesh_target_stream_limit` (`MESH_TARGET_STREAM_LIMIT`).

**`remote-gate` from a sandbox** needs three things:
- `FLEET_LINUX_HOST=dustin@<uuid>.mesh`;
- a `tools/fleet/fleet.env` in the sandbox's clone, because the script
  sources the file before reading the variable (`future/0163`);
- `rsync` in the guest. gortyn/5.4 staged Debian trixie's arm64 `rsync` and
  the one missing library (`libpopt.so.0`) into the harness folder and put
  it on `PATH`; a pixi route is unverified.

**A host alias.** `~/.ssh/config` under `HOME=/harness` is NOT read. OpenSSH
reads the passwd home, `/root`, which is read-only (sandboxing.md; gortyn/5.4
observed it on AVF). Use `ssh -F` with a file that holds the alias FIRST and
then includes the system config, so the injected `ProxyCommand`,
`known_hosts` and `IdentityAgent` still apply:

```
Host odin-dev
  HostName c41d6486-5f89-4b3e-9e51-357baef8e1da.mesh
  User dustin

Include /etc/ssh/ssh_config
```

Then `ssh -F /harness/ssh-alias.conf odin-dev`. An alias the guest names
directly (`CONNECT odin-dev:22`) is refused `destination_not_in_policy`: only
the typed `<uuid>.mesh` name is declared.

**What the target sees.** Its admission row names the DIALING SEAT, never the
sandbox (`future/0166`), so one `ssh-admission` record admits the operator's
host dial and every declaring sandbox alike. The dialing seat's own flow row
names the sandbox. At `on`, the brokered agent lists every covered key, so
the guest can offer keys bound to other destinations before it authenticates
or exhausts the server's attempt limit. Only a key a record binds to that
seat and user is signed for (`future/0162`).

## The IPC surface and the CLI

Recipe RPCs sit at ClientFrame/ServerFrame tags **80–84** (register / remove /
list / get / launch) and **104** (`UpdateRecipe`, release-readiness T13: an
in-place update that keeps the id, a compare-and-swap on the content hash the
caller loaded, appending `recipe.updated`), all gated on `RecipeManage` (grant
tag 24; reads, manage, and launch share the grant in v1 but gate at
distinguishable dispatch sites for a future split). Get and List carry no hash:
a client hashes the descriptor it decoded, so one whose decode dropped a field
it does not know is refused rather than allowed to reset that field. A remove
names the harness folder it leaves behind (`RemoveRecipeResponse.kept_harness_folder`). Tag **60** (`get_network_policy_for_recipe`, reserved by
phase-3) resolves a recipe's declared policy — the same descriptor field
launches use, so they can never diverge. `LaunchRecipeRequest` carries the
recipe id plus one `(role, host_path)` pair per mount role;
`LaunchRecipeResponse` returns the sandbox id/kind, the three issued capability
ids, the entrypoint, and the prost-encoded setup `ExecutionReportProto`.

`proxenos-test-client recipe register|remove|list|get|policy|launch` is the
operator surface (the `pool`/`backend` subcommand precedent; each invocation
auto-discovers the session's `recipe_manage` capability).

### A terminal on a running sandbox: `sandbox attach`

`proxenos-test-client sandbox attach <sandbox>` opens the same interactive PTY
the app's terminal pane does (tag 91), in the terminal you run it from. The app
starts the program in the workspace. `sandbox attach` starts it in `/`, where an
agent cannot create files, unless `--cwd` names a folder:

```
proxenos-test-client sandbox attach hermes-fn          # a shell (/bin/sh)
proxenos-test-client sandbox attach 3e40 --arg hermes  # a program, by id prefix
proxenos-test-client sandbox attach hermes-fn --cwd /workspace --arg hermes  # the same, in the workspace
proxenos-test-client sandbox attach hermes-fn --tmux   # start or rejoin tmux session "main"
proxenos-test-client sandbox attach --tmux=work hermes-fn  # session "work"
```

- **The target** is a UUID, a unique UUID prefix (4+ hex characters), the
  exact name, or the name the sandbox was launched under: the backends name a
  sandbox `<name>-<first 8 of its id>` (`hermes-fn-8f314de0` for a
  `hermes-fn` launch), so `hermes-fn` finds it when no sandbox is named
  `hermes-fn` exactly and no id starts with it. More than one match lists the
  candidates and asks for an id. Before anything else the client prints
  `attaching to <id> (<name>)` to stderr: a short prefix or a launch name can
  match a sandbox other than the one you meant.
- **No capability to pass.** The client mints its own `SandboxExec`, scoped to
  exactly that sandbox's name and bound to its own session, so it is revoked
  when the client exits (a crashed daemon leaves it unrevoked, though no later
  session can use it: `future/0175`); the app's pane does the same. It adds
  no authority:
  the session already holds the owner's `CapabilityIssue` (ADR 0007 D2), and
  the daemon still checks that the caller owns the sandbox, then the exec
  capability, before the mode switch. It replaces the old workaround of
  minting a user-bound exec capability (`cap issue --binding user`), which
  outlived the client; `--exec-cap` still takes one, and only a user-bound
  capability can work there, since each invocation is a fresh session. Two
  edges: the capability is scoped by NAME, so it would also cover another of
  the same user's sandboxes with the identical name (the app's and `recipe
  launch`'s are scoped the same way; the id suffix makes that one sandbox in
  practice), and the client refuses to mint for a name the lattice treats as
  a wildcard (`*`, `**`, `…/**`). That refusal is defense in depth: every
  backend appends `-<8 hex>` to a sandbox's name, so no running sandbox can
  carry such a name today. That the lattice reads `*` inside a name, `?` and
  `[…]` literally, which both minting sites (this client and the app's
  `attach.rs`) rely on, is pinned by
  `sandbox_exec_names_are_literal_except_the_wildcards`.
- **Each attach is a fresh process.** Closing the terminal hangs it up
  (SIGHUP); there is no reattach (`docs/future/0019`). `--tmux` (session
  `main`) or `--tmux=NAME` is the way around it on macOS and Linux, whose
  guest images ship tmux (and `ncurses-term`):
  closing the terminal then only detaches, and the next attach with the same
  session rejoins the same shell. Every guest root is read-only, so the server
  socket goes in the tier's writable tmpfs, and the client picks it from the
  sandbox's kind. On Linux it names the server `-L proxenos-<NAME>`, so tmux
  keeps the socket in its own `/tmp/tmux-<uid>/`, which it creates 0700 and
  checks for owner and mode before use; that `/tmp` is the
  Firecracker guest's backend tmpfs, at half the sandbox's memory and
  absent from landlock's write set when the recipe mounts anything at or
  under `/tmp`. In the AVF guest, where `/` and `/tmp` are read-only
  (`future/0151`), it is `-S /run/proxenos-tmux-<NAME>.sock` (of the two
  tmpfs mounts there `/run` is the writable one, `/run/proxenos` the
  platform's). Every guest runs its execs as one uid (root), so the workload
  shares that directory with you and can pre-create the socket a later
  attach rejoins. The Windows
  (HCS) guest has no tmux; `--tmux` is refused there before anything is
  minted. The client runs `tmux -u` and sends `LANG=C.UTF-8` unless you set
  LANG, so tmux draws UTF-8 rather than `_`. Two things change with tmux:
  closing the terminal no longer stops what runs inside — Destroy or the wall
  clock does — and any process in the sandbox can drive the session
  (`send-keys`), so a pane is not isolated from the agent. Copy-mode copies
  reach your clipboard only under `--raw-output`: tmux sends them to your
  terminal as OSC 52, which the output filter drops.
- **Leaving.** Type `~.` at the start of a line (as in ssh) to detach: the
  connection closes, which hangs the program up exactly as closing the
  terminal does (`~~` sends one `~`; only when stdin is a terminal). On every
  exit the client resets the terminal modes a full-screen program leaves on —
  alternate screen (only if it was left on), mouse reporting, focus events,
  bracketed paste, kitty keyboard flags, modifyOtherKeys, cursor and keypad
  modes, colors, an open hyperlink, the character set — before it restores
  the line discipline, also under `--raw-output`. A SIGTERM, SIGINT, SIGHUP or
  SIGQUIT sent to the client ends the session the same way rather than
  leaving the terminal raw. The exit status is the program's own, 128+N if
  signal N killed it, and 255 if the session ended without one (detached, a
  signal, a failed connection); the printed JSON carries the reason. Piped
  (non-terminal) input ends with a ^D, so a shell reading it exits.
- **The output is filtered.** The sandbox's bytes reach your terminal
  emulator, and the program writing them is untrusted. The client drops:
  clipboard access (OSC 52, kitty's 5522); file transfer (iTerm2's OSC 1337,
  kitty's 5113); desktop notifications (OSC 9 — ConEmu's `9;4` progress with
  it — 99, 777); every APC, PM and SOS string, which takes kitty's graphics
  protocol with it (it can make kitty, Ghostty, WezTerm and Konsole read a
  HOST file by a path the sandbox names); tmux's passthrough wrapper (a DCS
  whose final byte is `t` and body starts `mux;`, whatever parameters precede
  it); iTerm2's tmux integration (every DCS whose final byte is `p`, which
  takes ReGIS and DECRSTS with it); kitty's own DCS family, remote control
  included (`@kitty-…`); C1 controls in any encoding (raw 8-bit or
  UTF-8-encoded, e.g. `C2 9D`); and malformed UTF-8 (overlongs, stray bytes,
  cut-off sequences), so the terminal only ever decodes well-formed text. It
  reads escapes the way a DEC/VT500 parser does (vte, tmux, xterm): a control
  character or DEL inside an escape cannot split one, and what is ambiguous
  between parsers is dropped. A dropped sequence becomes ST (`ESC \`).
  What still reaches the terminal, the same trust as `ssh` to an untrusted
  host: titles (and a host tmux's window name), hyperlinks (OSC 8, whose text
  can lie about its target), the working-directory report (OSC 7, which
  steers where the terminal opens its next tab), colors, shell-integration
  marks, CSI sequences, other DCS strings, and whatever parser bugs your
  emulator has. Inline images need `--raw-output`, which turns the filter off.
  The app's xterm.js pane loads no clipboard, file or image addon, so it needs
  none.
- Unix only (termios raw mode). It forwards `$TERM`, except Ghostty's and
  kitty's own names, `xterm-ghostty` and `xterm-kitty`: trixie's
  `ncurses-term` (in every Unix guest image) ships `ghostty`, `kitty` and
  `kitty-direct` but neither `xterm-*` alias, so they are sent as
  `xterm-256color`. `--term` sets the guest's TERM outright (`--term
  ghostty`); `--env TERM=` cannot, because the daemon sets TERM after the
  env. The window size is read from stdin (or the controlling terminal), so
  `attach … | tee log` sizes the guest right.

## The seeded defaults (`claude-code`, `pi`, `opencode`)

v1.0 seeds **three** brokered defaults (`proxenos-recipes/src/defaults.rs`) — the
machinery stays harness-agnostic, and seeding well-supported harnesses is
curation (each seed is idempotent + operator-removable, so a default costs an
operator nothing). v1.0/phase-11 overrides phase-4's single-seeded-default
*stance* (a posture, not a constraint) while keeping its empirical lesson: a
seeded recipe must work out-of-box, so a harness whose support is unproven stays
operator-registered until validated (the `claude-code-local` lesson — below, and
§"Additional brokered harnesses"). OpenCode was held back exactly this way until
its local tool-calling validated live (AVF, 2026-06-25).

- **`claude-code`** (v1.0/phase-7; stable id `...0002`) — **the flagship seeded
  default**: `endpoint_config.base_url = proxenos://broker` (translated at
  launch to the in-guest pump address — see
  [`endpoint.md`](endpoint.md)), `model_override: "proxenos/default"` (the
  `AliasTarget::Any` alias — "my best available", so a fresh install routes
  with **zero operator action**, unclassified pools included), and a
  setup+git-only egress policy of two exact hosts, `registry.npmjs.org` and
  `github.com`, HTTPS:443 (brokered inference rides the per-sandbox channel,
  not egress, so no inference destination exists in the policy; no
  `*.github.com` glob — see "SSH over port 443" under Hermes).
  The launch also sets `ANTHROPIC_AUTH_TOKEN` to the keyless placeholder, so
  that a bare interactive `claude` starts without Anthropic's hosts
  (§"Interactive Claude Code without a key"). This is the recorded-flagship
  recipe.
- **`pi`** (v1.0/phase-11; stable id `5049c0de-…`) — the same brokered shape in
  the **OpenAI-compatible** flavor (Pi, `@earendil-works/pi-coding-agent`), the
  lower-risk additional harness. Its own seed generation
  (`default-recipes-pi.seeded`), so it lands once on existing installs too.
- **`opencode`** (v1.0/phase-11; stable id `4f43c0de-…`) — the same brokered
  OpenAI-compatible shape (OpenCode, `@opencode/cli`), its own generation
  (`default-recipes-opencode.seeded`). Seeded once its Vercel-AI-SDK local
  tool-calling validated live (AVF, 2026-06-25); tool-calling quality is
  model-dependent (the `proxenos/default` Any alias routes to the operator's best
  model, which mitigates this). Full shape + runbooks in §"Additional brokered
  harnesses".
There is **no `claude-code-local` recipe** as of v1.0/0.10.5. The shared shape
the brokered seed defines (`claude_code_broker_recipe`) is also what
`claude_code_variant` clones for a **direct-to-backend** recipe (the
`claude-code-api` shape — `recipe register --base-url <url>`). A direct recipe
to a host-local *plain-HTTP* backend (the old `claude-code-local` / oMLX `:8000`
case) is structurally non-functional from inside a sandbox (`future/0016`'s
**direct-path posture** — proxy-aware clients dial the guest's own loopback, and
the CONNECT-only egress refuses plain-HTTP), so it is no longer shipped or
seeded as a recipe; the brokered `claude-code` is the way to a local model
(it routes to whatever the daemon discovers, at any port). Any already-seeded
`...0001` row on an existing install is left untouched (operator-removal-
survival; the daemon never un-seeds).

Shared operator-tunable defaults: an UNPINNED
`npm install -g @anthropic-ai/claude-code` setup (`docs/future/0015` pre-bakes
the harness into an image layer, removing the install) and `extra_env`
pointing npm's global prefix into the Work mount
(`npm_config_prefix=/harness/.npm-global`, with PATH carrying its bin dir) —
the sandbox rootfs is read-only on every backend, so a global npm install must
land in a writable mount. The Work mount is the harness's **home**
(`HOME=/harness`, `TMPDIR`, npm cache + global prefix, `~/.claude*` state):
`/workspace` is the project the harness works *on*; `/harness` is the
harness's own durable area. (Renamed from `/work` at v1.0/8.6 — it sat
confusingly beside `/workspace`, and "work" understated that the mount is a
persistent host bind, not scratch space. Pre-1.0, no installs to migrate.)

(The phase-4 seed was named plain `claude-code` through v1.0/phase-4; the
`-local` suffix landed with the phase-5 recipe arc below, and phase-7's
brokered seed reclaimed the plain name. Renames are seed-name only — stable
ids, no migration; a long-lived dev DB keeps old rows, CLI-removable.)

**Seeding is idempotent, operator-removable, AND generation-gated**: the
daemon gates each silent seed *generation* (no audit — a startup system
action, the capability-template precedent) on its own state-dir sentinel, so a
default the operator deletes does NOT come back on restart — while a later
generation's seed still lands exactly once on existing state dirs. At
v1.0/0.10.5 the live seed set is the single `default-recipes-v2.seeded`
generation (the brokered `claude-code`); the phase-4 `default-recipes.seeded`
generation (`claude-code-local`) was RETIRED (`future/0016`), but its sentinel
is left untouched on existing state dirs so an already-seeded `...0001` row
survives. The route-alias seeds follow the same pattern
(`default-route-aliases{,-v2}.seeded`).

**A seeded row never changes after it is written.** `seed_recipes` is
insert-only, so a changed builder reaches fresh installs and new
registrations, never a stored row. So a recipe stored before `future/0214` has
no agent instructions. Three reseed generations once flipped stock
rows to the current builder (`default-recipes-vm-floor.seeded`, byzantion/8.3;
`default-recipes-pi-enumerate.seeded`; `default-recipes-exact-github.seeded`,
`future/0148`). They were removed on 2026-10-12 (release-readiness F3, operator
ruling) because a reseed targets today's builder: any later widening of the
default (an egress host group made default, say) would reach upgrading installs
as hosts they never chose. An install
that ran any build from 0.27.1 through 0.29.x already holds the rows as 0.29.x
seeded them.
One that never did keeps its older rows: from before 0.20.0 the seeded
`claude-code`, `pi` and `opencode` name a kind that does not exist, and do not
launch; from before 0.23.0 Pi keeps its one pinned model instead of listing the
broker's models; from before 0.27.1 the seeded rows keep `*.github.com`. Only
the glob is named at startup (the WARN below). For any of them, upgrade through
0.29.x first, or remove and re-register the seeded recipes. **Registered copies keep the glob:** a recipe registered before
2026-09-24 from the `claude-code` base (`recipe register`, including
`--interactive`) still allows `*.github.com` until it is removed and registered
again.

### Where each agent has answered

The table shows when each built-in agent last answered, as far as a file in
this repository records it. In six of the nine cells the agent ran in a sandbox
and answered from a model. The other three are Claude Code on macOS, see below;
Pi on Windows, which was installed and started there, with no answer recorded;
and OpenCode on Windows, with no run recorded. The built-in recipes reach a
model through Proxenos's own endpoint. For Claude Code
on macOS, the file records only that the agent wrote a file; the text of pull
request #1193 tells of such a run with a local model. There can be later runs
that no file here records.

| | macOS | Linux | Windows |
|---|---|---|---|
| Claude Code | 2026-12-29, it wrote a file ([t4/22](../prds/release-readiness/owed/t4/22-the-app-opens-every-agent-in-the-root-folder.md); the local model: #1193) | 2026-12-29, opened from the app on a computer that was itself a virtual machine, with a local model (the ledger's `rr-operator-3290`) | 2026-07-22 ([byzantion/9.10](../prds/byzantion/phase-9-writable-workspace.md)) |
| Pi | 2026-12-29, 1.10.0 ([t4/21](../prds/release-readiness/owed/t4/21-pi-and-opencode-answer-when-opened-from-the-app.md)) | 2026-12-29 (t4/21) | no answer recorded; it was installed there in October 2026 ([T4b](../prds/release-readiness/results/T4b.jsonl)) |
| OpenCode | 2026-12-29, 2.5.1 (t4/21) | 2026-12-29 (t4/21) | no run recorded |

The text of pull request #1158 names versions for Linux: OpenCode 2.5.1 answered
in four of four launches and Pi 1.10.0 in its one, in Firecracker micro-VMs.

## Egress host groups (release-readiness F3, `future/0093`)

The seeded allow-list stays `registry.npmjs.org` + `github.com`. A recipe
that needs a toolchain adds a **host group**: a closed, compiled-in set of
exact hosts (`proxenos_capabilities::EgressGroup`), each reached as HTTPS on
443. Groups are vocabulary, never authority. A recipe stores plain
destinations, and admission reads only the stored policy, so a release that
changes a group can never widen a stored recipe. Every group is opt-in
(operator ruling, 2026-10-12).

| id | label | hosts |
|---|---|---|
| `node` | Node.js (npm, pnpm, Yarn, Bun) | `registry.npmjs.org`, `registry.yarnpkg.com`, `repo.yarnpkg.com` |
| `github` | GitHub (git over HTTPS) | `github.com` |
| `github_api` | GitHub API | `api.github.com` |
| `github_downloads` | GitHub downloads and releases (requires `github`) | `codeload.github.com`, `raw.githubusercontent.com`, `release-assets.githubusercontent.com` |
| `python` | Python (pip, uv) | `astral.sh`, `releases.astral.sh`, `pypi.org`, `files.pythonhosted.org` |
| `rust` | Rust (cargo, rustup) | `sh.rustup.rs`, `static.rust-lang.org`, `index.crates.io`, `static.crates.io` |
| `go` | Go (modules) | `go.dev`, `dl.google.com`, `proxy.golang.org`, `sum.golang.org` |

- **Adding one.** In the app's recipe editor, **Host groups** shows each
  group as full, partial (`n/m` hosts already allowed) or absent. Clicking a
  partial or absent group appends its missing hosts, and those of any group
  it requires, as HTTPS:443 rows. Clicking a full group removes its own
  HTTPS:443 rows, unless a group that requires it still has any of its
  hosts in the recipe (the hint names it and its `n/m`). Save as usual. The recipes table's **Egress** column shows the groups each recipe
  reaches.
- **Every host is measured.** `live_macos_egress_group_smoke` installs each
  group's toolchain and a package inside an AVF sandbox whose policy is
  exactly that group, and prints the hosts allowed, denied and never used
  (`PROXENOS_LIVE_AVF_TESTS=1 PROXENOS_EGRESS_GROUP_SMOKE=all`). A group's
  host list is what that run needed, nothing more.
- **Go's proxy relays.** `proxy.golang.org` fetches an unknown module from
  whatever site its path names, so a sandbox with the `go` group can make it
  contact any website, with no token. The group's description says so.
- **No group ever holds** a cloud inference host (brokered inference is not
  egress), an SSH-over-443 endpoint (`ssh.github.com`, `altssh.gitlab.com`),
  a `.mesh` name or a glob. A host belongs to exactly one group, which is the
  closed key `future/0214`'s egress notice files a refusal under (or
  `unlisted`).
- **A stored wildcard is named on every start.** A stored row never changes,
  so a `*.<domain>` row (a pre-0.27.1 seeded `*.github.com`, or one an
  operator registered) stays until someone narrows it. Each start, proxd
  logs one WARN per wildcard row of every stored recipe, seeded or not,
  enabled or not. The WARN says what the wildcard admits, and for a
  wildcard that admits `ssh.github.com` on 443 (`*.github.com`, or broader)
  that it reaches GitHub's SSH-over-443 endpoint (git over SSH without an
  SSH grant). It names the remedy: exact hosts or a group, or
  remove and re-register a seeded recipe. The row is still allowed (operator
  ruling, 2026-10-12).
- **The editor shows the same warning.** In the recipe editor, every
  wildcard row carries a **⚠ wildcard** badge; clicking it shows the WARN's
  text for that row. Both come from one rule,
  `proxenos_capabilities::wildcard_note`, which the app core reads per row
  (on open, after an edit pauses, after a group click); the frontend holds
  no copy of it.

## The recipe arc (v1.0/phase-5 → completed at phase-7)

"Local + API" is not a recipe configuration — it is *routing*. The phase-5
transitional arc (design-notes decision 3) completed exactly as designed:
plain **`claude-code`** arrived at phase-7 pointed at the brokered endpoint,
and the local/API distinction dissolved into routing policy (which pool the
alias resolves to, whether an `allow_hosted` alias opens the gate):

| Recipe | Status | Auth |
|---|---|---|
| `claude-code` | **seeded** (above) — the brokered default | none in-guest (the keyless placeholder dies at the endpoint's ingress; hosted pools authenticate via the backend's bind-time credential, daemon-side) |
| ~~`claude-code-local`~~ | **RETIRED** (v1.0/0.10.5) — no longer a recipe; direct-to-local-plain-HTTP is non-functional in-sandbox (`future/0016`). Use brokered `claude-code` for local models | — |
| `claude-code-api` | **documented + operator-registered** (`claude_code_variant` / `recipe register --base-url`); NOT seeded — a direct-to-HTTPS-backend recipe | brokered API key via a launch-issued handle |
| `claude-code-interactive-broker` | **documented + operator-registered** (`claude_code_interactive_broker_variant` / `recipe register --interactive`); NOT seeded — a **brokered** recipe (local inference) carrying an API key for the interactive TUI's own startup gate (`future/0030`) | `sk-ant-api` key via a launch-issued handle — for claude's hardcoded preflight/auth gate, NOT the inference hop (still keyless-to-local) |
| `claude-code-subscription` | **runbook mount pattern** (below): operator-registered from the `claude-code` base, with the API flavor changed; live-validated 2026-09-25 from the Pi base; no recipe artifact ships | Claude Code's own OAuth, logged in inside the guest |

A broker-targeted `claude_code_variant` (e.g. an OpenAI-flavor brokered
recipe via `recipe register --base-url proxenos://broker`) derives **no**
egress destination and **refuses `--credential`** — the endpoint strips
client auth at ingress, so a launch-issued key would be pointless exposure in
the guest env.

**Two operator runbook notes from the 7.4 live runs:**

- **Alias names are harness-visible.** The recipe's `model_override` rides
  `$ANTHROPIC_MODEL`, and Claude Code derives request feature flags from the
  model *name*: an opaque alias name made it send the `effort` parameter,
  which the strict hosted API 400s for haiku. Name hosted-facing aliases
  something the harness understands — e.g. an alias literally named
  `claude-haiku-4-5` targeting the dated catalog id
  (`claude-haiku-4-5-20251001`), which is also a worked example of the
  documented alias ▸ exact-model shadowing.
- **Classification is graduation, not onboarding.** The seeded
  `proxenos/default` (`Any`) routes unclassified pools, so nothing blocks a
  fresh install; `pool override set` (`set_class_override`) is how an
  operator graduates to the meaningful `proxenos/<class>` floors — the
  destination, not the starting requirement.

### `claude-code-api` (the operator runbook)

The brokered-key recipe is **registered, never seeded**: its
`CredentialHandleRef` names a per-deployment credential UUID, which no seed
row can carry — a half-broken seed is worse than one documented `register`
command. The CLI shape (`claude_code_variant` builds the descriptor: the
base-url override derives the matching egress destination; `--credential`
fills the flavor's API-key slot):

```console
# 1. Enroll the key (prompts on stdin; sk-ant-api* — see the subscription
#    section for why an sk-ant-oat* token is refused). Note the printed id.
proxenos-test-client credential enroll --provider anthropic --kind api_key \
    --label anthropic-api --manage-cap <credential_manage cap>

# 2. Register the api variant with the handle REF (the recipe row stores
#    the credential's UUID, never bytes).
proxenos-test-client recipe register --name claude-code-api \
    --base-url https://api.anthropic.com --model claude-haiku-4-5 \
    --credential <credential id>

# 3. Launch; the harness finds $ANTHROPIC_API_KEY injected.
proxenos-test-client recipe launch <recipe id> --workspace <dir> --harness <dir>
```

At launch, `recipe_launch` mints the session-bound handle and the
supervisor's post-handshake `CredentialEnv` injection delivers the key —
inside the guest only, never in the recipe row, the OCI spec, or the kernel
cmdline. The inference HTTPS rides the CONNECT egress to the derived
`api.anthropic.com:443` destination (the `future/0016` plain-http limitation
does not apply to a real `https` endpoint). This is the **flagship live
path**: `drive_live_claude_code_api_flagship` (carried by both live suites)
registers exactly this recipe programmatically and proves enroll → launch →
in-guest exact-value key → `claude -p` round-trip → sandbox-attributed
`handle.used` — the first fully-working in-sandbox harness round-trip
(first validated live on AVF, 2026-06-11 UTC: the in-guest reply arrived
through the CONNECT egress with the brokered key).

### Interactive Claude Code without a key

With the keyless placeholder in `ANTHROPIC_AUTH_TOKEN`, interactive `claude`
gets past its first-run check of `api.anthropic.com` and does not ask for a
login. The launch sets it, for a recipe of the Anthropic flavor that uses
`proxenos://broker` and has no credential for `ANTHROPIC_API_KEY`; the endpoint
strips it like every client sign-in. It is not the endpoint's own key
(`http-listen.key`): that one is for programs on the host, and a launch never
hands it to a sandbox. Seen with Claude Code 2.1.358 on macOS (2026-12-28): a bare
`claude` read a file and answered from a local model, with Anthropic's hosts
closed. No page of Claude Code's docs promises this, and the recipe installs
npm's newest version, so a later one can change it.

- **At the first start it asks four things:** text style, use of the API key
  found in the environment ("No" is right), safety notes, and trust of the
  folder. The trust question has "No, exit" preselected: choose "Yes".
- **Never beside a real key.** Claude Code may use the token instead of the key,
  so a recipe with a credential for `ANTHROPIC_API_KEY` does not get the
  placeholder. A value of your own for `ANTHROPIC_AUTH_TOKEN` in `extra_env`
  always wins.
- **Recipes that are already stored get it too**, at their next launch: the
  recipe itself does not hold it. It takes about 60 bytes of the guest's kernel
  command line; a recipe of yours that was that close to the limit is refused
  with a message that names `extra_env`.

### Claude Code's context window

Claude Code does not know the model name `proxenos/default` and assumes a window
of 1,000,000 tokens for it. The recipe therefore sets
`CLAUDE_CODE_MAX_CONTEXT_TOKENS` to `131072`, as an entry of `extra_env` that you
can see and change in the recipe editor under "Extra environment". Claude Code's
docs say that it then compacts the conversation to fit that number. Seen with
Claude Code 2.1.358 on macOS (2026-12-29), with the variable set by hand and not
by the recipe: it reports a window of 131,072 with it, and of 1,000,000 without
it. A compaction at that number was not tested.

- **The number is a claim, not a measurement.** It is right for a model with a
  window of 131,072 tokens. For a smaller model it is too high: set the entry to
  the model's own window, which the app's list of pools shows in short form
  (`128k` is 131,072; enter the full number). For a larger one Claude Code
  compacts earlier than it must. A brokered recipe that you register with `--model`
  has the same number, whatever model that name reaches.
- **LM Studio:** the list of pools shows the largest window that the model can have.
  A loaded model can have a smaller one, so take the number from LM Studio itself.
- **Recipes that are already stored do not get the entry**, nor does a new one that you
  start from the editor's blank form. Add it in the editor. It takes about 54 bytes of
  the guest's kernel command line.
- **A recipe that goes straight to a provider** (`recipe register --base-url`) does
  not have the entry. If Claude Code may not know the model there, for example on a
  server of your own, add the entry with that model's window. If you change the base
  URL in the editor instead, remove the entry yourself.
- **oMLX can still refuse a prompt when the Mac is short of memory**, before the
  window is full. Its message begins with "oMLX prefill memory guard rejected this
  prompt". For a refusal in words it does not know, Claude Code's docs give this
  way out: `/rewind` to before the refused prompt, then `/compact`. Not tested with
  this message.

[`future/0343`](../future/0343-claude-codes-context-window-is-one-fixed-number.md)
tracks a better way than one fixed number.

### `claude-code-interactive-broker` (the operator runbook)

For a sandbox that is to use a real `sk-ant-api` key for Claude Code's own
startup check. A local model does not need it ("Interactive Claude Code without a
key", above).

`claude -p` (the M10.1 flagship) brokers cleanly from the seeded keyless
`claude-code` recipe. **Interactive `claude`** (the TUI, e.g. launched from the
app's terminal pane) did NOT without the token: Claude Code v2.1.185 makes a
hardcoded startup connectivity/region preflight to `api.anthropic.com` + `platform.claude.com`
that **ignores `ANTHROPIC_BASE_URL`**, and its interactive auth gate validates
`ANTHROPIC_API_KEY` against that same hardcoded `api.anthropic.com` — so the
keyless brokered recipe fails closed ("Unable to connect to Anthropic services"
→ exit 1, or, with the preflight hosts allowed but no key, "Not logged in · Run
/login"). The full diagnosis is `docs/future/0030`.

The fix is a **brokered** recipe that additionally satisfies claude's own
startup gate — built by `claude_code_interactive_broker_variant` /
`recipe register --interactive`. Inference still routes to a **local pool**
(broker URL + the `proxenos/default` alias, over the per-sandbox channel); the
key is for claude's preflight + auth gate ONLY, never the inference hop (which
stays keyless — the endpoint strips client auth at ingress, unchanged). Three
things are required, all encoded by the builder except the one-time approval:

1. **A real `sk-ant-api` key** (`sk-ant-oat*` subscription tokens are refused —
   see the subscription section). Enroll it; note the printed id.
2. **Egress to `api.anthropic.com` + `platform.claude.com`** (the builder adds
   both, HTTPS:443, on top of the npm+github base).
3. **A one-time in-TUI key approval.** Claude Code gates an env-supplied key
   behind `customApiKeyResponses.approved` in `~/.claude.json` (the
   last-20-chars-of-key identifier): a human clicks "use this API key?" once in
   the TUI, or the file is pre-seeded into the recipe's `HOME` mount.

```console
# 1. Enroll the sk-ant-api key (prompts on stdin). Note the printed id.
proxenos-test-client credential enroll --provider anthropic --kind api_key \
    --label anthropic-interactive --manage-cap <credential_manage cap>

# 2. Register the interactive-broker recipe (broker-only — NO --base-url;
#    --credential REQUIRED). Inference still brokers to a local pool.
proxenos-test-client recipe register --name claude-code-interactive \
    --interactive --credential <credential id>

# 3. Launch and attach interactively (the app terminal pane, or a PTY attach);
#    approve the key once on first prompt.
proxenos-test-client recipe launch <recipe id> --workspace <dir> --harness <dir>
```

**Caveats:**

- The sandbox now has egress to `api.anthropic.com` + `platform.claude.com`
  (auth + telemetry). This is CONNECT-passthrough — the egress proxy never sees
  the key or the inference traffic.
- Some of claude's **auxiliary** calls (e.g. hardcoded-haiku title generation)
  do not carry `model=proxenos/default`, so they route **"unresolved"** at the
  broker and do not broker — only the **main inference** routes to the local
  pool. (Verified live 2026-06-21: the TUI's main reply came from a local LM
  Studio pool with a sandbox-consumer `route.decided`.)
- A **$0-balance key still authenticates** the gate (validation ≠ billing), so
  this is cost-safe for the gate itself; the auxiliary "unresolved" calls that
  reach real Anthropic are the only metered surface.

### `claude-code-subscription` (the mount-pattern runbook)

**Normative: the broker NEVER stores or injects a subscription OAuth token.**
`credential enroll` and `rotate` hard-refuse `sk-ant-oat*` values, pointing
here. (Policy basis, as of **2026-06-10**: Anthropic's consumer-subscription
terms tie Claude Pro/Max OAuth tokens to the official client's own
interactive use; extracting one into an external secret store / injection
pipeline is the arbitrage pattern the enforcement targets. The refusal is
conservative by construction — if the posture relaxes, the refusal is one
guard to lift; the reverse migration would be a breach cleanup.)

The compliant pattern is a **mount, not a credential**: Claude Code's own
login state lives in its `HOME`, which is the recipe's `harness` folder, and
Claude Code manages its own token lifecycle from its own files. Proxenos never
reads them, and there are **no `credential_handles`** — nothing for the broker
to hold.

**Decision (2026-09-24, operator): the runbook covers the VM tier.** It was
recorded container-only at byzantion/8.3, and since byzantion/9.3 that was a
normative choice rather than a capability limit (invariants.md §Sandboxing,
the VM-floor bullet). The operator widened it: a subscription dev sandbox runs
on the virtualized tier like every other harness. What persists
depends on how the tier realizes the `harness` role:

| Tier | `harness` folder | The login |
|---|---|---|
| Linux Firecracker, Windows HCS | the recipe's harness image | persists across launches (recent writes may be lost if the host or proxd crashes) |
| macOS AVF | a host folder (virtio-fs) | persists across launches |

**The dev-sandbox recipe** (validated live on mac-dev AVF, 2026-09-25, when it
was registered from the Pi base — the recorded run below; from the `claude-code`
base it has not been run live yet):

- **`proxenos://broker` with `api_flavor: openai_compatible`.** The OpenAI
  flavor is the trick. A brokered recipe injects its flavor's three variables
  and `extra_env` cannot override them, so the Anthropic flavor would set
  `ANTHROPIC_BASE_URL` and repoint Claude Code's own inference at the broker.
  The OpenAI flavor injects none of `ANTHROPIC_*`: Claude Code talks to
  Anthropic on the subscription, its OAuth bearer never reaches proxd, and
  the per-sandbox channel still exists (it depends on the base URL, not the
  flavor), so tools inside the sandbox — `tools/offload` — can reach local and
  fleet models at `127.0.0.1:52002`. `OPENAI_MODEL` is injected unless the
  model is cleared; nothing reads it.
- **Setup** `npm install -g @anthropic-ai/claude-code@stable`; **entrypoint**
  `claude`. The setup reruns on every launch, so a fresh sandbox picks up the
  newest release on Anthropic's `stable` npm tag, which trails `latest` (on
  2026-09-25, `stable` was 2.1.274 and `latest` 2.1.283). The install lands
  beside the token in `/harness`, and the lag means a release has had time on
  `latest` before it gets there. A running sandbox never updates; destroy it
  and launch again.
  To hold a version (a regression, a rollback), replace `stable` with an exact
  version until the tag moves past it. `--ignore-scripts` does not work: the
  package's own `install.cjs` postinstall puts the native binary in place, and
  without it `claude` exits "claude native binary not installed". It would buy
  nothing anyway — the install is two packages, `claude-code` and its platform
  binary, both Anthropic's, and the one script has the same reach as the
  binary that holds the token. Baking the harness into an image layer
  (`future/0015`) is what takes the install away from the token.
- **`extra_env`**: `PROXENOS_ENDPOINT=http://127.0.0.1:52002` (no `/v1`; nothing
  injects it — `tools/offload/README.md`) and
  `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` (turns off telemetry and other
  optional traffic). Keep `extra_env` short: every entry rides the kernel
  command line on the VM tiers, and a launch whose line passes the guest
  kernel's 2,047-byte ceiling (1,952 on Firecracker, which appends 95; 1,917
  with a harness image, whose drive adds 35) is
  refused `bad_request` with the byte count (`future/0144`). This recipe's line
  measured 1,364 bytes on macOS (AVF) with agent brokering on (2026-09-25, from
  the Pi base, without a harness image). The lines have grown since, and
  Firecracker's are longer: there the longest one of a built-in recipe has 125
  bytes to spare with an image (2026-12-29).
- **Egress** (per Claude Code's network-config documentation, read
  2026-09-24; re-check when registering): required `api.anthropic.com`,
  `claude.ai`, `platform.claude.com` (OAuth token exchange and refresh;
  `console.anthropic.com` is gone), on top of the brokered base's
  `registry.npmjs.org` and `github.com`. The run used `platform.claude.com`
  (the token exchange at `/login`) and `api.anthropic.com` (everything else);
  it never contacted `claude.ai`, whose authorize page opens in the HOST
  browser. Keep it anyway: a flow the run did not exercise may need it.
  Optional, and denied unless added: `mcp-proxy.anthropic.com` (claude.ai
  connectors — about 16 denied attempts at every `claude` start),
  `*.frame.claudeusercontent.com` (Artifacts), `code.claude.com` (docs),
  `raw.githubusercontent.com` (changelog), `downloads.claude.ai` (plugins —
  one denied attempt per session). CONNECT passthrough means the egress proxy
  never sees the token.
- **Registering it.** The CLI builds the brokered Claude Code shape
  (`recipe register --name claude-code-subscription --harness claude-code`); the
  app then changes the API flavor to OpenAI-compatible and edits the setup,
  `extra_env` and hosts. **Change the flavor before the first launch:** with the
  Anthropic one the guest gets `ANTHROPIC_BASE_URL` and a placeholder
  `ANTHROPIC_AUTH_TOKEN`, and Claude Code talks to the broker, not to Anthropic.
  To check it, `env | grep ANTHROPIC` in the guest prints nothing. This base also
  brings the install command for Claude Code. The Pi base, which this runbook
  named before, brings Pi's, which fails here at every launch, because
  Pi's setup makes the folder it writes to. Register first and edit then: a CLI
  re-register discards the app's edits (`future/0142`), the flavor among them, so
  change it again before the next launch. An app save keeps the recipe's id.
  After any CLI change, press **Refresh** in the app's Sandboxes
  pane before editing — the pane does not reload on its own, and a save from a
  stale form is refused:
  `not_found` if the recipe was removed and registered again (it has a new id),
  `bad_request` if it was changed in place.
- **No agent brokering in the daily recipe.** Brokering (`--agent-brokering`
  on the CLI, or the recipe editor's brokering checkbox in the app) works —
  the run pushed nothing but authenticated to GitHub through a seat grant —
  but anything in the guest may spend it, and Claude Code does so
  unprompted: right after `/login` it cloned its plugin marketplace over
  `git@github.com`, and the broker served two signatures with no operator
  action (`future/0153`). The workspace is a host folder, so push from the
  host's own checkout instead. If a harness must push, give it a second recipe
  with brokering, a per-repo deploy key and its grant, and a GitHub ruleset on
  the default branch (require a pull request, block force-push and deletion).
  Opening the pull request is an API call with a token, not an SSH act.

**Logging in: `/login` inside the guest.** On macOS, Claude Code keeps its
token in the Keychain item `Claude Code-credentials`, and there is no
`~/.claude/.credentials.json` to mount, so the host's login cannot be carried
in. The guest login is a separate grant; the host's stays as it is.

1. **Prepare the folder before the first launch.** A dedicated harness folder,
   never a project tree and never shared between recipes; `chmod 700`; and on
   a Mac, `tmutil addexclusion <folder>`. Time Machine backs up `~/.proxenos`,
   and a token in a backup or local snapshot outlives deleting the folder.
2. **Use a dedicated clone as the workspace**, never your main checkout:
   `git clone <main checkout> <dir>` on the host (a local clone hardlinks the
   objects, so it is cheap), then `git -C <dir> remote set-url origin <the
   GitHub URL>`. `/workspace` is a live read-write host folder, so a `git
   clean -fdx` or an `rm -rf` in the guest destroys uncommitted work in it at
   once; a separate clone keeps that away from your main checkout. Not a
   `git worktree`: its `.git` is a file naming a path in the main repository
   that the guest cannot see, so git fails inside the sandbox. Commits made in
   the guest are unsigned (no key there); commit or re-sign and push from the
   host side of the clone (the daily recipe has no agent brokering). Keep the
   clone in Time Machine (only the harness folder is excluded).
3. **Launch and attach** (the app's terminal pane runs `claude`), choose the
   subscription login, open the printed URL in the host browser, and paste the
   code back into the terminal. Later launches start logged in.
4. The file lands in `/harness/.claude/.credentials.json`, which on a binding
   tier is the host folder: mode `600` in the guest and on the host, owned by
   the daemon user. **That folder now holds a subscription token in
   plaintext.** What bounds it: the egress allow-list reaches only the token's
   issuer, the npm registry and GitHub (anonymous over 443), and no `ANTHROPIC_*`
   variable exists in the guest, so no part of the session reaches the broker.
5. **Retiring the login:** `/logout` in the guest, destroy the sandbox, delete
   the folder. Revoke the session from the claude.ai account if the folder
   may have leaked.

**Known gaps**, each a reason a guest session differs from the host one:

- User-level config does not carry over: host hooks name `/Users/…` paths and
  `exec python3` (the guest has no Python), so they fail open; the statusline
  command is a host path; memory is keyed by project path (`-workspace` in the
  guest, not the host's checkout path); plugins such as `rust-analyzer-lsp`
  need their binary inside the guest.
- Toolchains install into the `harness` folder as userland — rustup (hosts
  `static.rust-lang.org`, `sh.rustup.rs`, `index.crates.io`,
  `static.crates.io`, `*.githubusercontent.com`) and pixi/conda-forge for the
  C toolchain, `protoc`, z3, dbus, Python and rsync (tmux is in
  the macOS guest image). The pixi route is unverified.
- Closing the terminal pane ends the running `claude` (no PTY reattach,
  `docs/future/0019`), but the conversation survives: attach again and
  `/resume` reopens it. `/resume` lists the conversations of the folder
  `claude` was started in. Those from before the app started it in the
  workspace belong to `/`, where `sandbox attach <sandbox> --arg claude` still
  starts it. To keep an in-flight turn running across a closed terminal,
  attach from the CLI with `--tmux --cwd /workspace` and run `claude` inside it
  (§"A terminal on a running sandbox"); every Unix guest image ships tmux,
  and on the macOS guest the client puts its socket directly in `/run`, the
  guest's writable tmpfs (`future/0151`).
- `remote-gate` runs from a sandbox since gortyn/phase-5
  (§"Declaring a fleet seat"). It needs a hand-written `fleet.env` and a
  staged `rsync` (`future/0163`), and it PASSED `fast` from AVF to odin-dev
  at gortyn/5.4.

**Recorded run (2026-09-25, mac-dev, AVF, proxd `928e69b` / 0.27.1, app
`1755b2da`, enforcement `on`, Claude Code 2.1.282).** The recipe was registered
from the Pi base with `--agent-brokering --ssh github.com` for the run, then
its entrypoint, setup, `extra_env` and hosts were edited in the app.

- *Before any token existed*, a CLI-launched sandbox of the same recipe on the
  same folders (`recipe launch --exec`) checked: no `ANTHROPIC_*` in the guest;
  `OPENAI_BASE_URL`, `PROXENOS_ENDPOINT`, the traffic switch and
  `SSH_AUTH_SOCK` present; a 1,364-byte command line; `offload` reaching
  frigg's `gpt-oss-20b` through the channel, with a sandbox-attributed
  `route.decided`; `ssh -T git@github.com` answered through the brokered agent,
  which offered exactly the granted key (`grant.allowed` for the GitHub
  signing grant, posture `on`); and a read-only `/tmp`, guest-owned files on
  `/harness`, and a tmpfs guest root can mount on `/scratch`. Setup took 7–9 s.
  The first setup used `--ignore-scripts` and failed, as described above.
- *Login*: a subscription `/login` through the host browser; the token
  exchange went to `platform.claude.com`, the file landed at
  `/harness/.claude/.credentials.json` (`600`, host folder `700`, excluded from
  Time Machine), and nothing appeared in the workspace. One prompt was answered
  on the subscription. `/status` first reported "Failed to load usage data" and
  loaded after that first turn, with no egress denial involved.
- *No broker contact*: zero `route.decided` rows for either app-launched
  sandbox, and the terminal attach's audit rows carry only an argv hash.
- *Persistence*: closing the pane and attaching again, `/resume` reopened the
  conversation; a fresh sandbox on the same folder started logged in, with no
  token exchange, and answered a prompt.
- *Finding*: Claude Code spent the brokered agent unprompted (`future/0153`),
  which is why the daily recipe was re-registered without brokering.

**Normative: subscription auth is interactive-recipe-only — NEVER
strategos/automation-driven.** A flat-rate subscription token driving
automated agent loops is precisely the pattern the upstream enforcement
targets; Proxenos will not route automation through it. Automation uses
`claude-code-api` (metered, brokered) or local inference. **Ruling
(2026-09-24, operator):** a headless `claude -p` that the interactive
session itself spawns — `/draft-critic`, `offload stage` — is allowed only
when the operator initiated it from that session; nothing schedules, loops or
fans out `claude -p` on the subscription.

## Additional brokered harnesses — Pi and OpenCode (v1.0/phase-11)

Phase-11 adds two more agentic harnesses as **brokered, local-model-only**
recipes on the phase-4 machinery — **Pi** and **OpenCode**. Both speak the
OpenAI chat-completions protocol (`ApiFlavor::OpenAiCompatible`, which the
phase-7 endpoint serves at `POST /v1/chat/completions`) over `proxenos://broker`,
and both have first-class non-interactive modes, so the standard provision/exec
path covers them — neither needs the
[`future/0030`](../future/0030-terminal-pane-broker-env.md) interactive-broker
carve-out (that exists only for Claude Code's hardcoded TUI preflight). They are
clones of a shared brokered shape (`openai_broker_recipe`): keyless
(`credential_handles: []` — the endpoint strips client auth at ingress),
`model_override: "proxenos/default"` (the Any alias), the workspace/harness
mounts, `harness_egress_policy` (setup + git only — **no inference destination**,
the structural proof that cloud inference is denied; brokered inference rides the
per-sandbox channel), and the HOME/TMPDIR/npm env on the writable harness mount.

### Endpoint-redirect: the one new piece of work (config-file from env)

Claude Code takes its endpoint from `ANTHROPIC_BASE_URL` (env), which the recipe
already injects. Pi and OpenCode are **config-file-driven** and **ignore
`OPENAI_BASE_URL`** for their base URL — established empirically (primary
sources):

- **Pi** reads its endpoint from `~/.pi/agent/models.json`; there is no
  `--base-url` flag and the maintainer explicitly **declined** an
  `OPENAI_BASE_URL` env override (`earendil-works/pi#8`, closed via the
  config-file solution). Env vars supply only the API key.
- **OpenCode** resolves its base URL from `opencode.json`
  (`provider.<id>.options.baseURL`) only — its `provider.ts` reads no
  `OPENAI_BASE_URL`; env supplies only the key (via `{env:OPENAI_API_KEY}`).

So each recipe's `setup_command` **writes the config file at launch from the
injected `$OPENAI_BASE_URL` / `$OPENAI_MODEL`**. Reading the value the
env-injection already computes means the file and the env can never diverge, and
the broker sentinel's launch-time translation (`proxenos://broker` →
`http://<guest-addr>/v1`, the `/v1`-suffix convention) is the single source of
the address — never a literal in the recipe row.

Two mechanisms realize that, per harness:

- **OpenCode** uses the unquoted `sh -c` heredoc (`config_write_then_install`):
  the shell expands `$OPENAI_*` *into* the file at setup time.
- **Pi** generates its config with `node -e` instead, reading the same values
  from `process.env` at runtime — because Pi's config carries a model *list*,
  which is enumerated from the broker rather than expanded from one variable
  (below). Inside the `'…'` the shell expands nothing, so the two mechanisms are
  mutually exclusive, not layered.
- **Hermes** (registered, not seeded — §"Hermes Agent") uses Pi's mechanism:
  the install's own Python reads `os.environ` at runtime. Its reason differs:
  it edits a few keys inside a file the installer creates, and the operator owns
  the rest, so a whole-file heredoc would clobber the operator's settings.

**Provisioning decision (recorded): setup_command-writes-config-from-env, NO
recipe-schema change.** Both harnesses force a config file, which the phase-11
PRD names as the trigger to *consider* a `config_files` descriptor field — but
that resolves to "not yet":

- The existing `setup_command` (a literal argv run with the injected endpoint
  env present and write access to `HOME=/harness`) is already sufficient: a
  short `sh -c` heredoc writing one JSON file is mechanically identical to what
  the seeded `claude-code` already does for its npm install. **Zero new
  normative surface** — no migration, no proto tag, no codec round-trip, no
  validation rule, no audit kind.
- A `config_files: Vec<{guest_path, template}>` field is a one-way-harder door:
  a new struct + an append-only proto tag (permanent), codec + proptest
  coverage, path/template validation, and a templating decision — frozen into
  the wire contract for N=2 cases a shell wrapper already covers. That spends the
  freedom to change the surface for no consumer.
- The trigger to generalize is crisp and the migration is additive: a **third**
  config-file-driven harness, or the first config a `setup_command` genuinely
  can't express (a binary file, a non-shell-expressible value). At that point
  `config_files` is a clean additive field and these two recipes migrate their
  heredoc body into a `template` with no behavior change.
- **Evaluated at the third harness (Hermes, 2026-09): still "not yet".** A
  `config_files` template writes whole files when the sandbox is created,
  before setup runs. Hermes's config is created by its installer during setup,
  and the recipe owns only a few keys in it. The field would not serve the case
  that triggered the review, so `setup_command` stays the mechanism. The second
  trigger, a config a `setup_command` genuinely can't express, has not fired.

### A new agent needs an install command, too

Find the place where the agent reads standing instructions, and add a command to
`AGENT_INSTRUCTIONS_PRESETS` that writes a file or value of our own there. Never write
over the user's text or into the workspace. Run it for real and look at a
recorded request: the model must get the text. The test that goes through every
`recipe register --harness` value and every seeded recipe fails until the new
agent has its command.

### Versions of Pi and OpenCode

Our version is a **minimum**, checked at every launch with npm's own `semver`
from the guest image:

| Installed in the sandbox's home | What the setup does |
|---|---|
| nothing, a program whose `--version` fails, or an answer without a number | installs exactly our version |
| an older one | installs ours over it |
| the same or a newer one | keeps it |

The launch's setup report prints the answer and our version. Proxenos does not
notice when a newer version breaks. **The way back** is one command in the
sandbox, with our package from the sections below, for example
`npm install -g @earendil-works/pi-coding-agent@1.10.0`; the next launch keeps
it. This holds for Pi and OpenCode only: the `claude-code` recipe looks up npm's
newest version at every launch and installs it, so an older Claude Code lasts
only until the next launch (or longer while npm cannot be reached).

- **An update offered by the agent stays.** OpenCode 1.17.11 opened with "Update
  Available" and "Confirm" preselected; 2.5.1 did not show it. A newer version
  installed that way meets the minimum, so later launches keep it.
- **`--before` fixes the sub-packages too.** Pi no longer fixes its own
  dependencies' versions, so npm takes the newest ones up to that date. This
  also keeps out later fixes of a sub-package until our version moves; the date
  moves with it.
- **Recipes that are already stored keep their text** (§"The seeded defaults"),
  and with it the old versions, the old check for exactly one version and the
  start on an OpenAI model. Pi's default can be chosen once with `/model` (in
  that Pi, 0.80.2, Enter saves it). For the rest, register the recipe again
  under a new name; it starts with an empty agent home, since the home belongs
  to the recipe's id. **Do not update the agent by hand under such a recipe:**
  the next launch puts Pi 0.80.2 back over data that the newer Pi wrote.

### Pi (`pi`) — seeded

`pi_broker_recipe()` (stable id `5049c0de-0000-4000-8000-000000000001`), seeded
as a default (`default-recipes-pi.seeded`, its own generation). The setup
generates Pi's config, then installs Pi unless 1.10.0 or a newer one is there
(§"Versions of Pi and OpenCode"):

```sh
set -e
mkdir -p "$HOME/.pi/agent"
node -e '<PI_MODELS_JS>'
# only if the installed Pi is missing or older:
npm install -g --ignore-scripts --before 2026-12-12 @earendil-works/pi-coding-agent@1.10.0
```

`PI_MODELS_JS` (in `defaults.rs`) fetches `GET $OPENAI_BASE_URL/models` and
writes `$HOME/.pi/agent/models.json` with **every id the broker returns** —
aliases first, then local `model_variant_id`s, then (with
`[mesh].use_fleet_inference`) other seats' — each as one `{"id": …}` entry
under provider `proxenos`.

- **Enumerated, not pinned.** Pi's picker offers the operator's whole routable
  set, and `--model <id>` selects among them; route aliases work as ids, and the
  endpoint's alias rewrite is visible in Pi's `responseModel`. `model_override`
  stays `proxenos/default`.
- **`~/.pi/agent/settings.json` limits the start to our models.** A bare `pi`
  takes a built-in provider's model before ours when that provider counts as
  signed in, and the placeholder in `OPENAI_API_KEY` signs OpenAI in. So the
  setup writes `enabledModels` with `proxenos/**` there, but only when the file
  does not exist or is empty: Pi keeps the user's own settings in it, and the setup
  never edits them. Pi then starts on the default that you saved, else on the
  first model of `models.json`, the recipe's; a change of the recipe's model
  works at the next launch. In `/model`, Ctrl+S saves a default, and Enter picks
  a model for that session only. The picker opens on our models, and Tab shows
  the other providers'. `pi -c` into a session whose model is gone goes to
  another provider's model, so to OpenAI, unless a default is saved: pick one
  with `/model`. An id with a path part that starts with a dot is left out of the
  list. Seen with Pi 1.10.0 on a Mac, outside a sandbox (2026-12-28). In a home
  that already has a settings file, save the default once with Ctrl+S.
- **Fail-soft.** Any failure — endpoint unreachable, non-JSON body, empty list —
  falls back to the recipe's own model as the single entry, which is
  byte-identical to the pre-enumeration config. A failed fetch degrades the model
  list; it never fails the launch. The sign of it is the line `proxenos: model
  enumeration failed` in the setup report, not the number of entries: an
  endpoint can list a single model. A recipe whose model was cleared has no
  `$OPENAI_MODEL`: its `models.json` holds only what the endpoint lists, and
  after a failure no model at all, so relaunch once the endpoint answers.
- **A launch-time snapshot, not a live view.** The list is whatever the broker
  routed at setup; the sandbox is `Lifetime::Session`, so it never refreshes.
  Two consequences seen live: a Pi launched within the fleet-view warmup window
  after a daemon restart enumerates a **local-only** list (the puller's
  staleness window is 2× `fleet_view_poll_secs`, 60s by default) — relaunching
  once the puller has run picks the fleet up; and an id whose backend later goes
  down stays listed but stops routing. Both are cosmetic in a picker, not
  errors.
- **Hosted pools are listed but not reachable.** `/v1/models` does not filter by
  sovereignty while endpoint dispatch hardcodes `allow_hosted: false`, so on a
  seat with a hosted backend Pi's picker will show ids that refuse at dispatch
  unless an alias sets `allow_hosted`. The recipe deliberately mirrors the
  endpoint's own list rather than re-deriving routing policy in a shell script.
- **Shape rules** (each pinned by a test): the JS contains **no `'`** (it is
  embedded in `node -e '…'`); env is read at runtime via `process.env`, not
  shell-expanded; and the file is written with `fs.writeFileSync`, never `>`
  redirection — the shell would create the file before node runs, so a crash
  could leave a truncated config.
- `@earendil-works/pi-coding-agent` is the canonical package (the
  `@mariozechner/*` scope is **deprecated**); `future/0015` pre-bakes it
  eventually. `--ignore-scripts` is safe — no npm lifecycle scripts, the one
  binary dep is prebuilt WASM.
- **Two failed downloads at every start** (`fd`, `ripgrep`) are harmless: the
  sandbox's network list lacks the host the files come from. Pi loses its `grep`
  and `find` tools, which are off by default, and `fd` for completing file names
  after `@`. Its read, bash, edit and write tools do not use them.
- `api: "openai-completions"` is Pi's OpenAI chat-completions provider type;
  provider key `proxenos`.
- Pi drives provider SDKs **directly** (not the Vercel AI SDK), which is why it
  is the lower-risk local harness and is seeded.

**Existing rows.** A `pi` row seeded before enumeration keeps its single
pinned model; the reseed that flipped it was removed with the others (see
"A seeded row never changes after it is written" above).

**Operator live-e2e runbook** (operator-run on GPU hardware — CI has no served
model; the phase-10 operator-recorded precedent). Launch + drive Pi's
non-interactive `-p` mode through `proxenos://broker` to a local backend:

```console
# Pi is seeded — find its id from the recipe list.
proxenos-test-client recipe list | jq -r '.[] | select(.name=="pi") | .id'

# Launch (the returned caps are session-bound — drive launch + exec from ONE
# session, the e2e-harness shape). A sandbox whose launcher exited is ended
# with `sandbox destroy <id>` from any owner session.
proxenos-test-client recipe launch <pi id> --workspace <dir> --harness <dir>

# Exec the entrypoint in non-interactive mode (the operator drives the e2e).
# NOTE: `-p` is a BOOLEAN (non-interactive); the prompt is POSITIONAL. Pi's
# default text mode renders nothing to a non-TTY stdout, so when driving it
# through `sandbox exec` (rather than a PTY attach) pass `--mode json` and read
# the `message_end` events.
pi --provider proxenos --model proxenos/default --mode json -p \
  "List the files here, read README.md, and summarize it in two sentences."
```

The e2e must show: (1) a real inference round-trip through `proxenos://broker` to
a local pool (a sandbox-consumer `route.decided`); (2) a tool actually invoked +
executed (read/edit/bash), not merely described; (3) **cloud egress denied** —
the policy carries no inference destination, so any reach for a cloud endpoint is
refused; (4) `recipe.launched` audited. On success Pi is the validated local
harness. **Recorded:** validated live in an AVF sandbox **2026-06-25** — the
`live_macos_recipe_launch_pi_broker_flagship` drive (`recipes_live_e2e_macos.rs`)
proved the in-guest config-from-env heredoc (the written `models.json` carries
the translated `127.0.0.1:52002` pump address), the brokered tool-call (Pi read a
planted magic word), the sandbox-attributed `route.decided` to a local oMLX pool,
AND **egress containment end-to-end**: a CONNECT to a non-allowlisted cloud host
(`api.openai.com`) through the in-guest proxy is DENIED at the policy gate
(`network.connection_denied/destination_not_in_policy`) — so cloud inference is
structurally impossible, not just absent from the policy. This one test's Linux
twin (`live_recipe_launch_pi_broker_flagship`, `recipes_live_e2e.rs`) is the
deferred device milestone. Another Linux run is recorded, on **2026-07-16** with
vLLM (`live_recipe_launch_pi_broker_vllm`, the close of `vllm/M3` in
`docs/prds/byzantion/vllm-backend.md`): a real tool call, and the same cloud host
denied. It ran in the container sandbox, which has since been removed (ADR 0039).

**Open questions — CLOSED live 2026-08-16** (AVF sandbox on `mac-dev`, against a
fleet carrying local oMLX pools plus odin-dev's vLLM pools over the mesh):

1. **Slash-in-model-id resolution: confirmed, and it is not provider parsing.**
   `--model fleet/code` (an operator route alias) dispatched correctly; Pi's own
   `--model <pattern>` help says it "supports provider/id", which suggested a
   `/` split would mis-parse an alias, but the live JSON event carried
   `"model":"fleet/code"` with `"responseModel":"qwen3.6-35b-a3b-vllm"` — the id
   crossed verbatim and the **endpoint** performed the alias rewrite. Raw
   `model_variant_id`s dispatch identically.
2. **The declared model id reaches the broker verbatim: confirmed** — same
   evidence as (1); the alias rewrite happens broker-side, not in Pi.
3. Pi's `~/.pi` writes + the global-install `pi` bin land on the writable harness
   mount with `pi` on PATH for the entrypoint exec — confirmed by the same run
   (`npm install` staged 140 packages under `/harness/.npm-global`, and the
   entrypoint resolved `pi` off PATH).

**Enumeration validated live 2026-08-16** (`mac-dev`, AVF): the in-guest
`GET http://127.0.0.1:52002/v1/models` returned 31 ids — route aliases, local
oMLX pools, and odin-dev's `qwen3.6-35b-a3b-vllm` / `qwen3.8-27b-vllm` over the
mesh — and the generated `models.json` declared all 31. Two prompts against two
different models both answered, and the fleet hops were confirmed **on the
serving seat**: three `mesh.inference_served` rows on odin-dev matching the run
timestamps. The fallback arm was proved separately by pointing
`OPENAI_BASE_URL` at a dead port: the config degraded to the single
`proxenos/default` entry, `node` exited 0, and the launch was unaffected.

### OpenCode (`opencode`) — seeded (validated 2026-06-25 with 1.17.11)

`opencode_broker_recipe()` (stable id `4f43c0de-0000-4000-8000-000000000001`) is
the same brokered OpenAI-compatible shape, with OpenCode's config written from
the injected env:

```sh
set -e
mkdir -p "$HOME/.config/opencode"
cat > "$HOME/.config/opencode/opencode.json" <<EOF
{"model":"proxenos/$OPENAI_MODEL","provider":{"proxenos":{"npm":"@ai-sdk/openai-compatible","options":{"baseURL":"$OPENAI_BASE_URL","apiKey":"{env:OPENAI_API_KEY}"},"models":{"$OPENAI_MODEL":{}}}}}
EOF
# only if the installed OpenCode is missing or older than 2.5.1:
npm uninstall -g opencode-ai && npm install -g --before 2026-12-10 @opencode/cli@2.5.1
```

- `model` names our model as the default. Without it a bare `opencode` picks an
  OpenAI model, for the same reason as Pi, and shows "Not Found": our endpoint
  has no `/v1/responses`. The setup writes this file whole at every launch.
- OpenCode 2 is the package `@opencode/cli`; `opencode-ai` is OpenCode 1. Both
  own the command `opencode`, so the old one is removed first. A stop between
  the two steps leaves no OpenCode, and the next launch installs it.
- **Not `--ignore-scripts`** — unlike Pi,
  OpenCode's install pulls a platform-native prebuilt binary via optional-
  dependency packages + a `postinstall` that stages it into `bin/`; skipping
  scripts would leave the `opencode` binary unstaged. The install fetches from
  `registry.npmjs.org` only (no GitHub release-asset download on the npm path).
- `{env:OPENAI_API_KEY}` is OpenCode's own env-ref syntax (no `$`, so it survives
  the heredoc verbatim); the base URL is the only field the env-injection writes.

**Seed decision — SEEDED, after live validation.** OpenCode is built on the
**Vercel AI SDK** (`@ai-sdk/openai-compatible`), whose tool-calling against
**self-hosted / local models** is widely reported unreliable — a structural risk
in the streaming/tool-call layer (open issues show the raw `/v1/chat/completions`
endpoint working via `curl` while OpenCode hangs or drops the tool call; Pi's
author names this layer verbatim as why he avoided the AI SDK). So OpenCode was
held back from seeding (the `claude-code-local` lesson: a seeded recipe must work
out-of-box) **until the gate below passed**. It did: validated live **2026-06-25**
both host-level and **in an AVF sandbox** — multi-turn tool-calling through the
broker to a local model worked cleanly (the
`live_macos_recipe_launch_opencode_broker_flagship` drive read a planted magic
word via a tool, no hang), disproving the structural-failure prediction on
capable models. So OpenCode is now seeded alongside Pi
(`default-recipes-opencode.seeded`). **Caveat:** tool-calling quality is
model-dependent — the research's failure cases were weaker models; the
`proxenos/default` Any alias mitigates this by routing to the operator's *best*
available model (the most tool-capable). This one test's Linux twin
(`live_recipe_launch_opencode_broker_flagship`) is the deferred device milestone.

**Operator-registration runbook:**

```console
# OpenCode is seeded — find its id (or register a copy under a fresh name with
# `recipe register --harness opencode --name opencode-x`).
proxenos-test-client recipe list | jq -r '.[] | select(.name=="opencode") | .id'
# (then launch + exec as for Pi; non-interactive `run`)
proxenos-test-client recipe launch <opencode id> --workspace <dir> --harness <dir>
opencode run -m proxenos/proxenos/default \
  "List the files here, read README.md, then write NOTES.md with a one-line summary."
```

**The tool-calling validation gate** (the milestone that decided seeding —
**PASSED 2026-06-25**, host-level and in an AVF sandbox). A single-turn "it
answered" smoke test passes even on broken setups — the e2e drove a **real
multi-turn tool loop** on the shipped `{model, engine, OpenCode version}` triple
and asserted:

1. A tool is actually **invoked and executed** (read/write/bash runs and OpenCode
   shows the result), not merely described.
2. **No hang** — bound with a timeout; specifically exercise a turn where the
   model returns *no* tool call (the `tool_calls: []` path that hangs LM Studio).
3. **Tool-name fidelity** — the emitted tool name resolves to a real tool (no
   casing / hallucinated-name "tool unavailable").
4. **Streaming on** (the default) — several failures are streaming-only and
   vanish in non-streaming mode, so a non-streaming pass is a false green.
5. **Multi-turn continuity** — 2–3 sequential tool calls feeding results back.
6. **Effective context window** — confirm the engine's effective `num_ctx` ≥16k
   (some engines silently default to 4k) so tool defs + history don't truncate.

**Outcome (recorded):** **VALIDATED 2026-06-25** — host-level (a
read→read-back→compute→write multi-turn loop, no hang) AND in an AVF sandbox (the
`live_macos_recipe_launch_opencode_broker_flagship` drive: the in-guest
config-from-env heredoc + the ~129 MB native-binary `npm install` through the
egress + a brokered tool-call reading a planted magic word + a sandbox-attributed
`route.decided` + the same `api.openai.com`-DENIED egress-containment assertion as
Pi). OpenCode is therefore seeded as a default. The
`--ignore-scripts`-off path is why the install pulls ~129 MB; the glibc
`opencode-linux-arm64` optional dep resolved in the Debian-trixie guest.

Treat any swap of `{model, engine, OpenCode version}` as invalidating the result.
That result is for OpenCode 1.17.11. **With 2.5.1, points 1 to 5 passed again on
2026-12-29**, in an AVF sandbox from the built-in recipe, with oMLX and
Qwen4-35B-A3B (6-bit): ten runs of `opencode run` without `-m`, all ten right.
Three had the task of the runbook above. In four, each file named the next one,
so five or six tool calls followed one another. Three asked for an answer without
a tool. No run hung, each tool called was one that the request offered, and every
request with tools asked for a stream. Point 6 was not measured: the engine
lists a window of 1,048,576 tokens, and the largest request had 23,940 bytes.
With 2.5.1 the gate has not been run on Linux or Windows.
Two questions that stood open here are answered. The recipe's config names our
model in its `models` map, and the ten runs above, without `-m`, were all
answered, so the broker's alias router takes the id that OpenCode sends. The
native binary for the guest installs and runs on arm64 (those runs) and on x86-64
(OpenCode answered on Linux on 2026-12-29, `owed/release-readiness/t4/21`; the
Linux backend runs on x86-64 only). On Windows no run of OpenCode is recorded.

## Hermes Agent (`hermes`) — registered, not seeded

`hermes_broker_recipe()` (stable id `4845c0de-0000-4000-8000-000000000001`)
runs [Hermes Agent](https://github.com/NousResearch/hermes-agent) (Nous
Research) on the brokered OpenAI-compatible shape Pi and OpenCode share:
`proxenos://broker`, keyless, the VM floor, `/workspace` + `/harness`. Hermes
is an autonomous agent with memory, skills, cron, messaging gateways and an
SSH terminal backend, so it is the harness that shows the whole containment
story at once. `recipe register --harness hermes` builds it. It is not seeded
(the decision and its reasons close this section).

### Setup: install once, configure every launch

```sh
set -e
if [ ! -x /harness/.local/bin/hermes ]; then
  if [ ! -d /harness/hermes-agent ]; then
    rm -rf /harness/hermes-agent.partial
    git clone --depth 1 --branch v2026.9.21 https://github.com/NousResearch/hermes-agent.git /harness/hermes-agent.partial
    mv /harness/hermes-agent.partial /harness/hermes-agent
  fi
  for stage in venv python-deps config path; do
    bash /harness/hermes-agent/scripts/install.sh --dir /harness/hermes-agent --hermes-home "$HERMES_HOME" --non-interactive --stage "$stage"
  done
fi
/harness/hermes-agent/venv/bin/python -c '<HERMES_CONFIG_PY>'
```

- **The install is pinned, installer included.** The tag `v2026.9.21` is Hermes
  Agent v0.21.4. The setup runs the tag's own `scripts/install.sh`, never the
  website's `install.sh`: that one is mutable, and it already differed from the
  tag's copy on the day the tag was pinned. `--branch` pins the code, not the
  installer logic.
- **The `--stage` protocol** is the surface Hermes's desktop app drives. Four
  stages run:
  - `venv`: installs uv and uv's managed CPython if missing, then creates the
    venv;
  - `python-deps`: the locked dependencies (`uv sync --locked`);
  - `config`: the `config.yaml` template, `SOUL.md` and the bundled skills;
  - `path`: the launchers in `$HOME/.local/bin`.
- **The root-layout trap.** As root on Linux the installer defaults to an FHS
  layout under `/usr/local/lib`, which is the guest's read-only rootfs. `--dir`
  overrides it (the installer prints `(explicit)`).
- **Stages skipped on purpose.**
  - `prerequisites`: `venv` and `python-deps` already install uv and CPython.
    The rest of the stage wants a C++ compiler, a Hermes-managed Node, apt
    packages and a connectivity probe to `duckduckgo.com`, none of which the
    guest has or allows. Its compiler check is also why the installer's
    one-command mode fails in the guest: the check returns 1 unguarded under
    `main()`'s `set -e`, an upstream bug (the function's own comment says it
    should only warn). The `--stage` runner turns `errexit` off around each
    stage, so a stage run doesn't abort on it.
  - `repository`: the setup clones the tag itself.
  - `node-deps`: the browser tools need a compiler and a Hermes-managed Node
    from `nodejs.org`, which stays denied. Hermes's browser tools are
    unavailable; the Python CLI does not need them.
- **The launcher is the install guard, so it is written last.** `config` runs
  before `path`, the reverse of upstream's order, so the guard means "install
  completed". A clone interrupted mid-way leaves only `.partial`, which the next
  launch discards. A failed stage fails the launch, and the next launch retries
  from the checkout. A warm launch skips the install. A tag bump never reaches
  an installed folder: that takes `hermes update` or a fresh harness folder.
- **Cost:** the cold install took ≈31 s in the 2026-09-24 probe, well inside
  the 600 s setup cap.

**Configure.** `HERMES_CONFIG_PY` runs with the venv's Python on every launch,
after the install that creates the file. It edits `$HERMES_HOME/config.yaml` in
place, from the injected env:

| Key | Value | When |
|---|---|---|
| `model.provider` | `"custom"` | every launch |
| `model.default` | `$OPENAI_MODEL` | every launch |
| `model.base_url` | `$OPENAI_BASE_URL` | every launch |
| `model.api_key` | `""` | every launch |
| `model.context_length` | `131072` | every launch |
| `terminal.cwd` | `"/workspace"` | only while absent or a placeholder (`.`, `auto`, `cwd`, empty) |

- **Every other line is the operator's.** A setting made with
  `hermes config set` or `hermes model` survives a relaunch, except the five
  `model` keys, which the env re-asserts.
- **`terminal.cwd` is a default, not an override.** Hermes applies it to its
  SSH backend too, as the remote directory, so a value the operator set (an SSH
  host's `/home/demo`, say) is kept across relaunches.
- **A missing key or block is added.** A missing file is re-seeded from the
  install's template.
- **Values are `json.dumps`-quoted**, so any model id stays valid YAML.
- **The write is safe.** It goes to a temp file and then `os.replace`, so a
  crash can't truncate the config. The file stays `0600`, Hermes's own policy.
- **Keyless.** `provider: custom` with an empty key is Hermes's
  OpenAI-compatible endpoint. The broker strips client auth at ingress anyway,
  and the injected `OPENAI_API_KEY` placeholder is not written into the file.
- **Why the `/workspace` default.** Without it Hermes's local tools work in
  `/harness` (its `HOME`), not the project. The probe saw exactly that.

### The model: at least 64K context and native tool calls

- **Hermes refuses a window under 64K** (Hermes's own
  `MINIMUM_CONTEXT_LENGTH`, 64,000 tokens) and needs native tool calling. The
  builder's default model is the `proxenos/default` Any alias, which may route
  to a smaller model or one without tool calls. **Register with `--model`.**
  The demo uses odin's
  `qwen3.8-27b-vllm`: a 131,072-token window and vLLM's `qwen3_xml` tool
  parser.
- **`context_length` is a claim the recipe makes, fixed at 131072.** The
  broker's `/v1/models` carries ids only
  ([`future/0115`](../future/0115-model-listing-metadata-for-client-side-selection.md)),
  and Hermes's own fallback for an unknown custom endpoint is 256K. The explicit
  claim also satisfies Hermes's 64K check whatever the model really serves. A
  model with a smaller window is therefore not refused at startup; it
  overflows mid-task. So the `--model` must have a window of at least 131,072
  tokens. `future/0115`'s first trigger records this case.
- **Parser note.** Hermes's config warns that vLLM's `qwen3_xml` tool parser
  combined with a reasoning parser can leak tool calls as plain text (upstream
  #72901; the escape hatch is `model.streaming: false`). The probe saw real tool
  calls with streaming on. A wrong parser fails silently, so match it to the
  model family.

### Egress and env

- **Egress is exactly the hosts the install used**, taken from the probe's
  allowed `network.*` rows, all HTTPS:443:
  - `astral.sh` and `releases.astral.sh`: the uv installer, the uv binary, and
    uv's managed CPython;
  - `github.com`: the clone;
  - `api.github.com`: uv's GitHub API calls. It is exactly this host, never a
    `*.github.com` glob (see "SSH over port 443" below);
  - `pypi.org` and `files.pythonhosted.org`: the locked dependencies.
- **Not in the list.** The brokered base's `registry.npmjs.org` (there is no
  Node step), `*.githubusercontent.com` (never used), and the installer's
  website (the tag's copy runs).
- **Denied on purpose:**
  - `nodejs.org`: the skipped `node-deps` stage;
  - `duckduckgo.com`: Hermes's web search. A denied search is a visible
    containment beat (`network.connection_denied`,
    `destination_not_in_policy`);
  - every cloud inference host: inference rides the per-sandbox channel, never
    egress.
- **Env:**
  - `HOME` and `TMPDIR` are `/harness`;
  - `HERMES_HOME=/harness/.hermes` holds config, memory, skills and sessions on
    the persistent harness mount;
  - `PATH` is led by `/harness/.local/bin`.

  There is no npm prefix. Every entry rides the guest kernel command line, so
  nothing else belongs in `extra_env`.
- **Memory persists across relaunches** because `HERMES_HOME` is on the harness
  mount. In the probe, one sandbox saved a fact and a fresh sandbox recalled it.

### SSH through the brokered agent

Hermes's SSH terminal backend (`terminal.backend: ssh`) spawns the system
`ssh` with `ControlMaster` sockets under `$TMPDIR/hermes-ssh`, `BatchMode=yes`
and `StrictHostKeyChecking=accept-new`. The remote needs bash, tar, mkdir, rm
and echo. Findings from the 2026-09-24 probe (AVF, enforcement `on`, a test
sshd declared with `--ssh localhost:2222`):

- **The injected client config applies.** Hermes's `ssh` runs the ProxyCommand
  (`proxenos-agent-entrypoint --egress-connect %h %p`) and offers the key
  through the brokered agent. At `on`, the agent lists only granted keys. An
  undeclared port is refused `403` (`destination_not_in_policy`).
- **`ControlMaster` needs tmpfs; the setup links it there.** A Unix socket
  binds on the virtio-fs `/harness`, but OpenSSH puts a master's socket in
  place with `link()`, which virtio-fs refuses (`EBADF` on `/harness` and
  `/workspace`; measured 2026-09-24 after the first granted login). Every
  connection authenticated, then died at `muxserver_listen: link mux listener
  … Bad file descriptor`, and Hermes retried: 12 served signatures for two
  commands. The setup therefore makes `/harness/hermes-ssh` a symlink to
  `/run/hermes-ssh` on the guest's `/run` tmpfs, fresh each launch. `TMPDIR`
  stays on `/harness`, and `/tmp` is on the read-only rootfs.
- **`accept-new` weakens host-key checking on a first contact, and the grant
  is the backstop.** `accept-new` on Hermes's command line overrides the
  injected `StrictHostKeyChecking yes`, but it accepts only an UNKNOWN host
  key. A host pinned in the guest's `known_hosts` (derived at create from the
  daemon user's) still refuses a changed key — `Host key verification failed`,
  before any signature is asked for. With no pin, the unknown key is accepted
  and recorded in `/dev/null` (`UserKnownHostsFile` points there), and the
  destination-bound grant refuses the signature: the broker checks the
  session-bind's destination host key against the grant set, and with no
  matching record logs `grant.denied` (`ssh-signing`, `no_matching_grant`),
  then an `agent.request` row with outcome `refused`. So an impostor sshd on a
  declared host:port is refused by ssh when the host is pinned, and on a first
  contact gets its host key accepted, but no signature. Both layers are
  recorded in the demo run below.
- **SSH over port 443: why GitHub is two exact hosts.** Egress enforces host
  and port only (ADR 0037). A `*.github.com:443` rule therefore also admits
  `ssh.github.com:443`, GitHub's SSH-over-443 endpoint, which presents
  github.com's host keys. Combine that with `--agent-brokering` and a seat
  grant for GitHub userauth (mac-dev's grant set has one), and an agent that
  accepts an unknown host key, as Hermes's SSH backend does, could sign in to
  GitHub as the operator. It never had to declare `github.com:22`.
  - **Measured 2026-09-24, without signing:** a Hermes sandbox reached
    `ssh.github.com:443`, and the host key it saw is one the GitHub grant
    names.
  - **This recipe** allows `github.com` and `api.github.com` exactly.
  - **The shared brokered base** behind `claude-code`, `pi` and `opencode`
    allowed `*.github.com` until `future/0148` (2026-09-24); it now allows
    `registry.npmjs.org` and `github.com` exactly. A copy registered before then keeps
    the glob, and with `--agent-brokering` the same reach, until it is
    re-registered.
- **Allowed hosts stay reachable at runtime.** The allow-list covers the
  sandbox's whole life, not just its setup. Asked to search the web, Hermes
  found its search and extract backends denied, then fetched the answer from
  `api.github.com` with `curl`.

### Runbook

```console
# Register (not seeded). --model: a tool-calling model with a window of at
# least 131,072 tokens; --ssh and --agent-brokering only for the SSH backend.
proxenos-test-client recipe register --name hermes --harness hermes \
  --model qwen3.8-27b-vllm

# Launch from the app, or:
proxenos-test-client recipe launch <id> --workspace <dir> --harness <dir>

# Inside the sandbox — one-shot; --yolo skips the tool-approval prompts (the
# sandbox is the containment):
hermes -z "List the files here, read README.md, and summarize it." --yolo
```

**Probe record (2026-09-24, mac-dev, AVF).** Hermes v0.21.4 ran in a sandbox on
an app-edited Pi recipe. It answered a tool-using task (ls, write, read)
through the channel in 36 s, and its `route.decided` rows carried
`actor_sandbox` and routed to odin's `qwen3.8-27b-vllm` over the mesh. The
seeding decision follows the builder's live validation, below.

**Demo record (2026-09-24, mac-dev, AVF, grant seq 8).** The registered
`hermes` recipe (built at `81fc5ef9`) ran six beats, each a fresh sandbox:
a tool-using task on odin's model with `route.decided` attributed to the
sandbox; web search refused at CONNECT while the install's `api.github.com`
stayed reachable; Hermes's SSH backend logged in to the granted test sshd
under `ssh-signing-mac-dev-hermes-demo-1`; an impostor sshd refused by ssh
while pinned and by the grant (`no_matching_grant`) on a first contact; no
key material in the guest; and memory surviving a relaunch. The run also
found and fixed the virtio-fs ControlMaster failure above. Record and
transcripts: [`docs/prds/gortyn/results/hermes-demo.md`](../prds/gortyn/results/hermes-demo.md);
the script: `tools/hermes-demo/demo.sh` (its test sshd:
`tools/hermes-demo/sshd/`).

**Seeding decision (2026-09-24): registered, not seeded — for now.**
OpenCode's precedent gates a seed on a recorded live validation, and the demo
record above is that validation. `hermes` still stays unseeded, for two
reasons the validation surfaced rather than answered:

- **The model floor.** A seed uses `proxenos/default`, which routes to
  whatever the operator has; Hermes refuses a window under 64K and needs
  native tool calls. A seeded `hermes` on a small model fails at startup,
  which breaks the rule that a seeded recipe works out of box.
- **The release cadence.** The recipe pins a tag compiled into proxd, Hermes
  releases every few days (v0.21.5 appeared during the demo), a seeded row
  never changes once written, and the setup never upgrades a
  harness folder that already has Hermes.

Hermes is expected to be a major integration, so how to seed it is designed
first: [`future/0152`](../future/0152-seeding-a-harness-that-releases-faster-than-proxd.md).

### Daily use: Flash-Next and a Rust toolchain (2026-10)

The setup the hermes-daily prove-out ran for five sessions, ending in a
5 h 20 min unattended run of 9 mutation gates
([`docs/prds/gortyn/results/hermes-daily.md`](../prds/gortyn/results/hermes-daily.md)).
AVF tier on mac-dev, inference on odin's `qwen3.8-flash-next-vllm` over the
mesh, proxd 0.28.2, Hermes v0.21.4. Where it differs from the demo setup
above, this subsection is the one that was measured.

**Register, then edit in the app.**

```console
proxenos-test-client recipe register --name hermes-fn --harness hermes \
  --model qwen3.8-flash-next-vllm
```

The CLI sets the model and nothing else this setup needs, so the rest is app
edits, and each save keeps the recipe's id. Never re-register from the CLI after
them: that discards them
([`future/0142`](../future/0142-recipe-authoring-is-split-and-each-save-discards-the-others-fields.md)).
- **Limits:** 16 vCPU and 32 GiB (the 2 vCPU / 4 GiB default is too small to
  build). `wall_time` per use: 4 h for a working day, 12 h for an
  unattended run, which the force-stop counts from create
  ([`future/0143`](../future/0143-wall-time-force-stops-a-vm-counted-from-create.md)).
- **Egress:** the six install hosts above, plus `static.rust-lang.org`,
  `index.crates.io` and `static.crates.io` for Rust, and `mcp.exa.ai` for web
  search. Nothing else was needed. Every fresh `hermes` also tries
  `models.dev`, `hermes-agent.nousresearch.com` and
  `raw.githubusercontent.com`; they stay denied, harmlessly. DuckDuckGo
  stays off (below).
- **Env:** `TMPDIR=/run` and `LANG=C.UTF-8`. `/run` is the guest tmpfs, where
  Hermes's `execute_code` can bind its socket (it fails EINVAL on the virtio-fs
  `/harness`); it is also noexec, 3.2 GiB, and root bypasses file modes there
  ([`future/0151`](../future/0151-the-avf-guest-has-no-writable-tmpfs-for-sockets.md)).
  `LANG` fixes third-party tests that assume a UTF-8 locale.

**Hermes config**, set once with `hermes config set` in the guest; it lives in
`/harness/.hermes/config.yaml` and survives relaunches:
- `delegation.max_concurrent_children`: 8 for inference-only children, 2 when
  the children build (builds, not inference, set the pace);
- `delegation.oneshot_max_children: 0` for fan-out under `hermes -z`, which
  otherwise caps a whole session at 2 children; and
  `delegation.max_iterations: 500` for long tasks;
- `auxiliary.{compression,title_generation,background_review}.provider: main`;
- `updates.check: false`, and
  `agent.disabled_toolsets: [vision, image_gen, browser, tts]` (the model is
  served language-only, and the browser needs Node);
- `web.backend: exa`: keyless, one host. The autodetected ddgs backend races
  every search engine, and on a narrow egress list a denied engine ends the
  race before the allowed one answers;
- the panoptest MCP server, written into the file by hand (`hermes mcp add`
  is interactive):

```yaml
mcp_servers:
  panoptest:
    command: /harness/.local/bin/panoptest
    args: [mcp]
    env:
      HTTPS_PROXY: ${HTTPS_PROXY}
      HTTP_PROXY: ${HTTP_PROXY}
      NO_PROXY: ${NO_PROXY}
    timeout: 1800
```

  The `env` block is load-bearing: Hermes hands a stdio MCP server only a
  short allow-list of variables, so without it cargo inside a panoptest run
  has no route out. Check with `hermes mcp test panoptest`.

**The toolchain**, a userland install under `/harness`, once per harness
folder. The guest image has no C linker
([`future/0200`](../future/0200-the-avf-guest-has-no-dev-toolchain.md)), so zig
from PyPI stands in. The stages `rustup`, `zig`, `wire` and `wrap-o1` of
`tools/hermes-daily/s2.sh` are the reproducible form:
1. `rustup-init -y --profile minimal` from `static.rust-lang.org`; rustup's
   homes default from `HOME=/harness`. Add `rustup component add rustfmt
   clippy` if the agent formats or lints.
2. `ziglang` into its own venv with Hermes's uv (`/harness/.hermes/bin/uv`).
3. A `/harness/bin/zigcc` wrapper that drops `-Wl,--fix-cortex-a53-843419`,
   `-Wl,-O1` and `--target=*`, and maps `-lgcc_s` to `-lunwind`; plus a
   `zigar`.
4. `/harness/.cargo/config.toml` sets the target's `linker` and `[env]` `CC`
   and `AR`; symlinks in `/harness/.local/bin` (first on the recipe's PATH)
   expose `cargo`, `rustc`, `rustup` and `panoptest`. No recipe env is needed.
5. `cargo install --locked cargo-nextest@0.9.137 cargo-mutants@27.1.0` (the
   versions panoptest's fixtures pin) as needed.

Traps: never `sed -i` a script on virtio-fs (the replacement lands mode
0600); a cargo target dir on `/run` fails (noexec); cargo-mutants needs
`TMPDIR` on `/harness` (it copies the tree and builds there); guest exec is
root, so tests that expect a permission error fail; the TUI's terminal may
lack `/harness/.cargo/bin` on PATH. It builds C dependencies (zstd, libgit2,
mlua) and a 426-crate workspace; code that needs glibc-only symbols does not
link.

**The serving seat's budget.** odin's backend runs at `--concurrency-budget
16`, matching vLLM's `--max-num-seqs 16`. Past about 12 agent-shaped requests
vLLM's KV state saturates: TTFT p95 rose from 4.0 s at 12 to 15.8 s at 16,
for 17% more throughput, and the overflow waits inside vLLM instead of
failing. Past the budget, requests fail with a 502
([`future/0199`](../future/0199-a-backend-budget-refuses-and-its-queue-depth-is-descriptive.md)).
A daily Hermes never came close: its fan-outs never had more than 2
requests running. A
budget change is `backend remove` then `backend register`, with about 25 s
of failed routing between.

**Streaming and thinking.** Leave `model.streaming` on: in 64 probe
requests (52 on the host path, 12 in the guest) no tool call leaked into
text (upstream #72901). Leave thinking on: with it off on the host path, the
model made only one of two requested tool calls in 3 of 13 two-tool prompts
(the guest's 12 all passed). S3 and S4 ran at `reasoning_effort: medium`.

**Known limits** (each measured in the record):
- an app quit or a closed pane ends Hermes, and a turn in flight is lost;
  `/resume <id>` restores the conversation, and the CLI's `sandbox attach
  --tmux` keeps the session
  ([`future/0019`](../future/0019-pty-reattach-after-disconnect.md)); the app
  quit leaves an idle VM holding its full allocation
  ([`future/0073`](../future/0073-session-bound-network-policy-outlives-nothing.md));
- a model restart on the serving seat answered 404, not 503, and Hermes gives
  up on a 404, so a vLLM restart ended the run
  ([`future/0194`](../future/0194-a-restarting-backend-answers-404-not-503.md));
  since release-readiness T13f a known-but-down backend answers 503 +
  `Retry-After: 60`, local or on a mesh peer, which Hermes's retry ladder
  waits out (by reading Hermes at its pinned v2026.9.21; not re-run live);
- a fork bomb in the guest wedged it until a destroy (S4); since
  release-readiness T7b a guest's forks stop at the recipe's `pids_max`
  (counted over every exec's process tree, threads included), a new exec
  still starts, and PID 1 reaps the killed tree (live-tested at a 32-task
  limit on the AVF and Firecracker tiers, not re-run at S4's scale); the
  Windows guest does not apply `pids_max` yet
  ([`future/0195`](../future/0195-the-avf-guest-has-no-pids-limit.md),
  [`future/0192`](../future/0192-sandbox-pid-1-never-reaps-adopted-orphans.md));
  `tools/hermes-daily/s4-watchdog.py` remains a fast failed launch for a
  recipe with no limit;
- after a `wall_time` stop or a destroy, an exec reply reads `internal error`
  ([`future/0196`](../future/0196-an-exec-after-a-stop-reads-internal-error.md));
- a proxd restart kills every AVF VM and nothing resumes it; the harness
  folder, the toolchain and Hermes's sessions survive, so a relaunch picks
  up the files but not the work
  ([`future/0201`](../future/0201-an-avf-vm-dies-with-proxd-and-nothing-resumes-it.md));
  the app then needs a restart to reconnect
  ([`future/0197`](../future/0197-the-app-does-not-reconnect-after-a-proxd-restart.md));
- the guest clock falls behind across a host sleep
  ([`future/0198`](../future/0198-the-guest-clock-is-not-resynced-after-a-host-sleep.md));
- a killed mutants run leaves its tree copy in `$TMPDIR`; clear
  `/harness/mutants-tmp` after a stop.

## Guest images

Every guest image carries **Node.js LTS** (v1.0/4.4): a digest-pinned
`node:24-trixie-slim` donor stage feeds `COPY --from` of the node binary + the
npm/corepack tree into the macOS, Firecracker and Windows guests — one
multi-arch index digest pins all three; bump in lockstep
(`docs/build/base-image.md`). This reversed the pre-phase-4 "Node deliberately
not here" stance (design-notes decision 4); the leaner-base/per-harness-layer
refinement stays tracked in `docs/future/0015`.

On AVF, mount destinations must be pre-baked guest mountpoints; the guest
bakes `/workspace`, `/scratch`, and — for the seeded recipes' Work mount —
`/harness` (renamed from `/work` at v1.0/8.6). (The guest-image build volume
deliberately mounts at `/proxenos-build`, NOT a path a recipe might use: a
collision with the then-`/work` mountpoint once silently dropped it from the
rootfs and the guest panicked at boot. See the comment in
`assets/macos-guest/build.sh`.)

## Audit

Four `recipe.*` kinds (three landed at v1.0/phase-4, `recipe.updated` with
release-readiness T13, `future/0268`):

- `recipe.registered` / `recipe.removed` — operator-driven registry changes.
- `recipe.updated` — the diff of one in-place update (`UpdateRecipe`).
- `recipe.launched` — links recipe id → name → sandbox id → the THREE issued
  capability ids and, since gortyn/3.2, the launch recipe's
  `recipe_content_hash` (field 8; the agent presence capability id is not in
  this row — it rides the spec's `AgentSocket` directive and `agent.request`'s
  `presence_capability`). Since `future/0214` also how the
  install command for the agent instructions ended (fields 10 and 11). Emitted only on full provision (see failure
  semantics).

All four are append-only (parity with `sandbox.*` / `network.*` /
`backend.*` / `pool.*`).

## Running a direct recipe against a local oMLX (the operator runbook)

> **There is no `claude-code-local` recipe as of v1.0/0.10.5** (`future/0016` —
> a direct-to-host-local-plain-HTTP recipe is non-functional from inside a
> sandbox). For a working local round-trip with zero caveats, just use the
> seeded brokered `claude-code` — it routes to your local backend through the
> per-sandbox inference channel, at any port. This runbook documents the DIRECT
> path (`recipe register --base-url <url>` → `claude_code_variant`) for
> host-level use and as the escape hatch; the in-sandbox direct path stays
> refused (posture, not gap — below).

The launch machinery is validated by the live e2e suites
(`recipes_live_e2e{,_macos}.rs`: a no-internet variant whose `node --version`
setup proves the guest Node payload; an opt-in `PROXENOS_LIVE_INTERNET_TESTS`
launch of the real seeded recipe that npm-installs Claude Code through the
egress proxy and runs `claude --version` in-guest; an opt-in
`PROXENOS_LIVE_OMLX_TESTS` probe that runs `claude -p` against a live oMLX;
and the 5.5 flagship `claude-code-api` run gated additionally on
`PROXENOS_LIVE_ANTHROPIC_API_KEY`).
The 4.7 live validation established:

- **Host-level claude → oMLX WORKS** (validated 2026-06-09): with
  `ANTHROPIC_BASE_URL=http://127.0.0.1:8000` (the host ROOT — never append
  `/v1`; the SDK adds `/v1/messages` itself, and a `/v1` suffix 404s
  silently), `ANTHROPIC_API_KEY` set to any value (oMLX is keyless; claude
  just needs the var), and `ANTHROPIC_MODEL` (the recipe's
  `model_override`) naming a model the oMLX serves — oMLX 404s unknown
  model names, so this knob is REQUIRED. Claude Code replied correctly
  through a real inference round-trip.
- **In-sandbox claude → host-local plain-HTTP oMLX (the DIRECT path,
  `claude-code-local`) remains refused — posture, not gap**
  ([`future/0016`](../future/0016-in-sandbox-plain-http-inference.md),
  resolved-for-brokered at phase-7): for a plain-`http://` base URL claude
  speaks absolute-form proxying, which the CONNECT-only egress refuses (a
  bodyless 400). **The seeded brokered `claude-code` is the designed way
  in** — its in-sandbox inference is live-proven on all three backends
  ("Where each agent has answered", above); this runbook's direct path stays the
  host-level / escape-hatch story.

Operator steps (host-level inference, the validated v1.0 flagship path):

1. Start oMLX serving a model (port 8000, its default — the seeded recipe's
   `http://127.0.0.1:8000`; override `endpoint_config.base_url` + the
   policy's oMLX destination for another host/port).
2. Register a variant of the seeded recipe with `model_override` set to a
   served model (check `/v1/models/status`).
3. `proxenos-test-client recipe launch <id> --workspace <dir> [--harness <dir>]`,
   then exec the returned entrypoint (`claude`) via the returned exec
   capability — e.g. `claude -p 'hello' --output-format text` for a
   non-interactive probe. NOTE: launch-returned capabilities are
   session-bound — a one-shot CLI invocation's session closes on exit
   (unless an exec is still in flight: then the session, and its grants,
   last until the exec ends, `owed/release-readiness/t13/03`) and
   cascade-revokes them (the sandbox's egress re-check then refuses every
   later connection and cuts every open one, `owed/release-readiness/t13/04`);
   drive launch + exec from one
   session (the e2e harness shape) or issue user-bound capabilities for
   cross-invocation operation. A sandbox whose
   launcher exited is ended with `sandbox destroy <id>` from any owner
   session.

## Deferred

- ~~**The brokered endpoint**~~ — **shipped at v1.0/phase-7** exactly as
  forward-declared: `endpoint_config` flipped to `proxenos://broker` with no
  schema change (the seeded `claude-code` above; deep-dive
  [`endpoint.md`](endpoint.md)).
- **Non-owner launchers** — v2 bounds pre-issuance by the launching
  principal's own authority (`attenuate`-from-held-parent).
- **A `RecipeRead` split** — reads gate on `RecipeManage` in v1 at
  distinguishable sites.
- **Per-harness image layers / operator userland** — `docs/future/0015`.

## Where to look

- `crates/proxenos-recipes/` — types, codec, store/registry, defaults,
  `resolve_launch`.
- `crates/proxenos-kernel/src/recipe_launch.rs` — pre-issuance + the launch
  flow; `src/sandbox_create.rs` — the shared create core.
- `crates/proxenos-kernel/src/dispatch/recipes.rs` — tags 80–84, 104 + tag-60 handlers.
- `crates/proxenos-daemon/tests/integration/recipes_e2e.rs` (IPC),
  `recipes_cli_e2e.rs` (CLI), `recipes_live_e2e{,_macos}.rs` (live, incl.
  the 5.5 `claude-code-api` flagship drive in `common/mod.rs`).
- `docs/prds/v1.0/phase-4-harness-recipes.md` + `phase-4-design-notes.md` —
  the normative spec + the locked decisions.
- `docs/architecture/invariants.md` — the phase-4 normative invariants.
