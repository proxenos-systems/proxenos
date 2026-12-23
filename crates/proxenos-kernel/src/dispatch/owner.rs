// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Who may own an empty store (`docs/future/0301`): the daemon's own account.
//!
//! The door decides it because the door knows both identities, and the store
//! stays free of platform SIDs. On Unix the listener's peer check already admits
//! this uid only. On Windows it is the rule that matters: the pipe's DACL admits
//! LocalSystem as well.

use proxenos_identity::{IdentityError, IdentityStore, OsUserInfo, User};
use proxenos_ipc::{LOCAL_SYSTEM_SID, PeerInfo};

/// Whether `peer` may create the owner of an empty store served by a daemon
/// whose own OS identity is `daemon`.
///
/// A daemon that runs as LocalSystem creates none: its pipe admits nobody else,
/// so SYSTEM would own the store for its life and no person could.
///
/// A vsock, HvSocket or mesh peer carries the placeholder uid 0, which is a
/// root-run daemon's own uid, so its transport refuses it here by name.
fn may_create_owner(peer: &PeerInfo, daemon: &str) -> bool {
    let local = peer.cid.is_none() && peer.vm_id.is_none() && peer.mesh_id.is_none();
    local && daemon != LOCAL_SYSTEM_SID && super::uid_or_sid_for(peer) == daemon
}

/// The store's user for `peer`, created only when [`may_create_owner`] allows
/// it. A peer that may not create is still looked up, so an owner already stored
/// is served whatever account the daemon runs as. A daemon identity that cannot
/// be read lets nobody create.
pub(super) async fn resolve_user(
    identity: &dyn IdentityStore,
    peer: &PeerInfo,
    os_user: OsUserInfo,
    daemon: std::io::Result<String>,
) -> Result<User, IdentityError> {
    let may_create = match daemon {
        Ok(daemon) => may_create_owner(peer, &daemon),
        Err(error) => {
            tracing::warn!(
                %error,
                "could not read this process's own OS identity; no connection can create a \
                 store's owner until it reads"
            );
            false
        }
    };
    if may_create {
        identity.get_or_create_local_user(os_user).await
    } else {
        identity.local_user(&os_user).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
    use proxenos_identity::SqliteIdentityStore;
    use proxenos_store::Store;
    use std::sync::Arc;

    const OWN: &str = "S-1-5-21-1111111111-2222222222-3333333333-1000";
    const OTHER: &str = "S-1-5-21-1111111111-2222222222-3333333333-1005";

    fn unix(uid: u32) -> PeerInfo {
        PeerInfo {
            uid,
            pid: None,
            cid: None,
            vm_id: None,
            mesh_id: None,
            sid: None,
        }
    }

    fn windows(sid: &str) -> PeerInfo {
        PeerInfo {
            sid: Some(sid.into()),
            ..unix(0)
        }
    }

    #[test]
    fn only_the_daemons_own_account_may_create_the_owner_table() {
        let vsock = PeerInfo {
            cid: Some(3),
            ..unix(0)
        };
        let hvsocket = PeerInfo {
            vm_id: Some(proxenos_types::Guid::from_bytes([7; 16])),
            ..unix(0)
        };
        let mesh = PeerInfo {
            mesh_id: Some([7; 32]),
            ..unix(0)
        };
        // (case, the peer, the daemon's own identity, may create?)
        let cases: &[(&str, PeerInfo, &str, bool)] = &[
            ("Unix, the daemon's uid", unix(501), "501", true),
            ("Unix, another uid", unix(502), "501", false),
            (
                "Unix, root's client of a root-run daemon",
                unix(0),
                "0",
                true,
            ),
            ("Windows, the daemon's account", windows(OWN), OWN, true),
            ("Windows, another account", windows(OTHER), OWN, false),
            ("Windows, SYSTEM", windows(LOCAL_SYSTEM_SID), OWN, false),
            (
                "Windows, SYSTEM's client of a SYSTEM-run daemon",
                windows(LOCAL_SYSTEM_SID),
                LOCAL_SYSTEM_SID,
                false,
            ),
            ("Windows, a peer with no SID", unix(0), OWN, false),
            ("a vsock guest's placeholder uid", vsock, "0", false),
            ("an HvSocket guest's placeholder uid", hvsocket, "0", false),
            ("a mesh peer's placeholder uid", mesh, "0", false),
        ];
        for (case, peer, daemon, expected) in cases {
            assert_eq!(may_create_owner(peer, daemon), *expected, "{case}");
        }
    }

    struct Rig {
        identity: SqliteIdentityStore,
        audit: Arc<dyn AuditLog>,
        store: Store,
        _state: tempfile::TempDir,
    }

    impl Rig {
        async fn new() -> Self {
            let state = tempfile::tempdir().unwrap();
            let store = Store::open(state.path()).await.unwrap();
            let audit: Arc<dyn AuditLog> =
                Arc::new(SqliteAuditLog::open(store.pool().clone()).await.unwrap());
            Self {
                identity: SqliteIdentityStore::new(store.pool().clone(), audit.clone()),
                audit,
                store,
                _state: state,
            }
        }

        /// `peer`'s connection to a daemon whose own identity is `daemon`.
        async fn connect(
            &self,
            peer: &PeerInfo,
            daemon: std::io::Result<&str>,
        ) -> Result<User, IdentityError> {
            let uid_or_sid = super::super::uid_or_sid_for(peer);
            let os_user = OsUserInfo {
                username: format!("user-{uid_or_sid}"),
                display_name: String::new(),
                uid_or_sid,
            };
            resolve_user(&self.identity, peer, os_user, daemon.map(str::to_owned)).await
        }

        /// (users, `user.created` rows).
        async fn created(&self) -> (i64, usize) {
            let users = sqlx::query_scalar("SELECT COUNT(*) FROM users")
                .fetch_one(self.store.pool())
                .await
                .unwrap();
            let events = self
                .audit
                .query(AuditQuery {
                    event_kind: Some("user.created".to_string()),
                    ..AuditQuery::default()
                })
                .await
                .unwrap();
            (users, events.len())
        }
    }

    fn is_refused(result: &Result<User, IdentityError>) -> bool {
        matches!(result, Err(IdentityError::AutoCreateRefused))
    }

    /// SYSTEM or another account first on an empty store: refused, nothing
    /// written or audited, and the daemon's own account still becomes the owner
    /// after it.
    #[tokio::test]
    async fn a_foreign_peer_on_an_empty_store_creates_nothing() {
        for foreign in [OTHER, LOCAL_SYSTEM_SID] {
            let rig = Rig::new().await;
            let refused = rig.connect(&windows(foreign), Ok(OWN)).await;
            assert!(is_refused(&refused), "{foreign}: {refused:?}");
            assert_eq!(rig.created().await, (0, 0), "{foreign}");

            rig.connect(&windows(OWN), Ok(OWN))
                .await
                .expect("the daemon's own account creates the owner");
            assert_eq!(rig.created().await, (1, 1), "{foreign}");
            let refused = rig.connect(&windows(foreign), Ok(OWN)).await;
            assert!(is_refused(&refused), "{foreign}, after: {refused:?}");
            rig.store.close().await;
        }
    }

    /// Both first connections at once, in both orders. The store's write lock is
    /// held until each has been polled to its first wait, so neither has finished
    /// before the other starts.
    #[tokio::test]
    async fn a_foreign_peer_racing_the_daemons_account_never_becomes_owner() {
        for foreign in [OTHER, LOCAL_SYSTEM_SID] {
            for foreign_first in [true, false] {
                let case = format!("{foreign}, first: {foreign_first}");
                let rig = Rig::new().await;
                let mut holder = rig.store.pool().acquire().await.unwrap();
                sqlx::query("BEGIN IMMEDIATE")
                    .execute(&mut *holder)
                    .await
                    .unwrap();
                let release = async {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    sqlx::query("ROLLBACK").execute(&mut *holder).await.unwrap();
                    drop(holder);
                };
                let (foreign_peer, own_peer) = (windows(foreign), windows(OWN));
                let foreigner = rig.connect(&foreign_peer, Ok(OWN));
                let own = rig.connect(&own_peer, Ok(OWN));
                let (foreigner, own) = if foreign_first {
                    let (foreigner, own, ()) = tokio::join!(biased; foreigner, own, release);
                    (foreigner, own)
                } else {
                    let (own, foreigner, ()) = tokio::join!(biased; own, foreigner, release);
                    (foreigner, own)
                };
                assert!(own.is_ok(), "{case}: {own:?}");
                assert!(is_refused(&foreigner), "{case}: {foreigner:?}");
                assert_eq!(rig.created().await, (1, 1), "{case}");
                rig.store.close().await;
            }
        }
    }

    /// The daemon's own identity does not read: nobody creates the owner, and an
    /// owner already stored is still served.
    #[tokio::test]
    async fn an_unreadable_daemon_identity_creates_nobody_and_still_serves_the_owner() {
        let unreadable = || Err(std::io::Error::other("the rig's failed read"));
        let rig = Rig::new().await;
        let refused = rig.connect(&windows(OWN), unreadable()).await;
        assert!(is_refused(&refused), "{refused:?}");
        assert_eq!(rig.created().await, (0, 0));

        let owner = rig.connect(&windows(OWN), Ok(OWN)).await.unwrap();
        let served = rig.connect(&windows(OWN), unreadable()).await.unwrap();
        assert_eq!(served.id, owner.id);
        rig.store.close().await;
    }

    /// Over a real pipe, with this process as its own daemon: the SID the
    /// listener reads off the client is the one the process reads of itself, so
    /// the seat's user can become its owner.
    #[cfg(windows)]
    #[tokio::test]
    async fn the_daemons_own_pipe_client_creates_the_owner() {
        let name = format!(r"\\.\pipe\proxenos-first-owner-{}", std::process::id());
        let listener = proxenos_ipc::Listener::bind_pipe(name.clone()).expect("bind");
        let (accepted, client) = tokio::join!(
            listener.accept(),
            proxenos_ipc::Connection::connect_pipe(&name)
        );
        let (peer, _server) = accepted.expect("accept");
        let _client = client.expect("connect");
        let daemon = proxenos_ipc::current_process_identity().expect("own SID");

        let rig = Rig::new().await;
        rig.connect(&peer, Ok(&daemon))
            .await
            .expect("the daemon's own client creates the owner");
        assert_eq!(rig.created().await, (1, 1));
        rig.store.close().await;
    }
}
