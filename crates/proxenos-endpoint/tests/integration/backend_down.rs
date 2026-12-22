// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! future/0194: a model whose backend is KNOWN but DOWN answers `503` +
//! `Retry-After`, never `404`; a model that is gone (never registered, removed,
//! disabled, no longer served) or that would be refused while up still answers
//! `404`. Local and mesh (the fleet view's down set), both flavors.

use std::collections::HashMap;
use std::sync::Arc;

use prost::Message;
use proxenos_audit::AuditQuery;
use proxenos_endpoint::{Attribution, EndpointState, serve_connections};
use proxenos_pools::{
    BackendInstanceId, BackendKind, FleetView, PoolFilter, PoolRegistry, Residency,
    SovereigntyClass,
};
use proxenos_routing::{AliasTarget, CapabilityClass, PolicyPreset};
use tokio_util::sync::CancellationToken;

use crate::common::Harness;
use crate::common::failing_pools::FailingListPools;

const MODEL: &str = "qwen3.8-flash-next-vllm";
const PEER: &str = "6f1c2a9e-0d4b-4c1a-9f2e-3b7d5a8c1e42";

struct Served {
    base: String,
    shutdown: CancellationToken,
    handle: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Served {
    async fn new(state: EndpointState) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        let handle = tokio::spawn(serve_connections(
            listener,
            Attribution::HostLoopback,
            state,
            shutdown.clone(),
        ));
        Self {
            base: format!("http://{addr}"),
            shutdown,
            handle,
        }
    }

    /// POST `model` on the Anthropic (`/v1/messages`) or OpenAI
    /// (`/v1/chat/completions`) door; returns status, `Retry-After`, body.
    async fn ask(&self, anthropic: bool, model: &str) -> (u16, Option<String>, serde_json::Value) {
        let path = if anthropic {
            "/v1/messages"
        } else {
            "/v1/chat/completions"
        };
        let resp = reqwest::Client::new()
            .post(format!("{}{path}", self.base))
            .json(&serde_json::json!({"model": model, "messages": []}))
            .send()
            .await
            .unwrap();
        let status = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .map(|v| v.to_str().unwrap().to_string());
        (status, retry_after, resp.json().await.unwrap())
    }

    async fn stop(self) {
        self.shutdown.cancel();
        self.handle.await.unwrap().unwrap();
    }
}

fn message(anthropic: bool, body: &serde_json::Value) -> String {
    if anthropic {
        assert_eq!(body["type"], "error", "Anthropic-shaped: {body}");
    } else {
        assert!(body["error"].is_object(), "OpenAI-shaped: {body}");
    }
    body["error"]["message"].as_str().unwrap().to_string()
}

/// A loopback URL nothing listens on — the probe that marks a backend down is
/// written directly, so nothing ever dials it.
const NOWHERE: &str = "http://127.0.0.1:9/v1";

async fn mark_down(h: &Harness, b: &BackendInstanceId) {
    h.pools
        .record_backend_probe(b, false, None, None)
        .await
        .unwrap();
}

async fn outcomes(h: &Harness) -> Vec<String> {
    h.audit
        .query(AuditQuery::default())
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.event_kind == "route.decided")
        .map(|e| {
            proxenos_proto::audit::RouteDecidedPayload::decode(e.payload.as_slice())
                .unwrap()
                .outcome
        })
        .collect()
}

// --- local -------------------------------------------------------------------

#[tokio::test]
async fn a_local_backend_restarting_answers_503_with_retry_after_in_both_flavors() {
    let h = Harness::new().await;
    let b = h
        .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
        .await;
    mark_down(&h, &b).await;
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    for anthropic in [true, false] {
        let (status, retry_after, body) = s.ask(anthropic, MODEL).await;
        assert_eq!(status, 503, "{body}");
        assert_eq!(retry_after.as_deref(), Some("60"));
        let msg = message(anthropic, &body);
        assert_eq!(
            msg,
            format!(
                "model `{MODEL}` is served by a backend on this seat that is not answering \
                 its probe right now (restarting, stopped, or refusing its credential); \
                 retry shortly"
            )
        );
        assert!(!msg.contains("127.0.0.1"), "no endpoint_url in the message");
    }
    // The audit is unchanged: the engine's answer really is unresolved.
    assert_eq!(outcomes(&h).await, ["unresolved", "unresolved"]);
    // Pre-forward: the in-flight counter was never entered.
    assert_eq!(h.router_state.in_flight(&b), 0);
    s.stop().await;
}

/// owed release-readiness/t13/28: a refusal records the outage it warned
/// about, a retry adds nothing, and the first request after the backend
/// answers again forgets it, so the next outage warns. Which refusals warn is
/// `down_warned`'s own table; this pins that dispatch feeds it.
#[tokio::test]
async fn a_warned_outage_is_forgotten_once_the_backend_answers() {
    let h = Harness::new().await;
    let b = h
        .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
        .await;
    let state = h.state(PolicyPreset::PreferCheapest);
    let warned = state.down_warned.clone();
    let holds = || format!("{warned:?}").matches(&b.to_string()).count();
    let s = Served::new(state).await;
    for _outage in 0..2 {
        mark_down(&h, &b).await;
        for _retry in 0..2 {
            assert_eq!(s.ask(true, MODEL).await.0, 503);
            assert_eq!(holds(), 1, "one pair for the outage");
        }
        h.pools
            .record_backend_probe(&b, true, None, None)
            .await
            .unwrap();
        assert_eq!(s.ask(true, "no-such-model").await.0, 404);
        assert_eq!(holds(), 0, "the backend answers again");
    }
    s.stop().await;
}

#[tokio::test]
async fn a_never_registered_model_still_answers_404_without_retry_after() {
    let h = Harness::new().await;
    let b = h
        .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
        .await;
    mark_down(&h, &b).await;
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    let (status, retry_after, body) = s.ask(true, "never-registered").await;
    assert_eq!(status, 404, "{body}");
    assert_eq!(retry_after, None);
    assert_eq!(
        message(true, &body),
        "model `never-registered` is not a known alias or model"
    );
    s.stop().await;
}

#[tokio::test]
async fn a_removed_backends_model_answers_404() {
    let h = Harness::new().await;
    let b = h
        .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
        .await;
    mark_down(&h, &b).await;
    h.pools.remove_backend(&b, h.actor).await.unwrap();
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    let (status, retry_after, _) = s.ask(true, MODEL).await;
    assert_eq!((status, retry_after), (404, None));
    s.stop().await;
}

#[tokio::test]
async fn a_disabled_pool_on_a_down_backend_answers_404() {
    let h = Harness::new().await;
    let b = h
        .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
        .await;
    let pool = h.pools.list_pools(false).await.unwrap()[0].id;
    h.pools
        .set_pool_enablement(&pool, false, h.actor)
        .await
        .unwrap();
    mark_down(&h, &b).await;
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    let (status, retry_after, _) = s.ask(true, MODEL).await;
    assert_eq!((status, retry_after), (404, None));
    s.stop().await;
}

#[tokio::test]
async fn a_down_pool_the_flavor_gate_would_refuse_answers_404() {
    // An OpenAI-only engine never serves `/v1/messages`, up or down.
    let h = Harness::new().await;
    let b = h
        .register_backend(NOWHERE, BackendKind::OpenAiCompatible, MODEL, (0.0, 0.0))
        .await;
    mark_down(&h, &b).await;
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    let (status, retry_after, _) = s.ask(true, MODEL).await;
    assert_eq!((status, retry_after), (404, None));
    let (status, retry_after, _) = s.ask(false, MODEL).await;
    assert_eq!((status, retry_after.as_deref()), (503, Some("60")));
    s.stop().await;
}

#[tokio::test]
async fn a_down_hosted_pool_answers_404_even_through_an_allow_hosted_alias() {
    // A hosted backend reads Unreachable on a credential failure too (a
    // revoked key), which a retry never clears — so it is never "restarting".
    let h = Harness::new().await;
    let b = h
        .register_backend_custom(
            NOWHERE,
            BackendKind::OpenAi,
            MODEL,
            (1.0, 1.0),
            Residency::Resident,
            4,
            SovereigntyClass::HostedTrusted,
            None,
        )
        .await;
    mark_down(&h, &b).await;
    h.set_model_alias_with_hosted("hosted-ok", MODEL, true)
        .await;
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    let (status, retry_after, _) = s.ask(false, MODEL).await;
    assert_eq!((status, retry_after), (404, None));
    let (status, retry_after, _) = s.ask(false, "hosted-ok").await;
    assert_eq!((status, retry_after), (404, None));
    s.stop().await;
}

#[tokio::test]
async fn an_alias_to_a_down_model_answers_503_and_audits_no_eligible() {
    let h = Harness::new().await;
    let b = h
        .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
        .await;
    mark_down(&h, &b).await;
    h.set_model_alias("hermes-main", MODEL).await;
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    let (status, retry_after, body) = s.ask(true, "hermes-main").await;
    assert_eq!(
        (status, retry_after.as_deref()),
        (503, Some("60")),
        "{body}"
    );
    assert!(message(true, &body).starts_with("model `hermes-main` is served by a backend"));
    assert_eq!(outcomes(&h).await, ["no_eligible"]);
    s.stop().await;
}

#[tokio::test]
async fn a_down_model_that_still_resolves_through_a_gated_pool_answers_503() {
    // MODEL resolves (a hosted pool for it is routable but gated), so the
    // outcome is NoEligible — its servable local pool is the one that is down.
    let h = Harness::new().await;
    let local = h
        .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
        .await;
    h.register_backend_custom(
        "http://127.0.0.1:10/v1",
        BackendKind::OpenAi,
        MODEL,
        (1.0, 1.0),
        Residency::Resident,
        4,
        SovereigntyClass::HostedTrusted,
        None,
    )
    .await;
    mark_down(&h, &local).await;
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    let (status, retry_after, body) = s.ask(false, MODEL).await;
    assert_eq!(
        (status, retry_after.as_deref()),
        (503, Some("60")),
        "{body}"
    );
    assert_eq!(outcomes(&h).await, ["no_eligible"]);
    s.stop().await;
}

// --- mesh --------------------------------------------------------------------

/// A serving peer: its own registry, projected the way its stoa reply does —
/// every Local backend's view, only routable pools.
struct Peer {
    h: Harness,
    backend: BackendInstanceId,
    device_uuid: &'static str,
}

impl Peer {
    async fn new() -> Self {
        Self::new_as(PEER).await
    }

    async fn new_as(device_uuid: &'static str) -> Self {
        let h = Harness::new().await;
        let backend = h
            .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
            .await;
        Self {
            h,
            backend,
            device_uuid,
        }
    }

    async fn pull_into(&self, fleet: &FleetView) {
        self.pull_into_as(fleet, None).await;
    }

    /// [`Self::pull_into`], optionally claiming `as_id` for the backend — a
    /// cloned `state.db`'s id collision.
    async fn pull_into_as(&self, fleet: &FleetView, as_id: Option<BackendInstanceId>) {
        let mut views: Vec<_> = self
            .h
            .pools
            .list_backends()
            .await
            .unwrap()
            .into_iter()
            .filter_map(|b| b.cross_node_view())
            .collect();
        let mut pools = self
            .h
            .pools
            .list_routable_pools(PoolFilter::default())
            .await
            .unwrap();
        if let Some(id) = as_id {
            views.iter_mut().for_each(|v| v.id = id);
            pools.iter_mut().for_each(|p| p.backend_instance = id);
        }
        fleet.ingest(
            self.device_uuid,
            views,
            pools,
            Some(5),
            time::OffsetDateTime::now_utc(),
        );
    }
}

const POLL: std::time::Duration = std::time::Duration::from_secs(30);

#[tokio::test]
async fn a_peer_backend_restarting_answers_503_naming_the_peer_in_both_flavors() {
    let peer = Peer::new().await;
    let fleet = Arc::new(FleetView::new(POLL));
    peer.pull_into(&fleet).await;
    mark_down(&peer.h, &peer.backend).await;
    peer.pull_into(&fleet).await;

    let h = Harness::new().await;
    let s = Served::new(h.state_with_fleet(PolicyPreset::PreferCheapest, fleet)).await;
    let node = proxenos_types::NodeId::local();
    for anthropic in [true, false] {
        let (status, retry_after, body) = s.ask(anthropic, MODEL).await;
        assert_eq!(status, 503, "{body}");
        assert_eq!(retry_after.as_deref(), Some("60"));
        assert_eq!(
            message(anthropic, &body),
            format!(
                "model `{MODEL}` is served by mesh peer {node} (6f1c2a9e), whose backend is \
                 not answering its probe right now (restarting, stopped, or refusing its \
                 credential); retry shortly"
            )
        );
    }
    assert_eq!(outcomes(&h).await, ["unresolved", "unresolved"]);
    s.stop().await;
}

#[tokio::test]
async fn a_peer_backend_that_no_longer_serves_the_model_answers_404() {
    // probe_unserved on a reachable probe: the view reads Reachable, the pool
    // is gone — a deliberate removal, not a restart.
    let peer = Peer::new().await;
    let fleet = Arc::new(FleetView::new(POLL));
    peer.pull_into(&fleet).await;
    mark_down(&peer.h, &peer.backend).await;
    peer.pull_into(&fleet).await;
    let pool = peer.h.pools.list_pools(true).await.unwrap()[0].id;
    peer.h
        .pools
        .record_backend_probe(&peer.backend, true, None, None)
        .await
        .unwrap();
    peer.h.pools.remove_pool(&pool).await.unwrap();
    peer.pull_into(&fleet).await;

    let h = Harness::new().await;
    let s = Served::new(h.state_with_fleet(PolicyPreset::PreferCheapest, fleet)).await;
    let (status, retry_after, _) = s.ask(true, MODEL).await;
    assert_eq!((status, retry_after), (404, None));
    s.stop().await;
}

#[tokio::test]
async fn a_peer_backend_removed_while_down_answers_404() {
    let peer = Peer::new().await;
    let fleet = Arc::new(FleetView::new(POLL));
    peer.pull_into(&fleet).await;
    mark_down(&peer.h, &peer.backend).await;
    peer.pull_into(&fleet).await;
    peer.h
        .pools
        .remove_backend(&peer.backend, peer.h.actor)
        .await
        .unwrap();
    peer.pull_into(&fleet).await;

    let h = Harness::new().await;
    let s = Served::new(h.state_with_fleet(PolicyPreset::PreferCheapest, fleet)).await;
    let (status, retry_after, _) = s.ask(true, MODEL).await;
    assert_eq!((status, retry_after), (404, None));
    s.stop().await;
}

#[tokio::test]
async fn a_down_backend_on_an_absent_peer_answers_the_peer_unreachable_503() {
    let peer = Peer::new().await;
    let fleet = Arc::new(FleetView::new(POLL));
    peer.pull_into(&fleet).await;
    mark_down(&peer.h, &peer.backend).await;
    peer.pull_into(&fleet).await;
    fleet.sync_presence(&HashMap::new());

    let h = Harness::new().await;
    let s = Served::new(h.state_with_fleet(PolicyPreset::PreferCheapest, fleet)).await;
    let node = proxenos_types::NodeId::local();
    let (status, retry_after, body) = s.ask(true, MODEL).await;
    assert_eq!((status, retry_after), (503, None), "{body}");
    assert_eq!(
        message(true, &body),
        format!(
            "model `{MODEL}` is served only by mesh peer {node} (6f1c2a9e), unreachable right \
             now (asleep or offline); retry once it reconnects"
        )
    );
    s.stop().await;
}

/// owed release-readiness/t13/28, for the peers: a refusal over a down backend
/// on a present peer, and on an absent one, each records the pair it warned
/// about, and a retry adds nothing.
#[tokio::test]
async fn a_peers_down_backend_is_recorded_once_whether_the_peer_is_present_or_absent() {
    for present in [true, false] {
        let peer = Peer::new().await;
        let fleet = Arc::new(FleetView::new(POLL));
        peer.pull_into(&fleet).await;
        mark_down(&peer.h, &peer.backend).await;
        peer.pull_into(&fleet).await;
        if !present {
            fleet.sync_presence(&HashMap::new());
        }

        let h = Harness::new().await;
        let state = h.state_with_fleet(PolicyPreset::PreferCheapest, fleet);
        let warned = state.down_warned.clone();
        let holds = || {
            format!("{warned:?}")
                .matches(&peer.backend.to_string())
                .count()
        };
        let s = Served::new(state).await;
        assert_eq!(holds(), 0, "present={present}: nothing refused yet");
        for _retry in 0..2 {
            let (status, retry_after, body) = s.ask(true, MODEL).await;
            // Only the present peer's refusal carries `Retry-After`.
            assert_eq!(status, 503, "present={present}: {body}");
            assert_eq!(retry_after.is_some(), present, "{body}");
            assert_eq!(holds(), 1, "present={present}: one pair for the outage");
        }
        s.stop().await;
    }
}

#[tokio::test]
async fn a_down_peer_view_the_merge_refuses_answers_404() {
    // A peer view whose backend id collides with a LOCAL backend (a cloned
    // state.db) is refused by the merge: its model is 404 while up, so it
    // must stay 404 while down.
    let h = Harness::new().await;
    let local = h
        .register_backend(NOWHERE, BackendKind::Vllm, "other-model", (0.0, 0.0))
        .await;
    let peer = Peer::new().await;
    let fleet = Arc::new(FleetView::new(POLL));
    peer.pull_into_as(&fleet, Some(local)).await;
    let s = Served::new(h.state_with_fleet(PolicyPreset::PreferCheapest, fleet.clone())).await;
    let (status, retry_after, _) = s.ask(true, MODEL).await;
    assert_eq!((status, retry_after), (404, None), "refused while up");
    mark_down(&peer.h, &peer.backend).await;
    peer.pull_into_as(&fleet, Some(local)).await;
    assert_eq!(
        fleet
            .down_backends_for(MODEL, time::OffsetDateTime::now_utc())
            .len(),
        1,
        "the down set holds it; the merge is what refuses it"
    );
    let (status, retry_after, _) = s.ask(true, MODEL).await;
    assert_eq!(
        (status, retry_after),
        (404, None),
        "and so refused while down"
    );
    s.stop().await;
}

#[tokio::test]
async fn a_local_restart_beside_an_asleep_peer_answers_the_local_503() {
    // The model is served here (down) and by a peer that is asleep: the peer's
    // routable pool near-misses PeerUnreachable, but the restart is local and
    // clears in seconds — the local backend-down 503, not "served only by".
    let h = Harness::new().await;
    let local = h
        .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
        .await;
    mark_down(&h, &local).await;
    let peer = Peer::new().await;
    let fleet = Arc::new(FleetView::new(POLL));
    peer.pull_into(&fleet).await;
    fleet.sync_presence(&HashMap::new());
    let s = Served::new(h.state_with_fleet(PolicyPreset::PreferCheapest, fleet)).await;
    let (status, retry_after, body) = s.ask(true, MODEL).await;
    assert_eq!(
        (status, retry_after.as_deref()),
        (503, Some("60")),
        "{body}"
    );
    assert!(
        message(true, &body).starts_with(&format!(
            "model `{MODEL}` is served by a backend on this seat"
        )),
        "{body}"
    );
    assert_eq!(outcomes(&h).await, ["no_eligible"]);
    s.stop().await;
}

#[tokio::test]
async fn an_asleep_peer_alone_still_answers_the_peer_unreachable_503() {
    // The status quo the fix above must keep: nothing is down here, so the
    // peer-unreachable 503 stands, without Retry-After.
    let h = Harness::new().await;
    let peer = Peer::new().await;
    let fleet = Arc::new(FleetView::new(POLL));
    peer.pull_into(&fleet).await;
    fleet.sync_presence(&HashMap::new());
    let s = Served::new(h.state_with_fleet(PolicyPreset::PreferCheapest, fleet)).await;
    let (status, retry_after, body) = s.ask(true, MODEL).await;
    assert_eq!((status, retry_after), (503, None), "{body}");
    assert!(
        message(true, &body).contains("is served only by mesh peer"),
        "{body}"
    );
    s.stop().await;
}

#[tokio::test]
async fn an_asleep_peers_503_is_not_replaced_by_another_asleep_peers() {
    // The model resolves through peer A's routable pool (A asleep: the
    // peer-unreachable 503 naming A). Peer B's backend went down before B fell
    // asleep too, so the down set holds B, absent. Only a LOCAL restart
    // replaces the 503 the engine explained, so B's never does.
    const PEER_B: &str = "b20d7c55-3e1a-4f6b-8c9d-0a1b2c3d4e5f";
    let a = Peer::new().await;
    let b = Peer::new_as(PEER_B).await;
    let fleet = Arc::new(FleetView::new(POLL));
    a.pull_into(&fleet).await;
    b.pull_into(&fleet).await;
    mark_down(&b.h, &b.backend).await;
    b.pull_into(&fleet).await;
    fleet.sync_presence(&HashMap::new());

    let h = Harness::new().await;
    let s = Served::new(h.state_with_fleet(PolicyPreset::PreferCheapest, fleet)).await;
    let (status, retry_after, body) = s.ask(true, MODEL).await;
    assert_eq!((status, retry_after), (503, None), "{body}");
    let msg = message(true, &body);
    assert!(
        msg.contains("(6f1c2a9e)"),
        "names A, whose pool resolved it: {msg}"
    );
    assert!(!msg.contains("(b20d7c55)"), "does not swap in B: {msg}");
    assert_eq!(outcomes(&h).await, ["no_eligible"]);
    s.stop().await;
}

#[tokio::test]
async fn a_present_peers_down_backend_does_not_hide_the_asleep_peer() {
    // The model resolves through asleep peer A's routable pool, so the engine
    // explains a 503 naming A. Peer B is PRESENT and its backend is down. Only
    // a LOCAL restart replaces A's 503: B's "retry shortly" must not hide the
    // peer the model actually resolved through.
    const PEER_B: &str = "b20d7c55-3e1a-4f6b-8c9d-0a1b2c3d4e5f";
    let a = Peer::new().await;
    let b = Peer::new_as(PEER_B).await;
    let fleet = Arc::new(FleetView::new(POLL));
    a.pull_into(&fleet).await;
    b.pull_into(&fleet).await;
    mark_down(&b.h, &b.backend).await;
    b.pull_into(&fleet).await;
    fleet.sync_presence(&HashMap::from([(PEER_B.to_string(), Some(5))]));
    assert!(fleet.down_backends_for(MODEL, time::OffsetDateTime::now_utc())[0].peer_present);

    let h = Harness::new().await;
    let s = Served::new(h.state_with_fleet(PolicyPreset::PreferCheapest, fleet)).await;
    let (status, retry_after, body) = s.ask(true, MODEL).await;
    assert_eq!((status, retry_after), (503, None), "{body}");
    let msg = message(true, &body);
    assert!(
        msg.contains("(6f1c2a9e)"),
        "names A, whose pool resolved it: {msg}"
    );
    assert!(!msg.contains("(b20d7c55)"), "does not swap in B: {msg}");
    assert_eq!(outcomes(&h).await, ["no_eligible"]);
    s.stop().await;
}

// --- the down check cannot read the pools ------------------------------------

/// owed release-readiness/t13/35: the engine already answered a `503` naming
/// the asleep peer the model resolved through. The down check then cannot read
/// the pools, and that `503` stands: a failed read is no news of a restart.
#[tokio::test]
async fn a_failed_pool_read_keeps_the_503_naming_the_asleep_peer() {
    let h = Harness::new().await;
    let local = h
        .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
        .await;
    mark_down(&h, &local).await;
    let peer = Peer::new().await;
    let fleet = Arc::new(FleetView::new(POLL));
    peer.pull_into(&fleet).await;
    fleet.sync_presence(&HashMap::new());
    let mut state = h.state_with_fleet(PolicyPreset::PreferCheapest, fleet);
    let pools = FailingListPools::over(h.pools.clone());
    state.pool_registry = pools.clone();
    let s = Served::new(state).await;
    let (status, retry_after, body) = s.ask(true, MODEL).await;
    assert_eq!((status, retry_after), (503, None), "{body}");
    assert!(message(true, &body).contains("(6f1c2a9e)"), "{body}");
    assert_eq!(pools.failed(), 1, "the down check tried to read");
    assert_eq!(outcomes(&h).await, ["no_eligible"]);
    s.stop().await;
}

/// owed release-readiness/t13/35: where the answer would be a `404`, a failed
/// read is a `500`. It cannot tell "never existed" from "restarting", and a
/// client retries a `5xx`. Both paths to that `404`: a model that resolves to
/// nothing (`unresolved`), and an alias whose model has no pool to route to
/// (`no_eligible`).
#[tokio::test]
async fn a_failed_pool_read_answers_500_where_the_answer_would_be_404() {
    for (model, outcome) in [(MODEL, "unresolved"), ("hermes-main", "no_eligible")] {
        let h = Harness::new().await;
        let b = h
            .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
            .await;
        mark_down(&h, &b).await;
        h.set_model_alias("hermes-main", MODEL).await;
        let mut state = h.state(PolicyPreset::PreferCheapest);
        let pools = FailingListPools::over(h.pools.clone());
        state.pool_registry = pools.clone();
        let s = Served::new(state).await;
        let (status, retry_after, body) = s.ask(true, model).await;
        assert_eq!((status, retry_after), (500, None), "{outcome}: {body}");
        assert_eq!(message(true, &body), "registry read failed", "{outcome}");
        assert_eq!(pools.failed(), 1, "{outcome}: the down check tried to read");
        assert_eq!(outcomes(&h).await, [outcome]);
        s.stop().await;
    }
}

// --- Any and class aliases ----------------------------------------------------

#[tokio::test]
async fn an_any_alias_whose_only_pool_is_down_answers_503() {
    // Every seeded brokered recipe sends `proxenos/default`, an Any alias: a
    // restart of the seat's only servable backend must not read as a 404.
    let h = Harness::new().await;
    let b = h
        .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
        .await;
    mark_down(&h, &b).await;
    h.set_alias_target("proxenos/default", AliasTarget::Any, false)
        .await;
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    for anthropic in [true, false] {
        let (status, retry_after, body) = s.ask(anthropic, "proxenos/default").await;
        assert_eq!(
            (status, retry_after.as_deref()),
            (503, Some("60")),
            "{body}"
        );
        assert!(
            message(anthropic, &body)
                .starts_with("model `proxenos/default` is served by a backend on this seat"),
            "{body}"
        );
    }
    assert_eq!(outcomes(&h).await, ["no_eligible", "no_eligible"]);
    s.stop().await;
}

#[tokio::test]
async fn an_any_alias_whose_only_pool_is_a_peers_down_backend_answers_503() {
    let peer = Peer::new().await;
    let fleet = Arc::new(FleetView::new(POLL));
    peer.pull_into(&fleet).await;
    mark_down(&peer.h, &peer.backend).await;
    peer.pull_into(&fleet).await;

    let h = Harness::new().await;
    h.set_alias_target("proxenos/default", AliasTarget::Any, false)
        .await;
    let s = Served::new(h.state_with_fleet(PolicyPreset::PreferCheapest, fleet)).await;
    let (status, retry_after, body) = s.ask(true, "proxenos/default").await;
    assert_eq!(
        (status, retry_after.as_deref()),
        (503, Some("60")),
        "{body}"
    );
    assert!(message(true, &body).contains("(6f1c2a9e)"), "{body}");
    s.stop().await;
}

#[tokio::test]
async fn an_any_alias_ignores_a_down_backend_on_an_absent_peer() {
    // Nothing deletes an absent peer's down set until this seat restarts, so
    // under Any one such entry would answer every request nothing else can
    // serve. An exact model still gets the peer-unreachable 503 (above).
    let peer = Peer::new().await;
    let fleet = Arc::new(FleetView::new(POLL));
    peer.pull_into(&fleet).await;
    mark_down(&peer.h, &peer.backend).await;
    peer.pull_into(&fleet).await;
    fleet.sync_presence(&HashMap::new());

    let h = Harness::new().await;
    h.set_alias_target("proxenos/default", AliasTarget::Any, false)
        .await;
    let s = Served::new(h.state_with_fleet(PolicyPreset::PreferCheapest, fleet)).await;
    let (status, retry_after, body) = s.ask(true, "proxenos/default").await;
    assert_eq!((status, retry_after), (404, None), "{body}");
    s.stop().await;
}

#[tokio::test]
async fn an_any_alias_over_a_down_pool_the_flavor_gate_would_refuse_answers_404() {
    let h = Harness::new().await;
    let b = h
        .register_backend(NOWHERE, BackendKind::OpenAiCompatible, MODEL, (0.0, 0.0))
        .await;
    mark_down(&h, &b).await;
    h.set_alias_target("proxenos/default", AliasTarget::Any, false)
        .await;
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    let (status, retry_after, _) = s.ask(true, "proxenos/default").await;
    assert_eq!((status, retry_after), (404, None));
    let (status, retry_after, _) = s.ask(false, "proxenos/default").await;
    assert_eq!((status, retry_after.as_deref()), (503, Some("60")));
    s.stop().await;
}

#[tokio::test]
async fn an_any_alias_over_a_down_hosted_pool_answers_404_even_when_it_allows_hosted() {
    let h = Harness::new().await;
    let b = h
        .register_backend_custom(
            NOWHERE,
            BackendKind::OpenAi,
            MODEL,
            (1.0, 1.0),
            Residency::Resident,
            4,
            SovereigntyClass::HostedTrusted,
            None,
        )
        .await;
    mark_down(&h, &b).await;
    h.set_alias_target("proxenos/default", AliasTarget::Any, true)
        .await;
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    let (status, retry_after, _) = s.ask(false, "proxenos/default").await;
    assert_eq!((status, retry_after), (404, None));
    s.stop().await;
}

#[tokio::test]
async fn an_any_alias_over_a_down_peer_view_the_merge_refuses_answers_404() {
    // A peer view whose backend id collides with a LOCAL backend is refused by
    // the merge, as in the exact-model pin above.
    let h = Harness::new().await;
    let local = h
        .register_backend(NOWHERE, BackendKind::Vllm, "other-model", (0.0, 0.0))
        .await;
    // Its pool disabled, so the Any alias has nothing up to route to: only the
    // collision's down peer view is left for the down check to refuse.
    let pool = h.pools.list_pools(false).await.unwrap()[0].id;
    h.pools
        .set_pool_enablement(&pool, false, h.actor)
        .await
        .unwrap();
    h.set_alias_target("proxenos/default", AliasTarget::Any, false)
        .await;
    let peer = Peer::new().await;
    let fleet = Arc::new(FleetView::new(POLL));
    peer.pull_into_as(&fleet, Some(local)).await;
    mark_down(&peer.h, &peer.backend).await;
    peer.pull_into_as(&fleet, Some(local)).await;
    assert_eq!(
        fleet
            .down_backends_any(time::OffsetDateTime::now_utc())
            .len(),
        1,
        "the down set holds it; the merge is what refuses it"
    );
    let s = Served::new(h.state_with_fleet(PolicyPreset::PreferCheapest, fleet)).await;
    let (status, retry_after, body) = s.ask(true, "proxenos/default").await;
    assert_eq!((status, retry_after), (404, None), "{body}");
    s.stop().await;
}

#[tokio::test]
async fn an_any_alias_with_nothing_down_still_answers_404() {
    // Nothing registered at all: the Any alias resolves to no pool, and no
    // backend is known-down, so the 404 stands.
    let h = Harness::new().await;
    h.set_alias_target("proxenos/default", AliasTarget::Any, false)
        .await;
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    let (status, retry_after, _) = s.ask(true, "proxenos/default").await;
    assert_eq!((status, retry_after), (404, None));
    s.stop().await;
}

#[tokio::test]
async fn a_class_alias_whose_only_pool_is_down_still_answers_404() {
    // The stated carve-out: a class floor needs the down model's class, which
    // the peer down set does not carry, so class aliases keep the 404.
    let h = Harness::new().await;
    let b = h
        .register_backend(NOWHERE, BackendKind::Vllm, MODEL, (0.0, 0.0))
        .await;
    mark_down(&h, &b).await;
    h.set_alias_target(
        "proxenos/mid",
        AliasTarget::Class(CapabilityClass::Mid),
        false,
    )
    .await;
    let s = Served::new(h.state(PolicyPreset::PreferCheapest)).await;
    let (status, retry_after, _) = s.ask(true, "proxenos/mid").await;
    assert_eq!((status, retry_after), (404, None));
    s.stop().await;
}
