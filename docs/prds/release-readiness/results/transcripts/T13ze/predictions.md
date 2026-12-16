# iroh17, the final cited batch at 1cc2d330cbc24c924ef028b54a33d60b7a1c0bf3 (to be frozen before the runs)

Head: 1cc2d330cbc24c924ef028b54a33d60b7a1c0bf3 (tree 6ee50f78, the 39fde7af tree), set by
rr-946-review-1. Worktree iroh17, clean, CARGO_TARGET_DIR=iroh17/target, one mac-dev lock hold,
the tree dirty only by the patch of the run in hand. Each patch is checked by `git apply -v`
(no offset) and its spliced files' sha256 against the values below. It is then restored by
`git apply -R` to the pre-run hashes before the next run. A held "HOTSPOT PAUSE" stops the batch
between runs, never inside one.

Pre-run hashes (HEAD): transport.rs 3ed729e8023fa08801f7e54371c44350f6a24f2d6cdb1e4486ef645f5d03f7a9;
relay.rs 766860f5bd0e0cb833abd72ee7f22114620e8c54937ffb29fdbfe147a7fc4ac9;
tools/iroh-interop/src/main.rs d3083a583a109c9e90283b04d0de05a77b8c7f1c79b4099c384f8b66c869acce;
Cargo.toml 569aa260e3f94ae09eee4f181671bbc5406585c78ebefd94b956c6a8d98e765c;
Cargo.lock e4b478f4c2cd2254bad3649a6903128a2b690eaf293f2a07f98d16bc7cfad826;
crates/proxenos-ipc/Cargo.toml 800ed37357d79a435c0965477fd979e85837b272b1b8aa3b09a4bc4cbaae5aec.

## Patches

- S1: S1-pq-no-hybrid-v2-c.patch 76b94eed13be032c59e167c9d1563bb1c0730c319257f71fcc18b27742345715.
  It is S1-pq-no-hybrid-v2.patch (57e240d2) with its hunk header moved by 2 lines (994 to 996),
  so `git apply` reports no offset at this head. Removes the hybrid group (kx_groups[0]) from
  the mesh endpoint's provider. Spliced transport.rs
  d29fa7cf6d04272e380e0304e013c080947447199e89260e11455998474d761d.
- S2: S2-relay-bare-ring.patch 1350b2ad43ff45418f154181386422c4f8686ee582c131a32912422694c5ff0f.
  The relay TLS provider becomes rustls's bare ring provider. Spliced relay.rs
  4a08e558e4948ec4c8840771c858322fa4e6b8f2da38b995374400808315515c.
- S4: S4-interop-x25519-only.patch 2172457c6753a213d37308b0ce45af3a38016dd5cfdbb0334a737a324fc170c3.
  Removes X25519MLKEM768 from the interop tool's endpoint provider. Spliced main.rs
  9f737f6872941ccdf6e24804756a91074348030e2359bea4a5646a1f37152760.
- S5: S5-interop-no-acceptor-kx.patch e2fad8fb734c136d4f2067a727c3fd7e350347e2a930f243db1c6a9c0c48b944.
  The acceptor stops printing its KX line. Spliced main.rs
  18183732c3ce0c5a6a5942c1e866a6c841d8ff0a0d179159559508dcf1e4a866.
- SPIN: spin-1.2.0.patch c91f61e50f5dff56bde690da3b2037cb2fd7b28e09c847badcb6c5938f61eb9c, the
  same splice as the uncited pair. It puts iroh back to registry 1.2.0. Spliced Cargo.toml
  77817bc312c360d9aa47085b90ebb2fcf9db47a13f255d7cc828f0025c422ed2, Cargo.lock
  cb0d179c7880b15f55a7b0faf881363bb7d4fb7abc0b36e2de25a74382871782, crates/proxenos-ipc/Cargo.toml
  fb53c3d0ce32cc774711061c81a8b7d86cb7e34a191586cae95083f1d37daf47.

All five were checked by `git apply -v` on a `git archive HEAD` copy: "Applied patch ...
cleanly", with no offset for each when applied alone.

## Runs and predictions (in this order)

1. C1, no patch: discriminate-package, proxenos-ipc, features mesh,
   filter test(/(^|::)mesh_handshake_negotiates_post_quantum_hybrid$/). VIOLATED, 1 run, 1 passed.
2. S1, S1 patch, the same run: MET, 1 run, 1 failed:
   transport::tests::mesh_handshake_negotiates_post_quantum_hybrid panics at transport.rs:1912:9
   (the "dialer" assert_eq, line 1907 at HEAD + the 5 spliced lines), the group read X25519.
3. C2, no patch: discriminate-package, proxenos-agora, features mesh,
   filter test(/(^|::)the_relay_tls_agrees_on_the_post_quantum_hybrid$/). VIOLATED, 1 run, 1 passed.
4. S2, S2 patch, the same run: MET, 1 run, 1 failed:
   cert::tests::the_relay_tls_agrees_on_the_post_quantum_hybrid panics at cert.rs:669:9, the
   group read Some(X25519).
5. CM, no patch: iroh-interop-matrix. MET, 20 run, 20 passed; its SUMMARY line reads
   "cells=16 passed=16 controls=4 controls_failed=4". Every 1.7.0-by-1.7.0 cell reads
   kx=X25519MLKEM768 on both ends, and every cell with a 1.5.0 end reads kx=X25519.
6. S4, S4 patch, the matrix: VIOLATED, 20 run, 16 passed, 4 failed. The 4 are the a14 d14
   cells, r12 and r14, each in relay-only and direct, each a "BAD ... want kx=X25519MLKEM768 on
   both ends" line reading kx=X25519. SUMMARY "cells=16 passed=12 controls=4 controls_failed=4".
7. S5, S5 patch, the matrix: INSTRUMENT_ERROR (unparseable_output) at the first cell, with the
   line "INSTRUMENT: acceptor v12 logged no KX line on relay v12 (relay-only)".
8. SPIN-S, SPIN patch: discriminate-ignored, proxenos-agora,
   filter test(/(^|::)relay_outage_does_not_spin$/). MET, 1 run, 1 failed:
   path_open_spin::relay_outage_does_not_spin panics at tests/coord/path_open_spin.rs:99:9 with
   "spin: N% of one core in [<phase> <window>] with nothing to do". The phase, window and N are
   not predicted; the uncited run read 103% in [relay-down 29].
9. SPIN-C, the SPIN patch restored (1.7.0): the same run. VIOLATED, 1 run, 1 passed.

For S4, MET means the matrix passed with the patch in, and VIOLATED is the discriminating
result. That is the reverse of the discriminate suites, because iroh-interop-matrix is a
declared/pass suite. S5's discrimination is the instrument fault: the check refuses to read a
cell with no acceptor KX line. Another test, assertion, line, cell or verdict is a miss and a
stop. The spin pair is the both-ways check the mesh rules require at every iroh move. S3 is not
re-run (rr-946-review-1).
