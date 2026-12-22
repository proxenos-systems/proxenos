// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Which down backends a refusal has already warned about
//! (`owed/release-readiness/t13/28`).
//!
//! A request for a model on a known-but-down backend is refused with a `503`
//! and a log line. A client that retries makes one such request after another
//! for as long as the backend stays down, so only the first refusal of an
//! outage is a WARN; the rest are `debug`. `route.decided` still records every
//! request.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use proxenos_pools::{BackendInstanceId, Reachability};
use proxenos_routing::RegistrySnapshot;

/// The (backend, model) pairs already warned about in their current outage.
///
/// Bounded by what this seat already holds: a pair is added only for a pool in
/// its registry or an entry of the fleet view's down set, and leaves once its
/// backend is not down in a request's snapshot. A name a client typed is never
/// a key.
///
/// An outage is the backend's, not its peer's: a peer that leaves or returns
/// during one outage does not warn again.
#[derive(Debug, Default)]
pub struct DownWarned {
    pairs: Mutex<HashSet<(BackendInstanceId, String)>>,
}

impl DownWarned {
    /// Drop every pair whose backend does not read `Unreachable` in
    /// `snapshot` (it answers again, or it is gone), so its next outage warns.
    ///
    /// Two limits, both only in the level a line gets. Only a request brings a
    /// snapshot, so a backend that recovers and fails again between two
    /// requests stays in the same outage here. And requests overlap: one still
    /// on an older snapshot can put a pair back after a recovery, which leaves
    /// the next outage at `debug` if no request sees the backend up before it,
    /// or drop a pair after a new failure, which warns a second time.
    pub(crate) fn forget_recovered(&self, snapshot: &RegistrySnapshot) {
        self.lock().retain(|(id, _)| {
            let local = snapshot.backends.get(id).map(|b| b.reachability);
            let remote = snapshot
                .remote_backends
                .get(id)
                .map(|r| r.view.reachability);
            local.or(remote) == Some(Reachability::Unreachable)
        });
    }

    /// Record `down`, the pairs one refusal names. True if any of them had not
    /// been warned about: the refusal is then a WARN.
    pub(crate) fn is_news<'a>(
        &self,
        down: impl IntoIterator<Item = (BackendInstanceId, &'a str)>,
    ) -> bool {
        let mut pairs = self.lock();
        let mut news = false;
        for (id, model) in down {
            news |= pairs.insert((id, model.to_string()));
        }
        news
    }

    fn lock(&self) -> MutexGuard<'_, HashSet<(BackendInstanceId, String)>> {
        // Nothing here panics while it holds the lock, so a poisoned set is
        // still a good one.
        self.pairs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashMap};

    use proxenos_pools::{
        BackendInstance, BackendKind, BackendManagement, BatchBehavior, ConcurrencyProfile, NodeId,
        PagingPolicy, SovereigntyClass, TrustClassIsolation,
    };
    use proxenos_routing::RemoteBackendEntry;
    use uuid::Uuid;

    const LOCAL: BackendInstanceId = BackendInstanceId(Uuid::from_u128(1));
    const PEER: BackendInstanceId = BackendInstanceId(Uuid::from_u128(2));

    fn backend(id: BackendInstanceId, reachability: Reachability) -> BackendInstance {
        BackendInstance {
            id,
            node: NodeId::local(),
            kind: BackendKind::Vllm,
            paging_policy: PagingPolicy::DemandPaged,
            endpoint_url: "http://127.0.0.1:9/v1".to_string(),
            memory_ceiling_bytes: None,
            concurrency_budget: 1,
            concurrency_profile: ConcurrencyProfile::SerializesWithQueue { depth: 1 },
            batch_behavior: BatchBehavior::Neutral,
            sovereignty_default: SovereigntyClass::Local,
            trust_class_isolation: TrustClassIsolation::Shared,
            backend_management: BackendManagement::External,
            reachability,
            last_probed_at: None,
            backend_version: None,
            credential: None,
            model_filter: vec![],
        }
    }

    /// A snapshot holding the local and the peer's backend as given; `None` is
    /// a backend the snapshot does not hold.
    fn snapshot(local: Option<Reachability>, peer: Option<Reachability>) -> RegistrySnapshot {
        let backends: HashMap<_, _> = local
            .map(|r| (LOCAL, backend(LOCAL, r)))
            .into_iter()
            .collect();
        let mut s = RegistrySnapshot::new(vec![], backends, BTreeMap::new(), BTreeMap::new());
        s.remote_backends = peer
            .map(|r| {
                let entry = RemoteBackendEntry {
                    view: backend(PEER, r).cross_node_view().unwrap(),
                    origin_device_uuid: "peer".to_string(),
                    rtt_ms: None,
                    present: true,
                };
                (PEER, entry)
            })
            .into_iter()
            .collect();
        s
    }

    /// Each row is one request: what its snapshot reads for (local, peer), the
    /// pairs its refusal names (none for a request that was served), and
    /// whether that refusal is a WARN. The rows run in order over one set.
    #[test]
    fn a_down_backend_warns_once_per_outage() {
        use Reachability::{Reachable, Unreachable};
        type Row<'a> = (
            &'a str,
            Option<Reachability>,
            Option<Reachability>,
            &'a [(BackendInstanceId, &'a str)],
            bool,
        );
        let down = Some(Unreachable);
        let up = Some(Reachable);
        let rows: &[Row<'_>] = &[
            ("first refusal", down, down, &[(LOCAL, "a")], true),
            ("a retry", down, down, &[(LOCAL, "a")], false),
            ("another retry", down, down, &[(LOCAL, "a")], false),
            ("a second model", down, down, &[(LOCAL, "b")], true),
            (
                "both, again",
                down,
                down,
                &[(LOCAL, "a"), (LOCAL, "b")],
                false,
            ),
            ("a peer's", down, down, &[(PEER, "a")], true),
            ("a peer's retry", down, down, &[(PEER, "a")], false),
            (
                "one new of two",
                down,
                down,
                &[(LOCAL, "a"), (PEER, "b")],
                true,
            ),
            ("served: the local one is back", up, down, &[], false),
            (
                "the peer's is still down",
                down,
                down,
                &[(PEER, "a")],
                false,
            ),
            (
                "the local one's next outage",
                down,
                down,
                &[(LOCAL, "a")],
                true,
            ),
            ("served: the peer's is back", down, up, &[], false),
            ("the peer's next outage", down, down, &[(PEER, "a")], true),
            (
                "the local one was not reset",
                down,
                down,
                &[(LOCAL, "a")],
                false,
            ),
        ];
        let warned = DownWarned::default();
        for (what, local, peer, pairs, warns) in rows {
            warned.forget_recovered(&snapshot(*local, *peer));
            assert_eq!(warned.is_news(pairs.iter().copied()), *warns, "{what}");
        }
    }

    /// The set holds no pair of a backend the snapshot does not name, so a
    /// removed backend, or a peer's view that is gone, cannot stay in it.
    #[test]
    fn a_removed_backend_leaves_the_set() {
        let down = Some(Reachability::Unreachable);
        let warned = DownWarned::default();
        assert!(warned.is_news([(LOCAL, "a"), (LOCAL, "b"), (PEER, "a")]));
        warned.forget_recovered(&snapshot(down, down));
        assert_eq!(warned.lock().len(), 3, "both are still down");
        warned.forget_recovered(&snapshot(None, down));
        assert_eq!(warned.lock().len(), 1, "the local backend was removed");
        warned.forget_recovered(&snapshot(None, None));
        assert!(warned.lock().is_empty(), "the peer's view is gone");
    }
}
