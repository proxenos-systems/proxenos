# owed/release-readiness/t7/09 — The Firecracker API socket stays live after boot
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Filed:** 2026-10-19 — the harness-image design's adversarial review (finding M1); filed by the release-readiness coordinator on the operator's ruling the same day (paraphrased: owed, Gate RELEASE, fixed in the next round's egress-hardening work)

## The gap

proxd starts each Firecracker VMM with `--api-sock ${state_dir}/fc/<id>/api.sock`
(`crates/proxenos-sandbox/src/backend/firecracker.rs:822,991-992`) and uses the socket only for
the boot-time PUTs (`:1080-1121`). The socket stays live for the VM's whole life. Firecracker's
`PATCH /drives/{id}` accepts a new `path_on_host` after boot (`assumed`, Firecracker API spec;
to verify against v1.16.1). A sandbox whose bind reaches the state dir — N12 only WARNs on such a
bind, and a read-only bind is enough to `connect()` — can re-point another VM's drive:
- today: the read-only rootfs drive → a READ primitive on any file the user owns;
- with harness images: a writable drive → a WRITE primitive, and a second writer on another
  recipe's image with no lock taken.

## Bounds

- Needs a bind reaching `${state_dir}` (WARNed at create, N12), or another local process
  running as the user.
- Other API calls (actions, machine config) are reachable the same way.

## Candidate fixes (unverified)

- proxd unlinks `api.sock` right after `InstanceStart` (it never uses it again), pinned by a
  test that the path is gone once the VM runs; the harness-image measurement's FC PATCH arm
  records whether the unlink closes it.
- Scheduled: the next round's egress-hardening batch.
