# owed/release-readiness/t7/38 — The guest's start program keeps a one-shot mode that nothing uses

> **Status:** Owed
> **Kind:** deferred-refinement
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None. The mode gives no right that a program in the guest does not have already.
> **Filed:** 2026-12-29 — the review of #1182

## The gap

`proxenos-agent-entrypoint`, the first program of every guest, has two run modes beside its three helper modes. With
`--daemon`, or with no argument in a VM, it serves proxd. With any other first argument it replaces itself by that
command (`run_argv` in `crates/proxenos-agent-entrypoint/src/linux.rs`). Only the container backend used the second one,
and that backend is gone (ADR 0039).

## Bounds

- By reading, not run: the init scripts of the three guest images hand their own arguments on, and the kernel command
  lines that proxd writes (`assemble_guest_cmdline`) hold no word meant as one.
- It stays for now, because any change of this program changes the guest images.

## Candidate fix

With the next change of the program that needs new guest images anyway: remove `run_argv` and its usage line, and refuse
an unknown first argument with the usage text. The texts on two modes go with it: the crate's README, its `Cargo.toml`,
and the head of `linux.rs` with three comments further down. The three helper modes stay.
