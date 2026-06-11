// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! In-process exercise of [`proxenos_kernel::handle_connection`].
//!
//! Uses real `Listener::bind` + `Connection::connect` against a tempdir
//! socket — `Connection::from_parts` is `pub(crate)`, so a raw
//! `UnixStream::pair()` shortcut isn't available, and going through the
//! listener has the side benefit of exercising peer-cred verification.

use proxenos_audit::{AuditLog, SqliteAuditLog};
use proxenos_capabilities::{CapabilityEngine, CapabilityEngineImpl, default_templates};
use proxenos_credentials::backend::MemoryBackend;
use proxenos_credentials::{Broker, BrokerImpl};
use proxenos_identity::{IdentityStore, SqliteIdentityStore};
use proxenos_ipc::{Connection, Listener};
use proxenos_kernel::{Kernel, error_codes, handle_connection};
use proxenos_proto::ipc as proto;
use proxenos_store::Store;
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

struct Harness {
    _state: TempDir,
    _sock: TempDir,
    socket_path: PathBuf,
    listener_task: tokio::task::JoinHandle<()>,
    kernel: Arc<Kernel>,
    store: Option<Store>,
    shutdown: CancellationToken,
}

impl Harness {
    async fn start() -> Self {
        let state = TempDir::new().unwrap();
        let store = Store::open(state.path()).await.unwrap();
        let audit: Arc<dyn AuditLog> =
            Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
        let identity: Arc<dyn IdentityStore> = Arc::new(SqliteIdentityStore::new(
            store.pool().clone(),
            audit.clone(),
        ));
        let engine = CapabilityEngineImpl::new(store.pool().clone(), audit.clone());
        engine
            .seed_default_templates(default_templates())
            .await
            .unwrap();
        let capabilities: Arc<dyn CapabilityEngine> = Arc::new(engine);
        let broker: Arc<dyn Broker> = Arc::new(BrokerImpl::new(
            store.pool().clone(),
            Box::new(MemoryBackend::new()),
            Arc::clone(&capabilities),
            audit.clone(),
        ));
        let credential_resolver = Arc::new(proxenos_credentials::CredentialResolver::new(
            broker.clone(),
        ));
        let backend_adapters: Arc<[Box<dyn proxenos_backends::BackendAdapter>]> =
            Arc::from(Vec::new());
        let kernel = Arc::new(Kernel::new(
            identity,
            audit,
            capabilities,
            broker,
            None, // sandbox_registry: not needed for the handshake test
            None, // pool_registry: not needed for the handshake test
            None, // recipe_registry: not needed for the handshake test
            None, // route_alias_registry: not needed for the handshake test
            std::sync::Arc::new(proxenos_routing::RouterState::new()),
            backend_adapters, // empty: calibrate not exercised here
            credential_resolver,
            proxenos_routing::PolicyPreset::PreferLocal,
            proxenos_types::NodeId::local(),
            "0.0.1-test",
        ));

        let sock = TempDir::new().unwrap();
        let socket_path = sock.path().join("proxenos.sock");
        let discovery_path = sock.path().join("socket-path");
        let listener = Listener::bind(socket_path.clone(), discovery_path)
            .await
            .unwrap();

        let shutdown = CancellationToken::new();
        let kernel_clone = kernel.clone();
        let shutdown_clone = shutdown.clone();
        let cancel_for_loop = shutdown.clone();
        let listener_task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    _ = cancel_for_loop.cancelled() => return,
                    res = listener.accept() => match res {
                        Ok((_peer, conn)) => {
                            let k = kernel_clone.clone();
                            let s = shutdown_clone.clone();
                            tokio::spawn(async move {
                                let _ = handle_connection(k, conn, s).await;
                            });
                        }
                        Err(_) => return,
                    }
                }
            }
        });

        Self {
            _state: state,
            _sock: sock,
            socket_path,
            listener_task,
            kernel,
            store: Some(store),
            shutdown,
        }
    }

    async fn connect(&self) -> Connection {
        Connection::connect(&self.socket_path).await.unwrap()
    }

    async fn shutdown(mut self) {
        self.shutdown.cancel();
        let _ = self.listener_task.await;
        if let Some(store) = self.store.take() {
            store.close().await;
        }
    }
}

fn open_session_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::OpenSession(
            proto::OpenSessionRequest {
                client_name: "test-client".into(),
                client_version: "0.0.1".into(),
                client_host: "localhost".into(),
            },
        )),
    }
}

fn ping_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::Ping(proto::PingRequest {})),
    }
}

fn close_session_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::CloseSession(
            proto::CloseSessionRequest {},
        )),
    }
}

fn get_identity_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::GetIdentity(
            proto::GetIdentityRequest {},
        )),
    }
}

fn query_audit_frame(req_id: u64) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::QueryAudit(
            proto::QueryAuditLogRequest {
                since_sequence: 0,
                limit: 0,
                event_kind_filter: String::new(),
            },
        )),
    }
}

#[tokio::test]
async fn first_frame_must_be_open_session() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;

    conn.send(&ping_frame(7)).await.unwrap();
    let frame: proto::ServerFrame = conn.recv().await.unwrap().unwrap();
    assert_eq!(frame.request_id, 7);
    match frame.body {
        Some(proto::server_frame::Body::Error(e)) => {
            assert_eq!(e.code, error_codes::UNAUTHENTICATED);
        }
        other => panic!("expected Error, got {other:?}"),
    }
    h.shutdown().await;
}

#[tokio::test]
async fn session_lifecycle_in_process() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;

    // OpenSession.
    conn.send(&open_session_frame(1)).await.unwrap();
    let frame: proto::ServerFrame = conn.recv().await.unwrap().unwrap();
    assert_eq!(frame.request_id, 1);
    let session_resp = match frame.body {
        Some(proto::server_frame::Body::OpenSession(r)) => r,
        other => panic!("expected OpenSession, got {other:?}"),
    };
    assert!(!session_resp.session_id.is_empty());
    assert!(!session_resp.user_id.is_empty());
    assert!(!session_resp.user_handle.is_empty());
    assert_eq!(session_resp.bindings.len(), 1);
    assert_eq!(session_resp.bindings[0].role_id, "owner");

    // Ping.
    conn.send(&ping_frame(2)).await.unwrap();
    let frame: proto::ServerFrame = conn.recv().await.unwrap().unwrap();
    assert_eq!(frame.request_id, 2);
    match frame.body {
        Some(proto::server_frame::Body::Ping(p)) => {
            assert_eq!(p.daemon_version, "0.0.1-test");
        }
        other => panic!("expected Ping, got {other:?}"),
    }

    // GetIdentity.
    conn.send(&get_identity_frame(3)).await.unwrap();
    let frame: proto::ServerFrame = conn.recv().await.unwrap().unwrap();
    assert_eq!(frame.request_id, 3);
    match frame.body {
        Some(proto::server_frame::Body::GetIdentity(i)) => {
            assert_eq!(i.user_id, session_resp.user_id);
            assert_eq!(i.user_handle, session_resp.user_handle);
            assert_eq!(i.session_id, session_resp.session_id);
        }
        other => panic!("expected GetIdentity, got {other:?}"),
    }

    // QueryAudit (since_sequence = 0, no filter).
    conn.send(&query_audit_frame(4)).await.unwrap();
    let frame: proto::ServerFrame = conn.recv().await.unwrap().unwrap();
    assert_eq!(frame.request_id, 4);
    match frame.body {
        Some(proto::server_frame::Body::QueryAudit(q)) => {
            assert!(
                q.entries.iter().any(|e| e.event_kind == "session.opened"),
                "expected session.opened in audit entries; got {:?}",
                q.entries.iter().map(|e| &e.event_kind).collect::<Vec<_>>()
            );
        }
        other => panic!("expected QueryAudit, got {other:?}"),
    }

    // CloseSession.
    conn.send(&close_session_frame(5)).await.unwrap();
    let frame: proto::ServerFrame = conn.recv().await.unwrap().unwrap();
    assert_eq!(frame.request_id, 5);
    match frame.body {
        Some(proto::server_frame::Body::CloseSession(_)) => {}
        other => panic!("expected CloseSession, got {other:?}"),
    }

    // Drop the client connection so the server task records
    // session.closed, then verify the chain *before* the harness
    // closes the pool. Allow the server-side close_session to land.
    drop(conn);
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let result = h.kernel.audit.verify_chain(false).await.unwrap();
    assert!(
        result.valid,
        "audit chain invalid at sequence {:?}",
        result.first_invalid_sequence
    );
    h.shutdown().await;
}

#[tokio::test]
async fn shutdown_signals_unavailable() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;

    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame = conn.recv().await.unwrap().unwrap();

    // Trigger shutdown while the dispatch loop is idle.
    h.shutdown.cancel();

    // The biased select! arm picks up cancellation first and emits an
    // UNAVAILABLE Error frame with request_id == 0.
    let frame: proto::ServerFrame = conn.recv().await.unwrap().unwrap();
    assert_eq!(frame.request_id, 0);
    match frame.body {
        Some(proto::server_frame::Body::Error(e)) => {
            assert_eq!(e.code, error_codes::UNAVAILABLE);
        }
        other => panic!("expected Error, got {other:?}"),
    }
    drop(conn);
    h.shutdown().await;
}

#[tokio::test]
async fn second_open_session_is_bad_request() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;

    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame = conn.recv().await.unwrap().unwrap();

    conn.send(&open_session_frame(2)).await.unwrap();
    let frame: proto::ServerFrame = conn.recv().await.unwrap().unwrap();
    assert_eq!(frame.request_id, 2);
    match frame.body {
        Some(proto::server_frame::Body::Error(e)) => {
            assert_eq!(e.code, error_codes::BAD_REQUEST);
        }
        other => panic!("expected Error, got {other:?}"),
    }
    drop(conn);
    h.shutdown().await;
}

#[tokio::test]
async fn missing_body_is_bad_request() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;

    conn.send(&open_session_frame(1)).await.unwrap();
    let _open: proto::ServerFrame = conn.recv().await.unwrap().unwrap();

    let empty = proto::ClientFrame {
        request_id: 99,
        body: None,
    };
    conn.send(&empty).await.unwrap();
    let frame: proto::ServerFrame = conn.recv().await.unwrap().unwrap();
    assert_eq!(frame.request_id, 99);
    match frame.body {
        Some(proto::server_frame::Body::Error(e)) => {
            assert_eq!(e.code, error_codes::BAD_REQUEST);
        }
        other => panic!("expected Error, got {other:?}"),
    }
    drop(conn);
    h.shutdown().await;
}
