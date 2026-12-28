// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The carrier check (coordinator-roles part 1, I1): a seat serves a request,
//! or makes an independent send on a connection it serves, only for a peer the
//! installed set admits at that moment.
//!
//! Registration asks once and the sweep asks every tick. Between an install,
//! or a certificate's lapse, and the sweep's close, a live connection can
//! still deliver a request. [`CarrierGate`] asks the same question
//! ([`membership_close`]) at that request, under the lock the install writes
//! through, so the two are ordered: an admission is made before the install,
//! or it judges the installed set.
//!
//! **The compiler holds this crate's serving loops to it.** The supervisor
//! wraps each configured handler at start ([`Served`]) and a loop gets it as a
//! [`Gated`]. The raw handler is private to this module, and every method that
//! runs one for a peer consumes an [`Admission`], which only the gate makes.
//! The claim stops at this crate: whoever built the handler still holds it.
//! What is not fresh service needs no admission and has its own narrow method
//! (`retains`, `retains_key`, `stream_closed`, `ended`). The sends that reach
//! no handler (a ping, a pong, a notify, a refusal of a malformed request) and a
//! coordination request take a [`SendAdmission`]. That claim is smaller: the
//! functions that ask for one are held to it, and the stream itself is not
//! wrapped.
//!
//! **A refusal answers nothing and closes nothing.** The caller drops that
//! request and goes on accepting, because closing is the sweep's: a certificate
//! renewed before the next tick keeps its connection, and a loop that had ended
//! would leave it open with nobody serving it. The first refusal on a
//! connection is one WARN, and the next are silent until the peer is admitted
//! again: the peer chooses how many requests it sends, and behind a poisoned
//! lock the sweep may not end them.
//! A keryx connection carries one exchange, so there a refusal ends it, with the
//! close that a finished exchange has.
//!
//! What an admission does not do: withdraw work admitted under the set before.
//! That work may finish, or have effects, until the connection closes. Two
//! sends ask nothing here: an accepted agent stream's progress frame, which
//! belongs to its admitted open, and a request on a stoa, inference, ssh or
//! ssh-agent connection this seat dialed, which rests on that connection's
//! registration and the sweep. The coordinator client's connection is never
//! registered, and that client's own gate asks at each request
//! (`crate::coordinator`).

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use proxenos_ipc::MeshId;
use proxenos_mesh_cert::{AuthorizedSet, CapabilityEnvelope};
use zeroize::Zeroizing;

use crate::inference::{InfHeader, InferenceHandler, InferenceOutcome, RequestBody};
use crate::keryx::{Heard, KeryxHandler, State};
use crate::presence::{GoneReason, Input};
use crate::ssh::{SshAdmission, SshHandler, SshOpen, SshStreamClosed};
use crate::ssh_agent::{
    AgentKeySink, AgentOpen, AgentOpenVerdict, AgentOutcome, AgentSession, AgentStreamEnd,
    SshAgentHandler,
};
use crate::stoa::{StoaHandler, StoaRequest, StoaResponse};
use crate::supervisor::{hex, membership_close, now_unix};

/// One request's admission: the peer, and the set the check itself read.
/// Neither `Clone` nor constructible outside this module, so it serves one
/// request and is never a session's licence.
pub(crate) struct Admission {
    peer: MeshId,
    set: AuthorizedSet,
}

impl Admission {
    /// The set this admission was judged against.
    pub(crate) fn set(&self) -> &AuthorizedSet {
        &self.set
    }
}

/// The admission of one send that reaches no handler.
pub(crate) struct SendAdmission(());

impl SendAdmission {
    /// Agora's named exemption: its coordinator keeps its own membership, slot
    /// and entitlement checks, and the seat's rule adds nothing to them.
    pub(crate) fn agora_exempt() -> Self {
        Self(())
    }
}

/// The capability key of a peer whose proof was judged good, as the set that judged it
/// has it. Only [`Gated::judge`] makes one, so what needs it comes after a judgement.
pub(crate) struct ProvedKey(Vec<u8>);

/// The check, bound to the one peer a connection authenticated. One per
/// connection: its clones share the memory that keeps the log to one line.
#[derive(Clone)]
pub(crate) struct CarrierGate {
    authorized: Arc<RwLock<AuthorizedSet>>,
    peer: MeshId,
    /// The last answer was a refusal, so the next one is not logged.
    refusing: Arc<AtomicBool>,
}

impl CarrierGate {
    /// `peer` is the connection's TLS-verified peer, never a claim.
    pub(crate) fn new(peer: MeshId, authorized: Arc<RwLock<AuthorizedSet>>) -> Self {
        Self {
            authorized,
            peer,
            refusing: Arc::default(),
        }
    }

    /// Admit one request, with the set it is to be judged against.
    pub(crate) fn admit(&self, action: &'static str) -> Option<Admission> {
        self.judge(action, |set| Admission {
            peer: self.peer,
            set: set.clone(),
        })
    }

    /// Admit one send that reaches no handler.
    pub(crate) fn admit_send(&self, action: &'static str) -> Option<SendAdmission> {
        self.judge(action, |_| SendAdmission(()))
    }

    /// Admit one send to a peer that proved `key`, or the use of what it said, if that is
    /// still its key: a member that got a new one has proved nothing with it yet.
    pub(crate) fn admit_send_to(
        &self,
        action: &'static str,
        key: &ProvedKey,
    ) -> Option<SendAdmission> {
        self.judge(action, |set| {
            let same = set.capability_pubkey_of(&self.peer) == Some(key.0.as_slice());
            same.then_some(SendAdmission(()))
        })
        .flatten()
    }

    /// The one place a carrier is refused. The admission is made under the
    /// read guard that judged it. A poisoned lock refuses: an install may have
    /// died half way through its write.
    fn judge<T>(
        &self,
        action: &'static str,
        admitted: impl FnOnce(&AuthorizedSet) -> T,
    ) -> Option<T> {
        let set = self.authorized.read();
        let why = match &set {
            Ok(set) => match membership_close(set, &self.peer, now_unix()) {
                None => {
                    self.refusing.store(false, Ordering::Relaxed);
                    return Some(admitted(set));
                }
                Some(Input::Keyless { end }) => GoneReason::Keyless { end }.to_string(),
                Some(_) => GoneReason::Revoked.to_string(),
            },
            Err(_) => "installed_set_poisoned".to_owned(),
        };
        // Marked under the guard that judged it: a renewal's install cannot
        // land in between and leave the next run of refusals without its line.
        let first = !self.refusing.swap(true, Ordering::Relaxed);
        drop(set);
        if first {
            tracing::warn!(
                target: "mesh",
                peer = %hex(&self.peer),
                action,
                reason = %why,
                "carrier refused; nothing answered, and no further line on this connection until \
                 its peer is admitted again"
            );
        }
        None
    }
}

/// A configured handler, as the supervisor holds it from start on.
pub(crate) struct Served<H: ?Sized>(Arc<H>);

impl<H: ?Sized> Clone for Served<H> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<H: ?Sized> Served<H> {
    pub(crate) fn new(handler: Arc<H>) -> Self {
        Self(handler)
    }

    /// The handler as one connection's serving loop gets it.
    pub(crate) fn behind(&self, gate: CarrierGate) -> Gated<H> {
        Gated {
            handler: self.0.clone(),
            gate,
        }
    }
}

impl Served<dyn SshHandler> {
    /// The sweep's question ([`SshHandler::retains`]).
    pub(crate) fn retains(
        &self,
        peer: MeshId,
        set: &AuthorizedSet,
        target_service: &str,
        now: u64,
    ) -> bool {
        self.0.retains(peer, set, target_service, now)
    }
}

impl Served<dyn KeryxHandler> {
    /// The grant of this seat's own proof ([`KeryxHandler::grant`]).
    pub(crate) fn keryx_grant(&self) -> Vec<u8> {
        self.0.grant()
    }
}

impl Served<dyn SshAgentHandler> {
    /// The sweep's question ([`SshAgentHandler::retains_key`]).
    pub(crate) fn retains_key(
        &self,
        peer: MeshId,
        set: &AuthorizedSet,
        key_fp: &str,
        now: u64,
    ) -> bool {
        self.0.retains_key(peer, set, key_fp, now)
    }
}

/// A handler a serving loop can run only with an [`Admission`].
pub(crate) struct Gated<H: ?Sized> {
    handler: Arc<H>,
    gate: CarrierGate,
}

impl<H: ?Sized> Clone for Gated<H> {
    fn clone(&self) -> Self {
        Self {
            handler: self.handler.clone(),
            gate: self.gate.clone(),
        }
    }
}

impl<H: ?Sized> Gated<H> {
    pub(crate) fn gate(&self) -> &CarrierGate {
        &self.gate
    }
}

impl Gated<dyn StoaHandler> {
    pub(crate) async fn handle(&self, by: Admission, request: StoaRequest) -> StoaResponse {
        self.handler.handle(by.peer, by.set, request).await
    }
}

impl Gated<dyn KeryxHandler> {
    /// Judge the peer's proof; the reason if it is refused.
    pub(crate) async fn judge(
        &self,
        by: Admission,
        envelope: CapabilityEnvelope,
    ) -> Result<ProvedKey, &'static str> {
        let key = by.set.capability_pubkey_of(&by.peer).unwrap_or_default();
        let key = ProvedKey(key.to_vec());
        self.handler.judge(by.peer, by.set, envelope).await?;
        Ok(key)
    }

    pub(crate) async fn state(&self, by: Admission) -> State {
        self.handler.state(by.peer, by.set).await
    }

    /// The connection's peer.
    pub(crate) fn peer(&self) -> MeshId {
        self.gate.peer
    }

    /// When the peer is to be asked again: this seat's own plan, so it needs no
    /// admission.
    pub(crate) fn ask_again(&self, after: Duration) {
        self.handler.ask_again(self.gate.peer, after);
    }

    /// This seat's own plan, as the next three are.
    pub(crate) fn handed_over(&self, payload_sha256: [u8; 32]) {
        self.handler.handed_over(payload_sha256);
    }

    pub(crate) fn takes_sets(&self) -> bool {
        self.handler.takes_sets()
    }

    /// The caller has asked [`CarrierGate::admit_send_to`], and the installing task asks
    /// for the membership once more.
    pub(crate) fn take_set(&self, set: crate::keryx::HandedSet) {
        self.handler.take_set(set);
    }

    pub(crate) fn set_to_give(&self) -> Option<crate::keryx::SetToGive> {
        self.handler.set_to_give()
    }

    /// The record of a gift. The caller has asked [`CarrierGate::admit_send_to`], and asks
    /// again for the gift itself.
    pub(crate) async fn giving_set(&self, seq: u64, payload_sha256: [u8; 32]) {
        let peer = self.gate.peer;
        self.handler.giving_set(peer, seq, payload_sha256).await;
    }

    /// The grant of this seat's own proof: about no peer, so it needs no admission.
    pub(crate) fn grant(&self) -> Vec<u8> {
        self.handler.grant()
    }

    /// A report of what the peer said. The caller has asked
    /// [`CarrierGate::admit_send_to`].
    pub(crate) async fn heard(&self, key: &ProvedKey, heard: Heard) {
        self.handler.heard(self.gate.peer, &key.0, heard).await;
    }
}

impl Gated<dyn InferenceHandler> {
    /// Judge a request by its header; its reason, if it is refused.
    pub(crate) async fn admit(&self, by: Admission, header: &InfHeader) -> Result<(), String> {
        self.handler.admit(by.peer, by.set, header).await
    }

    /// Have a refusal of this crate's own audited.
    pub(crate) async fn refused(&self, by: Admission, header: &InfHeader, reason: &'static str) {
        self.handler.refused(by.peer, header, reason).await;
    }

    pub(crate) async fn serve(
        &self,
        by: Admission,
        header: InfHeader,
        body: RequestBody,
    ) -> InferenceOutcome {
        self.handler.serve(by.peer, by.set, header, body).await
    }
}

impl Gated<dyn SshHandler> {
    pub(crate) async fn admit_stream(&self, by: Admission, open: SshOpen) -> SshAdmission {
        self.handler.admit(by.peer, by.set, open).await
    }

    /// A question about a stream already admitted, so it needs no admission.
    pub(crate) async fn destination_confirmed(
        &self,
        destination: SocketAddr,
        ours: SocketAddr,
    ) -> bool {
        self.handler
            .destination_confirmed(self.gate.peer, destination, ours)
            .await
    }

    /// A report about a stream already admitted, so it needs no admission.
    pub(crate) fn stream_closed(&self, info: SshStreamClosed) {
        self.handler.stream_closed(self.gate.peer, info);
    }
}

impl Gated<dyn SshAgentHandler> {
    pub(crate) async fn open(
        &self,
        by: Admission,
        open: AgentOpen,
    ) -> Result<GatedSession, String> {
        match self.handler.open(by.peer, by.set, open).await {
            AgentOpenVerdict::Accepted(session) => Ok(GatedSession(session)),
            AgentOpenVerdict::Refused { reason } => Err(reason),
        }
    }
}

/// An accepted agent stream's session: each request needs its own
/// [`Admission`], because the stream can outlive the set it opened under.
pub(crate) struct GatedSession(Box<dyn AgentSession>);

impl GatedSession {
    pub(crate) async fn request(
        &mut self,
        by: Admission,
        message: Zeroizing<Vec<u8>>,
        keys: &dyn AgentKeySink,
    ) -> AgentOutcome {
        self.0.request(by.peer, by.set, message, keys).await
    }

    pub(crate) async fn ended(self, end: AgentStreamEnd, requests: u64) {
        self.0.ended(end, requests).await;
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::sync::Mutex;

    use proxenos_mesh_cert::{CapabilityKey, CertPayload, MeshRoot, VerifierPolicy};
    use tracing::field::{Field, Visit};

    use super::*;

    /// A subscriber that keeps every WARN, whoever wrote it: its `action` and
    /// `reason`, which only the gate's own lines have. Another's are empty.
    #[derive(Clone, Default)]
    pub(crate) struct Warns(Arc<Mutex<Vec<(String, String)>>>, Arc<Mutex<Vec<String>>>);

    impl Warns {
        pub(crate) fn logged(&self) -> Vec<(String, String)> {
            self.0.lock().unwrap().clone()
        }

        /// The text of every event, at any level.
        pub(crate) fn said(&self) -> Vec<String> {
            self.1.lock().unwrap().clone()
        }
    }

    #[derive(Default)]
    struct Fields {
        action: String,
        reason: String,
        message: String,
    }

    impl Visit for Fields {
        fn record_str(&mut self, field: &Field, value: &str) {
            if field.name() == "action" {
                self.action = value.to_owned();
            }
        }
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            match field.name() {
                "reason" => self.reason = format!("{value:?}"),
                "message" => self.message = format!("{value:?}"),
                _ => {}
            }
        }
    }

    impl tracing::Subscriber for Warns {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let mut fields = Fields::default();
            event.record(&mut fields);
            self.1.lock().unwrap().push(fields.message);
            if *event.metadata().level() == tracing::Level::WARN {
                self.0.lock().unwrap().push((fields.action, fields.reason));
            }
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// The device the one member of [`keyed_set`] is bound to.
    pub(crate) const DEVICE_UUID: &str = "00000000-0000-4000-8000-0000000000b1";

    /// A set whose one member is `peer`, keyed.
    pub(crate) fn keyed_set(peer: MeshId) -> AuthorizedSet {
        let root = MeshRoot::generate();
        let cert = root
            .mint(CertPayload {
                endpoint_id: peer.to_vec(),
                device_uuid: DEVICE_UUID.to_string(),
                user_id: "u".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                not_after_unix: now_unix() + 30 * 86_400,
                capability_pubkey: CapabilityKey::generate().public_bytes().to_vec(),
                ..Default::default()
            })
            .expect("mint");
        AuthorizedSet::from_snapshot(
            &root.sign_snapshot(1, &[cert], &[]).expect("sign"),
            &root.root_public_sec1(),
            now_unix(),
            VerifierPolicy::AllowDevSoftware,
        )
        .expect("a fresh snapshot verifies")
    }

    /// The gate for a serving-loop test. An EMPTY set says the test is about
    /// the stream and not about who carries it, so the check is given one that
    /// admits `peer`; any other set is the one it judges.
    pub(crate) fn gate(peer: MeshId, authorized: Arc<RwLock<AuthorizedSet>>) -> CarrierGate {
        if authorized.read().expect("the test's own set").is_empty() {
            return CarrierGate::new(peer, Arc::new(RwLock::new(keyed_set(peer))));
        }
        CarrierGate::new(peer, authorized)
    }

    /// A session a test opened by hand.
    pub(crate) fn session(session: Box<dyn AgentSession>) -> GatedSession {
        GatedSession(session)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proxenos_mesh_cert::{CapabilityKey, CertPayload, MeshRoot, VerifierPolicy};

    use super::testing::Warns;
    use super::*;

    const PEER: MeshId = [1u8; 32];
    const BYSTANDER: MeshId = [2u8; 32];

    /// What an installed set says of [`PEER`].
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Standing {
        Keyed,
        Keyless,
        Lapsed,
        Absent,
    }

    fn set_with(epoch: u64, peer: Standing) -> AuthorizedSet {
        let root = MeshRoot::generate();
        let now = now_unix();
        let cert = |id: MeshId, device: &str, standing: Standing| {
            root.mint(CertPayload {
                endpoint_id: id.to_vec(),
                device_uuid: device.to_string(),
                user_id: "u".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                not_after_unix: match standing {
                    Standing::Lapsed => now - 60,
                    _ => now + 30 * 86_400,
                },
                capability_pubkey: match standing {
                    Standing::Keyless => vec![],
                    _ => CapabilityKey::generate().public_bytes().to_vec(),
                },
                ..Default::default()
            })
            .expect("mint")
        };
        let mut certs = vec![cert(
            BYSTANDER,
            "00000000-0000-4000-8000-0000000000b2",
            Standing::Keyed,
        )];
        if peer != Standing::Absent {
            certs.push(cert(PEER, testing::DEVICE_UUID, peer));
        }
        AuthorizedSet::from_snapshot(
            &root.sign_snapshot(epoch, &certs, &[]).expect("sign"),
            &root.root_public_sec1(),
            // Verified while the lapsed certificate was still good.
            now - 3600,
            VerifierPolicy::AllowDevSoftware,
        )
        .expect("the snapshot verifies")
    }

    /// The whole decision, for a request and for a send: who is admitted, with
    /// which set, and the one WARN the two refusals leave.
    #[test]
    fn the_carrier_check_table() {
        let poisoned = Arc::new(RwLock::new(set_with(7, Standing::Keyed)));
        let held = poisoned.clone();
        let _ = std::thread::spawn(move || {
            let _guard = held.write().unwrap();
            panic!("an install that dies in its write");
        })
        .join();
        assert!(poisoned.is_poisoned());

        let set = |standing| Arc::new(RwLock::new(set_with(7, standing)));
        let rows = [
            ("a keyed member", set(Standing::Keyed), None),
            (
                "a keyless member",
                set(Standing::Keyless),
                Some("keyless(peer)"),
            ),
            ("a lapsed member", set(Standing::Lapsed), Some("revoked")),
            ("not a member", set(Standing::Absent), Some("revoked")),
            ("no set installed", Arc::default(), Some("revoked")),
            ("a poisoned lock", poisoned, Some("installed_set_poisoned")),
        ];
        for (row, authorized, refused) in rows {
            let gate = CarrierGate::new(PEER, authorized);
            let logged = Warns::default();
            let (request, send) = tracing::subscriber::with_default(logged.clone(), || {
                (gate.admit("a request"), gate.admit_send("a send"))
            });
            assert_eq!(request.is_some(), refused.is_none(), "{row}");
            assert_eq!(send.is_some(), refused.is_none(), "{row}");
            if let Some(by) = request {
                assert_eq!((by.peer, by.set().epoch()), (PEER, 7), "{row}");
            }
            let warned: Vec<(String, String)> = refused
                .map(|reason| ("a request".into(), reason.into()))
                .into_iter()
                .collect();
            assert_eq!(logged.logged(), warned, "{row}");
        }
    }

    /// The log a refused peer can drive: one line for a run of refusals,
    /// whichever clone of its connection's gate answers, and one more only
    /// after it has been admitted again.
    #[test]
    fn a_run_of_refusals_leaves_one_warn() {
        let authorized = Arc::new(RwLock::new(set_with(7, Standing::Lapsed)));
        let gate = CarrierGate::new(PEER, authorized.clone());
        let logged = Warns::default();
        tracing::subscriber::with_default(logged.clone(), || {
            for action in ["first", "second", "third"] {
                assert!(gate.clone().admit(action).is_none());
                assert!(gate.clone().admit_send(action).is_none());
            }
            *authorized.write().unwrap() = set_with(8, Standing::Keyed);
            assert!(gate.clone().admit_send("renewed").is_some());
            *authorized.write().unwrap() = set_with(9, Standing::Keyless);
            assert!(gate.admit("dropped").is_none());
            assert!(gate.admit("dropped again").is_none());
        });
        let line = |action: &str, reason: &str| (action.to_owned(), reason.to_owned());
        assert_eq!(
            logged.logged(),
            [line("first", "revoked"), line("dropped", "keyless(peer)")]
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// One gate across any run of installs: each admission follows the set
        /// installed last and carries that set, whatever came before it.
        #[test]
        fn each_admission_follows_the_last_install(
            standings in prop::collection::vec(
                prop_oneof![
                    Just(Standing::Keyed),
                    Just(Standing::Keyless),
                    Just(Standing::Lapsed),
                    Just(Standing::Absent),
                ],
                1..6,
            ),
        ) {
            let authorized = Arc::new(RwLock::new(AuthorizedSet::default()));
            let gate = CarrierGate::new(PEER, authorized.clone());
            for (epoch, standing) in (1u64..).zip(standings) {
                *authorized.write().unwrap() = set_with(epoch, standing);
                let keyed = standing == Standing::Keyed;
                let admitted = gate.admit("a request").map(|by| by.set().epoch());
                prop_assert_eq!(admitted, keyed.then_some(epoch));
                prop_assert_eq!(gate.admit_send("a send").is_some(), keyed);
            }
        }
    }
}
