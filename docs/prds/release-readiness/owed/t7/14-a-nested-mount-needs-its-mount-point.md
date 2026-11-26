# owed/release-readiness/t7/14 — A mount nested under the harness image or a tmpfs needs its mount point
> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A VM-tier create whose spec nests a mount under the harness image or a
> tmpfs never boots (the guest exits 64) instead of being refused at create with the path named;
> no recipe role and no backend-added mount produces that layout, only an explicit raw spec
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-20 — the harness-image build (PR A), its local review round 2; filed on the release-readiness arbiter's away-mode ruling the same day, not the operator's (paraphrased: state it in the round's commit and owe it; creating mount points on demand is a design change)

## The gap

The VM guest entrypoint (`crates/proxenos-agent-entrypoint/src/linux.rs`, `plan_mounts`) mounts
every share, tmpfs and the harness image parent-first, by guest-path depth. A mount whose guest
path lies under the harness image or a tmpfs therefore needs its mount point to exist inside that
filesystem. A freshly formatted image or a new tmpfs is empty, so such a mount fails `ENOENT`,
`mount_shares_from_cmdline` errs and the guest exits 64: the sandbox never boots. The guest never
creates a mount point (`mount_one` only calls `mount(2)`).

The earlier orders hid such mounts instead: with the image mounted last, a share or tmpfs under the
harness path was covered by the image; with all shares before tmpfs, a share under a tmpfs was
covered by it. Both were silent losses; this is a loud refusal.

## Bounds

- The roles a recipe declares are a workspace and a harness; the backends' own tmpfs mounts (the
  run dir, Firecracker's `/tmp`) carry nothing beneath them. A nested layout needs an explicit spec
  mount under one of those paths.
- `validate()` refuses duplicate guest paths, not nested ones.

## Candidate fixes (unverified)

1. Create the mount point when its parent is a filesystem the guest owns (the harness image, a
   tmpfs), never in a host-backed share (that would write into the operator's folder).
2. Or refuse a spec mount nested under the harness role or a tmpfs at create, naming the path.
