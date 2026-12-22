# owed/release-readiness/t7/07 — a long runtime directory fails sandbox create as an untyped error
> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Filed:** 2026-10-19 — release-readiness coordinator, on the operator's ruling the same day (paraphrased: file it and fold it into the refusal-legibility batch, future/0214; no gate of its own)
> **Fixed:** PR #1000 (2026-12-21) — shipped crates/proxenos-sandbox/src/backend/host_posture.rs::socket_path_refusal: a create whose socket path would pass Linux's 107 bytes is refused unavailable, with the path, its length, the limit and the fix, before anything is allocated, on the container and Firecracker tiers, and both are named at startup and the micro-VM tier's by proxenos-doctor virtualization; deviation the directory that counts is the state directory, not the runtime directory, and proxenos-doctor sandbox does not check the container tier's limit (owed t11/14); pin crates/proxenos-sandbox::a_socket_path_over_the_limit_is_refused_with_the_fix, run 20261222-052423Z-861951-000000 MET 0/1; pin crates/proxenos-sandbox::a_state_dir_too_long_for_a_socket_refuses_create_before_allocating, runs 20261222-052458Z-875664-000000 MET 0/1 and 20261222-052508Z-881923-000000 MET 0/1; pin crates/proxenos-sandbox::a_state_dir_too_long_for_a_mux_socket_fails_the_startup_probe, runs 20261222-053810Z-903856-000000 MET 0/1 and 20261222-053821Z-909118-000000 MET 0/1; pin crates/proxenos-sandbox::a_create_over_the_socket_path_limit_is_tier_unavailable, run 20261222-053855Z-923830-000000 MET 0/1; pin crates/proxenos-sandbox::tier_decision_names_every_missing_prerequisite, run 20261222-053935Z-937168-000000 MET 0/1; pin crates/proxenos-daemon::a_state_dir_too_long_for_sandbox_sockets_is_named_at_startup, run 20261222-054011Z-950528-000000 MET 0/1; pin crates/proxenos-sandbox::a_tierless_refusal_never_offers_a_container_that_cannot_be_created, run 20261222-060917Z-1066505-000000 MET 0/1; pin crates/proxenos-sandbox::a_tierless_refusal_offers_a_container_only_where_one_fits, runs 20261222-060949Z-1079485-000000 MET 0/1 and 20261222-060959Z-1085393-000000 MET 0/1; pin crates/proxenos-doctor::a_state_dir_too_long_for_a_micro_vm_is_a_failure_here_too, runs 20261222-061028Z-1098466-000000 MET 0/1 and 20261222-061029Z-1099086-000000 MET 0/1; applies when proxd runs a sandbox tier on Linux

## The gap

The per-sandbox control socket is bound under the runtime directory
(`crates/proxenos-sandbox/src/backend/native_linux.rs`, `bind_control_socket`, ~:1595-1602). When
that path exceeds the platform's `sockaddr_un.sun_path` limit, the bind fails and create returns a
raw `internal` (`bind control socket: path must be shorter than SUN_LEN`); the cause shows only in
the daemon log. Seen on odin on 2026-10-18 (the NativeVm harness-home measurement): a proxd whose
runtime directory was about 46 characters failed a container create; 32 characters worked.

The sandboxing invariant asks for the opposite: a host missing a prerequisite is reported at startup
and create refuses typed (`unavailable` plus the fix).

Corrected by PR #1000: the sockets are bound under the state directory (`<state_dir>/sandbox-sockets/<id>/`, and `<state_dir>/fc/<id>/` for a micro-VM), not the runtime directory. By arithmetic a container needs a state directory of at most 42 bytes, 39 with the inference channel, and a micro-VM 54.

## Bounds

- Default runtime directories (`/run/user/<uid>`) are short, so this mostly bites custom or test
  setups. Firecracker had the same exposure (PR #1000). AVF and HCS are unmeasured.

## Candidate fix (unverified)

The host agent door's precedent: an early check of the longest socket path the daemon will bind
against `SUN_PATH_LEN` (`crates/proxenos-daemon/src/config.rs:510-530`, `:779`), refused before any
state is touched with a message naming the fix (a shorter runtime directory). It was to ride the
refusal-legibility batch (future/0214) when that dispatched; the batch dispatched as #812 (merge
`9d8b8770`) and did not carry it: `crates/proxenos-sandbox/src/backend/native_linux.rs:1826-1827`
still maps the bind failure to `SandboxError::Backend("bind control socket: …")`, and future/0214
is still Open (corrected 2026-11-17 by the owed triage).
