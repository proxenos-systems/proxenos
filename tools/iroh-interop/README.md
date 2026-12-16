# tools/iroh-interop — the iroh cross-version interop matrix

A transport move is a fleet that runs two iroh versions at once, since seats
and relays update one at a time. This harness shows that the two
interoperate. It is plain iroh: raw endpoints and an `iroh-relay` server, with
no Proxenos code on the path. Proxenos's ALPNs and frames ride on top
unchanged.

- `src/main.rs` + `build.rs`: one `peer` binary (`version`, `relay`,
  `accept`, `dial`). Every role reports the iroh / noq / iroh-relay versions
  it was built with, read from its own lock at build time. The acceptor and
  the dialer also report the key exchange group their handshake agreed
  (`kx=`), read from noq's handshake data (iroh does not re-export its type).
- `v12/`, `v14/`: the same source built against each side's pins.
  `Cargo.lock.pinned` holds the exact iroh family of the proxenos lock on
  that side: main `5a16fd1f` for 1.5.0, the release-readiness/iroh17 branch
  for 1.7.0 (seeded from its lock; every crates.io package in it is at a
  version that lock or the pinned locks it replaced already held).
  The files are `Cargo.toml.pinned` and `Cargo.lock.pinned`, not `Cargo.toml`
  and `Cargo.lock`, so the lockfile check, the advisories lane and GitHub's
  dependency graph do not read the outgoing version's graph as a shipped
  one. Neither side is a workspace member.
- `run.sh`: copies each side into a scratch dir, builds it `--locked` into a
  persistent target dir keyed by that side's sources' sha256 (under
  `$IROH_INTEROP_CACHE`, default `~/.cache/proxenos-iroh-interop`), and runs
  the binaries from there. It runs relay × acceptor × dialer × {relay-only,
  direct}: 16 cells, each needing both stream echoes, all 20 datagrams, the
  expected path and, on both ends, the expected key exchange group:
  X25519MLKEM768 between two 1.7.0 ends, X25519 where either end is 1.5.0.
  Then 4 negative controls: dials to an endpoint id nobody holds, which must
  time out unconnected (exit CONNECT_TIMED_OUT, 3; an immediate connect error
  exits 4 and is an instrument fault). Its exit contract is in its header.

Run it as panoptest's `iroh-interop-matrix` suite (cite the run id and its
counts):

    panoptest run iroh-interop-matrix --root "$PWD"

**At the next iroh move**, re-pin the sides: `v12` becomes the outgoing
version and `v14` the incoming one, with `want()` in `run.sh` and each
manifest's `=` pins. Regenerate each `Cargo.lock.pinned` from that side's
proxenos lock, and check the `version` line each build prints.

First run: record T13n (iroh 1.2.0 → 1.4.1, 2026-11-05). Second: iroh
1.4.1 → 1.5.0, record T13t. Third: iroh 1.5.0 → 1.7.0, record T13ze.
