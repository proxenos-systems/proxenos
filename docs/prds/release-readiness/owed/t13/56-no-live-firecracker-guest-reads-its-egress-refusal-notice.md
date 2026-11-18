# owed/release-readiness/t13/56 — no live Firecracker guest reads its egress refusal notice

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (track T13's gate, future/0214; REL-9): Firecracker is Linux's
> default tier, and no real Firecracker guest has been seen to write
> `/run/proxenos/egress-refusal`; if the live path fails, a refused agent there is pointed at a
> file that does not exist. The other three tiers each have a live pin (rr-owed-gates-1117-1).
> **Filed:** 2026-11-04 — release-readiness refusal legibility (future/0214), the #812 wording brief's live-coverage review; the operator's ruling ("Owed + hermetic test"), relayed by proxenos-cf, who assigned the number

## The gap

Firecracker receives the egress refusal notice the same way as AVF: a latest-value slot registered at create
(`crates/proxenos-sandbox/src/backend/firecracker.rs`, `EgressNotice::slot()` into `pending_egress_notices`),
sent as tag 21 by the shared owner task, and installed by the guest entrypoint's tag-21 arm. The container,
AVF and HCS tiers each have a live pin. Firecracker has only a hermetic one,
`a_refused_connect_on_firecracker_points_at_the_notice_and_fills_its_slot` (`tests/integration/firecracker.rs`,
fc-fake-vmm, no KVM, no guest). It checks that a denied CONNECT through the per-VM mux answers the exact
pointer status line, and that the guest's control channel then receives the line as tag 21. Its odin splices
(F1–F3, 2026-11-04) are each MET, and the control `20261105-041217Z-735503-000000` is VIOLATED. No live
Firecracker guest has read `/run/proxenos/egress-refusal`.

## Bounds

- Pinned without a guest: the slot's registration, the status line and the tag-21 frame at the handshake (the
  hermetic test), the owner task's send (`control_host.rs`), the guest arm (`proxenos-agent-entrypoint`
  `linux.rs`, unit), and the codec.
- Not pinned: a real Firecracker guest boots with this branch's entrypoint, receives tag 21 over the vsock mux
  and writes the file, inside the tmpfs budget (`GUEST_RUN_DIR_TMPFS_BYTES`).

## Candidate fix

A live Firecracker test (`PROXENOS_LIVE_FIRECRACKER_TESTS=1`, the odin lane) named
`a_refused_connect_writes_the_egress_refusal_file_in_the_firecracker_guest`, modeled on the AVF twin. It needs:
- the FC guest rootdisk built from the tree under test, since the tag-21 arm is in the entrypoint;
- a frozen splice proof by a fresh verifier;
- an odin window under fleet-lock with KVM.

The 2026-11-04 estimate was 2–3 hours, mostly the window and the guest image.
