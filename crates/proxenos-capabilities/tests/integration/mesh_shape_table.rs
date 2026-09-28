// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Table twin of `mesh_shape_proptest.rs`: the fleet-seat (`.mesh`) shape
//! rule, row by row (gortyn/5.1 P5-1a). The PRD names the refused and
//! admitted rows; each is one line here, so a mutant that loosens one clause
//! reds a named row rather than a random seed.

use proxenos_capabilities::{
    AllowedDestination, CapabilityError, DnsHostPattern, NetworkPolicy, Protocol, is_mesh_host,
    mesh_seat_of_host,
};

const SEAT: &str = "c41d6486-5f89-4b3e-9e51-357baef8e1da";
const OTHER: &str = "6060a0f4-f377-446e-bf5f-0258acbb48f4";

fn dest(host: &str, ports: &[u16], protocols: &[Protocol]) -> AllowedDestination {
    AllowedDestination::new(
        DnsHostPattern::parse(host).expect("the table's hosts all parse"),
        ports.to_vec(),
        protocols.to_vec(),
    )
    .expect("the table's rows all construct")
}

fn policy(dests: Vec<AllowedDestination>) -> NetworkPolicy {
    NetworkPolicy::new(dests, false, false, None).unwrap()
}

#[test]
fn the_prd_rows_refuse_every_malformed_seat_declaration() {
    let simple = SEAT.replace('-', "");
    let rows: Vec<(&str, AllowedDestination)> = vec![
        (
            "a non-uuid label",
            dest("odin-dev.mesh", &[], &[Protocol::Ssh]),
        ),
        (
            "the 32-hex form",
            dest(&format!("{simple}.mesh"), &[], &[Protocol::Ssh]),
        ),
        (
            "a nested label",
            dest(&format!("a.{SEAT}.mesh"), &[], &[Protocol::Ssh]),
        ),
        ("the suffix glob", dest("*.mesh", &[], &[Protocol::Ssh])),
        (
            "a glob under a seat",
            dest(&format!("*.{SEAT}.mesh"), &[], &[Protocol::Ssh]),
        ),
        ("the bare apex", dest("mesh", &[], &[Protocol::Ssh])),
        (
            "port 2222",
            dest(&format!("{SEAT}.mesh"), &[2222], &[Protocol::Ssh]),
        ),
        (
            "22 beside another port",
            dest(&format!("{SEAT}.mesh"), &[22, 2222], &[Protocol::Ssh]),
        ),
        (
            "https",
            dest(&format!("{SEAT}.mesh"), &[], &[Protocol::Https]),
        ),
        (
            "ssh beside https",
            dest(
                &format!("{SEAT}.mesh"),
                &[],
                &[Protocol::Ssh, Protocol::Https],
            ),
        ),
        (
            "tcp on 22",
            dest(&format!("{SEAT}.mesh"), &[22], &[Protocol::Tcp]),
        ),
    ];
    for (name, row) in rows {
        let err = row
            .check_mesh_shape()
            .expect_err(&format!("{name} must be refused"));
        assert!(
            matches!(err, CapabilityError::InvalidNetworkPolicy(_)),
            "{name}: refused as a malformed policy, got {err:?}"
        );
        // The policy-level check is the one every door calls: one bad row
        // refuses the whole policy, even beside a well-formed seat.
        let beside_a_good_seat = policy(vec![
            dest(&format!("{OTHER}.mesh"), &[], &[Protocol::Ssh]),
            row,
        ]);
        assert!(
            beside_a_good_seat.check_mesh_shape().is_err(),
            "{name}: a valid seat beside it does not rescue the policy"
        );
    }
}

#[test]
fn the_prd_rows_admit_a_canonical_seat_on_the_default_or_explicit_22() {
    let rows: Vec<(&str, AllowedDestination)> = vec![
        (
            "no ports",
            dest(&format!("{SEAT}.mesh"), &[], &[Protocol::Ssh]),
        ),
        (
            "exactly 22",
            dest(&format!("{SEAT}.mesh"), &[22], &[Protocol::Ssh]),
        ),
        (
            "an uppercase uuid",
            dest(
                &format!("{}.MESH", SEAT.to_ascii_uppercase()),
                &[],
                &[Protocol::Ssh],
            ),
        ),
        (
            "the FQDN form",
            dest(&format!("{SEAT}.mesh."), &[22], &[Protocol::Ssh]),
        ),
    ];
    for (name, row) in rows {
        assert_eq!(
            row.check_mesh_shape().unwrap(),
            Some(SEAT.to_string()),
            "{name}: admitted, naming the canonical seat"
        );
    }
}

#[test]
fn a_destination_outside_the_suffix_is_not_the_rules_business() {
    for host in [
        "github.com",
        "*.github.com",
        "mesh.example.com",
        "xmesh",
        "meshy.net",
        "*.mesh.example",
    ] {
        // Any label, any port, any protocol: the rule never touches it.
        let row = dest(host, &[2222], &[Protocol::Tcp, Protocol::Https]);
        assert_eq!(row.check_mesh_shape().unwrap(), None, "{host}");
        assert!(!row.host_pattern.is_mesh(), "{host}");
    }
}

#[test]
fn the_policy_check_returns_each_declared_seat_once_canonical_and_sorted() {
    let p = policy(vec![
        dest(&format!("{SEAT}.mesh"), &[], &[Protocol::Ssh]),
        dest("github.com", &[], &[Protocol::Ssh]),
        dest(
            &format!("{}.mesh", OTHER.to_ascii_uppercase()),
            &[22],
            &[Protocol::Ssh],
        ),
        dest(&format!("{SEAT}.mesh"), &[22], &[Protocol::Ssh]),
    ]);
    // OTHER sorts before SEAT ("6…" < "c…").
    assert_eq!(
        p.check_mesh_shape().unwrap(),
        vec![OTHER.to_string(), SEAT.to_string()]
    );
    assert!(p.declares_mesh());

    let none = policy(vec![dest("github.com", &[], &[Protocol::Ssh])]);
    assert_eq!(none.check_mesh_shape().unwrap(), Vec::<String>::new());
    assert!(!none.declares_mesh());
}

#[test]
fn declares_mesh_covers_malformed_rows_too() {
    // The raw-create refusal's scope (P5-12): ANY `.mesh` row, well-formed
    // or not — a malformed one is no more acceptable on a raw create.
    for host in ["*.mesh", "mesh", "odin-dev.mesh"] {
        let p = policy(vec![dest(host, &[], &[Protocol::Ssh])]);
        assert!(p.declares_mesh(), "{host}");
    }
}

#[test]
fn the_host_helpers_normalize_exactly_as_matches_does() {
    let upper = SEAT.to_ascii_uppercase();
    for (host, claimed, seat) in [
        (format!("{SEAT}.mesh"), true, Some(SEAT)),
        (format!("{SEAT}.mesh."), true, Some(SEAT)),
        (format!("{upper}.MESH."), true, Some(SEAT)),
        ("mesh".to_string(), true, None),
        ("MESH.".to_string(), true, None),
        ("odin-dev.mesh".to_string(), true, None),
        (format!("a.{SEAT}.mesh"), true, None),
        (format!("{}.mesh", SEAT.replace('-', "")), true, None),
        (format!("{{{SEAT}}}.mesh"), true, None),
        // `matches` strips ONE trailing dot; a second leaves `….mesh.`,
        // which no pattern admits and the suffix does not claim.
        (format!("{SEAT}.mesh.."), false, None),
        (format!("{SEAT}.mesh.com"), false, None),
        ("github.com".to_string(), false, None),
        ("xmesh".to_string(), false, None),
    ] {
        assert_eq!(is_mesh_host(&host), claimed, "is_mesh_host({host})");
        assert_eq!(
            mesh_seat_of_host(&host).as_deref(),
            seat,
            "mesh_seat_of_host({host})"
        );
    }
}
