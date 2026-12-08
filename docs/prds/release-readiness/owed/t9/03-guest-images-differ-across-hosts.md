# owed/release-readiness/t9/03 — The Linux-built guests differ between an Odin build and a CI build of one commit

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (REL-5), for the mirror arm: Someone who rebuilds a tagged guest on
> another host gets different bytes and cannot confirm the published image; function is
> unaffected. The mirror arm is ruled as part of REL-5's tag procedure (the item's Q1 paraphrase;
> `README.md` Close texts, the REL-5 entry's operator ruling of 2026-10-18; lines 2289-2292 at
> 6926b8cf). The linker and `/etc/hosts` arms could ship in 1.0 with the same-host
> claim (rr-owed-gates-1117-1).
> **Filed:** 2026-10-18 — release-readiness/T9 (step 0, the cross-host pair)

## The gap

The Firecracker guest of `b85462d5` (the 0.29.0 close) built on Odin
(rootdisk `104565dc…`) differs from the one CI built and the close bundle
embeds (archive `237e1bac…`, rootdisk `e792df2d…`). Per-file, besides the
SELinux labels T9 fixed:
- **The entrypoint** (`e2869ffc…` on Odin, `dd8af11c…` on CI, 1,517,280 vs
  1,517,352 B). Every function symbol matches in name and size; the GOT,
  `__EH_FRAME_LIST__` and `__GNU_EH_FRAME_HDR` differ. The x86_64 musl link
  goes through the host `cc`, so the layout follows the host linker (the
  aarch64 stanza already pins `rust-lld`).
- **`/etc/hosts`**: an empty file only the CI runner's podman export adds
  (Odin runs podman 5.8.7).
- **apt packages the mirror moved** between the builds (curl, libexpat
  1.12.3 → 1.13.0, their dpkg records). The operator ruled Q1 on
  2026-10-18 (paraphrased): no pin for dev builds; a release tag pins
  `snapshot.debian.org` for its build or publishes its shas within the
  mirror window.

The Windows guest shares the recipe and very likely the first two causes
(not measured cross-host).

## Bounds

Nothing ships an Odin-built guest; bundles embed CI's. It matters when
someone checks a CI-built image by rebuilding it elsewhere, which REL-5's
byte-honesty control may ask for at a tag. T9 claims same-host only.

## Candidate fixes

- `CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld` in the three
  x86_64 entrypoint steps, proven by an Odin build matching a CI build's
  entrypoint.
- Remove or create `/etc/hosts` in the staged rootfs so the export
  difference cannot reach the image.
- The mirror, as ruled (Q1): the tag's build pins `snapshot.debian.org`,
  or the release procedure builds once and publishes the shas.
