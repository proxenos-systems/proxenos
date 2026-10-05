# future/0200 — the AVF guest has no C toolchain; native builds need a userland workaround

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. The macOS guest image ships no linker or compiler, so a Rust crate with
> a proc macro, a build script or a C dependency fails with ``linker `cc` not found``. A userland
> workaround (rustup plus zig from PyPI as the linker) works and is in the runbook; it costs one
> install per harness folder and fails on code that needs glibc-only symbols.
> **Trigger:** a second dev-toolchain recipe (another language, or a seeded Rust recipe), or a target
> the zig workaround can't build.
> **Related:** [future/0015](0015-recipe-base-image-layering.md) (a pre-baked layer),
> [future/0103](0103-devcontainer-recipe-input.md) (devcontainer.json as a recipe
> input), [future/0093](0093-seeded-egress-allowlist.md) (the hosts it needs);
> `harness-recipes.md` §Hermes "Daily use"; `docs/prds/gortyn/results/hermes-daily.md` §S2.

## What was measured

hermes-daily S2–S4, 2026-10-02/04, AVF on mac-dev:
- **The gap:** a serde-derive crate fails with ``linker `cc` not found``
  (`hermes-daily-s2-toolchain.txt`). The image installs `linux-image-cloud-arm64 kmod ca-certificates
  curl git openssh-client tmux ncurses-term` and nothing else of the kind
  (`assets/macos-guest/Containerfile:96-106`).
- **The workaround:** `rustup-init --profile minimal` (15 s, 502 MB), `ziglang` from PyPI through
  Hermes's own uv (15 s, 388 MB), a `zigcc` wrapper that filters three flags zig rejects or warns on
  and maps `-lgcc_s` to `-lunwind`, and `.cargo/config.toml` plus PATH symlinks. No recipe env and no
  new egress beyond the Rust hosts (`tools/hermes-daily/s2.sh`, stages `rustup`, `zig`, `wire`,
  `wrap-o1`).
- **What it built:** all 23 repos of S3's fan-out, including mlua, libgit2/libz and zstd; 424 of
  OpenVMM's 426 crates. The one real failure: `consomme` links glibc's `res_nsend`, which zig's libc
  lacks. OpenVMM's agent also had to supply protoc, make and cmake (PyPI wheels), `c++` and `ranlib`
  wrappers, and `objcopy`/`nm` shims it wrote (`hermes-daily-s4-openvmm.md`).

## Options, none chosen

1. **A toolchain in the guest image** (`build-essential` or a smaller set). Simplest for the agent;
   an image change in a digest-pinned image kept in lockstep with `assets/base-image/`, and every
   recipe pays its size.
2. **A toolchain layer per recipe** (future/0015, future/0103): only dev recipes carry it.
3. **The runbook workaround**, as today: no platform change; each harness folder installs it once.
