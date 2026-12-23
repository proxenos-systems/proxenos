# owed/release-readiness/t9/166 — the Firecracker line we ship gets no more fixes since 2026-12-03

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **Before the first release with a Linux bundle** (operator ruling rr-fc-version-line-1, 2026-12-22)
> **Filed:** 2026-12-22 — the guest-rebuild builder, from the plan that keeps the guests' inputs current; number assigned by the orchestrator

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

- **Decided by the operator on 2026-12-22** (ADR 0023, decision 7): the move to v1.19. The Linux test machine may be
  upgraded for it; a restart of that machine only after the operator has been told.
- **The accepted version,** `firecracker_version.rs`: the line becomes `v1.19.` and the floor 0, or the newest patch
  then. `version-floor-cases.txt` follows: v1.16 to v1.18 are refused as other lines. With a floor of 0 only
  a pre-release of v1.19.0 itself is below it.
- **Two messages become untrue with a new number alone:** the daemon's and the doctor's refusals say that releases
  before the floor carry CVE-2026-122192. v1.17 and v1.18 do not. They need new words.
- **Also:** the three pins and the licence texts beside `fetch.sh`, `NON_ASCII_MEASURED_VMM`, `fc_fake_vmm.rs`, two
  sentences in `invariants.md`, and the version in `NOTICE`, `README.md` and `docs/build/base-image.md`.
- **The proof:** the whole Firecracker live tier, the non-ASCII arm included; v1.17 changed the vsock device, which
  carries all our traffic. Read v1.19's full changelog first: only the three lines' release notes were read.
