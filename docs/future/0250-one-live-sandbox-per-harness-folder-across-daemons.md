# future/0250 — One live sandbox per harness folder across daemons and restarts

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** not blocking.
> **Trigger:** a second observed shared-folder race; a supported setup running
> two daemons on one OS account (e.g. selfhost plus an app-managed daemon, or a
> dev daemon beside the dogfood one); a Linux restart survivor, or a
> closed-but-live row (`future/0118`, `future/0249`), seen holding a folder a
> new launch took; or multi-seat on one account.
> **Owner:** founder
> **Related:** `future/0141` (B-lite, which shipped), `future/0118`, `future/0249`,
> [ADR 0026](../decisions/0026-writable-host-mounts-across-vm-tiers.md) (decision
> 6 as amended 2026-10-13), `docs/architecture/harness-recipes.md` §Mount
> realization.

## What B-lite enforces

**Scope since the harness image (release-readiness, 2026-10-20):** this item now
covers only the Linux container's managed folder, and macOS AVF's until its own
harness-image build. On Firecracker and Windows HCS the harness role is the
recipe's harness image, which an OS lock holds for the writer's life across
daemons and restarts (`docs/architecture/invariants.md`, the harness-image
bullet).

B-lite (release-readiness, 2026-10-13) enforces one sandbox per managed harness
folder **per daemon**, in memory. The daemon refuses a second launch while it
has a launch in flight on the folder, or a sandbox on it whose row is not
terminated.

The operator's CX-Q03 ruling originally required one live sandbox per folder
across daemons and restarts: a platform lock plus a durable lease. It was
narrowed on 2026-10-13: "I am good with the narrowing for CX-Q03's ownership
rule, with the full implementation deferred."

## What B-lite does not cover

- **A second daemon on the same OS account.** Each daemon keeps its own map.
  On 2026-10-13 mac-dev ran one daemon, the selfhost LaunchAgent
  `systems.proxenos.dogfood` with its state in `~/.proxenos/selfhost/state`,
  so this gap needs an ad-hoc second daemon (a dev `cargo run`, a live test).
- **Sandboxes surviving a daemon restart.** The map starts empty, so a Linux
  container that reconcile could not kill no longer holds its folder.
- **A backend that fails after starting its sandbox.** It returns no id, so the
  folder is freed while the sandbox may run.
- **A row closed without an observed death** (`future/0118`, `future/0249`).
- **A home shared over the network, unwarned.** Another machine using the same
  home can share a folder at any time; the daemon only WARNs on a network
  filesystem it detects, and a Windows mapped drive or DFS-redirected
  `%LOCALAPPDATA%` is not detected (no `GetDriveTypeW` until gortyn/phase-8's
  `Win32_Storage_FileSystem` feature reaches `proxenos-ipc` on main).

## The full design, as far as it got

The full design reached revision 3 (the rr-0141b plan) after two NOT CLEAR
cross-model rounds (Fable 5.1; Codex GPT-6). Its requirements:

- a kernel-minted `SandboxId` threaded into create, so the lease names the
  sandbox before the bind (a normative `SandboxSpec` change);
- a lease written before the bind and changed only by compare-and-swap against
  what the actor saw;
- no row ⇒ conflict, because rows are inserted after start on every binding
  tier;
- the lease kept once backend create is entered;
- a terminal non-`Orphaned` row trusted only after `future/0118` and
  `future/0249` close;
- a collection admission lock outside the name charset (`<collection>/@lock`);
- a Windows ownership check;
- an audited `unlock` (one wire tag pair, one audit kind) with a `digest:`
  token for an unreadable lease.

Its standing cost: an `unlock` after every daemon restart with a running recipe
sandbox, unless AVF orphans (which cannot outlive proxd) are ruled as death.

A future mesh/sandbox daemon split should keep today's state dir on the sandbox
side, so a lease's `state_dir` identity stays valid across it.
