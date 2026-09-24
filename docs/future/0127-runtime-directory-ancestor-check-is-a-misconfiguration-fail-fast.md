# future/0127 — check runtime-directory ancestors as a misconfiguration fail-fast

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. The runtime-directory contract now states its protected-ancestor precondition; supported defaults have protected paths. Enforcement needs a separate predicate and measurements before it may refuse startup.
> **First flagged:** gortyn/4.4 independent correctness review, 2026-09-20 — Q1, answered by the operator: document the precondition and defer enforcement.
> **Owner:** founder

## The concrete hazard

The host agent door and `enable --identity-agent` verify the immediate runtime
directory, not its ancestors. A uid-owned 0700 directory under a shared,
non-sticky writable directory passes those checks. Another uid can rename that
private child, replace it with a directory of their own, and bind an agent at
the old path. OpenSSH resolves the `IdentityAgent` pathname frozen at enable
time and reaches the replacement. A second check at bind does not protect
later pathname resolutions.

This is distinct from `future/0125`: that item concerns a sandbox deliberately
given the runtime directory and therefore the daemon's uid authority. This
item concerns replacement by another local uid through an unsafe ancestor.

## The candidate predicate, and the trap

An ancestor check must use a different predicate from the runtime directory's
own check. Candidate: ancestors owned by root or the daemon uid, without
group/other write permission unless sticky protection prevents replacement of
the next path component. Admit protected root-owned system symlinks, or
canonicalize first and account for the race introduced by that resolution.
Do not create or chmod any ancestor.

The operator measured these two seats on 2026-09-20 while answering Q1. This
review did not independently rerun those measurements:

| Seat | Path | Owner | Mode / type |
|---|---|---|---|
| mac-dev | `/var/folders/pz/sd1r…__r0000gn/T` | dustin | 0700 directory |
| mac-dev | `/var/folders/pz/sd1r…__r0000gn` | dustin | 0755 directory |
| mac-dev | `/var/folders/pz` | root | 0755 directory |
| mac-dev | `/var` | root | symlink to `private/var` |
| mac-dev | `/private`, `/private/var`, `/` | root | 0755 directories |
| odin-dev | `/run/user/1000` | dustin | 0700 directory |
| odin-dev | `/run/user`, `/run`, `/` | root | 0755 directories |

Reusing the immediate parent's `mode & 0o077 == 0` predicate would refuse the
first ancestor on mac-dev. Reusing its symlink refusal would refuse `/var` on
every macOS seat. Read/search permission for other users is compatible with
the ancestor contract; permission to replace a path component is the concern.

## What enforcement would and would not establish

Describe the eventual check as a **misconfiguration fail-fast**. It can refuse
a deployment whose ancestor permissions are unsafe when checked. It cannot
police a live swap after startup, bind, or enable, nor guarantee that an
ancestor's owner or permissions stay unchanged. The deployment precondition
must continue to hold for the lifetime of the frozen pathname.

The operator deferred enforcement because a false startup refusal would be an
outage, including sandbox git under enforcement, while the unsupported unsafe
placement has to be constructed explicitly. The normal Linux runtime and
Darwin per-user temporary directory have protected paths; sticky `/tmp` is
also different from the non-sticky shared ancestor in the failure scenario.

## Triggers and acceptance

Reopen when a supported deployment proposes a runtime placement under a
non-root-owned ancestor outside the measured Darwin hierarchy, or when the
runtime moves away from `/run/user/<uid>` and Darwin's per-user temporary
directory. Treat the existing Darwin user-owned 0755 ancestor as a required
positive control, not as a reason to refuse it.

Before enforcement lands: a shared daemon/CLI predicate, independent tests for
protected and replaceable paths and system symlinks, and measured green runs
on mac-dev and odin-dev plus a Windows no-op. A test that only repeats the
immediate-parent predicate does not establish this contract.
