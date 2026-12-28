# owed/release-readiness/t13/148 — A throwaway proxd's native_linux sandbox exits at create on odin

> **Status:** Fixed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-23; rr-container-tier-1). It was Gate RELEASE for the diagnosis: whether
> the fault is in how the throwaway daemon was started or in the shipped container tier's create path.
> **Filed:** 2026-12-09 — the test-client-raw lane (feat/test-client-raw, #916), from its Linux live rehearsal (rr-916-answers-1); number assigned by the orchestrator
> **Fixed:** e05ac1bcb42b19b21cad10c457a4f9bdc2c60142 (2026-12-27) — shipped
> crates/proxenos-sandbox/src/registry_impl.rs::HOST_NATIVE_KIND; deviation by removal, not by a
> fix: the Linux container and libcontainer are gone (ADR 0039), and the cause was never found,
> and the second half, that attach --raw has not run on Linux, is owed/release-readiness/t13/223
> now; pin none the code that had the fault is gone, so nothing is left that a test could reach;
> run none; applies when always

## The gap

#916's live test of `sandbox attach --raw` on the Linux container tier did not run. A throwaway
`proxd` on odin (built from #916's head 5f267917, `[sandbox] allow_container` on, its own state
dir) created a `native_linux` sandbox whose entrypoint exited at once:
`proxenos-agent-entrypoint: --daemon: connect /run/proxenos/daemon.sock: No such file or directory`.
The per-sandbox socket dir read empty inside the guest. The supervisor recorded the sandbox as
exited, and every attach answered "already terminated". Three state-dir locations (the home path,
its `/var/home` real path, and a dir under `/tmp`) gave the same result. Each sandbox was destroyed
and each throwaway daemon stopped; the seat's own daemon was not touched.

So #916's Linux leg is deferred: only the AVF tier was rehearsed.

## Bounds

- Unknown whether this is an instrument fault (how the throwaway daemon was started beside the
  seat's own) or a defect in the shipped container tier's create path.
- No byte test ran on Linux; nothing about `--raw` on Linux is measured.

## Candidate fix

- Find why the per-sandbox listener's bind mount is empty in the guest for a daemon started this
  way (its state dir, runtime dir and the bind source), and fix the setup or the daemon.
- Then run #916's live leg on the Linux container tier: the same byte tests as AVF, plus the
  call-site splice's discriminate as a panoptest run.
