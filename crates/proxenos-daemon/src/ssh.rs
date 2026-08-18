// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The seat's fleet-SSH enforcement point (gortyn/1.1, ADR 0029) — the second
//! of spike gate G1's three call sites, over the ONE shared verify path. The
//! third (ssh signing) joins this file in the next commit.
//!
//! [`KernelSshHandler`] is the `proxenos/ssh/1` admission gate: the
//! `proxenos-mesh` [`SshHandler`] impl the supervisor injects when
//! `[mesh].serve_ssh` is on. The mesh crate carries the wire and stays
//! grant-blind; this file runs the whole gate and writes the seat's audit
//! chain — the [`crate::a2a::KernelA2aHandler`] / [`crate::inference`]
//! division, verbatim.
//!
//! The two methods ask two DIFFERENT predicates, and the split is the one
//! thing a reviewer should check hardest:
//!
//! | | predicate | ledger | staleness | audits |
//! |---|---|---|---|---|
//! | [`SshHandler::admit`] | `verify_against` | SPENT | enforced | yes |
//! | [`SshHandler::retains`] | `covered_against` | skipped | skipped | no |
//!
//! Admission is a NEW operation. Retention asks whether an ALREADY-ADMITTED
//! stream may stay up — an exhausted budget is not a withdrawal of
//! authorization, and asking `verify` there would tear down the very stream a
//! count-of-1 grant just admitted, spending a use per sweep tick to do it.
//! Swapping them is a fail-open in one direction and a torn-down live stream
//! in the other. Retention writes NO audit row: a sweep is not an operation,
//! and one row per live ssh connection per tick would drown the chain.

use std::sync::Arc;

use proxenos_audit::{AuditLog, AuditLogExt as _};
use proxenos_grants::{ClassOperation, DenyReason, Verdict};
use proxenos_ipc::MeshId;
use proxenos_kernel::{EnforcePosture, GrantPlane};
use proxenos_mesh::AuthorizedSet;
use proxenos_mesh::ssh::{SshAdmission, SshHandler, SshOpen};
use proxenos_proto::audit as audit_proto;

use crate::mesh::hex;

/// The `enforcement_point` discriminants for this file's two call sites
/// (append-only; the registered set is
/// `proxenos_audit::GRANT_ENFORCEMENT_POINTS`).
const ADMISSION_POINT: &str = "ssh_admission";

/// The seat's `ssh-admission` enforcement point.
pub(crate) struct KernelSshHandler {
    plane: Arc<GrantPlane>,
    audit: Arc<dyn AuditLog>,
}

impl KernelSshHandler {
    pub(crate) fn new(plane: Arc<GrantPlane>, audit: Arc<dyn AuditLog>) -> Self {
        Self { plane, audit }
    }
}

#[async_trait::async_trait]
impl SshHandler for KernelSshHandler {
    async fn admit(&self, peer: MeshId, set: AuthorizedSet, open: SshOpen) -> SshAdmission {
        let advisory = self.plane.posture() == EnforcePosture::Audit;
        // The dialer's stable name, resolved from the TLS-verified connection
        // through the seat's OWN installed snapshot — never from anything the
        // dialer asserts. A peer whose endpoint the snapshot no longer binds
        // is not a member, which is a denial with its own reason rather than
        // a missing grant.
        let Some(dialer) = set.sole_device_uuid_of(&peer).map(str::to_owned) else {
            return self
                .record_admission(
                    Verdict::Deny(DenyReason::PeerNotMember),
                    advisory,
                    String::new(),
                    peer,
                )
                .await;
        };

        // Spawn-isolated for the reason `GrantEgressAuthorizer::verdict` gives
        // in full: `verify` commits its ledger spend inside `try_spend`, and a
        // dropped `JoinHandle` does not cancel a task. The mesh serve task can
        // be aborted with its connection at any await, so the spend must not
        // ride the caller's future.
        let plane = self.plane.clone();
        let target_service = open.target_service.clone();
        let dialer_owned = dialer.clone();
        let now = now_unix();
        let verdict = match tokio::spawn(async move {
            plane
                .verify_against(
                    &ClassOperation::SshAdmission {
                        dialer: &dialer_owned,
                        target_service: &target_service,
                    },
                    &set,
                    now,
                )
                .await
        })
        .await
        {
            Ok(v) => v,
            Err(e) => {
                tracing::error!(
                    target: "grants",
                    error = %e,
                    "the ssh admission verdict task did not complete; refusing"
                );
                Verdict::Deny(DenyReason::LedgerUnavailable)
            }
        };
        self.record_admission(verdict, advisory, dialer, peer).await
    }

    fn retains(&self, peer: MeshId, set: &AuthorizedSet, target_service: &str) -> bool {
        // Posture `off` never reaches here: the sweep clause is gated on a
        // configured handler, and an unarmed seat's handler still answers —
        // `covered_against` denies on an absent set, so an `off` seat that
        // somehow served ssh would sweep its own admissions away. That is the
        // fail-closed direction and is left as-is rather than special-cased,
        // because an admitted stream on an unarmed seat should not exist.
        let Some(dialer) = set.sole_device_uuid_of(&peer) else {
            // Membership loss is already the sweep's FIRST clause, so this is
            // belt-and-braces: a peer with no resolvable name retains nothing.
            return false;
        };
        self.plane.covered_against(
            &ClassOperation::SshAdmission {
                dialer,
                target_service,
            },
            set,
            now_unix(),
        )
    }
}

impl KernelSshHandler {
    /// Audit the admission verdict and translate it for the mesh.
    ///
    /// `append_or_log` for the `GrantEgressAuthorizer::record` reason: the
    /// verdict is computed and any counted use already spent, so refusing on
    /// an audit-write failure would refuse a stream the seat authorized AND
    /// still have burned the budget.
    async fn record_admission(
        &self,
        verdict: Verdict,
        advisory: bool,
        dialer: String,
        peer: MeshId,
    ) -> SshAdmission {
        match verdict {
            Verdict::Allow { grant_id } => {
                let counted = self.plane.installed().is_some_and(|set| {
                    set.records()
                        .iter()
                        .any(|r| r.grant_id() == grant_id && r.use_count().is_some())
                });
                self.audit
                    .append_or_log(proxenos_audit::build_event(
                        audit_proto::GrantAllowedPayload {
                            grant_id,
                            class: proxenos_grants::GrantClass::SshAdmission
                                .as_str()
                                .to_owned(),
                            enforcement_point: ADMISSION_POINT.to_owned(),
                            counted,
                            advisory,
                            peer_device_uuid: dialer,
                        },
                        None,
                        None,
                        None,
                        None,
                    ))
                    .await;
                SshAdmission::Accepted
            }
            Verdict::Deny(reason) => {
                self.audit
                    .append_or_log(proxenos_audit::build_event(
                        audit_proto::GrantDeniedPayload {
                            reason: reason.as_str().to_owned(),
                            class: proxenos_grants::GrantClass::SshAdmission
                                .as_str()
                                .to_owned(),
                            enforcement_point: ADMISSION_POINT.to_owned(),
                            advisory,
                            peer_device_uuid: dialer,
                            // The `mesh.inference_denied` pair: the CLAIMED
                            // name beside the TLS-verified endpoint, so a
                            // denial is attributable even when the name did
                            // not resolve.
                            presenting_endpoint_id: hex(&peer),
                        },
                        None,
                        None,
                        None,
                        None,
                    ))
                    .await;
                if advisory {
                    SshAdmission::Accepted
                } else {
                    SshAdmission::Refused {
                        reason: reason.as_str().to_owned(),
                    }
                }
            }
        }
    }
}

/// Wall-clock unix seconds — the `grants`/`a2a`/`inference` helper.
fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_audit::{AuditEntry, AuditError, AuditEvent, AuditQuery, ChainVerification};
    use proxenos_grants::binding::SshAdmissionBindingV1;
    use proxenos_grants::{Binding, GrantClass, GrantLedger, LedgerError, encode_binding};
    use proxenos_mesh_cert::{
        CertPayload, GRANT_SET_PROFILE_V1, GRANT_SSH_ADMISSION_PROFILE_V1, GrantRecordPayload,
        MeshRoot, VerifierPolicy, verify_grant_set,
    };
    use std::sync::{Mutex, RwLock};

    const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
    const DIALER: &str = "00000000-0000-4000-8000-00000000bee2";
    const USER: &str = "123e4567-e89b-12d3-a456-426614174000";
    const SERVICE: &str = "ssh";

    /// The `grants::egress` double, restated (the repo's
    /// duplicate-over-cross-module-test-deps convention).
    #[derive(Default)]
    struct RecordingAudit(Mutex<Vec<AuditEvent>>);

    impl RecordingAudit {
        fn kinds(&self) -> Vec<String> {
            self.0
                .lock()
                .unwrap()
                .iter()
                .map(|e| e.kind.clone())
                .collect()
        }

        fn sole<P: proxenos_audit::AuditPayload + Default>(&self) -> P {
            let events = self.0.lock().unwrap();
            let [event] = events.as_slice() else {
                panic!("expected exactly one audit row, got {:?}", self.kinds());
            };
            assert_eq!(event.kind, P::KIND, "wrong kind appended");
            assert!(
                event.actor_user.is_none()
                    && event.actor_session.is_none()
                    && event.actor_task.is_none()
                    && event.actor_sandbox.is_none(),
                "verdict rows carry ALL-None actors; attribution is in-payload"
            );
            P::decode(event.payload.as_slice()).expect("decode payload")
        }
    }

    #[async_trait::async_trait]
    impl AuditLog for RecordingAudit {
        async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
            self.0.lock().unwrap().push(event);
            Err(AuditError::ChainBroken(0)) // never read; `append_or_log` discards it
        }
        async fn query(&self, _: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
            Ok(vec![])
        }
        async fn verify_chain(&self, _: bool) -> Result<ChainVerification, AuditError> {
            unreachable!("the handler never verifies the chain")
        }
    }

    #[derive(Default)]
    struct BudgetLedger(Mutex<std::collections::HashMap<String, u32>>);

    #[async_trait::async_trait]
    impl GrantLedger for BudgetLedger {
        async fn try_spend(
            &self,
            grant_id: &str,
            limit: u32,
            _: u64,
            _: u64,
        ) -> Result<bool, LedgerError> {
            let mut spent = self.0.lock().unwrap();
            let used = spent.entry(grant_id.to_owned()).or_insert(0);
            if *used >= limit {
                return Ok(false);
            }
            *used += 1;
            Ok(true)
        }
    }

    fn endpoint(n: u8) -> [u8; 32] {
        let mut id = [0u8; 32];
        id[0] = n;
        id
    }

    struct Rig {
        handler: KernelSshHandler,
        audit: Arc<RecordingAudit>,
        plane: Arc<GrantPlane>,
        set: AuthorizedSet,
        root: MeshRoot,
    }

    impl Rig {
        fn new(posture: EnforcePosture) -> Self {
            let root = MeshRoot::generate();
            let certs: Vec<_> = [SEAT, DIALER]
                .iter()
                .enumerate()
                .map(|(i, dev)| {
                    root.mint(CertPayload {
                        format_version: 0,
                        endpoint_id: endpoint((i + 1) as u8).to_vec(),
                        device_uuid: (*dev).to_owned(),
                        role: String::new(),
                        allowed_routes: vec![],
                        chain_depth: 1,
                        not_after_unix: now_unix() + 86_400,
                        capability_pubkey: vec![],
                        transport_key_kind: 0,
                        not_before_unix: now_unix() - 86_400,
                        key_provenance: 0,
                        issuer_key_sec1: vec![],
                        user_id: String::new(),
                    })
                    .expect("mint cert")
                })
                .collect();
            let set = AuthorizedSet::from_snapshot(
                &root.sign_snapshot(1, &certs, &[]).expect("sign snapshot"),
                &root.root_public_sec1(),
                now_unix(),
                VerifierPolicy::AllowDevSoftware,
            )
            .expect("snapshot");
            let plane = Arc::new(GrantPlane::new(
                Arc::new(BudgetLedger::default()),
                Arc::new(RwLock::new(set.clone())),
                endpoint(1),
                Some(proxenos_types::UserId(USER.parse().expect("fixture uuid"))),
                proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
                posture,
            ));
            let audit = Arc::new(RecordingAudit::default());
            Self {
                handler: KernelSshHandler::new(plane.clone(), audit.clone()),
                audit,
                plane,
                set,
                root,
            }
        }

        /// Install one `ssh-admission` grant admitting DIALER for SERVICE.
        fn grant(&self, use_count: Option<u32>) {
            let binding = encode_binding(&Binding::SshAdmissionV1(SshAdmissionBindingV1 {
                dialer_device_uuids: vec![DIALER.into()],
                target_services: vec![SERVICE.into()],
            }))
            .expect("fixture binding");
            let record = self
                .root
                .mint_grant_record(
                    GRANT_SSH_ADMISSION_PROFILE_V1,
                    GrantRecordPayload {
                        format_version: GRANT_SSH_ADMISSION_PROFILE_V1.format_version(),
                        grant_id: "g-ssh".to_owned(),
                        subject_user: USER.into(),
                        seat_device_uuid: SEAT.into(),
                        class: GrantClass::SshAdmission.discriminant(),
                        binding,
                        not_before_unix: now_unix() - 60,
                        expires_at_unix: now_unix() + 3600,
                        use_count,
                        human_in_loop: false,
                    },
                )
                .expect("mint record");
            let signed = self
                .root
                .sign_grant_set(
                    GRANT_SET_PROFILE_V1,
                    1,
                    now_unix(),
                    None,
                    None,
                    vec![record],
                )
                .expect("sign set");
            self.plane.install_if_greater(
                verify_grant_set(&signed, &self.root.root_public_sec1(), SEAT).expect("verify set"),
            );
        }

        async fn admit(&self) -> SshAdmission {
            self.handler
                .admit(
                    endpoint(2),
                    self.set.clone(),
                    SshOpen {
                        target_service: SERVICE.into(),
                    },
                )
                .await
        }

        fn retains(&self) -> bool {
            self.handler.retains(endpoint(2), &self.set, SERVICE)
        }
    }

    #[tokio::test]
    async fn an_armed_seat_with_no_set_refuses_admission_and_records_it() {
        let rig = Rig::new(EnforcePosture::On);
        assert_eq!(
            rig.admit().await,
            SshAdmission::Refused {
                reason: "no_grant_set".into()
            }
        );
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.reason, "no_grant_set");
        assert_eq!(row.class, "ssh-admission");
        assert_eq!(row.enforcement_point, ADMISSION_POINT);
        assert!(!row.advisory);
        assert_eq!(
            row.peer_device_uuid, DIALER,
            "the dialer is resolved from the TLS-verified connection through \
             the seat's OWN snapshot, never from anything the dialer asserts"
        );
        assert_eq!(
            row.presenting_endpoint_id,
            hex(&endpoint(2)),
            "the mesh.inference_denied pair: claimed name beside verified endpoint"
        );
    }

    #[tokio::test]
    async fn a_peer_the_snapshot_does_not_bind_refuses_peer_not_member() {
        let rig = Rig::new(EnforcePosture::On);
        rig.grant(None);
        let verdict = rig
            .handler
            .admit(
                // An endpoint no cert in the snapshot binds.
                endpoint(9),
                rig.set.clone(),
                SshOpen {
                    target_service: SERVICE.into(),
                },
            )
            .await;
        assert_eq!(
            verdict,
            SshAdmission::Refused {
                reason: "peer_not_member".into()
            },
            "a non-member is denied by its own reason, not as a missing grant"
        );
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.peer_device_uuid, "", "no name resolved to record");
        assert_eq!(row.presenting_endpoint_id, hex(&endpoint(9)));
    }

    #[tokio::test]
    async fn an_audit_posture_admits_and_records_the_denial_as_advisory() {
        let rig = Rig::new(EnforcePosture::Audit);
        assert_eq!(rig.admit().await, SshAdmission::Accepted);
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert!(row.advisory);
    }

    #[tokio::test]
    async fn a_covering_grant_admits_and_records_the_grant_id() {
        let rig = Rig::new(EnforcePosture::On);
        rig.grant(None);
        assert_eq!(rig.admit().await, SshAdmission::Accepted);
        let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
        assert_eq!(row.grant_id, "g-ssh");
        assert_eq!(row.class, "ssh-admission");
        assert_eq!(row.enforcement_point, ADMISSION_POINT);
        assert_eq!(row.peer_device_uuid, DIALER);
        assert!(!row.counted);
    }

    /// **The predicate split.** `admit` asks `verify_against` — it SPENDS.
    /// `retains` asks `covered_against` — it must NOT, or a count-of-1
    /// admission would be swept away by the very next tick, and every tick
    /// after would burn another use.
    #[tokio::test]
    async fn retains_never_spends_the_budget_that_admit_does() {
        let rig = Rig::new(EnforcePosture::On);
        rig.grant(Some(1));

        // Admission spends the single use.
        assert_eq!(rig.admit().await, SshAdmission::Accepted);
        // The budget is now exhausted for any NEW admission...
        assert_eq!(
            rig.admit().await,
            SshAdmission::Refused {
                reason: "budget_exhausted".into()
            }
        );
        // ...but retention is unaffected, however many times it is asked.
        for _ in 0..5 {
            assert!(
                rig.retains(),
                "an exhausted budget is not a withdrawal of authorization; \
                 asking `verify` here would tear down the stream the \
                 count-of-1 grant just admitted"
            );
        }
        assert_eq!(
            rig.audit.kinds(),
            vec!["grant.allowed".to_string(), "grant.denied".to_string()],
            "retention writes NO audit row — a sweep is not an operation, and \
             one row per live conn per tick would drown the chain"
        );
    }

    /// Retention is coverage, so revocation-by-omission ends it. Installing a
    /// newer set that omits the grant flips `retains` to false, which is what
    /// the sweep clause reads.
    #[tokio::test]
    async fn retains_goes_false_when_a_newer_set_omits_the_grant() {
        let rig = Rig::new(EnforcePosture::On);
        rig.grant(None);
        assert!(rig.retains());

        let signed = rig
            .root
            .sign_grant_set(GRANT_SET_PROFILE_V1, 2, now_unix(), None, None, vec![])
            .expect("sign set");
        rig.plane.install_if_greater(
            verify_grant_set(&signed, &rig.root.root_public_sec1(), SEAT).expect("verify set"),
        );
        assert!(
            !rig.retains(),
            "revocation is BY OMISSION; the sweep's clause reads exactly this"
        );
    }

    /// Retention answers per SERVICE, not per peer: `binding_covers` is exact
    /// membership and no wildcard exists, which is why the supervisor records
    /// admitted services rather than asking a peer-wide question.
    #[tokio::test]
    async fn retains_is_scoped_to_the_admitted_service() {
        let rig = Rig::new(EnforcePosture::On);
        rig.grant(None);
        assert!(rig.retains());
        assert!(
            !rig.handler.retains(endpoint(2), &rig.set, "telnet"),
            "a service the binding does not name is not retained"
        );
    }
}
