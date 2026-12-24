// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The Firecracker version floor as a property: a `--version` first line
//! `Firecracker <the pinned line><n><tail>`
//! passes the startup probe iff the tail ends the patch (nothing or
//! whitespace) and `n >= FIRECRACKER_MIN_PATCH`, or the tail is a `-`
//! pre-release suffix and `n > FIRECRACKER_MIN_PATCH`; any other character
//! after the digits refuses, and so does a leading zero
//! (rr-fc-version-floor-4). The table twin is
//! `assets/firecracker-vmm/version-floor-cases.txt`, run by
//! `backend::firecracker::tests::version_pin_accepts_the_line_and_refuses_others`
//! (and by the doctor, over the same `#[path]`-compiled rule).

#![cfg(target_os = "linux")]

use proptest::prelude::*;
use proxenos_sandbox::backend::firecracker::{
    FIRECRACKER_MIN_PATCH, FIRECRACKER_PINNED_VERSION_LINE, version_line_matches_pin,
};

#[derive(Debug, Clone)]
enum Tail {
    End,
    Space(String),
    PreRelease(String),
    Other(char, String),
}

fn tail() -> impl Strategy<Value = Tail> {
    prop_oneof![
        Just(Tail::End),
        "[ \t\u{a0}\u{3000}][ -~]{0,12}".prop_map(Tail::Space),
        "-[0-9A-Za-z.]{1,8}".prop_map(Tail::PreRelease),
        (
            any::<char>().prop_filter("ends no patch", |c| {
                !c.is_ascii_digit() && !c.is_whitespace() && *c != '-'
            }),
            "[ -~]{0,8}",
        )
            .prop_map(|(c, rest)| Tail::Other(c, rest)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn the_floor_admits_exactly_the_ruled_shapes(
        patch in prop_oneof![0u32..40, any::<u32>()],
        zero_padded in prop::bool::weighted(0.2),
        tail in tail(),
    ) {
        // Not `>=`: clippy denies it against a floor of 0.
        let at_floor = patch.cmp(&FIRECRACKER_MIN_PATCH).is_ge();
        let (suffix, want) = match &tail {
            Tail::End => (String::new(), at_floor),
            Tail::Space(s) => (s.clone(), at_floor),
            Tail::PreRelease(s) => (s.clone(), patch > FIRECRACKER_MIN_PATCH),
            Tail::Other(c, s) => (format!("{c}{s}"), false),
        };
        let (pad, want) = if zero_padded { ("0", false) } else { ("", want) };
        let line = format!("Firecracker {FIRECRACKER_PINNED_VERSION_LINE}{pad}{patch}{suffix}");
        let got = version_line_matches_pin(&line);
        if want {
            prop_assert_eq!(got, Ok(()), "{:?}", line);
        } else {
            prop_assert_eq!(got, Err(line.clone()), "{:?}", line);
        }
    }
}
