# owed/release-readiness/t6 — owed items

> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-the-hcs-helper-runs-as-localsystem.md)** The HCS helper runs as LocalSystem — Owed · hardening · cost.

**[02](./02-document-keys-outside-devices-go-unchecked.md)** Document keys outside Devices go unchecked — Fixed · hardening · cost. Fixed: PR #989 (2026-12-21) — shipped crates/proxenos-hcs/src/document.rs::check_document_keys; deviation the check reads the document into the builder's own types at every level instead of listing keys at two, and it covers fields and types but not values, so three shapes the builder never writes still pass, an object written as an array of its values, a `null` optional field and an extra entry in a map keyed by an id such as a second COM port, and what HCS would have opened for a refused key was not measured; pin proxenos-hcs::an_unknown_key_in_any_object_is_refused; run 20261222-025114Z-20612-000000 MET 0/1; applies when the Windows helper is asked to create a VM

**[03](./03-plan9-share-host-paths-are-not-owner-checked.md)** Plan9 share host paths are not owner-checked — Fixed · hardening · cost. Fixed: PR #1092 (2026-12-26) — shipped crates/proxenos-hcs-helper/src/shares.rs::open_shares; deviation the helper checks whether the user may open the folder and not who owns it, and Windows holds the rights inside it, in the live tests the test's own process, with admin rights, does the helper's work, and proxd with the installed helper was not run; pin proxenos-sandbox::live_hcs_a_share_has_only_the_users_rights; run 20261226-192406Z-27212-000000 MET 0/1; record T6; applies when a sandbox with a shared folder runs on Windows

**[04](./04-an-unconfirmed-hcs-stop-is-reported-as-stopped.md)** An unconfirmed HCS stop is reported as stopped — Fixed · defect · minor · fix-optimization. Fixed: PR #989 (2026-12-21) — shipped crates/proxenos-hcs-helper/src/stop_policy.rs::stop_uvm; deviation no real HCS stop failure was reproduced, so the rule is tested with injected results, and HCS's answers for a VM it no longer knows or a lost service connection are not counted as a stop and are not measured (owed t6/08, and since 2026-12-27, #1117, Windows' own list decides there: a VM that it lacks is gone, for one that the helper holds only when two lists lack it, and ours is ended by its id), a VM left by a failed create is asked to stop three times and then forgotten (owed t6/06, and since 2026-12-23, #1051, it is asked until the helper confirms or proxd ends), and one VM that cannot be stopped keeps every daemon start degraded (owed t6/07); pin proxenos-hcs-helper::a_failed_terminate_keeps_the_handle_and_is_an_error; run 20261222-025121Z-31299-000000 MET 0/1; applies when the Windows helper is asked to stop a VM it holds

**[05](./05-the-windows-seats-carried-signing-record-is-re-issued-before-it-lapses.md)** the Windows seat's carried signing record is re-issued before it lapses, with one served signature — Fixed · deferred-refinement · later-phase. Fixed: the standing-grant ceremony (2026-12-11) — Shipped: record (a) re-issued as `ssh-signing-mjolnir-github-1-r2` with the rest of the standing set (grant seq 2, signed 2026-12-11; carried byte-identical into seq 3 the same day; ends 2027-03-11), and one served signature under it in gortyn/8.5 L3 arm (1)'s shape: a mac-dev sandbox authenticated to GitHub with mjolnir's phase-8 key through the agent forward. Deviation: three, each recorded in rr-934-review1-triage-1. K_U was dropped by ruling, not renewed; the hosted-fallback record was widened in a second signing (seq 3) the same sitting; the signature was served at seq 2 and not repeated at seq 3 (ruled; the record's bytes did not change). Proof: mjolnir's `grant.allowed` naming the re-issued id (`advisory: false`, requester mac-dev) beside the served `agent.request`, joined to mac-dev's row on `correlation_id`; the offline verify of both signed sets. A ceremony leaves no test: the evidence is the private observed record of 2026-12-11, cited, not copied.

**[06](./06-a-vm-left-by-a-failed-create-is-forgotten-after-three-stops.md)** A VM left by a failed create can be left running or never started — Owed · defect · minor · second-opinion.

**[07](./07-one-vm-that-cannot-be-stopped-keeps-every-windows-start-degraded.md)** One VM that cannot be stopped keeps every Windows start degraded — Owed · defect · minor · second-opinion.

**[08](./08-hcss-not-found-and-disconnected-answers-are-not-counted-as-a-stop.md)** After Windows' VM service restarts, a running VM cannot be stopped, and a restarted helper reports it gone — Fixed · defect · medium · cost. Fixed: PR #1117 (2026-12-27) — shipped crates/proxenos-hcs-helper/src/stop_policy.rs::stop_uvm; deviation a helper that restarted after Windows' VM service leaves our VM alone with an error that names `hcsdiag kill`, a helper that holds no handle says gone after one list without the VM, the 3 s before the second list are chosen and that wait was not run live, and not measured are a crash of the service, several VMs at once and the installed helper; pin proxenos-hcs-helper::a_vm_without_a_handle_that_answers_is_stopped_by_its_id; run 20261227-195859Z-53588-000000 MET 0/1; applies when a VM of a sandbox is stopped on Windows

<!-- owed/release-readiness/t6/09: unfiled -->

<!-- owed/release-readiness/t6/10: unfiled -->

<!-- owed/release-readiness/t6/11: unfiled -->

<!-- owed/release-readiness/t6/12: unfiled -->

<!-- owed/release-readiness/t6/13: unfiled -->

<!-- owed/release-readiness/t6/14: unfiled -->

<!-- owed/release-readiness/t6/15: unfiled -->

<!-- owed/release-readiness/t6/16: unfiled -->

<!-- owed/release-readiness/t6/17: unfiled -->

<!-- owed/release-readiness/t6/18: unfiled -->

<!-- owed/release-readiness/t6/19: unfiled -->

<!-- owed/release-readiness/t6/20: unfiled -->

<!-- tracker:index:end -->
