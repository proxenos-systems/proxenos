# owed/release-readiness/t9/166 — the Firecracker line we ship gets no more fixes since 2026-12-03

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **Before the first release with a Linux bundle** (operator ruling rr-fc-version-line-1, 2026-12-22)
> **Filed:** 2026-12-22 — the guest-rebuild builder, from the plan that keeps the guests' inputs current; number assigned by the orchestrator
> **Fixed:** PR #1060 (2026-12-24) — shipped crates/proxenos-sandbox/src/backend/firecracker_version.rs::FIRECRACKER_PINNED_VERSION_LINE; deviation none; pin proxenos-sandbox::version_pin_accepts_the_line_and_refuses_others; run 20261224-074818Z-3583681-000000 MET 0/1; applies when the Linux micro-VM tier starts

## The gap

Linux proxd bundles and the release AppImage carry Firecracker v1.16.2, and proxd accepts no line but v1.16.
Firecracker's `docs/RELEASE_POLICY.md` lists v1.16 as ended on 2026-12-03, six months after its release.
v1.17, v1.18 and v1.19 are supported, v1.19 until 2027-06-16 at least.

The next fault found in Firecracker will be fixed in those lines and not in ours. A user could not move on
their own: the startup probe and `proxenos-doctor` refuse any other line, for an installed binary too.

Nothing told us. No text in the repository says who reads that table, or when.

## Bounds

- **No published fault is open against v1.16.2** in the project's own advisory list on 2026-12-22. The newest,
  CVE-2026-122192, is fixed in it, and needs a snapshot restore and a device that we do not configure.
- What is at stake is the boundary itself: Firecracker is what separates a Linux micro-VM from the host.
- Only the Linux micro-VM tier is concerned. The macOS and Windows guests do not run Firecracker.
- Support lasts six months a line at least, so this returns about twice a year.
- After the move, a v1.16 binary that a user installed is refused. The changelog has to say so.

## Candidate fix

**Decided by the operator on 2026-12-22** (ADR 0023, decision 7): the move to v1.19, with new words for the two refusals, which named a CVE that v1.17 and v1.18 do not carry. The proof: the whole Firecracker live tier, the non-ASCII test included, because v1.17 changed the vsock device, which carries all our traffic.

**Shipped in PR #1060.** The line is `v1.19.` with a floor of 0, and the bundles carry v1.19.0. Both refusals name the one line that the build supports, and no CVE.

- **Pins.** With the old line back, or a floor of 1, the shared table is red in the daemon's crate (`20261224-074818Z-3583681-000000`, `20261224-074827Z-3585740-000000`) and in the doctor (`20261224-074826Z-3585171-000000`, `20261224-074834Z-3588220-000000`). With the old CVE back in a refusal, that refusal's test is red (`20261224-074835Z-3588789-000000`, `20261224-074843Z-3590326-000000`). Controls: `20261224-074817Z-3583332-000000` (4/0), `20261224-074818Z-3583501-000000` (2/0).
- **The proof** ran on 2026-12-23 on one Linux machine, with one tree, guest and test program (measured, not a cited run). The 16 live tests of the sandbox crate pass on v1.16.2 and on v1.19.0, and 6 of the daemon's on v1.19.0. Boot time, memory and throughput moved by 1% at most.
- **The vsock change** helps us. When the host took no connections, v1.16.2 also held up the guest's disk, for 5.5 s in the test, until the host went on. On v1.19.0 the same read took 2 ms.
- **Who reads the table now:** a release PR (`docs/build/release.md`). A line that ends within three months gets an owed item.
- **Accepted by the operator** (`rr-fc-version-line-2`): v1.19's own host seccomp filter, which allows more system calls than v1.16.2's.
- Its row in `docs/security-posture.md` leaves with the next docs PR.
