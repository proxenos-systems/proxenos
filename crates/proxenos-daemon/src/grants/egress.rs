// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The seat's hosted-egress authorizer (gortyn/1.1, ADR 0029) — the daemon
//! half of `proxenos_endpoint::EgressAuthorizer`, and the first of spike gate
//! G1's three enforcement points to have a production caller.
//!
//! The endpoint hands over four plain strings and the requesting sandbox (for
//! the audit row only, `docs/future/0150`) and learns nothing; everything
//! policy-shaped lives here: the endpoint-host derivation, the verdict through
//! the seat's [`GrantPlane`], the ledger spend that rides inside it, the audit
//! row, and what the enforcement posture does with the answer.
//!
//! Structurally the `crate::inference::SupervisorInferenceDialer` mould — a
//! daemon type implementing an endpoint trait over handles the daemon already
//! owns — with one addition the inference seam does not need: **the verdict
//! runs as a `tokio::spawn(...).await`**. See [`GrantEgressAuthorizer::verdict`].

use std::sync::Arc;

use proxenos_audit::{AuditLog, AuditLogExt as _};
use proxenos_endpoint::{EgressAuthorizer, EgressOp, EgressVerdict};
use proxenos_grants::{ClassOperation, DenyReason, Verdict, canonical_endpoint_host};
use proxenos_kernel::{EnforcePosture, GrantPlane};
use proxenos_proto::audit as audit_proto;
use proxenos_types::SandboxId;

/// The `enforcement_point` discriminant for this call site (append-only; the
/// registered set is `proxenos_audit::GRANT_ENFORCEMENT_POINTS`).
pub(crate) const ENFORCEMENT_POINT: &str = "inference_egress";

/// The endpoint host an `inference-egress` binding is matched on — the ONE
/// derivation, deliberately in the same file as the impl and the audit.
///
/// **This triple is the phone composer's contract**, stated verbatim here, in
/// the arming runbook, and in the phase-1 PRD's `inference-egress` row:
///
/// 1. the URL's host only — never the scheme, path, or userinfo;
/// 2. lowercased;
/// 3. **no port, and no brackets on an IPv6 literal** — `[::1]:8080` derives
///    `::1`, and `https://API.Example.com:443/v1` derives `api.example.com`.
///
/// Rule 2's explicit `to_ascii_lowercase` is REDUNDANT today and kept
/// deliberately: `url::Url` already case-normalizes the host of a special
/// scheme, and `normalize_endpoint_url` admits only `http`/`https`. Dropping
/// it would leave a contract this file states resting entirely on a
/// third-party crate's normalization behavior — an invisible dependency on
/// exactly the string whose mismatch is a silent total outage. A splice
/// removing it survives, which is the honest reading: the rule is documented
/// here and enforced upstream.
///
/// A one-character disagreement between what the phone signed and what this
/// returns is a silent, total hosted-inference outage that renders as a
/// perfectly correct grant — which is exactly why `enforce = "audit"` is a
/// REQUIRED pre-arming step rather than an optional one.
///
/// `None` is structurally unreachable: `normalize_endpoint_url` refuses a
/// backend registration whose URL parses without a host, so no stored
/// `endpoint_url` can lack one. Handled anyway, and fail-closed, because
/// "unreachable" is a property of today's registration path rather than of
/// this function.
pub(crate) fn egress_endpoint_host(endpoint_url: &str) -> Option<String> {
    // Preserve the registration contract: the daemon accepts only a full
    // URL here (the compose helper also accepts a bare host for operator
    // convenience), then share the exact host normalization implementation.
    url::Url::parse(endpoint_url).ok()?;
    canonical_endpoint_host(endpoint_url)
}

/// The seat's `inference-egress` enforcement point.
#[derive(Clone)]
pub(crate) struct GrantEgressAuthorizer {
    plane: Arc<GrantPlane>,
    /// The seat's audit chain. Held separately from anything else so the audit
    /// calls read as what they are (the `KernelInferenceHandler` shape).
    audit: Arc<dyn AuditLog>,
}

impl GrantEgressAuthorizer {
    pub(crate) fn new(plane: Arc<GrantPlane>, audit: Arc<dyn AuditLog>) -> Self {
        Self { plane, audit }
    }

    /// Run the verdict where a dropped caller cannot abandon it.
    ///
    /// `proxenos_grants::verify` is **not cancellation-safe past the ledger
    /// await**: the spend commits inside `try_spend`, and hyper drops the axum
    /// handler future the moment a client disconnects. A `verify` awaited
    /// directly on that future can therefore consume a use that no caller ever
    /// observes as an `Allow` — a budget that leaks on every cancelled request.
    ///
    /// `tokio::spawn(...).await` fixes it because dropping a `JoinHandle` does
    /// NOT cancel the task: the atomic step always completes and the row is
    /// always written, whatever happens to the caller. That is why the
    /// operation is rebuilt from OWNED `String`s inside the closure — the
    /// spawned future must be `'static`, and the daemon is where the owned
    /// values already are.
    ///
    /// A panicked task denies [`DenyReason::LedgerUnavailable`], not
    /// `NoMatchingGrant`: a verdict that did not finish computing is a fault,
    /// and reporting a fault as a policy answer would send an operator to fix
    /// a grant that was never consulted.
    ///
    /// The verdict's counted-use report and its audit row stay together in
    /// this task, including the append await (SC-Q04). Both describe the set
    /// the verdict judged, never a live reread after the ledger await.
    async fn verdict(&self, op: OwnedEgressOp, advisory: bool) -> EgressVerdict {
        let authorizer = self.clone();
        let now = now_unix();
        let requester = op.requester;
        match tokio::spawn(async move {
            let (verdict, spent) = authorizer
                .plane
                .verify_with_spend(
                    &ClassOperation::InferenceEgress {
                        provider: &op.provider,
                        endpoint_host: &op.endpoint_host,
                        model: &op.model,
                        request_class: op.request_class.as_deref(),
                    },
                    now,
                )
                .await;
            authorizer
                .record(verdict, spent, advisory, op.requester)
                .await
        })
        .await
        {
            Ok(answered) => answered,
            Err(e) => {
                tracing::error!(
                    target: "grants",
                    error = %e,
                    "the egress verdict task did not complete; denying"
                );
                self.record(
                    Verdict::Deny(DenyReason::LedgerUnavailable),
                    false,
                    advisory,
                    requester,
                )
                .await
            }
        }
    }
}

/// The operation's strings, owned — what crosses into the spawned task.
struct OwnedEgressOp {
    requester: Option<SandboxId>,
    provider: String,
    endpoint_host: String,
    model: String,
    request_class: Option<String>,
}

#[async_trait::async_trait]
impl EgressAuthorizer for GrantEgressAuthorizer {
    async fn authorize_egress(&self, op: &EgressOp) -> EgressVerdict {
        let advisory = self.plane.posture() == EnforcePosture::Audit;
        let Some(endpoint_host) = egress_endpoint_host(&op.endpoint_url) else {
            // Structurally unreachable (see `egress_endpoint_host`); a WARN
            // rather than a silent deny, because reaching it means the
            // registration guard changed, not that a grant is missing.
            tracing::warn!(
                target: "grants",
                endpoint_url = %op.endpoint_url,
                "a registered backend URL yielded no host; denying egress"
            );
            return self
                .record(
                    Verdict::Deny(DenyReason::NoMatchingGrant),
                    false,
                    advisory,
                    op.requester,
                )
                .await;
        };
        self.verdict(
            OwnedEgressOp {
                requester: op.requester,
                provider: op.provider.clone(),
                endpoint_host,
                model: op.model.clone(),
                request_class: op.request_class.clone(),
            },
            advisory,
        )
        .await
    }
}

impl GrantEgressAuthorizer {
    /// Audit the verdict and translate it for the endpoint.
    ///
    /// `append_or_log`, not fail-closed: the verdict has already been computed
    /// and any counted use has already been spent, so refusing on an audit
    /// write failure would deny a request the seat genuinely authorized AND
    /// still have consumed the budget for it. The lost row is logged at ERROR
    /// (the `AuditLogExt` contract), which is the honest handling of a gap the
    /// chain cannot close retroactively.
    ///
    /// Under `audit` posture the verdict is COMPUTED and RECORDED — with
    /// `advisory: true`, so the row can never be read as a refusal that
    /// happened — and the request is allowed regardless. That is the whole
    /// point of the posture: an `endpoint_host` mismatch surfaces as a row
    /// instead of an outage.
    ///
    /// `spent` is the verdict's own answer to "did this consume a counted
    /// use", computed against the set it judged. Re-reading the LIVE set here
    /// — as this once did — misreports a spend whenever a newer set lands
    /// during the ledger await: a replacement that re-uses the grant id
    /// uncounted reads `false` for a use that was consumed (gortyn/4.6 review
    /// F-38, pre-existing on main).
    ///
    /// `requester` is stamped as `actor_sandbox` on both verdict rows
    /// (`docs/future/0150`): the per-sandbox channel is the identity. A
    /// host-loopback request stamps none, the host listener authenticating no
    /// caller BY DESIGN (`docs/future/0021`). User, session and task stay
    /// `None`: no session on this seat drove an inference request.
    async fn record(
        &self,
        verdict: Verdict,
        spent: bool,
        advisory: bool,
        requester: Option<SandboxId>,
    ) -> EgressVerdict {
        match verdict {
            Verdict::Allow { grant_id } => {
                self.audit
                    .append_or_log(proxenos_audit::build_event(
                        audit_proto::GrantAllowedPayload {
                            grant_id,
                            class: proxenos_grants::GrantClass::InferenceEgress
                                .as_str()
                                .to_owned(),
                            enforcement_point: ENFORCEMENT_POINT.to_owned(),
                            counted: spent,
                            advisory,
                            // No mesh peer is involved in this seat's own egress;
                            // the requesting sandbox rides the envelope.
                            peer_device_uuid: String::new(),
                            // gortyn/phase-6's approval fields stay ABSENT:
                            // inference egress never asks a human (decision 7).
                            ..Default::default()
                        },
                        None,
                        None,
                        None,
                        requester,
                    ))
                    .await;
                EgressVerdict::Allow
            }
            Verdict::Deny(reason) => {
                // A stale set denies every request in the class, so the row is
                // rate-limited to one per requester per staleness window. The
                // REFUSAL below is not: suppression is about the chain, never
                // about what the seat serves.
                if reason != DenyReason::GrantSetStale
                    || self.plane.should_audit_stale_denial(
                        proxenos_grants::GrantClass::InferenceEgress,
                        requester,
                        now_unix(),
                    )
                {
                    self.audit
                        .append_or_log(proxenos_audit::build_event(
                            audit_proto::GrantDeniedPayload {
                                reason: reason.as_str().to_owned(),
                                class: proxenos_grants::GrantClass::InferenceEgress
                                    .as_str()
                                    .to_owned(),
                                enforcement_point: ENFORCEMENT_POINT.to_owned(),
                                advisory,
                                peer_device_uuid: String::new(),
                                // No mesh connection is involved in this seat's
                                // own egress.
                                presenting_endpoint_id: String::new(),
                                // No refusal budget on this path: suppression accounting is the
                                // agent tenant's alone, and ABSENT says "not reported" rather
                                // than "none".
                                suppressed: None,
                                // gortyn/phase-6's approval fields stay ABSENT:
                                // inference egress never asks a human (decision 7).
                                ..Default::default()
                            },
                            None,
                            None,
                            None,
                            requester,
                        ))
                        .await;
                }
                if advisory {
                    EgressVerdict::Allow
                } else {
                    EgressVerdict::Deny {
                        reason: reason.as_str().to_owned(),
                    }
                }
            }
        }
    }
}

/// Wall-clock unix seconds — the `grants`/`a2a`/`inference` helper, restated
/// for the same reason they each restate it.
fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message as _;
    use proxenos_audit::{AuditEntry, AuditError, AuditEvent, AuditQuery, ChainVerification};
    use proxenos_grants::binding::{InferenceEgressBindingV1, ProviderScopeV1};
    use proxenos_grants::{Binding, GrantClass, GrantLedger, LedgerError, encode_binding};
    use proxenos_mesh_cert::{
        AuthorizedSet, CertPayload, GRANT_INFERENCE_EGRESS_PROFILE_V1, GRANT_SET_PROFILE_V1,
        GrantRecordPayload, MeshRoot, VerifierPolicy, verify_grant_set,
    };
    use std::sync::{Mutex, RwLock};

    const NOW: u64 = 1_800_000_000;
    const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
    const OTHER: &str = "00000000-0000-4000-8000-00000000bee2";
    const USER: &str = "123e4567-e89b-12d3-a456-426614174000";
    const HOST: &str = "api.anthropic.com";
    const URL: &str = "https://api.anthropic.com/v1";
    const MODEL: &str = "claude-x";
    /// The sandbox whose channel carried [`Rig::ask`]'s request.
    const SANDBOX: SandboxId = SandboxId(uuid::Uuid::from_u128(0x5a_4db0));

    /// An audit log that keeps what it was handed — the `grants::install`
    /// double, restated here for the same reason: the assertion is about the
    /// ROW. A verdict that decides correctly and records the wrong thing is
    /// precisely what these kinds exist to catch, and only the appended event
    /// can see it.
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
            self.sole_as(Some(SANDBOX))
        }

        /// [`Self::sole`] for a row whose `actor_sandbox` is `sandbox`.
        fn sole_as<P: proxenos_audit::AuditPayload + Default>(
            &self,
            sandbox: Option<SandboxId>,
        ) -> P {
            let events = self.0.lock().unwrap();
            let [event] = events.as_slice() else {
                // From the guard we hold: `self.kinds()` would deadlock on this
                // non-reentrant mutex (the `ssh.rs` twin's trap).
                let kinds: Vec<_> = events.iter().map(|e| e.kind.clone()).collect();
                panic!("expected exactly one audit row, got {kinds:?}");
            };
            assert_eq!(event.kind, P::KIND, "wrong kind appended");
            assert!(
                event.actor_user.is_none()
                    && event.actor_session.is_none()
                    && event.actor_task.is_none(),
                "no session on this seat drove the request; attribution is in-payload"
            );
            assert_eq!(
                event.actor_sandbox, sandbox,
                "the channel rule: a verdict row names the sandbox whose channel \
                 carried the request (future/0150)"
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
            unreachable!("the authorizer never verifies the chain")
        }
    }

    /// A counting ledger — the budget arm's witness (see the kernel's twin for
    /// why `MemoryLedger` is not reached for through a dev-dep feature).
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

    /// The ~30 fixture lines DUPLICATED from `proxenos-grants`' rather than
    /// shared, per the repo's duplicate-over-cross-crate-test-deps convention
    /// (`src/inference.rs` does exactly this for `member_payload`).
    struct Rig {
        authorizer: GrantEgressAuthorizer,
        audit: Arc<RecordingAudit>,
        plane: Arc<GrantPlane>,
        root: MeshRoot,
    }

    impl Rig {
        fn new(posture: EnforcePosture, ledger: Arc<dyn GrantLedger>) -> Self {
            let root = MeshRoot::generate();
            let certs: Vec<_> = [SEAT, OTHER]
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
                        not_after_unix: NOW + 86_400,
                        capability_pubkey: vec![],
                        transport_key_kind: 0,
                        not_before_unix: NOW - 86_400,
                        key_provenance: 0,
                        issuer_key_sec1: vec![],
                        user_id: String::new(),
                    })
                    .expect("mint cert")
                })
                .collect();
            let authorized = AuthorizedSet::from_snapshot(
                &root.sign_snapshot(1, &certs, &[]).expect("sign snapshot"),
                &root.root_public_sec1(),
                NOW,
                VerifierPolicy::AllowDevSoftware,
            )
            .expect("snapshot");
            let plane = Arc::new(GrantPlane::new(
                ledger,
                Arc::new(RwLock::new(authorized)),
                endpoint(1),
                Some(proxenos_types::UserId(USER.parse().expect("fixture uuid"))),
                proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
                posture,
            ));
            let audit = Arc::new(RecordingAudit::default());
            Self {
                authorizer: GrantEgressAuthorizer::new(plane.clone(), audit.clone()),
                audit,
                plane,
                root,
            }
        }

        /// Install one `inference-egress` grant covering anthropic @ HOST for
        /// MODEL, any request class.
        fn grant(&self, use_count: Option<u32>) {
            self.grant_issued_at(use_count, now_unix());
        }

        /// The same grant, in a set the authority composed at `issued_at` —
        /// the handle for aging the SET without touching the grant's own
        /// validity window, which is what makes a `grant_set_stale` denial
        /// reachable rather than a `grant_expired` one.
        fn grant_issued_at(&self, use_count: Option<u32>, issued_at: u64) {
            self.grant_set(1, use_count, issued_at);
        }

        /// [`Self::grant_issued_at`], in a set of sequence `seq` — the handle
        /// for replacing the set while a verdict is in flight.
        fn grant_set(&self, seq: u64, use_count: Option<u32>, issued_at: u64) {
            let binding = encode_binding(&Binding::InferenceEgressV1(InferenceEgressBindingV1 {
                provider_scopes: vec![ProviderScopeV1 {
                    provider: "anthropic".into(),
                    any_endpoint_host: false,
                    endpoint_host: HOST.into(),
                    any_model: false,
                    models: vec![MODEL.into()],
                }],
                any_request_class: true,
                request_classes: vec![],
            }))
            .expect("fixture binding");
            let record = self
                .root
                .mint_grant_record(
                    GRANT_INFERENCE_EGRESS_PROFILE_V1,
                    GrantRecordPayload {
                        format_version: GRANT_INFERENCE_EGRESS_PROFILE_V1.format_version(),
                        grant_id: "g-egress".to_owned(),
                        subject_user: USER.into(),
                        seat_device_uuid: SEAT.into(),
                        class: GrantClass::InferenceEgress.discriminant(),
                        binding,
                        // The REAL clock: the authorizer reads wall time (no
                        // clock seam on this path by design), so a fixed-NOW
                        // window would read as `grant_expired` forever.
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
                    seq,
                    issued_at,
                    None,
                    None,
                    vec![record],
                )
                .expect("sign set");
            self.plane.install_if_greater(
                verify_grant_set(&signed, &self.root.root_public_sec1(), SEAT).expect("verify set"),
            );
        }

        async fn ask(&self) -> EgressVerdict {
            self.ask_as(Some(SANDBOX)).await
        }

        async fn ask_as(&self, requester: Option<SandboxId>) -> EgressVerdict {
            self.authorizer
                .authorize_egress(&EgressOp {
                    requester,
                    provider: "anthropic".into(),
                    endpoint_url: URL.into(),
                    model: MODEL.into(),
                    request_class: Some("frontier".into()),
                })
                .await
        }
    }

    /// The phone composer's contract, stated as a table. A disagreement here is
    /// a silent total hosted outage that renders as a perfectly correct grant,
    /// so each rule is asserted rather than described.
    #[test]
    fn egress_endpoint_host_is_lowercase_portless_and_unbracketed() {
        for (url, want) in [
            ("https://api.anthropic.com/v1", "api.anthropic.com"),
            // Scheme, path, port and case all dropped.
            ("https://API.Example.com:443/v1/messages", "api.example.com"),
            ("http://localhost:8645/v1", "localhost"),
            // Userinfo never reaches the host.
            ("https://user:pw@api.example.com/v1", "api.example.com"),
            // IPv6: the brackets are URL syntax, not part of the host a phone
            // composer would type.
            ("http://[::1]:8080/v1", "::1"),
            ("http://[2001:DB8::1]/v1", "2001:db8::1"),
            ("http://127.0.0.1:1234/v1", "127.0.0.1"),
        ] {
            assert_eq!(
                egress_endpoint_host(url).as_deref(),
                Some(want),
                "deriving from {url}"
            );
        }
        // Not a URL at all: `None`, which the caller denies fail-closed.
        assert_eq!(egress_endpoint_host("api.anthropic.com"), None);
    }

    #[tokio::test]
    async fn an_armed_seat_with_no_set_denies_and_records_a_non_advisory_row() {
        let rig = Rig::new(EnforcePosture::On, Arc::new(BudgetLedger::default()));
        assert_eq!(
            rig.ask().await,
            EgressVerdict::Deny {
                reason: "no_grant_set".into()
            }
        );
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.reason, "no_grant_set");
        assert_eq!(row.class, "inference-egress");
        assert_eq!(row.enforcement_point, ENFORCEMENT_POINT);
        assert!(!row.advisory, "an `on` seat's denial is not advisory");
        // The host listener has no caller authentication BY DESIGN, and no
        // mesh connection is involved in this seat's own egress.
        assert_eq!(row.peer_device_uuid, "");
        assert_eq!(row.presenting_endpoint_id, "");
    }

    #[tokio::test]
    async fn an_audit_posture_records_the_denial_and_serves_anyway() {
        // The whole point of the posture, and the reason the runbook makes it
        // a REQUIRED pre-arming step: an `endpoint_host` mismatch surfaces as
        // a row instead of a total hosted outage.
        let rig = Rig::new(EnforcePosture::Audit, Arc::new(BudgetLedger::default()));
        assert_eq!(
            rig.ask().await,
            EgressVerdict::Allow,
            "an audit posture computes the verdict and serves regardless"
        );
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.reason, "no_grant_set");
        assert!(
            row.advisory,
            "an advisory record must never read as a refusal that happened"
        );
    }

    /// The other half of the channel rule: a host-loopback request names no
    /// sandbox, because the host listener authenticates no caller BY DESIGN
    /// (future/0021). Both verdict kinds, so neither row can borrow a sandbox
    /// the request never had.
    #[tokio::test]
    async fn a_host_loopback_verdict_row_names_no_sandbox() {
        let denied = Rig::new(EnforcePosture::On, Arc::new(BudgetLedger::default()));
        denied.ask_as(None).await;
        let _: audit_proto::GrantDeniedPayload = denied.audit.sole_as(None);

        let allowed = Rig::new(EnforcePosture::On, Arc::new(BudgetLedger::default()));
        allowed.grant(None);
        allowed.ask_as(None).await;
        let _: audit_proto::GrantAllowedPayload = allowed.audit.sole_as(None);
    }

    #[tokio::test]
    async fn a_covering_grant_allows_and_records_the_grant_id_and_counted_flag() {
        let rig = Rig::new(EnforcePosture::On, Arc::new(BudgetLedger::default()));
        rig.grant(None);
        assert_eq!(rig.ask().await, EgressVerdict::Allow);
        let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
        assert_eq!(row.grant_id, "g-egress");
        assert_eq!(row.class, "inference-egress");
        assert_eq!(row.enforcement_point, ENFORCEMENT_POINT);
        assert!(
            !row.counted,
            "an uncounted grant authorizes without consuming — the chain must say so"
        );
        assert!(!row.advisory);
    }

    #[tokio::test]
    async fn a_counted_grant_records_counted_and_burns_one_use_per_attempt() {
        // The failover hazard, pinned: `verify` spends inside itself, so a
        // chain that walks two hosted candidates spends TWICE for one client
        // request. PRD-consistent and documented in the arming runbook — sized
        // against ATTEMPTS, never against client requests.
        let rig = Rig::new(EnforcePosture::On, Arc::new(BudgetLedger::default()));
        rig.grant(Some(1));
        assert_eq!(rig.ask().await, EgressVerdict::Allow);
        assert_eq!(
            rig.ask().await,
            EgressVerdict::Deny {
                reason: "budget_exhausted".into()
            },
            "the second ATTEMPT finds the budget spent"
        );
        assert_eq!(
            rig.audit.kinds(),
            vec!["grant.allowed".to_string(), "grant.denied".to_string()],
            "one row per authorization decision, not per client request"
        );
        let events = rig.audit.0.lock().unwrap();
        let allowed =
            audit_proto::GrantAllowedPayload::decode(events[0].payload.as_slice()).unwrap();
        assert!(
            allowed.counted,
            "a spend must be visible AS a spend, or `you have N left` is unanswerable"
        );
    }

    /// A ledger that parks every spend until released — the window in which
    /// a newer grant set can land between a verdict and its row.
    #[derive(Default)]
    struct HeldLedger {
        entered: tokio::sync::Notify,
        release: tokio::sync::Notify,
        spent: std::sync::atomic::AtomicUsize,
    }

    #[async_trait::async_trait]
    impl GrantLedger for HeldLedger {
        async fn try_spend(&self, _: &str, _: u32, _: u64, _: u64) -> Result<bool, LedgerError> {
            self.entered.notify_one();
            self.release.notified().await;
            self.spent.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(true)
        }
    }

    /// SC-Q04: the caller may disappear during a committed spend. The row
    /// must outlive it along with the verdict, rather than await a dead caller.
    #[tokio::test]
    async fn a_cancelled_egress_caller_keeps_the_completed_spends_row() {
        let ledger = Arc::new(HeldLedger::default());
        let rig = Arc::new(Rig::new(EnforcePosture::On, ledger.clone()));
        rig.grant(Some(1));
        let owners = Arc::strong_count(&rig.plane);
        let asking = rig.clone();
        let caller = tokio::spawn(async move { asking.ask().await });
        tokio::time::timeout(std::time::Duration::from_secs(5), ledger.entered.notified())
            .await
            .expect("the verdict reaches its spend");
        assert_eq!(Arc::strong_count(&rig.plane), owners + 1);
        caller.abort();
        assert!(caller.await.unwrap_err().is_cancelled());
        ledger.release.notify_one();
        // Wait for the detached work to finish, not merely for an audit
        // callback to start. This also fails promptly if no row is written.
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while Arc::strong_count(&rig.plane) != owners {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the detached verdict and row complete");
        assert_eq!(ledger.spent.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(rig.audit.kinds(), vec!["grant.allowed"]);
        let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
        assert_eq!(row.grant_id, "g-egress");
        assert_eq!(row.enforcement_point, ENFORCEMENT_POINT);
        assert!(row.counted);
        assert!(!row.advisory);
    }

    /// **gortyn/4.6 review F-38** (pre-existing on main). `counted` is the
    /// VERDICT's spend, from the set it judged. A newer set landing during the
    /// ledger await that re-uses the grant id UNCOUNTED must not turn a
    /// consumed use into `counted: false` — the live-set re-read this replaced
    /// did exactly that (the kernel's
    /// `counted_verdict_keeps_spend_metadata_across_replacement_during_ledger_await`,
    /// ported to the egress point).
    #[tokio::test]
    async fn a_counted_egress_stays_counted_when_a_newer_set_lands_mid_spend() {
        let ledger = Arc::new(HeldLedger::default());
        let rig = Rig::new(EnforcePosture::On, ledger.clone());
        rig.grant(Some(1));
        let replace = async {
            ledger.entered.notified().await;
            // The same grant id, now uncounted.
            rig.grant_set(2, None, now_unix());
            ledger.release.notify_one();
        };
        let (verdict, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(rig.ask(), replace)
        })
        .await
        .expect("the held spend is released");
        assert_eq!(verdict, EgressVerdict::Allow);
        let row: audit_proto::GrantAllowedPayload = rig.audit.sole();
        assert!(
            row.counted,
            "the use was spent under the counted record; a replacement set \
             installed during the ledger await must not rewrite that"
        );
    }

    #[tokio::test]
    async fn a_host_that_does_not_match_the_binding_denies() {
        // The `endpoint_host` equality match — the one string an operator
        // types on the phone and the daemon derives independently.
        let rig = Rig::new(EnforcePosture::On, Arc::new(BudgetLedger::default()));
        rig.grant(None);
        let verdict = rig
            .authorizer
            .authorize_egress(&EgressOp {
                requester: Some(SANDBOX),
                provider: "anthropic".into(),
                endpoint_url: "https://api.anthropic.com.evil.example/v1".into(),
                model: MODEL.into(),
                request_class: Some("frontier".into()),
            })
            .await;
        assert_eq!(
            verdict,
            EgressVerdict::Deny {
                reason: "no_matching_grant".into()
            }
        );
    }

    /// Every spending `GrantPlane` entry, as a call site spells it: `verify`
    /// and its three twins (`_with_spend(` covers the spend-reporting pair),
    /// and gortyn/phase-6's two (the approval entry's standing-first
    /// classification and its spend-last call), which the scan missed until
    /// the code-complete security review's S4.
    const SPENDING_CALLS: &[&str] = &[
        ".verify(",
        ".verify_against(",
        "_with_spend(",
        ".self_seat_verify(",
        ".self_seat_spend(",
    ];

    /// `src` with every comment and every string and char literal blanked to
    /// spaces, newlines kept, so names and brackets are matched on code alone
    /// (a comment that says "never inside a `select!`" is not a combinator).
    fn code_only(src: &str) -> String {
        fn ident(b: u8) -> bool {
            b.is_ascii_alphanumeric() || b == b'_'
        }
        let b = src.as_bytes();
        let mut out = b.to_vec();
        let blank = |out: &mut Vec<u8>, from: usize, to: usize| {
            for c in &mut out[from..to.min(b.len())] {
                if *c != b'\n' {
                    *c = b' ';
                }
            }
        };
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'/' if b.get(i + 1) == Some(&b'/') => {
                    let end = b[i..]
                        .iter()
                        .position(|&c| c == b'\n')
                        .map_or(b.len(), |p| i + p);
                    blank(&mut out, i, end);
                    i = end;
                }
                b'/' if b.get(i + 1) == Some(&b'*') => {
                    let (mut depth, mut j) = (1, i + 2);
                    while j < b.len() && depth > 0 {
                        if b[j..].starts_with(b"/*") {
                            depth += 1;
                            j += 2;
                        } else if b[j..].starts_with(b"*/") {
                            depth -= 1;
                            j += 2;
                        } else {
                            j += 1;
                        }
                    }
                    blank(&mut out, i, j);
                    i = j;
                }
                b'"' => {
                    // A raw string is `r`, then N `#`, then the quote; its end
                    // is the quote followed by N `#`, with no escapes inside.
                    let hashes = b[..i].iter().rev().take_while(|&&c| c == b'#').count();
                    let r = i.checked_sub(hashes + 1);
                    let raw = r.is_some_and(|r| {
                        b[r] == b'r'
                            && (r == 0
                                || !ident(b[r - 1])
                                || (b[r - 1] == b'b' && (r == 1 || !ident(b[r - 2]))))
                    });
                    let mut j = i + 1;
                    if raw {
                        let close: Vec<u8> = std::iter::once(b'"')
                            .chain(std::iter::repeat_n(b'#', hashes))
                            .collect();
                        while j < b.len() && !b[j..].starts_with(&close) {
                            j += 1;
                        }
                        j += close.len();
                    } else {
                        while j < b.len() && b[j] != b'"' {
                            j += if b[j] == b'\\' { 2 } else { 1 };
                        }
                        j += 1;
                    }
                    blank(&mut out, i, j);
                    i = j;
                }
                b'\'' => {
                    // A char literal (`'x'`, `'"'`, `'{'`, `'\n'`, `'…'`), or
                    // else a lifetime or a label, which stays code.
                    let end = if b.get(i + 1) == Some(&b'\\') {
                        b.get(i + 3..)
                            .and_then(|rest| rest.iter().position(|&c| c == b'\''))
                            .map(|p| i + 3 + p)
                    } else {
                        let width = src[i + 1..].chars().next().map_or(0, char::len_utf8);
                        (b.get(i + 1 + width) == Some(&b'\'')).then_some(i + 1 + width)
                    };
                    match end {
                        Some(end) => {
                            blank(&mut out, i, end + 1);
                            i = end + 1;
                        }
                        None => i += 1,
                    }
                }
                _ => i += 1,
            }
        }
        String::from_utf8(out).expect("only whole literals and comments were blanked")
    }

    /// Every line range, 0-based and inclusive, that a cancelling combinator's
    /// arguments span in `code`: the brackets after a `select!`, and the
    /// parentheses of a `timeout(`.
    fn combinator_spans(code: &str) -> Vec<(usize, usize)> {
        let b = code.as_bytes();
        let line_of = |at: usize| b[..at].iter().filter(|&&c| c == b'\n').count();
        let close = |open: usize| -> usize {
            let (o, c) = match b[open] {
                b'{' => (b'{', b'}'),
                b'[' => (b'[', b']'),
                _ => (b'(', b')'),
            };
            let mut depth = 0usize;
            for (j, &x) in b.iter().enumerate().skip(open) {
                if x == o {
                    depth += 1;
                } else if x == c {
                    depth -= 1;
                    if depth == 0 {
                        return j;
                    }
                }
            }
            b.len() - 1
        };
        let mut spans = Vec::new();
        for (at, _) in code.match_indices("select!") {
            let open = b[at + "select!".len()..]
                .iter()
                .position(|c| !c.is_ascii_whitespace())
                .map(|p| at + "select!".len() + p);
            if let Some(open) = open.filter(|&o| matches!(b[o], b'{' | b'(' | b'[')) {
                spans.push((line_of(at), line_of(close(open))));
            }
        }
        for (at, needle) in code.match_indices("timeout(") {
            spans.push((line_of(at), line_of(close(at + needle.len() - 1))));
        }
        spans
    }

    /// Every file under `dir`, for the scans below. A `target` directory is a
    /// build's, not source (a fuzz crate has its own).
    fn files_under(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("read source dir") {
                let path = entry.expect("dir entry").path();
                if !path.is_dir() {
                    out.push(path);
                } else if path.file_name().is_none_or(|name| name != "target") {
                    walk(&path, out);
                }
            }
        }
        let mut files = Vec::new();
        walk(dir, &mut files);
        files
    }

    /// The mesh door's consumer is fixed at `serve_target`. Its sibling that
    /// takes a chosen consumer is `pub` for the endpoint crate's integration
    /// tests, and a daemon caller could fire this seat's gate on a peer's
    /// request, name a sandbox on its row and relabel `credential.resolved`
    /// (future/0150), with every behaviour test green. So the source is the
    /// assertion: outside the endpoint crate, no file under `crates/` names it
    /// at all, in any form. Raw bytes rather than `code_only`, so a comment, an
    /// `include!`d file or a re-export in another crate cannot hide one. The
    /// needle is split so this file does not name it either.
    #[test]
    fn nothing_outside_the_endpoint_names_the_consumer_choosing_serve_door() {
        let needle = concat!("serve_target", "_as").as_bytes();
        let crates = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
        let endpoint = crates.join("proxenos-endpoint");
        let files = files_under(crates);
        assert!(
            files
                .iter()
                .any(|path| path.ends_with("proxenos-daemon/src/inference.rs"))
                && include_str!("../inference.rs").contains("match serve_target("),
            "the mesh door's own call was not read"
        );
        let offenders: Vec<_> = files
            .iter()
            .filter(|path| !path.starts_with(&endpoint))
            .filter(|path| {
                std::fs::read(path)
                    .expect("read source")
                    .windows(needle.len())
                    .any(|window| window == needle)
            })
            .collect();
        assert!(
            offenders.is_empty(),
            "names the test-only door: {offenders:?}"
        );
    }

    /// A STRUCTURAL tripwire, not a behavioral one: a grant verdict is not
    /// cancellation-safe past the ledger await — `proxenos_grants::verify`
    /// commits a spend inside `try_spend` — so no daemon call site may run a
    /// spending entry inside a `timeout(`/`select!` that can abandon it. A
    /// behavioral test cannot see this — the defect only fires under a client
    /// disconnect racing a spend — so the source itself is the assertion.
    ///
    /// A call is an offender when it sits INSIDE a combinator's arguments,
    /// however far below the combinator (the shape the ask's own withdrawable
    /// reads use), or has one within the three lines above it (the wrapped
    /// call rustfmt breaks). Comments and literals are blanked first. The
    /// needles are `SPENDING_CALLS`, and every async `GrantPlane` method (each
    /// awaits the ledger) must match one, so a new spending entry cannot slip
    /// past the scan as phase 6's two did (the security review's S4). Splice:
    /// wrapping the ask's standing-first classification in a withdrawal
    /// `select!` turns this red.
    #[test]
    fn no_daemon_call_site_wraps_a_verdict_in_a_cancelling_combinator() {
        let plane = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../proxenos-kernel/src/grant_plane.rs"
        ))
        .expect("read the grant plane");
        let entries: Vec<&str> = plane
            .lines()
            .filter_map(|l| l.trim_start().strip_prefix("pub async fn "))
            .filter_map(|l| l.split(['(', '<']).next())
            .collect();
        assert!(
            entries.contains(&"self_seat_spend"),
            "the grant plane's async entries were not read: {entries:?}"
        );
        let unscanned: Vec<&&str> = entries
            .iter()
            .filter(|name| {
                let call = format!(".{name}(");
                !SPENDING_CALLS.iter().any(|needle| call.contains(needle))
            })
            .collect();
        assert!(
            unscanned.is_empty(),
            "async GrantPlane entries the scan does not look for: {unscanned:?}. Each \
             awaits the ledger, so each is a spending entry: add it to SPENDING_CALLS."
        );

        let src = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        let files: Vec<_> = files_under(src)
            .into_iter()
            .filter(|path| path.extension().is_some_and(|e| e == "rs"))
            .collect();
        assert!(!files.is_empty(), "scanned zero daemon sources");
        let (mut calls, mut offenders) = (std::collections::BTreeMap::new(), Vec::new());
        for path in &files {
            let code = code_only(&std::fs::read_to_string(path).expect("read source"));
            let spans = combinator_spans(&code);
            let lines: Vec<&str> = code.lines().collect();
            // `/`-separated on every host, so the table below reads the same.
            let file = path
                .strip_prefix(src)
                .expect("a daemon source")
                .to_string_lossy()
                .replace('\\', "/");
            for (n, line) in lines.iter().enumerate() {
                if !SPENDING_CALLS.iter().any(|needle| line.contains(needle)) {
                    continue;
                }
                *calls.entry(file.clone()).or_insert(0) += 1;
                let wrapped = spans.iter().any(|&(from, to)| (from..=to).contains(&n))
                    || lines[n.saturating_sub(3)..=n]
                        .iter()
                        .any(|l| l.contains("timeout(") || l.contains("select!"));
                if wrapped {
                    offenders.push(format!("{}:{}", path.display(), n + 1));
                }
            }
        }
        // The needles still find every call site, file by file, so a lexer
        // slip that empties one file goes red (the fix diff's light pass, D1:
        // a floor of nine on the total passed with all of `ask.rs` blanked).
        // Fourteen lines at the security review: the nine production
        // grant-plane calls (`ask.rs`'s four; `signing.rs`'s three, the
        // entry's classification and the verdict task's two; `egress.rs`'s
        // and `ssh.rs`'s one each), `ask.rs`'s factor check
        // (`public_key.verify(`, a needle match that is no grant-plane call),
        // and four in tests. A new call site changes this table on purpose:
        // gortyn/6.1's live-touch driver added two (`FactorPublicKey::verify`
        // on the touch's signature and on its control), needle matches that
        // are no grant-plane call.
        let expected: std::collections::BTreeMap<String, usize> = [
            ("agent/tests.rs", 1),
            ("approval/live_touch_tests.rs", 2),
            ("approval/runner_tests.rs", 2),
            ("grants/egress.rs", 1),
            ("grants/signing.rs", 3),
            ("grants/signing/ask.rs", 5),
            ("mesh_agent/tests.rs", 1),
            ("ssh.rs", 1),
        ]
        .into_iter()
        .map(|(file, n)| (file.to_owned(), n))
        .collect();
        assert_eq!(
            calls, expected,
            "the spending calls the scan found, file by file"
        );
        assert!(
            offenders.is_empty(),
            "a grant verdict is wrapped in a cancelling combinator at {offenders:?}. \
             `proxenos_grants::verify` commits its ledger spend inside `try_spend`; \
             abandoning that future consumes a use no caller observes. Run the \
             verdict as `tokio::spawn(...).await` instead (see \
             `GrantEgressAuthorizer::verdict`), and never inside a `select!` arm."
        );
    }

    /// The scanner's own table: what `code_only` blanks and what
    /// `combinator_spans` sees, so a lexer slip cannot quietly empty the
    /// tripwire above.
    #[test]
    fn the_combinator_scan_reads_code_not_comments_or_literals() {
        let src = "let a = '\"'; // select! {\nlet b = \"timeout( .verify(\";\n\
                   let c = r#\"select! \"# ;\nlet d: &'static str = x;\n\
                   tokio::select! {\n    biased;\n    () = w.cancelled() => {}\n    \
                   v = plane.self_seat_verify(s) => v,\n}\n\
                   timeout(d,\n    plane.verify(op),\n).await;\n";
        let code = code_only(src);
        assert_eq!(code.lines().count(), src.lines().count(), "newlines kept");
        let lines: Vec<&str> = code.lines().collect();
        assert!(!lines[0].contains("select!"), "a comment: {:?}", lines[0]);
        assert!(!lines[1].contains(".verify("), "a string: {:?}", lines[1]);
        assert!(
            !lines[2].contains("select!"),
            "a raw string: {:?}",
            lines[2]
        );
        assert!(lines[3].contains("&'static str = x"), "a lifetime is code");
        assert_eq!(combinator_spans(&code), vec![(4, 8), (9, 11)]);
    }

    /// A stale set denies EVERY request in the class, so its row is written
    /// once per staleness window — but the REFUSAL is every time. Suppression
    /// is about the chain, never about what the seat serves.
    #[tokio::test]
    async fn a_stale_set_refuses_every_request_and_records_the_denial_once() {
        let rig = Rig::new(EnforcePosture::On, Arc::new(BudgetLedger::default()));
        rig.grant_issued_at(
            None,
            now_unix() - proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS - 1,
        );

        for _ in 0..4 {
            assert_eq!(
                rig.ask().await,
                EgressVerdict::Deny {
                    reason: "grant_set_stale".into()
                },
                "every request is refused, however many rows were written"
            );
        }
        assert_eq!(
            rig.audit.kinds(),
            vec!["grant.denied".to_owned()],
            "one row per requester per window — a busy seat must not bury the rest \
             of the chain under a fact its first occurrence already states"
        );
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.reason, "grant_set_stale");
    }

    /// The arm no grant reaches: a URL with no host denies fail-closed, and
    /// its row still names the requester.
    #[tokio::test]
    async fn a_host_less_url_denial_names_the_sandbox() {
        let rig = Rig::new(EnforcePosture::On, Arc::new(BudgetLedger::default()));
        let verdict = rig
            .authorizer
            .authorize_egress(&EgressOp {
                requester: Some(SANDBOX),
                provider: "anthropic".into(),
                endpoint_url: "api.anthropic.com".into(),
                model: MODEL.into(),
                request_class: Some("frontier".into()),
            })
            .await;
        assert_eq!(
            verdict,
            EgressVerdict::Deny {
                reason: "no_matching_grant".into()
            }
        );
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.reason, "no_matching_grant");
    }

    /// A ledger whose spend panics, so the spawned verdict task dies.
    struct PanickingLedger;

    #[async_trait::async_trait]
    impl GrantLedger for PanickingLedger {
        async fn try_spend(&self, _: &str, _: u32, _: u64, _: u64) -> Result<bool, LedgerError> {
            panic!("the ledger's spend panics");
        }
    }

    /// The task's own arm is gone with it, so the fallback row carries the
    /// requester from outside the task.
    #[tokio::test]
    async fn a_panicked_verdict_task_denies_and_names_the_sandbox() {
        let rig = Rig::new(EnforcePosture::On, Arc::new(PanickingLedger));
        rig.grant(Some(1));
        assert_eq!(
            rig.ask().await,
            EgressVerdict::Deny {
                reason: "ledger_unavailable".into()
            }
        );
        let row: audit_proto::GrantDeniedPayload = rig.audit.sole();
        assert_eq!(row.reason, "ledger_unavailable");
    }

    /// The row names its requester (future/0150), so the window is per
    /// requester: one shared row would name whichever sandbox drew it first
    /// and show the others as never refused.
    #[tokio::test]
    async fn a_stale_set_records_one_row_per_requesting_sandbox() {
        let rig = Rig::new(EnforcePosture::On, Arc::new(BudgetLedger::default()));
        rig.grant_issued_at(
            None,
            now_unix() - proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS - 1,
        );
        let other = SandboxId(uuid::Uuid::from_u128(0x0_7be2));

        for requester in [Some(SANDBOX), Some(SANDBOX), Some(other), None, None] {
            assert_eq!(
                rig.ask_as(requester).await,
                EgressVerdict::Deny {
                    reason: "grant_set_stale".into()
                },
                "every request is refused, however many rows were written"
            );
        }
        let actors: Vec<_> = rig
            .audit
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.actor_sandbox)
            .collect();
        assert_eq!(actors, vec![Some(SANDBOX), Some(other), None]);
    }

    /// The suppression is keyed on the reason: a denial that names a specific
    /// grant or caller is worth a row every time.
    #[tokio::test]
    async fn a_non_stale_denial_is_never_suppressed() {
        let rig = Rig::new(EnforcePosture::On, Arc::new(BudgetLedger::default()));
        for _ in 0..3 {
            assert_eq!(
                rig.ask().await,
                EgressVerdict::Deny {
                    reason: "no_grant_set".into()
                }
            );
        }
        assert_eq!(
            rig.audit.kinds().len(),
            3,
            "only `grant_set_stale` is rate-limited"
        );
    }
}
