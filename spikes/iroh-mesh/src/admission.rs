// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! H1 enforcement: the `EndpointHooks::after_handshake` implementation that
//! admits a peer iff its `EndpointId` is in the validated `AuthorizedSet`, and
//! otherwise **rejects before any application stream** (`AfterHandshakeOutcome::
//! Reject`). The set is behind an `RwLock` so H9 can revoke live (rebuild the set
//! and existing/new dials are refused). This is the one-way-door mechanism.

use std::future::Future;
use std::sync::{Arc, Mutex, RwLock};

use iroh::endpoint::{AfterHandshakeOutcome, Connection, EndpointHooks};

use crate::cert::AuthorizedSet;

/// What the hook observed, for the scenario to assert against.
#[derive(Default, Debug, Clone)]
pub struct AdmissionLog {
    pub admitted: Vec<[u8; 32]>,
    pub rejected: Vec<[u8; 32]>,
}

#[derive(Clone, Debug)]
pub struct AdmissionHook {
    authorized: Arc<RwLock<AuthorizedSet>>,
    events: Arc<Mutex<AdmissionLog>>,
}

impl AdmissionHook {
    pub fn new(authorized: Arc<RwLock<AuthorizedSet>>) -> Self {
        Self {
            authorized,
            events: Arc::new(Mutex::new(AdmissionLog::default())),
        }
    }

    pub fn admitted(&self) -> Vec<[u8; 32]> {
        self.events.lock().unwrap().admitted.clone()
    }

    pub fn rejected(&self) -> Vec<[u8; 32]> {
        self.events.lock().unwrap().rejected.clone()
    }
}

/// EndpointId (= Ed25519 public key) -> raw 32 bytes.
pub fn id32(pk: &iroh::PublicKey) -> [u8; 32] {
    *pk.as_bytes()
}

impl EndpointHooks for AdmissionHook {
    fn after_handshake<'a>(
        &'a self,
        conn: &'a Connection,
    ) -> impl Future<Output = AfterHandshakeOutcome> + Send + 'a {
        // Everything here is synchronous: the remote EndpointId + ALPN are known
        // post-handshake, and the decision is a set lookup. No lock is held across
        // an await point.
        let id = id32(&conn.remote_id());
        let authorized = self
            .authorized
            .read()
            .map(|s| s.contains(&id))
            .unwrap_or(false);
        {
            let mut ev = self.events.lock().unwrap();
            if authorized {
                ev.admitted.push(id);
            } else {
                ev.rejected.push(id);
            }
        }
        async move {
            if authorized {
                AfterHandshakeOutcome::Accept
            } else {
                AfterHandshakeOutcome::Reject {
                    error_code: 1u32.into(),
                    reason: b"unauthorized: endpoint not in mesh membership".to_vec(),
                }
            }
        }
    }
}
