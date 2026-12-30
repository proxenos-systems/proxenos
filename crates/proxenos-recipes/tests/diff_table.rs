// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Table tests for [`proxenos_recipes::diff`] (release-readiness T13): one
//! row per vocabulary field — a mutation of that field alone names exactly
//! it, with the recorded values its class promises — plus the
//! classification guard (every descriptor proto field maps to a vocabulary
//! name or is the id). The proptest twin is `diff_proptest.rs`.

use proxenos_capabilities::{
    AgentApproval, AllowedDestination, CredentialOperation, DnsHostPattern, Protocol,
};
use proxenos_recipes::diff::{FieldChange, FieldClass, RecipeDiff, VOCABULARY, diff, member};
use proxenos_recipes::{
    AgentInstructions, ApiFlavor, CredentialHandleRef, CredentialId, HarnessRecipe, Lifetime,
    MountRole, RecipeEnvEntry, RecipeMount, SandboxKindRequest, claude_code_broker_recipe,
};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;
use uuid::Uuid;

/// A mutation of one field, named by its vocabulary entry.
type Row = (&'static str, fn(&mut HarnessRecipe));

fn base() -> HarnessRecipe {
    claude_code_broker_recipe()
}

fn edited(f: impl FnOnce(&mut HarnessRecipe)) -> HarnessRecipe {
    let mut r = base();
    f(&mut r);
    r
}

fn only(d: &RecipeDiff, field: &str) {
    assert_eq!(d.changed_fields, vec![field], "{d:?}");
}

fn scalar(d: &RecipeDiff, field: &'static str, old: &str, new: &str) {
    only(d, field);
    assert_eq!(
        d.changes,
        vec![FieldChange {
            field,
            old_value: old.into(),
            new_value: new.into(),
            ..FieldChange::default()
        }]
    );
}

fn set(d: &RecipeDiff, field: &'static str, added: &[String], removed: &[String]) {
    only(d, field);
    assert_eq!(
        d.changes,
        vec![FieldChange {
            field,
            added: added.to_vec(),
            removed: removed.to_vec(),
            ..FieldChange::default()
        }]
    );
}

fn changed_only(d: &RecipeDiff, field: &str) {
    only(d, field);
    assert!(d.changes.is_empty(), "{d:?}");
}

#[test]
fn an_unchanged_descriptor_has_no_diff() {
    assert_eq!(diff(&base(), &base()), RecipeDiff::default());
}

#[test]
fn the_id_is_outside_the_vocabulary() {
    let other = edited(|r| r.id.0 = Uuid::new_v4());
    assert_eq!(diff(&base(), &other), RecipeDiff::default());
}

#[test]
fn each_value_recorded_scalar_records_old_and_new() {
    let d = diff(&base(), &edited(|r| r.name = "cc".into()));
    scalar(&d, "name", "claude-code", "cc");
    let d = diff(
        &base(),
        &edited(|r| r.kind_requested = SandboxKindRequest::Unknown(1)),
    );
    scalar(&d, "kind_requested", "native_vm", "native");
    let d = diff(
        &base(),
        &edited(|r| r.kind_requested = SandboxKindRequest::Wasm),
    );
    scalar(&d, "kind_requested", "native_vm", "wasm");
    let d = diff(&base(), &edited(|r| r.network_policy.allow_http = true));
    scalar(&d, "network_policy.allow_http", "false", "true");
    let d = diff(&base(), &edited(|r| r.network_policy.mitm_enabled = true));
    scalar(&d, "network_policy.mitm_enabled", "false", "true");
    let d = diff(
        &base(),
        &edited(|r| r.network_policy.bandwidth_cap_bps = Some(1000)),
    );
    scalar(&d, "network_policy.bandwidth_cap_bps", "", "1000");
    let d = diff(&base(), &edited(|r| r.agent_brokering = true));
    scalar(&d, "agent_brokering", "false", "true");
    let target = "0b5c2d3e-1111-4222-8333-444455556666";
    let d = diff(
        &base(),
        &edited(|r| r.agent_forward_target = Some(target.into())),
    );
    scalar(&d, "agent_forward_target", "", target);
    let d = diff(
        &base(),
        &edited(|r| r.agent_approval = AgentApproval::Prompt),
    );
    scalar(&d, "agent_approval", "deny", "prompt");
    let d = diff(
        &base(),
        &edited(|r| r.endpoint_config.base_url = "https://api.anthropic.com".into()),
    );
    scalar(
        &d,
        "endpoint_config.base_url",
        "proxenos://broker",
        "https://api.anthropic.com",
    );
    let d = diff(&base(), &edited(|r| r.enabled = false));
    scalar(&d, "enabled", "true", "false");
}

/// The audit chain gets no part of an address that can hold a secret, from the
/// old side either: a recipe from before the user-name rule can still hold one.
#[test]
fn an_address_is_recorded_without_the_parts_that_can_hold_a_secret() {
    let at = |url: &str| edited(|r| r.endpoint_config.base_url = url.into());
    const PLAIN: &str = "https://h.example/v1";
    for held in [
        "https://SECRET:SECRET@h.example/v1",
        "https://SECRET@h.example/v1",
        "https://:SECRET@h.example/v1",
        "https://h.example/v1?key=SECRET",
        "https://h.example/v1#SECRET",
        "https://SECRET:SECRET@h.example/v1?key=SECRET#SECRET",
    ] {
        let field = "endpoint_config.base_url";
        scalar(&diff(&at(held), &at(PLAIN)), field, PLAIN, PLAIN);
        scalar(&diff(&at(PLAIN), &at(held)), field, PLAIN, PLAIN);
    }
    // Written as it is when it has none of them, and never when it is no address.
    let d = diff(&at("https://h.example"), &at("SECRET@ h"));
    let field = "endpoint_config.base_url";
    scalar(&d, field, "https://h.example", "(not an address)");
}

#[test]
fn limits_record_the_whole_stored_message() {
    let d = diff(
        &base(),
        &edited(|r| r.limits.wall_time = Duration::from_secs(60)),
    );
    let old = "memory_bytes=4294967296;cpu_millicores=2000;pids_max=4096;wall_time_ms=14400000;\
               wasm_fuel=0;wasm_epoch_deadline_ms=0";
    let new = "memory_bytes=4294967296;cpu_millicores=2000;pids_max=4096;wall_time_ms=60000;\
               wasm_fuel=0;wasm_epoch_deadline_ms=0";
    scalar(&d, "limits", old, new);
}

#[test]
fn limits_name_every_field_of_the_stored_message() {
    // Every ResourceLimitsProto field, changed alone, moves the text: a field
    // the text omitted would show `limits` changed with equal texts.
    let mutations: [fn(&mut HarnessRecipe); 6] = [
        |r| r.limits.memory_bytes += 1,
        |r| r.limits.cpu_millicores += 1,
        |r| r.limits.pids_max = Some(7),
        |r| r.limits.wall_time += Duration::from_millis(1),
        |r| r.limits.wasm_fuel = Some(9),
        |r| r.limits.wasm_epoch_deadline_ms = Some(11),
    ];
    for m in mutations {
        let d = diff(&base(), &edited(m));
        only(&d, "limits");
        assert_ne!(d.changes[0].old_value, d.changes[0].new_value, "{d:?}");
    }
}

#[test]
fn mounts_record_added_and_removed_members() {
    let d = diff(&base(), &edited(|r| r.mount_spec[1].read_write = false));
    set(
        &d,
        "mount_spec",
        &[member(&["harness", "/harness", "ro"])],
        &[member(&["harness", "/harness", "rw"])],
    );
    // A role change is a new member (HARNESS -> WORKSPACE turns guest
    // scratch into a caller-supplied bind on some tiers).
    let d = diff(
        &base(),
        &edited(|r| r.mount_spec[1].role = MountRole::Workspace),
    );
    set(
        &d,
        "mount_spec",
        &[member(&["workspace", "/harness", "rw"])],
        &[member(&["harness", "/harness", "rw"])],
    );
}

#[test]
fn destinations_record_one_member_per_record() {
    let added = AllowedDestination::new(
        DnsHostPattern::parse("*.example.com").unwrap(),
        vec![8443, 443],
        vec![Protocol::Https],
    )
    .unwrap();
    let d = diff(
        &base(),
        &edited(|r| r.network_policy.allowed_destinations.push(added)),
    );
    set(
        &d,
        "network_policy.allowed_destinations",
        &[member(&["glob", "example.com", "8443,443", "https"])],
        &[],
    );
    // A port-list widening on an existing record is that record removed and
    // re-added.
    let d = diff(
        &base(),
        &edited(|r| r.network_policy.allowed_destinations[0].ports.push(22)),
    );
    only(&d, "network_policy.allowed_destinations");
    assert_eq!(d.changes[0].added.len(), 1, "{d:?}");
    assert_eq!(d.changes[0].removed.len(), 1, "{d:?}");
}

/// The private-address opt-in (future/0158) is part of a destination's
/// member text: flipping it on an existing record is that record removed and
/// re-added, never a change the row names but cannot show. Splice: dropping
/// the fifth component in `destination_text` empties `added` and `removed`.
#[test]
fn a_private_address_opt_in_flip_is_a_visible_member_change() {
    let deny = AllowedDestination::new(
        DnsHostPattern::parse("nas.lan.example").unwrap(),
        vec![22],
        vec![Protocol::Ssh],
    )
    .unwrap();
    let allow = deny.clone().with_private_addresses(true);
    for (old, new) in [(&deny, &allow), (&allow, &deny)] {
        let d = diff(
            &edited(|r| r.network_policy.allowed_destinations = vec![old.clone()]),
            &edited(|r| r.network_policy.allowed_destinations = vec![new.clone()]),
        );
        only(&d, "network_policy.allowed_destinations");
        assert_eq!(d.changes[0].added.len(), 1, "{d:?}");
        assert_eq!(d.changes[0].removed.len(), 1, "{d:?}");
    }
    let d = diff(
        &edited(|r| r.network_policy.allowed_destinations = vec![deny.clone()]),
        &edited(|r| r.network_policy.allowed_destinations = vec![allow.clone()]),
    );
    set(
        &d,
        "network_policy.allowed_destinations",
        &[member(&[
            "exact",
            "nas.lan.example",
            "22",
            "ssh",
            "private",
        ])],
        &[member(&["exact", "nas.lan.example", "22", "ssh"])],
    );
}

/// One-to-one inside a record: the same ports (or protocols) in another
/// order are a distinct record, so a reorder reads as removed + added and is
/// never an empty diff. The deterministic twin of the proptest's
/// `distinct_destinations_never_share_a_text` (which samples this pair too
/// rarely to catch a sorted member text at its case count). Splice: sorting
/// the ports in `destination_text` turns this red.
#[test]
fn a_reorder_inside_a_destination_is_a_distinct_member() {
    let reordered = |ports: Vec<u16>, protocols: Vec<Protocol>| {
        AllowedDestination::new(DnsHostPattern::parse("a.com").unwrap(), ports, protocols).unwrap()
    };
    for (old, new) in [
        (
            reordered(vec![80, 443], vec![Protocol::Https]),
            reordered(vec![443, 80], vec![Protocol::Https]),
        ),
        (
            reordered(vec![443], vec![Protocol::Https, Protocol::Http]),
            reordered(vec![443], vec![Protocol::Http, Protocol::Https]),
        ),
    ] {
        let d = diff(
            &edited(|r| r.network_policy.allowed_destinations = vec![old.clone()]),
            &edited(|r| r.network_policy.allowed_destinations = vec![new.clone()]),
        );
        only(&d, "network_policy.allowed_destinations");
        assert_eq!(d.changes[0].added.len(), 1, "{d:?}");
        assert_eq!(d.changes[0].removed.len(), 1, "{d:?}");
        assert_ne!(d.changes[0].added, d.changes[0].removed, "{d:?}");
    }
}

#[test]
fn credentials_record_id_operation_and_env_name() {
    let id = CredentialId(Uuid::from_u128(7));
    let d = diff(
        &base(),
        &edited(|r| {
            r.credential_handles.push(CredentialHandleRef {
                credential_id: id,
                operation: CredentialOperation::EnvInject("GH_TOKEN".into()),
                env_name: "GH_TOKEN".into(),
            });
        }),
    );
    set(
        &d,
        "credential_handles",
        &[member(&[
            &id.0.to_string(),
            "env_inject:GH_TOKEN",
            "GH_TOKEN",
        ])],
        &[],
    );
}

#[test]
fn each_changed_only_field_records_its_name_alone() {
    let rows: [Row; 6] = [
        ("recipe_version", |r| r.recipe_version = "2".into()),
        ("setup_command", |r| r.setup_command = None),
        ("entrypoint", |r| r.entrypoint.push("--x".into())),
        ("lifetime", |r| r.lifetime = Lifetime::OneShot),
        ("endpoint_config.api_flavor", |r| {
            r.endpoint_config.api_flavor = ApiFlavor::OpenAiCompatible;
        }),
        ("endpoint_config.model_override", |r| {
            r.endpoint_config.model_override = None;
        }),
    ];
    for (field, m) in rows {
        changed_only(&diff(&base(), &edited(m)), field);
    }
}

/// The instructions' two parts are named apart, never with their content: a user can
/// paste anything into them, and the audit chain cannot be edited.
#[test]
fn the_instructions_command_and_text_record_their_names_alone() {
    let instructed = |command: &str, text: Option<&str>| {
        edited(|r| {
            r.agent_instructions = Some(AgentInstructions {
                command: command.into(),
                text: text.map(Into::into),
                off: false,
            });
        })
    };
    let default_text = instructed("a", None);
    changed_only(
        &diff(&default_text, &instructed("b", None)),
        "agent_instructions.command",
    );
    for text in ["", "sk-live-do-not-record"] {
        let d = diff(&default_text, &instructed("a", Some(text)));
        changed_only(&d, "agent_instructions.text");
        assert!(!format!("{d:?}").contains("sk-live"));
    }
    changed_only(
        &diff(&instructed("a", Some("")), &instructed("a", Some("mine"))),
        "agent_instructions.text",
    );
}

/// The switch is recorded with its values, and the command and the text that the
/// recipe keeps are not named with it. Removing what is switched off does not
/// read as switching it on.
#[test]
fn switching_the_instructions_off_and_on_names_the_switch_alone() {
    let instructed = |off| {
        edited(|r| {
            r.agent_instructions = Some(AgentInstructions {
                command: "a".into(),
                text: Some("mine".into()),
                off,
            });
        })
    };
    for (old, new) in [(false, true), (true, false)] {
        let d = diff(&instructed(old), &instructed(new));
        assert_eq!(d.changed_fields, ["agent_instructions.off"]);
        assert_eq!(d.changes.len(), 1);
        assert_eq!(d.changes[0].old_value, old.to_string());
        assert_eq!(d.changes[0].new_value, new.to_string());
    }
    let removed = diff(&instructed(true), &edited(|r| r.agent_instructions = None));
    assert_eq!(
        removed.changed_fields,
        ["agent_instructions.command", "agent_instructions.text"]
    );
}

#[test]
fn extra_env_records_names_never_values() {
    // A value-only change: the name, no change entry.
    let d = diff(
        &base(),
        &edited(|r| r.extra_env[0].value = "/secret".into()),
    );
    changed_only(&d, "extra_env");
    // A new name: the name rides `added`; its value appears nowhere.
    let d = diff(
        &base(),
        &edited(|r| {
            r.extra_env.push(RecipeEnvEntry {
                name: "API_TOKEN".into(),
                value: "sk-live-do-not-record".into(),
            });
        }),
    );
    set(&d, "extra_env", &[member(&["API_TOKEN"])], &[]);
    assert!(!format!("{d:?}").contains("sk-live-do-not-record"));
}

#[test]
fn several_changes_are_sorted_by_field() {
    let d = diff(
        &base(),
        &edited(|r| {
            r.name = "z".into();
            r.enabled = false;
            r.kind_requested = SandboxKindRequest::Wasm;
        }),
    );
    assert_eq!(d.changed_fields, vec!["enabled", "kind_requested", "name"]);
    let fields: Vec<&str> = d.changes.iter().map(|c| c.field).collect();
    assert_eq!(fields, vec!["enabled", "kind_requested", "name"]);
}

#[test]
fn every_sub_message_compares_whole() {
    // The last field of each whole-classified sub-value, changed alone, is
    // still seen through its parent's entry.
    let rows: [Row; 4] = [
        ("limits", |r| r.limits.wasm_epoch_deadline_ms = Some(1)),
        ("mount_spec", |r| r.mount_spec[0].read_write = false),
        ("extra_env", |r| r.extra_env[0].value.push('x')),
        ("setup_command", |r| {
            r.setup_command.as_mut().unwrap().push("--y".into());
        }),
    ];
    for (field, m) in rows {
        only(&diff(&base(), &edited(m)), field);
    }
    let with_cred = edited(|r| {
        r.credential_handles.push(CredentialHandleRef {
            credential_id: CredentialId(Uuid::from_u128(1)),
            operation: CredentialOperation::HttpAuthBearer,
            env_name: "A".into(),
        });
    });
    let mut renamed = with_cred.clone();
    renamed.credential_handles[0].env_name = "B".into();
    only(&diff(&with_cred, &renamed), "credential_handles");
}

/// The classification guard: every field of the descriptor protos maps to
/// one vocabulary name (or is the id). The destructuring has no `..`, so a
/// field added to any of these messages fails to compile here until it is
/// classified — and the domain `diff` itself destructures the same way.
#[test]
fn every_descriptor_field_is_classified() {
    use proxenos_proto::capabilities::NetworkPolicyProto;
    use proxenos_proto::recipes::{
        AgentInstructionsProto, EndpointConfigProto, HarnessRecipeProto,
    };
    let HarnessRecipeProto {
        id: _,
        name: _,
        recipe_version: _,
        setup_command: _,
        entrypoint: _,
        kind_requested: _,
        limits: _,
        mount_spec: _,
        network_policy: _,
        credential_handles: _,
        endpoint_config: _,
        lifetime: _,
        extra_env: _,
        enabled: _,
        agent_brokering: _,
        agent_forward_target: _,
        agent_approval: _,
        agent_instructions: _,
    } = HarnessRecipeProto::default();
    let AgentInstructionsProto {
        command: _,
        text: _,
        off: _,
    } = AgentInstructionsProto::default();
    let NetworkPolicyProto {
        allowed_destinations: _,
        allow_http: _,
        mitm_enabled: _,
        bandwidth_cap_bps: _,
    } = NetworkPolicyProto::default();
    let EndpointConfigProto {
        base_url: _,
        api_flavor: _,
        model_override: _,
    } = EndpointConfigProto::default();
    let expected: BTreeSet<&str> = [
        "name",
        "recipe_version",
        "setup_command",
        "entrypoint",
        "kind_requested",
        "limits",
        "mount_spec",
        "network_policy.allowed_destinations",
        "network_policy.allow_http",
        "network_policy.mitm_enabled",
        "network_policy.bandwidth_cap_bps",
        "credential_handles",
        "endpoint_config.base_url",
        "endpoint_config.api_flavor",
        "endpoint_config.model_override",
        "lifetime",
        "extra_env",
        "enabled",
        "agent_brokering",
        "agent_forward_target",
        "agent_approval",
        "agent_instructions.command",
        "agent_instructions.text",
        "agent_instructions.off",
    ]
    .into_iter()
    .collect();
    let vocabulary: BTreeSet<&str> = VOCABULARY.iter().map(|(n, _)| *n).collect();
    assert_eq!(vocabulary, expected);
    assert_eq!(vocabulary.len(), VOCABULARY.len(), "a duplicate name");
    let sorted: Vec<&str> = VOCABULARY.iter().map(|(n, _)| *n).collect();
    assert!(sorted.is_sorted(), "VOCABULARY is kept sorted");
    // `extra_env` is the one changed-only field with a change entry.
    assert!(VOCABULARY.contains(&("extra_env", FieldClass::ChangedOnly)));
}

#[test]
fn a_changed_field_carries_a_change_entry_iff_value_recorded() {
    // Mutate everything at once; every value-recorded field has an entry,
    // and no changed-only field except extra_env (names) does.
    let new = edited(|r| {
        r.name = "n".into();
        r.recipe_version = "9".into();
        r.setup_command = None;
        r.entrypoint = vec!["x".into()];
        r.kind_requested = SandboxKindRequest::Wasm;
        r.limits.memory_bytes = 1;
        r.mount_spec.pop();
        r.network_policy.allowed_destinations.pop();
        r.network_policy.allow_http = true;
        r.network_policy.mitm_enabled = true;
        r.network_policy.bandwidth_cap_bps = Some(5);
        r.credential_handles.push(CredentialHandleRef {
            credential_id: CredentialId(Uuid::from_u128(3)),
            operation: CredentialOperation::Generic,
            env_name: "C".into(),
        });
        r.agent_brokering = true;
        r.agent_forward_target = Some("0b5c2d3e-1111-4222-8333-444455556666".into());
        r.agent_approval = AgentApproval::Prompt;
        r.agent_instructions = Some(AgentInstructions {
            command: "a-command".into(),
            text: Some("a text".into()),
            off: true,
        });
        r.endpoint_config.base_url = "http://localhost:1".into();
        r.endpoint_config.api_flavor = ApiFlavor::OpenAiCompatible;
        r.endpoint_config.model_override = None;
        r.lifetime = Lifetime::OneShot;
        r.extra_env.push(RecipeEnvEntry {
            name: "NEW".into(),
            value: "v".into(),
        });
        r.enabled = false;
        r.mount_spec.push(RecipeMount {
            role: MountRole::Workspace,
            guest_path: PathBuf::from("/data"),
            read_write: false,
        });
    });
    let d = diff(&base(), &new);
    let names: Vec<&str> = VOCABULARY.iter().map(|(n, _)| *n).collect();
    assert_eq!(d.changed_fields, names, "every field changed");
    let with_entries: Vec<&str> = d.changes.iter().map(|c| c.field).collect();
    let expected: Vec<&str> = VOCABULARY
        .iter()
        .filter(|(n, c)| *c == FieldClass::ValueRecorded || *n == "extra_env")
        .map(|(n, _)| *n)
        .collect();
    assert_eq!(with_entries, expected);
}
