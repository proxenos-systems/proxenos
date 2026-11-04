// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Does a snapshot being published REVOKE anyone, judged against the previous
//! signed snapshot the operator names (future/0056 item 5; release-readiness
//! grant-plane Part B(ii))?
//!
//! The durable leg of distribution has no protocol: agora keeps membership in
//! RAM and restarts onto its boot file, which the service never writes. A
//! publish that revokes is therefore not durable until someone refreshes that
//! file, and a skipped refresh silently admits the revoked device again at the
//! next restart (`owed/release-readiness/t13/48`). `coord-publish` makes that
//! step loud when, and only when, the publish revokes.
//!
//! The baseline is the previous SIGNED SNAPSHOT FILE, never what the
//! coordinator serves: members re-feed the coordinator within one poll, so by
//! the time the operator publishes, the coordinator usually already holds the
//! new epoch and a diff against it would show nothing (the adversarial plan
//! read's finding 3).
//!
//! The decode is STRUCTURAL, like the composer's: no signature check and no
//! lapsed-cert filter. A verifying decode drops lapsed certs, which would hide
//! a drop.

use std::collections::BTreeSet;

use prost::Message as _;
use proxenos_mesh_cert::{CertPayload, RevocationPayload, SignedSnapshot, SnapshotPayload};

/// One snapshot, structurally: its epoch, its members as `(device_uuid,
/// endpoint_id)` pairs, and its revoked device uuids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Membership {
    /// The snapshot epoch.
    pub epoch: u64,
    /// `(device_uuid, endpoint_id hex)` per member cert.
    pub members: BTreeSet<(String, String)>,
    /// The revocation list's device uuids.
    pub revoked: BTreeSet<String>,
}

impl Membership {
    /// Decode a `SignedSnapshot` artifact without verifying it.
    pub fn decode(bytes: &[u8]) -> anyhow::Result<Self> {
        let snap = SignedSnapshot::decode(bytes)
            .map_err(|e| anyhow::anyhow!("snapshot does not decode: {e}"))?;
        let payload = SnapshotPayload::decode(snap.payload.as_slice())
            .map_err(|e| anyhow::anyhow!("snapshot payload does not decode: {e}"))?;
        let members = payload
            .certs
            .iter()
            .map(|cert| {
                let p = CertPayload::decode(cert.payload.as_slice())
                    .map_err(|e| anyhow::anyhow!("member cert does not decode: {e}"))?;
                Ok((p.device_uuid, crate::snapshot::hex_encode(&p.endpoint_id)))
            })
            .collect::<anyhow::Result<BTreeSet<_>>>()?;
        let revoked = match payload.revocation {
            Some(list) => RevocationPayload::decode(list.payload.as_slice())
                .map_err(|e| anyhow::anyhow!("revocation list does not decode: {e}"))?
                .revoked_device_uuids
                .into_iter()
                .collect(),
            None => BTreeSet::new(),
        };
        Ok(Self {
            epoch: payload.epoch,
            members,
            revoked,
        })
    }
}

/// What a candidate takes away relative to the previous snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Revocations {
    /// Previous `(uuid, endpoint)` pairs the candidate no longer carries: a
    /// removed member, or a re-keyed one (its OLD key is what stops working).
    pub dropped: Vec<(String, String)>,
    /// Device uuids newly on the candidate's revocation list.
    pub newly_revoked: Vec<String>,
}

impl Revocations {
    /// Whether the publish takes anything away.
    pub fn any(&self) -> bool {
        !self.dropped.is_empty() || !self.newly_revoked.is_empty()
    }
}

/// Diff `candidate` against `previous`. Refuses a `previous` that is not
/// strictly older: a baseline at or above the candidate is the wrong file, and
/// a diff against it would under-report.
pub fn revocations(previous: &Membership, candidate: &Membership) -> anyhow::Result<Revocations> {
    anyhow::ensure!(
        previous.epoch < candidate.epoch,
        "--previous is epoch {}, not older than the published epoch {}: name the snapshot \
         this one replaces",
        previous.epoch,
        candidate.epoch
    );
    Ok(Revocations {
        dropped: previous
            .members
            .difference(&candidate.members)
            .cloned()
            .collect(),
        newly_revoked: candidate
            .revoked
            .difference(&previous.revoked)
            .cloned()
            .collect(),
    })
}

/// What the operator must do to make a revoking publish durable, by target.
///
/// A hosted tenant (the publisher carries a relay voucher) has no boot file and
/// no durable step: the relay's restart window is the operator's accepted risk
/// (`owed/release-readiness/t13/48`), and a hosted SIGHUP clears every tenant's
/// epoch floors, so plain reload advice is never given there.
pub fn durable_step(hosted: bool) -> &'static str {
    if hosted {
        "This publish revokes, and the hosted relay keeps membership in memory only: \
         after a relay restart, the revoked device can be admitted again until a current \
         member that is also in its old snapshot reconnects \
         (owed/release-readiness/t13/48). There is no durable step for a tenant to take. \
         Only the relay's own operator, whose mesh is its boot-seeded slot, has one: \
         refresh boot_snapshot, then reload, knowing a hosted SIGHUP also clears every \
         tenant's epoch floors. Pass --durable-confirmed to acknowledge it."
    } else {
        "This publish revokes, and it is NOT durable yet: agora keeps membership in memory \
         and restarts onto its boot file, so the revoked device is admitted again at the \
         next restart. Copy this snapshot over agora's boot_snapshot (owned by the service \
         account), then `systemctl reload` agora (SIGHUP re-reads it; never `restart`). \
         Then pass --durable-confirmed."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn membership(epoch: u64, members: &[(&str, &str)], revoked: &[&str]) -> Membership {
        Membership {
            epoch,
            members: members
                .iter()
                .map(|(u, e)| ((*u).to_owned(), (*e).to_owned()))
                .collect(),
            revoked: revoked.iter().map(|u| (*u).to_owned()).collect(),
        }
    }

    /// The table: an addition is not a revocation; a removal, a re-key and a
    /// newly listed uuid each are; a stale or equal baseline refuses.
    #[test]
    fn a_publish_revokes_exactly_when_it_takes_a_member_key_away() {
        let prev = membership(4, &[("a", "e1"), ("b", "e2")], &[]);

        let added = membership(5, &[("a", "e1"), ("b", "e2"), ("c", "e3")], &[]);
        assert!(
            !revocations(&prev, &added).unwrap().any(),
            "an addition revokes nothing"
        );

        let removed = membership(5, &[("a", "e1")], &["b"]);
        let r = revocations(&prev, &removed).unwrap();
        assert_eq!(r.dropped, vec![("b".to_owned(), "e2".to_owned())]);
        assert_eq!(r.newly_revoked, vec!["b".to_owned()]);

        let silently_removed = membership(5, &[("a", "e1")], &[]);
        assert!(
            revocations(&prev, &silently_removed).unwrap().any(),
            "a member left out without a revocation entry is still taken away"
        );

        let rekeyed = membership(5, &[("a", "e1"), ("b", "e9")], &[]);
        assert_eq!(
            revocations(&prev, &rekeyed).unwrap().dropped,
            vec![("b".to_owned(), "e2".to_owned())],
            "a re-key takes the OLD key away"
        );

        let listed_only = membership(5, &[("a", "e1"), ("b", "e2")], &["z"]);
        assert_eq!(
            revocations(&prev, &listed_only).unwrap().newly_revoked,
            vec!["z".to_owned()]
        );

        for stale in [4, 5] {
            let err = revocations(&membership(stale, &[], &[]), &membership(4, &[], &[]))
                .unwrap_err()
                .to_string();
            assert!(err.contains("not older"), "{stale}: {err}");
        }
    }

    /// The hosted text never advises a plain reload; the self-hosted one names
    /// the boot file, the reload and never `restart`.
    #[test]
    fn the_durable_step_fits_the_target() {
        let hosted = durable_step(true);
        assert!(
            hosted.contains("t13/48") && hosted.contains("clears every"),
            "{hosted}"
        );
        assert!(!hosted.contains("systemctl reload"), "{hosted}");
        let own = durable_step(false);
        assert!(
            own.contains("boot_snapshot") && own.contains("systemctl reload"),
            "{own}"
        );
    }
}
