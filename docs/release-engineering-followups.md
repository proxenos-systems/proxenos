# Release-engineering follow-ups (pre-1.0)

These are deliberate compromises taken during 0.0.x to keep dev ergonomics
smooth. They are **not** "minor issues" in the `docs/future/` sense — each is a
known blocker that must be revisited **before a tagged release**. `CLAUDE.md`
links here rather than carrying the detail inline.

- **Memory backend gating**: `proxenos-daemon` currently links
  `proxenos-credentials` with `test-memory-backend` enabled, which means
  `--backend memory` is always usable in the daemon binary. Pre-1.0, we accept
  this for test-spawning convenience. Before release, split into a daemon-level
  `test-memory-backend` feature that flows through to proxenos-credentials, drop
  the unconditional `features = ["test-memory-backend"]` on the dep, and have
  `--backend memory` error out at runtime in release builds. See TODO comments in
  `crates/proxenos-daemon/Cargo.toml` and `crates/proxenos-daemon/src/main.rs` for
  the concrete steps.
- **macOS code-sign detection**: the daemon emits an unconditional "dev build
  keychain prompts may appear" advisory at startup (Phase 3.8). Detection of
  code-signing status from inside the binary is non-trivial; before release,
  replace this with an actual `codesign -dv` probe so signed builds don't emit a
  spurious warning.
- **`cargo-semver-checks` baseline**: the plan called for adding this as
  regression defense for the `Secret` type's no-Display/Serialize/PartialEq
  invariants. Pre-1.0 we deferred the install + CI-lane work — the four
  `compile_fail` doctests on `Secret` are doing the load-bearing work and they fire
  on every `cargo test` run, which is sufficient for now. Before release, install
  `cargo install cargo-semver-checks`, capture a baseline against the Phase 3 close
  commit, and add a CI lane on PRs touching `proxenos-credentials`. The
  compile_fail doctests stay as the primary defense; semver-checks is the
  belt-and-suspenders.
- **Rootless-by-default operationalization (ADR 0008)**: 4.9 made the native-Linux
  backend run rootless and ADR 0008 made rootless the default posture (root = the
  auto-detected fallback). The runtime already does the right thing — auto-detect
  on `host_uid`, and the entrypoint fail-closes when landlock can't engage on a
  writable rootfs. Deferred to pre-release: (1) daemon-startup + `proxenos-doctor`
  **mode/guarantee reporting** and the per-scenario warn/ack/fallback behaviour for
  degraded hosts (rootless on kernel 5.19–6.1 → surface the rootfs-RO truncate
  residual; no landlock or no `systemd --user` → fall back to root or require an
  explicit operator acknowledgement, never a silent unconfined run); (2) a
  **privilege audit** confirming nothing in the shipped shape needs root beyond the
  optional mount-RO layer; (3) **root-mode coverage** on a privileged CI lane
  (root's absolute cgroupfs path + `MS_RDONLY` rootfs are currently only exercised
  by the same `native_linux` suite run rootless on the devbox); (4) the
  **packaging / systemd-unit** change that runs `proxd` as a non-root user by
  default, plus deployment docs for the root fallback. See
  `docs/decisions/0008-rootless-by-default.md`.
- **Licensing & legal go-public items (ADR 0009)**: the relicense to AGPL-3.0-only
  (`docs/decisions/0009-agpl-open-core-and-cla.md`) shipped the CLA,
  commercial-license, and security docs as *scaffolds* (drafts, `<PLACEHOLDER>`
  tokens, a wired-but-unarmed CLA bot). Before the repository goes **public** /
  before a tagged release: (1) **CLA finalization + arming** — counsel finalizes
  the HA-CAA CLA (remove the DRAFT banner; fill entity/jurisdiction/effective-date)
  and **verifies the Harmony §2.3 outbound option is "any terms," not OSI/FSF-only**
  (the make-or-break selection — without it the assignment cannot be dual-licensed),
  then arm the CLA bot's required status check (`.github/cla-assistant.yml` →
  `arm: true` + branch protection); no external PRs are accepted until armed.
  (2) **Entity / IP assignment** — at PBC formation, assign the founder's copyright
  plus all HA-CAA-assigned contributions to the PBC (the CLA's "successors and
  assigns" makes existing signatures survive); update `NOTICE` / copyright-holder
  references. (3) **Commercial-license finalization** — counsel/sales finalize
  `COMMERCIAL-LICENSE.md` terms + `<COMMERCIAL_CONTACT>`; nothing sells until the
  CLA is in force. (4) **SECURITY.md activation** — fill `<SECURITY_CONTACT>`;
  enable GitHub private vulnerability reporting. (5) **Trademark + domains** — file
  the "Proxenos" mark (clearance search first, software/computing class) and reserve
  domains + variants. (6) **Dependency-license clean pass** — `cargo deny check
  licenses` green; resolve any flagged dependency before tagging. (7) **Placeholder
  + stale-reference sweep** — all `<PLACEHOLDER>` tokens filled; no stale FSL refs
  (except ADR 0009's Context). See `docs/architecture/licensing-and-contribution.md`.
