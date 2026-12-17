# owed/release-readiness/t4/03 — Locks do not exclude between a guest and the host across a 9p share
> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A host tool and a guest that both lock one workspace file do not
> exclude each other on Firecracker; rare, and no harness home sits on a share any more
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-18 — the NativeVm harness-home measurement, Firecracker half (unattended builder)

Measured on odin: inside one Firecracker guest, flock and OFD locks on a 9p
file exclude, because the guest kernel takes the lock before it sends
`Tlock`. Between the guest and the host they do not. With the guest holding
an exclusive flock or OFD lock, the host acquires the same lock without
waiting, and the reverse holds too. The vendored `p9` answers `Tlock` with
success and takes no host lock (`third_party/p9/src/server/mod.rs`, `lock`).

By the same mechanism, two sandboxes on one share would not exclude each
other (inferred, not measured). For a harness home, that leaves
proxd's one-sandbox-per-folder rule (B-lite, in memory) as the only guard,
and `future/0250`'s durable lease as the planned one. A host-side tool
editing the home while a sandbox runs gets no lock protection (the Hermes
config race, `future/0141` §Concurrent launches).
A harness-bind build must state this residual or take host locks in the server.

*Corrected 2026-11-17 by the owed triage.* No harness-bind build exists at the pin (`7e7447cb`,
`crates/proxenos-recipes/src/launch.rs:100-108`), so that closing demand has nothing to bind to. The
lock gap stands for a workspace share, which is on a live 9p share today.
