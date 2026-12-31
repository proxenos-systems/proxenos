// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

use super::super::rig::{Member, Rig, snapshot_at};
use super::*;

const POLICY: VerifierPolicy = VerifierPolicy::AllowDevSoftware;

struct Lists {
    rig: Rig,
    /// The lists of versions 1 to 3, and another one of version 2.
    v: [Vec<u8>; 3],
    other_v2: Vec<u8>,
}

fn lists() -> Lists {
    let rig = Rig::new();
    let of = |epoch, n| snapshot_at(epoch, &rig.root, &[rig.me.clone(), Member::other(n)], &[]);
    Lists {
        v: [of(1, 1), of(2, 1), of(3, 1)],
        other_v2: of(2, 2),
        rig,
    }
}

impl Lists {
    fn select(
        &self,
        file: Option<&Vec<u8>>,
        kept: Option<&Vec<u8>>,
        settings: bool,
        candidate: &[u8],
    ) -> Result<Selected> {
        let installed = Installed {
            file: file.map(Vec::as_slice),
            kept: kept.map(Vec::as_slice),
            settings,
        };
        let now = crate::join::now_unix();
        select(&installed, candidate, &self.rig.root_pub(), now, POLICY)
    }
}

/// What a re-join does; `Err` holds words of the refusal.
type Want = Result<Selected, &'static str>;
/// A name, the installed and the kept list, and the outcome without and with the
/// settings file.
type Row<'a> = (
    &'a str,
    Option<&'a Vec<u8>>,
    Option<&'a Vec<u8>>,
    Want,
    Want,
);

/// Every pair of lists on the machine against a list of version 2, with and without
/// the settings file.
#[test]
fn a_re_join_ends_with_the_list_the_daemon_would_start_with_or_a_newer_one() {
    let l = lists();
    let [v1, v2, v3] = &l.v;
    const OLDER: &str = "older than the one on this machine";
    const NEWER: &str = "newer than the one on this machine";
    const FORK: &str = "not the same content";
    const GONE: &str = "(snapshot.bin) is gone";
    use Selected::{Install, Keep};
    #[rustfmt::skip]
    let rows: [Row; 12] = [
        ("no list", None, None, Ok(Install), Err(GONE)),
        ("file older", Some(v1), None, Ok(Install), Err(NEWER)),
        ("file the same", Some(v2), None, Ok(Keep), Ok(Keep)),
        ("file newer", Some(v3), None, Err(OLDER), Err(OLDER)),
        ("file another of the same version", Some(&l.other_v2), None, Err(FORK), Err(FORK)),
        // The kept list counts wherever the daemon would start with it.
        ("kept the same, file older", Some(v1), Some(v2), Ok(Keep), Ok(Keep)),
        ("kept newer", Some(v2), Some(v3), Err(OLDER), Err(OLDER)),
        ("kept another of the same version", Some(v2), Some(&l.other_v2), Err(FORK), Err(FORK)),
        ("kept older, file the same", Some(v2), Some(v1), Ok(Keep), Ok(Keep)),
        ("kept alone, older", None, Some(v1), Ok(Install), Err(GONE)),
        // Settings beside no `snapshot.bin` would refuse the next repair.
        ("kept alone, the same", None, Some(v2), Ok(Install), Err(GONE)),
        ("kept alone, newer", None, Some(v3), Err(OLDER), Err(GONE)),
    ];
    for (what, file, kept, without, with) in rows {
        for (settings, want) in [(false, without), (true, with)] {
            let got = l.select(file, kept, settings, v2);
            match (want, got) {
                (Ok(want), Ok(got)) => assert_eq!(got, want, "{what}, settings {settings}"),
                (Err(words), Err(e)) => {
                    let e = format!("{e:#}");
                    assert!(e.contains(words), "{what}, settings {settings}: {e}");
                    assert!(e.contains("Nothing was installed or removed"), "{e}");
                }
                (want, got) => panic!("{what}, settings {settings}: {got:?}, not {want:?}"),
            }
        }
    }
}

/// A list that this mesh's root did not sign refuses, at either place, also where
/// the other list is good: the daemon would pass over it, a join must not.
#[test]
fn a_list_on_the_machine_that_does_not_verify_refuses() {
    let l = lists();
    let good = &l.v[1];
    let foreign = lists().v[0].clone();
    let garbage = b"no list at all".to_vec();
    for bad in [&foreign, &garbage] {
        for (name, file, kept) in [
            ("(snapshot.bin)", Some(bad), None),
            ("(snapshot.bin)", Some(bad), Some(good)),
            ("(snapshot.kept.bin)", Some(good), Some(bad)),
            ("(snapshot.kept.bin)", None, Some(bad)),
        ] {
            for settings in [false, true] {
                let e = l.select(file, kept, settings, good).unwrap_err();
                let e = format!("{e:#}");
                assert!(e.contains(name) && e.contains("does not verify"), "{e}");
            }
        }
    }
}

/// The root signed it, and it still cannot be used: one endpoint under two names.
/// It counts as the installed list, so it refuses, and no list goes in over it.
#[test]
fn a_signed_list_that_cannot_be_used_refuses() {
    let l = lists();
    let twin = Member {
        uuid: Member::other(9).uuid,
        capability_pubkey: Member::other(9).capability_pubkey,
        ..l.rig.me.clone()
    };
    let unusable = snapshot_at(1, &l.rig.root, &[l.rig.me.clone(), twin], &[]);
    for (file, kept) in [(Some(&unusable), None), (None, Some(&unusable))] {
        let e = l.select(file, kept, false, &l.v[1]).unwrap_err();
        assert!(format!("{e:#}").contains("cannot be used"), "{e:#}");
    }
}
