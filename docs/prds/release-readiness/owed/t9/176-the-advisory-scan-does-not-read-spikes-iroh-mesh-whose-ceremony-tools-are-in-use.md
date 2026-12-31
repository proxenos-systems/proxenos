# owed/release-readiness/t9/176 — The advisory scan does not read spikes/iroh-mesh, whose ceremony tools are in use

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-23).
> **Filed:** 2026-12-23 — the lane that built `future/0240`

## The gap

`spikes/iroh-mesh` is a workspace with a lock of its own, and the daily advisory lane does not read it. It is not shipped,
but it is more than a spike: the tools of the mesh ceremonies are built from it. `mesh-root` composes the request that the
phone signs, `coord-publish` publishes the signed snapshot, and `verify_snapshot`, `verify_grant_set` and `dump_members`
check the result. An advisory against a crate that only this lock holds is seen by Dependabot's alerts at most, and on
2026-12-23 those showed none of the findings below.

Measured 2026-12-23 with cargo-deny 0.20.2, every target and feature, `unsound = "all"`, `yanked = "deny"`: 22 findings.

- 13 vulnerability findings, for 12 advisories: `hickory-proto` (5), `serde_json` (3), `curve25519-dalek` (1, on two
  versions), `h2`, `libsqlite3-sys` and `webpki-root-certs` (1 each).
- 2 unsound (`event-listener`, `rustix`), 1 unmaintained (`chrono`), 6 yanked (`chacha20`, `der`, `ecdsa`,
  `pin-project-lite`, two versions of `spin`).

The root accepts three of these advisories: RUSTSEC-2026-0620, RUSTSEC-2026-0459 and RUSTSEC-2026-0543. It was not checked
which of the others the ceremony tools can reach; the lock also serves the spike's old measuring programs.

## Bounds

- `mesh-root` is untrusted by design: the phone shows what it signs, and the operator checks it there.
- The snapshot that `coord-publish` sends is signed by the root, and the coordinator checks the signature.
- The computer that runs these tools is still the operator's own, so a flaw in one of them matters there.
- *(Note, 2026-12-27: the lock took `serde_json` 1.0.157, which clears its three, so 10 of the 13
  vulnerability findings are left. The five committed request fixtures came out the same with
  the new lock. All five say `"op":"none"` for grants, so a request with grants was not compared.)*
- *(Note, 2026-12-28: with `sqlx` 0.9.1 the lock holds `libsqlite3-sys` 0.40.0, which clears its finding. The root no longer
  accepts RUSTSEC-2026-0459, so the `deny.toml` below needs two entries, not three.)*
- *(Note, 2026-12-28: the lock holds `curve25519-dalek` 4.1.4 and 5.1.0, in place of 4.1.3 and 5.0.0-rc.0. The advisory
  still lists 4.1.4, so its entry stays: `owed/release-readiness/t9/142`.)*
- *(Note, 2026-12-30: the advisory names 4.1.4 as fixed since 2026-12-29, so the `deny.toml` below needs one entry, for
  `chrono`.)*

## Candidate fix

A plain `cargo update` clears most of it. By a dry run it moves every crate above to a release that its advisory names as
fixed, except three: `curve25519-dalek` 4.1.3 and `libsqlite3-sys` 0.30.1 stay, and `chrono` has no fixed release. Those
three are the ones that the root accepts. The dry run moves 214 packages, among them the signing crate under iroh
(`ed25519-dalek` 3.0.0-rc.0 to 3.0.0; iroh itself stays at 1.7.0). It was not built or scanned, so the tools need a trial
run before the next real ceremony.

Then a `deny.toml` beside the manifest with those three entries, and one more step in `.github/workflows/advisories.yml`, in
the form of the iOS and macOS ones.

The other way is to move the ceremony tools out of the spike into the workspace, where the root's check covers them.
