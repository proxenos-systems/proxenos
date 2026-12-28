# ADR 0027 — 9p symlink creation under a target-containment policy (the vendored `p9` TSYMLINK patch)

> **Status:** Accepted
> **Date:** 2026-07-21
> **Ratified:** 2026-07-21 — Ratified-by: Dustin Douglas, at the pre-9.6
> plan greenlight (the ADR-0023/0026 pattern: the same act as the work's
> greenlight; the decisions below are normative).
> **Amends:** [ADR 0026](0026-writable-host-mounts-across-vm-tiers.md)
> decisions 2 and 5 territory — the `p9` share plane's link semantics. The
> per-thread-landlock confinement model (decision 2) and the ro-Bind typed
> refusal (decision 5) stand unchanged; what changes is that the share
> plane now CREATES symlinks under a policy instead of refusing them.
> **Resolves:** [`future/0049`](../future/0049-firecracker-host-shares.md)
> **§1** (the symlink refusal — the shared-workspace asterisk from the
> byzantion/9.5 close). §2 (the 9p performance ceiling) is untouched.
> **Related:** [ADR 0023](0023-linux-microvm-firecracker-backend.md) (the
> tier this share plane belongs to), `invariants.md` "Linux micro-VM
> sandbox — Firecracker backend" (the normative recast lands with the
> implementation), the byzantion/9.5 close text in the phase-9 PRD (the
> measurement this decision consumes).
> **Amended (decisions 2 and 4, 2026-12-25):** a walk no longer leaves
> the share root, so a parent outside it is a folder that the host has
> moved out; the refusal stands. The vendored crate now also carries
> checks on names and attribute changes (ADR 0026's note of the same
> date).
> **Amended (decisions 2 and 3, 2026-12-26):** the `..` parts of a target
> come first now; a `..` after a name refuses `EACCES`. And the server moves
> no link, and no folder, to a place nearer to the share root, nor gives a
> link a second name there: `EXDEV`, which tools know as "copy instead". A
> plain file goes anywhere on the share. So decision 3's residual no longer
> holds for what a guest makes and moves. No link has to be tracked for it:
> only the two depths of a move are compared.
> **The price:** `mv` of a folder or a link to such a place copies it. If the
> share refuses the link there, or one in the folder (an absolute one, for
> example), `mv` ends with an error, keeps the source and may leave a part of
> the copy; what stood under the new name may be gone, as with any `mv` that
> copies. What only renames ends with an error, for example `git mv` and
> `git worktree move`, and so does a second name of a link at such a place. A
> move between two device numbers refuses `EXDEV` too, also between two btrfs
> subvolumes of one mount. A tool that makes a link with a `..` after a name
> gets `EACCES`.
> **What stays:** links from before this change; links that the user made,
> what leads through them, and what the user moves on the host; the same
> folder shared by another tier or by another `proxd`; a folder that the host
> shows at two depths, by a bind mount; a network folder whose host client
> reads certain plain files as links; a share inside another share, where a mount or a btrfs subvolume
> lies between the outer root and the link; one folder that the host shows
> under two device numbers. Current rule: `invariants.md`, "Symlink CREATION".
> **Amended (decision 4, 2026-12-27):** a read-only Bind is served now, and
> proxd refuses every change to it, a new link included (ADR 0026's note of the
> same date).

## Context

byzantion/9.5 measured the hole and routed around it for one of the two
roles: the `p9` crate (google/rust-p9 0.3.2, crosvm's 9P2000.L server)
answers `TSYMLINK` with an unconditional `EACCES` — a one-line policy
(`// symlinks are not allowed.`), not a protocol limit (the crate already
parses and dispatches Tsymlink/Rsymlink; opcode 16 is wired end-to-end)
and not our Landlock (which grants `from_all`, including `MAKE_SYM`).
npm AND bun both realize `node_modules/.bin` entries as symlinks, so the
harness role went guest-tmpfs-ALWAYS (the ADR 0026 decision-6 amendment)
and the SHARED WORKSPACE kept the asterisk: a project's own `npm install`
in a shared `/workspace` fails. That is not an exotic case — it is the
first thing an agent does in a Node project — and 9.6 builds the phase
flagship on the shared workspace. `future/0049` §1 recorded the fix shape
(a patched `p9` implementing TSYMLINK, QEMU virtfs's security models as
prior art) and this ADR lands the decision.

The alternatives that do NOT require touching the server were evaluated
first and dispatched (full arguments below): baking symlinks into the
base image covers only the harness's own tools (already off the share
since 9.5; `future/0015` §1 is that story) — a project's `.bin` links are
unknowable at image-build time and must live on the operator's shared
directory, the one place the server refuses. An entrypoint-time tmpfs
over `<workspace>/node_modules` is newly established as *feasible* (PID 1
can mount; only the runtime variant was rejected at 9.5) but is
ecosystem-specific and makes installed deps host-invisible. No
alternative 9p server escapes the problem: upstream HEAD still refuses
(verified 2026-07-21 against google/rust-p9 main — identical `symlink()`
body, knobless `Config`), `jetstream_p9` 0.6.0 is byte-identical
(measured at 9.5), and rs9p remains rejected for the ADR 0026 decision-2
reasons (dormant; a protocol library whose passthrough filesystem we
would have to author ourselves; tokio-async, structurally incompatible
with the per-thread landlock confinement).

## Decision

### 1. Vendor `p9` 0.3.2 and implement TSYMLINK behind a default-off knob

`third_party/p9/` via `[patch.crates-io]` — the exact `arcbox-vz`
precedent: the published crate vendored verbatim (LICENSE + provenance
retained, version stays 0.3.2 so the `p9 = "0.3"` requirement is
satisfied, workspace-`exclude`d so the gate never lints third-party
code), one patched file (`src/server/mod.rs`), and a sibling
`third_party/p9-server-hardening.patch` carrying the rationale header +
unified diff. (That file was `p9-symlink-policy.patch` until the
repo-correctness M1 batch added a second knob — a per-connection
`max_fids` ceiling; `scripts/check-third-party-drift.sh` allows exactly
one sibling patch per vendored crate, so the two share one file and it is
named for the crate, not for one of its knobs.) `p9_wire_format_derive` stays a registry dep — untouched,
not vendored.

The patch adds `Config.allow_symlinks: bool`, **default false** — the
vendored crate's default behavior is byte-for-byte upstream's, and only
the `fc_shares.rs` call site opts in. This keeps the diff upstreamable
as an opt-in knob and keeps "what did we change" answerable in one file.

**Exit strategy, stated honestly:** propose the opt-in knob upstream
(google/rust-p9); drop `third_party/p9` when a published release carries
it. Upstream HEAD shows no movement and Crostini — the crate's home
deployment — deliberately chose refusal for its own share plane, so this
vendor may be long-lived. The bump-off condition is recorded in the
`Cargo.toml` dep comment; the patch file keeps the diff re-applicable
against a future 0.3.x.

### 2. The policy is passthrough with target containment

QEMU virtfs met this exact concern and shipped security models rather
than refusal. `mapped` (symlink stored as a regular file + metadata) is
rejected: it keeps the host safe but makes host-side tools see garbage,
which defeats the point of sharing a directory the operator works in.
`passthrough` is the shape that serves sharing — and it is the less
precedented of QEMU's options, so it is taken WITH a check, not bare:

- **Absolute targets refuse `EACCES`.** A link to `/etc/passwd` or
  `$HOME/.ssh` has no legitimate role in a shared project tree.
- **Relative targets are walked lexically from the link's location**
  (component-by-component; `.` and empty skip, `..` ascends): a walk
  that ascends past the share root refuses `EACCES`. Landing exactly AT
  the root is allowed. npm's and bun's `.bin` links
  (`../pkg/bin/cli.js`) are relative and contained — they pass.
- **The parent fid must itself be under the share root** — `lookup`
  does not clamp `..` and Landlock does not restrict `O_PATH` opens, so
  a hostile client can hold a directory fid *outside* the root; the same
  check refuses `TSYMLINK` on such a fid with `EACCES` before any
  syscall. (A containment win beyond target analysis: this is the first
  server-side op that positively verifies fid-under-root.)
- **Malformed names refuse `EINVAL`**: empty, `.`, `..`, or containing
  `/` — multi-component names would break the depth math, and the
  kernel's v9fs client only ever sends single dentry components.
- The parent path and share root are both read through the server's
  existing `/proc/self/fd` handle at check time — canonical, same
  namespace, never prefix-stripped against the un-canonicalized
  configured root path.
- `EACCES` for every policy refusal — upstream's own TSYMLINK errno and
  Landlock's denial errno, so refusal semantics stay one errno on this
  plane. Creation then goes through `symlinkat(2)` on the parent
  `O_PATH` dirfd (the crate's `mkdir`/`*at` idiom); `symlinkat` never
  dereferences the target, so the server still follows nothing.

`mknod` stays refused — nothing needs it (FIFOs are refused by in-guest
seccomp anyway), and the burden of proof sits with the enabler.

### 3. The threat model, written down

**What the check defends:** not the server — the server never follows
symlinks (`O_PATH` fids, `AT_SYMLINK_NOFOLLOW` stats, and the per-thread
Landlock bounds every resolved open; ADR 0026 decision 2 unchanged). The
threat is the guest planting a link that HOST-side tools later follow:
the operator's editor, `grep -r`, a backup job, a build. Landlock does
nothing about that, because it is the operator's own tools doing the
following, outside the daemon.

**The counterweight, weighed rather than assumed:** a harness that can
write arbitrary FILE CONTENT into a shared project can already drop a
hostile `Makefile`, a `package.json` postinstall, or a
`.git/hooks/pre-commit` — all executed by ordinary host workflows. The
marginal delta symlinks add is specific: content lures require the
operator to *execute* something from the project; symlinks are followed
by *passive read* workflows — grep, tar, backup, indexing — a lure-free
exfiltration channel needing no operator action beyond reading. That
delta is exactly what the containment check closes, which is why the
policy is containment-checked passthrough rather than either refusal or
bare passthrough.

**The accepted residual, recorded:** the lexical check is best-effort. A
guest can create a *contained* `..`-relative link deep in the tree and
later `rename` its parent directory shallower, making the same target
string escape on subsequent host-side resolution (TOCTOU). No
creation-time check survives rename games; re-validating at rename would
require tracking every link under every moved directory (rejected as
disproportionate — and still racy against the host's own resolution
time). The residual sits in the same trust class as the
arbitrary-content threat above: an operator who shares a directory with
a sandboxed agent accepts that its contents are agent-written; the
containment check raises the bar from "trivially plant a link to
`~/.ssh`" to "construct a rename race", and the escape-test suite pins
that the *server* remains confined regardless (the rename-TOCTOU case is
an executable test, not prose). WSL and Crostini answered this whole
class with "keep projects in the native filesystem" — a retreat we do
not have, because the guest is ephemeral and the host directory IS the
project.

### 4. What does not change

The per-thread Landlock stays the sole filesystem-confinement boundary,
fail-closed on landlock-less kernels (ADR 0026 decision 2 — the patch
adds no confinement responsibility to the crate). ro Binds stay a typed
refusal (decision 5). Reads of host-created symlinks (`readlink`) were
always implemented and are untouched. The harness role stays guest tmpfs
ALWAYS on this tier: the forcing constraint (the refusal) is gone, but
reverting the byzantion/9.5 per-role rule is a separate product decision
— its rationale is recast from "9p refuses symlinks" to policy (VM-tier
harness state is per-launch by design; `future/0015` §1 removes the
install cost when it matters). No wire, proto, migration, IPC-tag, or
audit-kind change; kinds stay 51. Two new `unsafe` blocks
(`readlinkat`, `symlinkat`) land in the vendored crate's own
`syscall!`/`// SAFETY:` idiom — `third_party/` is workspace-excluded and
the four-crate `unsafe` rule governs authored workspace crates (the
arcbox-vz precedent already carries `unsafe`); named here, not slid past.

> **Since 2026-10-20:** the harness role on this tier is the recipe's harness
> image, kept for later launches (ADR 0026, decision 6 as amended). The rule
> above is retired.

## Consequences

- **`npm install` works in a shared `/workspace`** on the Firecracker tier
  (proven live on Odin 2026-07-21: path install AND registry-shaped tarball
  install both `rc=0`, the `.bin` lands as a real symlink and executes through
  the share) — the byzantion/9.5 asterisk closes before 9.6 builds the flagship
  on it. npm is the supported installer. **bun's `file:`-dependency install
  does NOT yet succeed on the share** — and notably NOT because of this policy:
  its `.bin` target is relative-contained (admitted, same as npm's), yet its
  install reports "Failed to install" for a bun-specific reason left
  undiagnosed here. Recorded, not chased (the user's call: npm is enough).
  Other symlink-using flows (`git checkout` of symlink repos, general `ln -s`)
  work for contained targets; absolute-target links (e.g. some `venv` layouts)
  refuse by policy and fall back per tool behavior — characterized, not
  promised.
- The share plane's link matrix changes shape:
  REGULAR/MKDIR/HARDLINK/RENAME/**SYMLINK-contained** admitted;
  SYMLINK-absolute, SYMLINK-escaping, MKNOD refused. The
  characterization test (`live_fc_share_link_semantics_and_installers`)
  flips from documenting the failure to asserting the policy, and the
  fc_shares escape suite gains creation-policy and rename-TOCTOU cases.
- The workspace carries a vendored dependency with a security-relevant
  local patch. Bounded: one file, one leaf method + one config field,
  default-off, diff-documented, exit condition recorded. Review burden
  on future `p9` bumps: re-apply `p9-server-hardening.patch`, re-run the
  escape suite (which never trusted the crate anyway).
- Host-side tools remain the operator's own responsibility outside the
  share root only insofar as the residual above — the honest statement
  is: a shared workspace is agent-writable space, with symlink targets
  policy-bounded at creation and the server confined regardless.

## Alternatives considered

- **Bake symlinks into the base image** — already done for guest tools
  (`assets/firecracker-guest/Containerfile` bakes npm/npx/corepack links
  on the RO rootdisk; symlinks in the *guest* were never the problem).
  Fully covers the harness case via `future/0015` §1 (pre-baked harness
  layer; `/harness` is off the share since 9.5 — nothing new needed).
  Structurally cannot reach the user's project deps: project-specific
  links, unknown at build time, must live on the shared directory.
- **Ship ALL npm-installed artifacts as container layers, generally**
  (operator-raised) — the structural version of the bake alternative that
  WOULD remove the need for runtime symlink creation across the board: if
  every `node_modules` (harness AND project) were delivered as a pre-built
  image/rootfs layer rather than installed live into a shared directory,
  no `.bin` symlink is ever created at runtime and the share plane could
  keep refusing `TSYMLINK`. Deferred, not rejected — it is a much larger
  requirement (a per-project dependency-resolution-and-layer-build pipeline,
  a content-addressed layer cache, and a fundamentally different workflow
  from "share a directory and run `npm install` in it" — the live shared
  workspace is the phase's headline). The vendored patch is the right
  answer FOR NOW; if a layer-build pipeline later lands for other reasons
  (reproducibility, cold-start, offline install), it could retire
  `allow_symlinks` back to the upstream refusal. Recorded here so the
  choice is deliberate, not defaulted.
- **Entrypoint-time tmpfs over `<workspace>/node_modules`** — feasible
  (PID-1 `mount_shares_from_cmdline` mounts privileged at boot, 9p
  before tmpfs; the 9.5 rejection covered only exec'd processes, rc=32)
  but rejected as the fix: it hardcodes a JS-ecosystem dirname into the
  boot path and fixes npm only (venv, git-checkout symlinks, `ln -s` in
  builds still break), and it makes installed deps host-invisible and
  launch-ephemeral — breaking host-side tooling on the very directory
  sharing exists for. May resurface on its own merits as a 9p-perf
  option under `future/0049` §2 (fast local `node_modules` as a *goal*,
  not a workaround).
- **Unrestricted passthrough** (QEMU's literal `passthrough`) — rejected:
  the containment check costs nothing legitimate (npm/bun/git-internal
  links are relative and contained) and closes the passive-tool planted
  -link channel, the one marginal threat symlinks add (decision 3).
- **QEMU `mapped`/`mapped-xattr`** — rejected: host-side tools see
  regular files where the project expects links; defeats sharing.
- **A different 9p server** — surveyed 2026-07-21; no off-the-shelf
  escape exists (Context above): upstream HEAD refuses identically,
  `jetstream_p9` is byte-identical, rs9p stays rejected per ADR 0026
  decision 2, `nine`/`p92000l` are not servers. Vendoring the hardened
  crate + a ~40-line patch is the minimum-new-attack-surface option.
- **Don't patch; document "keep projects native"** (the WSL/Crostini
  precedent) — rejected: both had a native filesystem to retreat to; our
  guest is ephemeral and the host is the source of truth. Shipping the
  shared workspace as the phase headline with "but don't run installs in
  it" is the ambiguity this ADR exists to remove.
