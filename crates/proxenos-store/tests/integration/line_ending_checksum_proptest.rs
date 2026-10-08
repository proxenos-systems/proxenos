// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `Store::open` over generated recorded checksums: the proptest twin of
//! `line_ending_checksum_table.rs`. Two properties:
//!
//! 1. **Only an LF or a CRLF stamp is accepted:** any recorded checksum that
//!    is neither is refused with that version's `VersionMismatch`, and the
//!    refused open writes nothing.
//! 2. **Any mix heals:** a store whose versions carry any mix of LF and CRLF
//!    stamps opens, and afterwards records exactly the LF stamps.

use proptest::prelude::*;
use proxenos_store::{Store, StoreError};
use sqlx::migrate::MigrateError;

use crate::fixtures::*;

/// Each case creates and reopens a store (every migration plus the genesis
/// check), so fewer than the usual 1024. Override via `PROPTEST_CASES=N`.
const CASES: u32 = 64;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

fn run<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn only_an_lf_or_a_crlf_stamp_is_accepted(
        pick in any::<prop::sample::Index>(),
        bad in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let ours = embedded();
        let target = &ours[pick.index(ours.len())];
        prop_assume!(bad != lf_stamp(target) && bad != crlf_stamp(target));

        run(async {
            let tmp = tempfile::TempDir::new().unwrap();
            stamp(tmp.path(), &[(target.version, bad)]).await;
            let before = recorded(tmp.path()).await;
            let refused = matches!(
                Store::open(tmp.path()).await,
                Err(StoreError::Migration(MigrateError::VersionMismatch(v))) if v == target.version
            );
            assert!(refused, "version {} was not refused", target.version);
            assert_eq!(recorded(tmp.path()).await, before);
        });
    }

    #[test]
    fn any_mix_heals(mask in prop::collection::vec(any::<bool>(), 32)) {
        let ours = embedded();
        prop_assert!(ours.len() <= mask.len());
        let crlf: Vec<_> = ours
            .iter()
            .zip(&mask)
            .filter(|(_, crlf)| **crlf)
            .map(|(m, _)| (m.version, crlf_stamp(m)))
            .collect();

        run(async {
            let tmp = tempfile::TempDir::new().unwrap();
            stamp(tmp.path(), &crlf).await;
            let store = Store::open(tmp.path()).await.unwrap();
            store.close().await;
            assert_eq!(recorded(tmp.path()).await, lf_stamped(&ours));
        });
    }
}
