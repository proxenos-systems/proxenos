// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property test for the install gate's floor (`GrantPlane::set_floor`):
//! whatever the floor, and in whatever order sets are offered, a set
//! installs if and only if its number is not below the floor and is above
//! the installed one. So the installed number never goes down and is never
//! below the floor, also while no set is installed; and a refusal names the
//! installed number, or the floor while there is none. The deterministic
//! table twin, `nothing_below_the_floor_installs_table`, lives beside the
//! code in `src/grant_plane.rs`'s tests (it shares the crate's private
//! fixtures).
//!
//! Case count is set in code (64); `PROPTEST_CASES` overrides it.

use std::sync::{Arc, RwLock};

use proptest::prelude::*;
use proxenos_grants::{GrantLedger, LedgerError};
use proxenos_kernel::{EnforcePosture, GrantPlane, GrantSetDisposition};
use proxenos_mesh_cert::{
    AuthorizedSet, GRANT_SET_PROFILE_V1, MeshRoot, VerifiedGrantSet, verify_grant_set,
};

const NOW: u64 = 1_800_000_000;
const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";

/// The gate never reaches the ledger; refusing is the closed choice.
struct NeverSpends;

#[async_trait::async_trait]
impl GrantLedger for NeverSpends {
    async fn try_spend(&self, _: &str, _: u32, _: u64, _: u64) -> Result<bool, LedgerError> {
        Ok(false)
    }
}

fn set(root: &MeshRoot, seq: u64) -> VerifiedGrantSet {
    let signed = root
        .sign_grant_set(GRANT_SET_PROFILE_V1, seq, NOW, None, None, vec![])
        .expect("sign set");
    verify_grant_set(&signed, &root.root_public_sec1(), SEAT).expect("verify set")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn the_gate_never_installs_below_the_floor_and_never_goes_down(
        floor in 0u64..8,
        offers in prop::collection::vec(1u64..10, 0..12),
    ) {
        let root = MeshRoot::generate();
        let plane = GrantPlane::new(
            Arc::new(NeverSpends),
            Arc::new(RwLock::new(AuthorizedSet::default())),
            [1; 32],
            None,
            90 * 86_400,
            EnforcePosture::Off,
        );
        plane.set_floor(floor);
        let mut held: Option<u64> = None;
        for seq in offers {
            let expected = if seq >= floor && held.is_none_or(|held| seq > held) {
                held = Some(seq);
                GrantSetDisposition::Installed {
                    seq,
                    revoked_grant_ids: vec![],
                }
            } else if held == Some(seq) {
                // `set` signs the same content for a number each time.
                GrantSetDisposition::Same { seq }
            } else {
                GrantSetDisposition::RollbackRefused {
                    current: held.unwrap_or(floor),
                    candidate: seq,
                }
            };
            prop_assert_eq!(plane.install_if_greater(set(&root, seq)), expected);
            prop_assert_eq!(plane.installed().map(|set| set.seq()), held);
            prop_assert!(held.is_none_or(|held| held >= floor));
            prop_assert_eq!(plane.floor(), floor);
        }
    }
}
