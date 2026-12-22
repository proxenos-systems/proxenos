// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The session seal and the permit a mint's store insert requires.
//!
//! Closing a session seals it, and a sealed session mints nothing
//! (`owed/release-readiness/t13/11`). That holds only if a mint's seal check
//! and its insert share ONE lock hold, so the check hands back a
//! [`MintPermit`] that owns the hold and
//! [`CapabilityStore::insert_capability`] will not compile without one
//! (`owed/release-readiness/t9/71`).
//!
//! [`CapabilityStore::insert_capability`]: crate::store::CapabilityStore::insert_capability

use crate::CapabilityBinding;
use crate::error::CapabilityError;
use proxenos_types::SessionId;
use std::collections::HashSet;
use tokio::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

/// The sessions whose close has begun, behind the lock every mint and every
/// revoke takes.
///
/// The constructor is public because this crate's store tests compile as an
/// outside crate. So a permit proves a hold on SOME seal, not on the engine's:
/// a caller that builds its own gets permits the engine never judged. Outside
/// tests, only [`CapabilityEngineImpl`] builds one.
///
/// [`CapabilityEngineImpl`]: crate::engine::CapabilityEngineImpl
#[derive(Debug, Default)]
pub struct SessionSeal {
    sealed: RwLock<HashSet<SessionId>>,
}

impl SessionSeal {
    /// A seal with no session sealed.
    pub fn new() -> Self {
        Self::default()
    }

    /// Take the read side and refuse a mint bound to, or issued by, a sealed
    /// session ([`CapabilityError::NotAuthorized`]). The permit keeps the hold
    /// the answer was read under.
    pub async fn admit(
        &self,
        binding: CapabilityBinding,
        issued_by: SessionId,
    ) -> Result<MintPermit<'_>, CapabilityError> {
        let hold = self.sealed.read().await;
        let bound_to_sealed = matches!(&binding, CapabilityBinding::Session(s) if hold.contains(s));
        if bound_to_sealed || hold.contains(&issued_by) {
            return Err(CapabilityError::NotAuthorized);
        }
        Ok(MintPermit {
            _hold: hold,
            binding,
            issued_by,
        })
    }

    /// The write side, for the two revoke paths: it waits out every permit
    /// already handed out, and no permit is handed out while it is held.
    pub(crate) async fn write(&self) -> RwLockWriteGuard<'_, HashSet<SessionId>> {
        self.sealed.write().await
    }
}

/// Proof that a mint's binding and issuing session were not sealed, and that
/// they cannot be until this is dropped: it owns the seal's read side.
///
/// **Reviewer warning**: do not add a public constructor (`pub fn new`), a
/// `From<...>` impl, `Default` or `Clone`. [`SessionSeal::admit`] is the only
/// source, and the hold must end when the one permit does. Review holds that
/// rule: the `compile_fail` doctests below pin only an insert after the drop
/// and a permit built from its fields, and would not notice a new constructor.
///
/// It does not check the row it is used with: the insert takes any
/// `Capability` beside any permit. The engine ties the two by building the row
/// from the permit.
///
/// A mint inserts while it holds its permit:
///
/// ```
/// use proxenos_capabilities::seal::SessionSeal;
/// use proxenos_capabilities::store::CapabilityStore;
/// use proxenos_capabilities::{Capability, CapabilityBinding, CapabilityError};
/// use proxenos_types::SessionId;
///
/// async fn mint(
///     seal: &SessionSeal,
///     store: &CapabilityStore,
///     binding: CapabilityBinding,
///     issued_by: SessionId,
///     cap: &Capability,
/// ) -> Result<(), CapabilityError> {
///     let permit = seal.admit(binding, issued_by).await?;
///     store.insert_capability(&permit, cap).await?;
///     drop(permit);
///     Ok(())
/// }
/// ```
///
/// The same mint, letting go of the hold before its insert, does not compile:
///
/// ```compile_fail,E0382
/// use proxenos_capabilities::seal::SessionSeal;
/// use proxenos_capabilities::store::CapabilityStore;
/// use proxenos_capabilities::{Capability, CapabilityBinding, CapabilityError};
/// use proxenos_types::SessionId;
///
/// async fn mint(
///     seal: &SessionSeal,
///     store: &CapabilityStore,
///     binding: CapabilityBinding,
///     issued_by: SessionId,
///     cap: &Capability,
/// ) -> Result<(), CapabilityError> {
///     let permit = seal.admit(binding, issued_by).await?;
///     drop(permit);
///     store.insert_capability(&permit, cap).await?;
///     Ok(())
/// }
/// ```
///
/// A caller with a lock of its own still has to ask the seal:
///
/// ```
/// use proxenos_capabilities::seal::{MintPermit, SessionSeal};
/// use proxenos_capabilities::{CapabilityBinding, CapabilityError};
/// use proxenos_types::SessionId;
/// use std::collections::HashSet;
/// use tokio::sync::RwLock;
///
/// async fn ask<'a>(
///     own: &RwLock<HashSet<SessionId>>,
///     seal: &'a SessionSeal,
///     binding: CapabilityBinding,
///     issued_by: SessionId,
/// ) -> Result<MintPermit<'a>, CapabilityError> {
///     let _hold = own.read().await;
///     seal.admit(binding, issued_by).await
/// }
/// ```
///
/// A permit built by hand over that lock does not compile:
///
/// ```compile_fail,E0451
/// use proxenos_capabilities::CapabilityBinding;
/// use proxenos_capabilities::seal::MintPermit;
/// use proxenos_types::SessionId;
/// use std::collections::HashSet;
/// use tokio::sync::RwLock;
///
/// async fn forge(
///     own: &RwLock<HashSet<SessionId>>,
///     binding: CapabilityBinding,
///     issued_by: SessionId,
/// ) -> MintPermit<'_> {
///     MintPermit {
///         _hold: own.read().await,
///         binding,
///         issued_by,
///     }
/// }
/// ```
#[derive(Debug)]
pub struct MintPermit<'a> {
    /// Never read: held so that a seal waits for this mint.
    _hold: RwLockReadGuard<'a, HashSet<SessionId>>,
    binding: CapabilityBinding,
    issued_by: SessionId,
}

impl MintPermit<'_> {
    /// The binding that was checked.
    pub(crate) fn binding(&self) -> &CapabilityBinding {
        &self.binding
    }

    /// The issuing session that was checked.
    pub(crate) fn issued_by(&self) -> SessionId {
        self.issued_by
    }
}
