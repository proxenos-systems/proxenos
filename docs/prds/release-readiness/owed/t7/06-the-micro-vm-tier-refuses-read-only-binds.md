# owed/release-readiness/t7/06 — the micro-VM tier refuses read-only binds
> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T7; REL-9): A Linux user or recipe asking for a read-only bind on the
> micro-VM (the only Linux sandbox) is refused, typed and documented, and must make the bind
> writable; the seeded recipes use read-write mounts only. A
> condition of the first public release since 2026-12-26 (rr-t7-06-readonly-gate-1).
> **Filed:** 2026-10-19 — release-readiness coordinator, on the operator's ruling the same day (paraphrased: document it in the container opt-in work; owe read-only serving, no gate)

**2026-12-27 (ADR 0039):** the container is no longer a way around the refusal: proxd starts none
any more. What is left is to make the bind writable. Where the text below names the container, it
describes the state as filed.

## The gap

Firecracker serves host binds over the in-daemon 9P2000.L share plane, and the vendored `p9` server
is read-write only, so a read-only `Bind` is a typed refusal
(`crates/proxenos-sandbox/src/backend/firecracker.rs:33-38`; ADR 0026 decision 5; future/0049).
Under future/0237's opt-in (the Linux container tier off by default, T7f), the micro-VM is the
default Linux tier, so a recipe or raw create that asks for a read-only bind is refused unless the
operator sets `[sandbox] allow_container` or makes the bind writable. Both are looser than what was
asked for: a writable bind lets the sandbox write the folder; the container shares the host kernel.

## Bounds

- Linux only, the micro-VM tier only. AVF and HCS have their own share paths.
- The seeded recipes and both `recipe register` shapes use read-write mounts only
  (`crates/proxenos-recipes/src/defaults.rs:159-170`), so the defaults are unaffected.
- T7f documents the refusal and the two ways around it.

## Candidate fix (unverified)

A read-only mode in the vendored `p9` server, enforced HOST-side: a read-only share rejects every
mutating operation (write, create, mkdir, unlink, rename, setattr, link, symlink, xattr set). A
read-only mount set inside the guest is not enough, since the guest is the untrusted side. This is a
second policy patch on the vendored crate (ADR 0027 is the first), so it is a security review. A
read-only harness IMAGE (the harness-image design, dm-verity) may cover some uses without it.

## Trigger

A user or a recipe needs a read-only bind on the micro-VM tier.
