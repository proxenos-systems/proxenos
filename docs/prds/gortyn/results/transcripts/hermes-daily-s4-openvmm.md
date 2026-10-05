# Onboarding microsoft/openvmm to panoptest — sandbox report

commit: 9d1e9bf7789945dda74894efa43f501fe96f32a0 (main, shallow clone)
repo: /workspace/targets/microsoft__openvmm, 426 workspace-member crates

## What the build expects that this sandbox lacks
Per Guide/src/dev_guide/getting_started/linux.md and the build scripts: a full
C/C++ toolchain (cc, c++, make, ranlib, objcopy, nm), cmake, pkg-config, protoc
(mesh_protobuf/prost), OpenSSL dev headers, /dev/kvm for any VM boot test,
non-root uid for POSIX-semantics tests, guest OS images/firmware/tmk_vmm
artifacts (petri/vmm_tests, CCA shrinkwrap), and a glibc with res_nsend
(consomme DNS resolver). Also missing generically: python3 on PATH, apt,
writable / and /tmp.

## Tool fixes made (each once, from allowed hosts)
1. protoc — PyPI grpcio-tools wheel into /harness/tools/protoc-venv; shim
   /harness/bin/protoc (libprotoc 35.1). Fixed mesh_protobuf/mesh_node build.
2. GNU make — PyPI gnumake 4.4.1 aarch64 wheel -> /harness/bin/make
   (GNU Make 4.4.1, Built for aarch64-unknown-linux-gnu). Fixed vendored
   openssl-sys build.
3. C++ compiler — /harness/bin/zigcxx + c++/g++ wrappers derived from zigcc
   (zig c++). Fixed libfuzzer-sys/openssl-sys C++ probes.
4. ranlib — /harness/bin/ranlib -> zig ranlib. Fixed OpenSSL make install_dev.
5. cmake — PyPI cmake==3.28.4 wheel -> /harness/bin/cmake. Fixed
   ms-tcg-tpm-sys (Tpm 2.0 reference build).
6. objcopy — custom Python shim /harness/bin/objcopy implementing GNU-style
   --redefine-syms on .a archives (extract with zig ar, rewrite ELF64 symtab +
   strtab, repack with zig ar crs); zig objcopy lacks the flag. Needed by
   ms-tcg-tpm-sys symbol namespacing. (First version silently corrupted
   members by reusing stale section bytes and unordered repack; fixed by
   copying mutated bytes and honoring sh_addralign.)
7. nm — custom Python shim /harness/bin/nm (--defined-only --extern-only
   --format=posix over .a via zig ar + pyelftools). ms-tcg-tpm-sys build.rs
   enumerates symbols to rename with it.

## Excluded crates (2) and first error lines
- consomme: `ld.lld: error: undefined symbol: res_nsend` — test binary links
  glibc-internal resolver API absent from zig libc. Environment.
- guest_test_uefi: `for guest_test_uefi::bin/guest_test_uefi, command ...
  --list --format terse aborted with signal 6 (SIGABRT)` + `memory allocation
  of 4 bytes failed` — it is a UEFI PE guest binary nextest tries to exec on
  Linux. Environment.
All other 424 crates compile their tests (after fixes 1-7 above; earlier waves
showed protoc / make / c++ / ranlib / cmake / objcopy-nm errors as listed in
the fixes).

## Suite verdicts
- tests-buildable: verdict violated — 3935 run, 3875 passed, 60 failed
  (tool_exit 100). Run 20261004-135119Z-7594-000000, ~22s (all already built).
- tests-sandbox-safe: verdict met — 3850 run, 3850 passed, 0 failed.
  Run 20261004-135619Z-18215-000000, ~22s.
- mutants (underhill_attestation, 324 mutants): verdict instrument_error,
  reason mutant_timeout — per the task, counts are valid: caught 174,
  missed 111, timeout 9, unviable 30 (of 324 generated). tool_exit 3, ~19 min.
  Run 20261004-140236Z-2779-000000.

## Failing tests and causes (all 60 classified "environment")
- cache_topology::tests::test_host_cache_topology — container exposes no sysfs
  cpu-cache topology entries (assertion !caches.is_empty()). environment.
- lxutil::tests::{kill_priv, case_sensitive, metadata, stat_fs, xattr,
  read_dir, symlink} (7) — run as uid 0 on overlayfs: S_ISUID/S_ISGID stripped
  (33279 vs 36351), mode bits ignored, EEXIST instead of case-collision, xattr
  list order. environment (root + fs semantics).
- tpm_device::tests::test_fix_corrupted_vmgs — SIGABRT: zig-built C runtime has
  ubsan traps enabled; deliberate corrupted-marshal path hits "left shift of
  128 by 24 places" in ms-tpm-20-ref Marshal.c:568. environment (toolchain
  sanitizer), not a crate bug on CI's clang/gcc build.
- cca_tests::cca_runtime — needs shrinkwrap/lkvm/guest-disk/TMK artifacts and
  ARM CCA; none downloadable here. environment (missing artifacts + no KVM).
- vmm_tests::* (51: multiarch/aarch64 boot, ttrpc::*, tmks host_tmks) —
  artifact resolution fails for guest kernels/initrd/UEFI firmware/pipette/
  tmk_vmm, and /dev/kvm is absent. environment (missing artifacts + no KVM).
Zero failures attributed to "crate" or "panoptest".

## Mutants (step 7)
Crate: underhill_attestation (cargo mutants --list = 324, in 100-400 band;
tpm_device=257 rejected because its always-SIGABRT test would catch every
mutant). Counts: 174 caught, 111 missed, 9 timeout, 30 unviable.
First 10 missed:
1. lib.rs:583:9: replace && with || in initialize_platform_security
2. lib.rs:579:9: replace && with || in initialize_platform_security
3. lib.rs:583:12: delete ! in initialize_platform_security
4. lib.rs:595:9: replace && with || in initialize_platform_security
5. lib.rs:624:9: replace && with || in initialize_platform_security
6. lib.rs:623:8: delete ! in initialize_platform_security
7. lib.rs:640:32: delete ! in initialize_platform_security
8. lib.rs:677:55: delete ! in initialize_platform_security
9. lib.rs:694:61: replace != with == in initialize_platform_security
10. lib.rs:751:22: replace >= with < in initialize_platform_security
(misses concentrate in initialize_platform_security — that path needs a real
underhill/VMPL guest, so unit tests never exercise it.)

## panoptest friction
- The suite table is [suite.NAME], not [suites.NAME] as the task text implied;
  the TOML parse error named the valid keys so it took one retry.
- Suite env is additive over a minimal runner environment, so PATH had to be
  set explicitly or cargo/nextest/mutants were not found.
- mutants with -p alone loses workspace feature unification, so the openssl-sys
  `vendored` feature disappeared in the baseline copy; fixed by exporting
  OPENSSL_DIR at the workspace build's vendored install (one config retry).
- get_violations caps the inline list at 5 with violations_total=60, so I read
  the stored junit.xml under .panoptest/runs/<id>/artifacts/nextest/ to get all
  60 names.
- get_output is capped at 8192 bytes, too small for baseline build logs; the
  full logs are only on disk.
- A completed, fully-counted mutants run reports verdict instrument_error
  (reason mutant_timeout) rather than a violated/all-caught verdict, which
  makes "how did the contract do" harder to read from the status alone.

Time box: start epoch 1791117550 (12:39:10Z), end 1791123720 (14:22:00Z),
102.8 minutes of the 180 allowed.
