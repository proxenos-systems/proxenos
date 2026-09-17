# future/0089 — the sandbox-side accept loops never got the hardening the IPC listener did

> **Status:** Resolved
> **Kind:** defect
> **Severity:** medium
> **Resolved:** sandbox exit-path batch (2026-09-17) — adopted the already-public
> `proxenos_ipc::UnixAcceptSupport` on the six tokio loops (four Firecracker mux
> loops, the 9p share loop, the shared container egress loop): transient faults
> and exhaustion are absorbed with the reserve + backoff, a fatal fault ends the
> loop at WARN (egress: ERROR); macOS per-VM loops end only on "listener closed",
> now at WARN; Windows per-UVM loops classify WSA codes via
> `proxenos_hcs::classify_accept_error`. Pinned (each proved to discriminate by
> reverting its site) by `inference_mux_recovers_descriptor_exhaustion_without_losing_queued_peers`,
> `drop_loop_survives_descriptor_exhaustion`,
> `p9_share_accept_loop_survives_descriptor_exhaustion`,
> `inference_mux_ends_on_a_fatal_accept_fault_with_a_warn`,
> `egress_listener_recovers_descriptor_exhaustion_and_serves_the_queued_peer`,
> `egress_accept_loop_ends_on_a_fatal_fault_instead_of_spinning`,
> `hvsocket_accept_fault_table`. The fd reserve is not extended beyond one per
> listener by design (per-listener reserves on one table). PR #331.
> **Blocking:** Nothing today. Both shapes need a descriptor-exhaustion or
> resource-pressure event to bite; shape B self-heals, shape A does not (the
> medium rating is shape A's — shape B alone would be low).
> **First flagged:** repo-correctness hardening, the pre-merge review round
> (2026-08-20), while auditing `AcceptFdReserve`'s blast radius.
> **Owner:** founder

## The class

`proxenos-ipc`'s Unix listener now classifies every `accept(2)` failure into
retry / backoff / fatal, absorbs the first two, and keeps a spare descriptor it
drops around the syscall. `crates/proxenos-sandbox` has four more accept loops
that never received any of it, and they split into two opposite failure modes.

### Shape A — `break` on any error (the per-VM mux loops)

`firecracker.rs`'s control, egress, inference and 9p-share mux loops all end
like this:

```rust
Err(e) => { tracing::debug!(..., "…mux accept loop ending"); break; }
```

The loops are per-VM and the shape is deliberate: the listeners outlive the
VMM, so a broken listener means the VM is gone and ending the loop is right.
But `accept(2)` also fails for reasons that have nothing to do with the VM —
`EMFILE`/`ENFILE` under daemon-wide descriptor pressure, `ECONNABORTED` when a
guest connection is reset between readiness and accept. Either PERMANENTLY ends
that VM's control, egress, inference or share plane, with a `debug!` line as the
only trace, while the VM keeps running. That is a silent, unrecoverable
capability loss on a live sandbox — and `debug!` is below the daemon's default
level, so nothing is even logged.

The Firecracker tier is exactly where this is most likely: the 9p share plane
reserves 8196 descriptors per share, so a daemon serving shares is the daemon
closest to its own descriptor ceiling.

### Shape B — log and re-poll with no pause (the shared Linux egress UDS)

`egress/mod.rs`'s shared listener does the opposite:

```rust
Err(e) => { tracing::warn!(error = %e, "egress accept failed; continuing"); }
```

No classification, no backoff, no reserve. This is the R41 shape verbatim, on
the loop shared by EVERY container sandbox — the one the `MAX_INFLIGHT_EGRESS`
cap exists to protect. tokio clears readiness only on `WouldBlock`, so under a
sustained `EMFILE` this re-polls to the same error at whatever rate arrivals
drive, one WARN per iteration.

## What to do

`classify_accept_error` + `absorb_accept_error` are private to `proxenos-ipc`
and pure. The fix is to make the classification reusable and adopt it in all
five loops, mapping `Fatal` to each loop's existing `break` and everything else
to continue-with-backoff. Shape A's loops additionally need their "the VM is
gone" exit to be the FATAL arm specifically, not any error.

Whether the fd reserve should extend to the per-VM listeners is a separate
question: the reserve is per-listener and the descriptor table is per-process,
so N reserves on one table buy less than the first one does. Probably not worth
it; the classification is.

Deliberately not fixed in the review round: it is a five-call-site change
crossing a crate boundary (a new `proxenos-ipc` public surface, or a small
shared helper), on loops with no hermetic test harness today — bigger than the
round's scope and wanting its own tests.
