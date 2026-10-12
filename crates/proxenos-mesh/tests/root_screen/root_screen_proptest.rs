// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The verdict's property twin (of `root_screen_table`).

use proptest::prelude::*;
use proxenos_mesh::CachedVoucher;

use crate::{decoded_payload, unsigned_token};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Over arbitrary byte strings — lengths around both SEC1 forms included —
    /// a token is `Kept` for exactly the root its payload names: no prefix,
    /// length, hash or normalization slack.
    #[test]
    fn a_token_is_kept_for_exactly_its_payload_root(
        named in proptest::collection::vec(any::<u8>(), 0..80),
        pinned in proptest::collection::vec(any::<u8>(), 0..80),
    ) {
        let token = unsigned_token(&named);
        prop_assert_eq!(CachedVoucher::of(Some(&token), &named), CachedVoucher::Kept);
        let expected = if named == pinned {
            CachedVoucher::Kept
        } else {
            CachedVoucher::OtherRoot
        };
        prop_assert_eq!(CachedVoucher::of(Some(&token), &pinned), expected);
    }

    /// No string makes the judgment panic. One that is empty after trimming
    /// is `Absent`; any other is `Undecodable` exactly when the public
    /// decoders reject its trimmed form — never kept.
    #[test]
    fn an_arbitrary_token_never_panics_and_is_undecodable_unless_it_decodes(
        token in "[ \t\n]{0,3}.{0,400}[ \t\n]{0,3}",
        pinned in proptest::collection::vec(any::<u8>(), 0..80),
    ) {
        let verdict = CachedVoucher::of(Some(&token), &pinned);
        let trimmed = token.trim();
        if trimmed.is_empty() {
            prop_assert_eq!(verdict, CachedVoucher::Absent);
        } else {
            prop_assert_eq!(
                verdict == CachedVoucher::Undecodable,
                decoded_payload(trimmed).is_none()
            );
        }
    }
}
