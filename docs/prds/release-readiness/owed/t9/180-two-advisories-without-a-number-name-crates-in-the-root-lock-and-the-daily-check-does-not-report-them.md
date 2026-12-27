# owed/release-readiness/t9/180 — Two advisories without a number name crates in the root lock, and the daily check does not report them

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None: no binary we ship holds either crate.
> **Filed:** 2026-12-27 — the local review of `t9/175`

## The gap

`cargo-deny` leaves out an advisory that RustSec has published without a number yet (`RUSTSEC-0000-0000`). It says so
only in a debug line, so the daily check reads "advisories ok". In advisory-db 3efcfee5 two such entries name a crate in
the root lock; the other three locks that the check reads have none.

| Crate | Advisory | Fixed in | Is it built? |
|---|---|---|---|
| `z3` 0.21.1 | 2026-12-23, unsound: a use after free when objects of two contexts are mixed | 0.25.1 | Only with `proxenos-prover`'s `smt` feature, off by default. The gate and CI turn it on. No other crate depends on the prover, so no shipped binary holds it |
| `zbus` 4.4.0 | 2026-12-26, denial of service: a message with an unknown header field cuts a program off from D-Bus | 6.9.0 | No. It stands in the lock as an optional dependency of `keyring` that we do not turn on |

## Bounds

- **`z3`, read in the sources, not tested:** each thread has one context of its own, made at its first use. Only
  `with_z3_config` and `with_z3_context` put another in its place, and the prover calls neither. It keeps no Z3 object in a
  static and starts no thread. So we found no place where it mixes two contexts.
- **`zbus`, shown 2026-12-27:** `cargo tree --workspace --all-features --target all -e all -i zbus` prints nothing. The same
  command for `dbus-secret-service` names `keyring`: that is the crate we use on Linux, over the system's `libdbus`.
- **When they get their numbers, shown with made-up ones** in a copy of the database (cargo-deny 0.20.2 and 0.22.3): the root
  step turns red on `z3`. It does not report `zbus`, which is not in the graph it checks. The `ee/` step stays green.

## Candidate fix

- **`z3`:** move from 0.21 to 0.25.1 or later. That is a change of the version we ask for, not only of the lock, so the
  prover's code and its proofs must pass with it. Not checked: the changes between the two, the Rust version it needs and the
  system `libz3` it accepts. Until then a red root step needs an accepted entry in `deny.toml`, which is the operator's.
- **`zbus`:** nothing to build. It leaves the lock when `keyring` moves off `secret-service` 4 or drops it.
- Nothing watches for the next advisory without a number; its number makes the check report it.
