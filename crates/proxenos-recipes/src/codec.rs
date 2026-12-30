// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `prost` encode/decode for [`HarnessRecipe`] (the `recipes` table's
//! `descriptor_blob` and the recipe-RPC wire form).
//!
//! Tag numbers in `proto/recipes.proto` are **append-only forever** (per
//! CLAUDE.md normative-invariant). Encode validates before encoding;
//! decode re-validates after mapping — a blob round-trip can never smuggle
//! an invalid descriptor (the `proxenos-pools` codec discipline).
//!
//! Cross-crate reuse keeps shared wire shapes in lockstep:
//! [`proxenos_capabilities::network_policy_to_proto`] /
//! [`proto_to_network_policy`](proxenos_capabilities::proto_to_network_policy)
//! for the embedded policy, [`proxenos_capabilities::cred_op_to_proto`] /
//! [`proto_to_cred_op`](proxenos_capabilities::proto_to_cred_op) for
//! credential operations, and
//! [`proxenos_sandbox::codec::limits_to_proto`] /
//! [`proto_to_limits`](proxenos_sandbox::codec::proto_to_limits) +
//! [`kind_request_to_proto`](proxenos_sandbox::codec::kind_request_to_proto) /
//! [`proto_to_kind_request`](proxenos_sandbox::codec::proto_to_kind_request)
//! for the sandbox-owned shapes.

use crate::error::RecipeError;
use crate::types::{
    AgentInstructions, ApiFlavor, CredentialHandleRef, EndpointConfig, HarnessRecipe, Lifetime,
    MountRole, RecipeEnvEntry, RecipeMount,
};
use prost::Message;
use proxenos_proto::recipes as proto;
use proxenos_types::{CredentialId, RecipeId};
use std::path::PathBuf;
use uuid::Uuid;

/// Encode a validated [`HarnessRecipe`] to the prost wire form persisted
/// in `recipes.descriptor_blob`.
pub fn encode_recipe(r: &HarnessRecipe) -> Result<Vec<u8>, RecipeError> {
    r.validate()?;
    Ok(recipe_to_proto(r).encode_to_vec())
}

/// Decode a [`HarnessRecipe`] from `recipes.descriptor_blob`, re-validating
/// after the mapping.
pub fn decode_recipe(bytes: &[u8]) -> Result<HarnessRecipe, RecipeError> {
    let p = proto::HarnessRecipeProto::decode(bytes)?;
    let r = proto_to_recipe(p)?;
    r.validate()?;
    Ok(r)
}

/// Map a [`HarnessRecipe`] to its prost wire message. The 4.5 recipe RPCs
/// carry `HarnessRecipeProto` typed (the pool precedent), so the kernel
/// dispatch layer needs this conversion in addition to the byte-blob
/// [`encode_recipe`]. Does NOT validate (encode/the registry validate at
/// their boundaries); the mapping is total.
pub fn recipe_to_proto(r: &HarnessRecipe) -> proto::HarnessRecipeProto {
    proto::HarnessRecipeProto {
        id: r.id.0.to_string(),
        name: r.name.clone(),
        recipe_version: r.recipe_version.clone(),
        setup_command: r
            .setup_command
            .as_ref()
            .map(|argv| proto::SetupCommandProto { argv: argv.clone() }),
        entrypoint: r.entrypoint.clone(),
        kind_requested: proxenos_sandbox::codec::kind_request_to_proto(r.kind_requested),
        limits: Some(proxenos_sandbox::codec::limits_to_proto(&r.limits)),
        mount_spec: r.mount_spec.iter().map(mount_to_proto).collect(),
        network_policy: Some(proxenos_capabilities::network_policy_to_proto(
            &r.network_policy,
        )),
        agent_brokering: r.agent_brokering,
        agent_forward_target: r.agent_forward_target.clone().unwrap_or_default(),
        // `Deny` is the proto zero, so a deny recipe carries no field 27 and
        // hashes as it did before gortyn/phase-6.
        agent_approval: proxenos_capabilities::agent_approval_to_proto(r.agent_approval) as i32,
        agent_instructions: r
            .agent_instructions
            .as_ref()
            .map(|n| proto::AgentInstructionsProto {
                command: n.command.clone(),
                text: n.text.clone(),
                off: n.off,
            }),
        credential_handles: r
            .credential_handles
            .iter()
            .map(handle_ref_to_proto)
            .collect(),
        endpoint_config: Some(endpoint_to_proto(&r.endpoint_config)),
        lifetime: lifetime_to_proto(r.lifetime) as i32,
        extra_env: r
            .extra_env
            .iter()
            .map(|e| proto::RecipeEnvEntryProto {
                name: e.name.clone(),
                value: e.value.clone(),
            })
            .collect(),
        enabled: r.enabled,
    }
}

/// Map a prost [`HarnessRecipeProto`](proto::HarnessRecipeProto) to a
/// [`HarnessRecipe`], rejecting `*_UNSPECIFIED` enums, absent required
/// sub-messages, and non-UUID id fields. Does NOT run the domain
/// [`validate`](HarnessRecipe::validate) — the typed RPC path (4.5) hands
/// the result to the registry, whose `encode_recipe` validates before the
/// write; the blob path's [`decode_recipe`] re-validates explicitly.
pub fn proto_to_recipe(p: proto::HarnessRecipeProto) -> Result<HarnessRecipe, RecipeError> {
    let limits = match &p.limits {
        Some(l) => proxenos_sandbox::codec::proto_to_limits(l),
        None => return Err(RecipeError::InvalidEncoding("limits missing")),
    };
    let network_policy = match p.network_policy {
        Some(np) => proxenos_capabilities::proto_to_network_policy(np)?,
        None => return Err(RecipeError::InvalidEncoding("network_policy missing")),
    };
    let endpoint_config = match p.endpoint_config {
        Some(e) => proto_to_endpoint(e)?,
        None => return Err(RecipeError::InvalidEncoding("endpoint_config missing")),
    };
    Ok(HarnessRecipe {
        id: RecipeId(parse_uuid(&p.id, "recipe id is not a UUID")?),
        name: p.name,
        recipe_version: p.recipe_version,
        setup_command: p.setup_command.map(|s| s.argv),
        entrypoint: p.entrypoint,
        kind_requested: proxenos_sandbox::codec::proto_to_kind_request(p.kind_requested),
        limits,
        mount_spec: p
            .mount_spec
            .into_iter()
            .map(proto_to_mount)
            .collect::<Result<Vec<_>, _>>()?,
        network_policy,
        agent_brokering: p.agent_brokering,
        agent_forward_target: (!p.agent_forward_target.is_empty())
            .then_some(p.agent_forward_target),
        // Absent (every pre-phase-6 descriptor) is the zero, `Deny`. A rung
        // this build does not know is refused, never narrowed.
        agent_approval: proxenos_capabilities::proto_to_agent_approval(p.agent_approval)
            .map_err(|_| RecipeError::InvalidEncoding("agent_approval is not a known rung"))?,
        agent_instructions: p.agent_instructions.map(|n| AgentInstructions {
            command: n.command,
            text: n.text,
            off: n.off,
        }),
        credential_handles: p
            .credential_handles
            .into_iter()
            .map(proto_to_handle_ref)
            .collect::<Result<Vec<_>, _>>()?,
        endpoint_config,
        lifetime: proto_to_lifetime(p.lifetime)?,
        extra_env: p
            .extra_env
            .into_iter()
            .map(|e| RecipeEnvEntry {
                name: e.name,
                value: e.value,
            })
            .collect(),
        enabled: p.enabled,
    })
}

fn mount_to_proto(m: &RecipeMount) -> proto::RecipeMountProto {
    proto::RecipeMountProto {
        role: mount_role_to_proto(m.role) as i32,
        guest_path: m.guest_path.to_string_lossy().into_owned(),
        read_write: m.read_write,
    }
}

fn proto_to_mount(p: proto::RecipeMountProto) -> Result<RecipeMount, RecipeError> {
    Ok(RecipeMount {
        role: proto_to_mount_role(p.role)?,
        guest_path: PathBuf::from(p.guest_path),
        read_write: p.read_write,
    })
}

/// Map a domain [`MountRole`] to its wire enum. Public for the same
/// reason as [`proto_to_mount_role`]: `LaunchRecipe` clients carry
/// mount roles on the wire (one host path per role).
pub fn mount_role_to_proto(r: MountRole) -> proto::MountRoleProto {
    use proto::MountRoleProto as P;
    match r {
        MountRole::Workspace => P::MountRoleWorkspace,
        MountRole::Harness => P::MountRoleHarness,
    }
}

/// Map a wire [`MountRoleProto`](proto::MountRoleProto) discriminant
/// (`i32`) to a domain [`MountRole`], rejecting `UNSPECIFIED`/unknown. The
/// 4.5 `LaunchRecipe` RPC carries mount roles on the wire (one host path
/// per role), so the dispatch layer needs this beyond the embedded
/// `mount_spec` decode.
pub fn proto_to_mount_role(i: i32) -> Result<MountRole, RecipeError> {
    use proto::MountRoleProto as P;
    match P::try_from(i) {
        Ok(P::MountRoleWorkspace) => Ok(MountRole::Workspace),
        Ok(P::MountRoleHarness) => Ok(MountRole::Harness),
        _ => Err(RecipeError::InvalidEncoding(
            "mount role UNSPECIFIED or unknown",
        )),
    }
}

fn handle_ref_to_proto(h: &CredentialHandleRef) -> proto::CredentialHandleRefProto {
    proto::CredentialHandleRefProto {
        credential_id: h.credential_id.0.to_string(),
        operation: Some(proxenos_capabilities::cred_op_to_proto(&h.operation)),
        env_name: h.env_name.clone(),
    }
}

fn proto_to_handle_ref(
    p: proto::CredentialHandleRefProto,
) -> Result<CredentialHandleRef, RecipeError> {
    let operation = match p.operation {
        Some(op) => proxenos_capabilities::proto_to_cred_op(op)?,
        None => {
            return Err(RecipeError::InvalidEncoding(
                "credential handle operation missing",
            ));
        }
    };
    Ok(CredentialHandleRef {
        credential_id: CredentialId(parse_uuid(&p.credential_id, "credential_id is not a UUID")?),
        operation,
        env_name: p.env_name,
    })
}

fn endpoint_to_proto(e: &EndpointConfig) -> proto::EndpointConfigProto {
    proto::EndpointConfigProto {
        base_url: e.base_url.clone(),
        api_flavor: api_flavor_to_proto(e.api_flavor) as i32,
        model_override: e.model_override.clone().unwrap_or_default(),
    }
}

fn proto_to_endpoint(p: proto::EndpointConfigProto) -> Result<EndpointConfig, RecipeError> {
    Ok(EndpointConfig {
        base_url: p.base_url,
        api_flavor: proto_to_api_flavor(p.api_flavor)?,
        model_override: if p.model_override.is_empty() {
            None
        } else {
            Some(p.model_override)
        },
    })
}

fn api_flavor_to_proto(f: ApiFlavor) -> proto::ApiFlavorProto {
    use proto::ApiFlavorProto as P;
    match f {
        ApiFlavor::Anthropic => P::ApiFlavorAnthropic,
        ApiFlavor::OpenAiCompatible => P::ApiFlavorOpenaiCompatible,
    }
}

fn proto_to_api_flavor(i: i32) -> Result<ApiFlavor, RecipeError> {
    use proto::ApiFlavorProto as P;
    match P::try_from(i) {
        Ok(P::ApiFlavorAnthropic) => Ok(ApiFlavor::Anthropic),
        Ok(P::ApiFlavorOpenaiCompatible) => Ok(ApiFlavor::OpenAiCompatible),
        _ => Err(RecipeError::InvalidEncoding(
            "api flavor UNSPECIFIED or unknown",
        )),
    }
}

fn lifetime_to_proto(l: Lifetime) -> proto::LifetimeProto {
    use proto::LifetimeProto as P;
    match l {
        Lifetime::Session => P::LifetimeSession,
        Lifetime::OneShot => P::LifetimeOneShot,
    }
}

fn proto_to_lifetime(i: i32) -> Result<Lifetime, RecipeError> {
    use proto::LifetimeProto as P;
    match P::try_from(i) {
        Ok(P::LifetimeSession) => Ok(Lifetime::Session),
        Ok(P::LifetimeOneShot) => Ok(Lifetime::OneShot),
        _ => Err(RecipeError::InvalidEncoding(
            "lifetime UNSPECIFIED or unknown",
        )),
    }
}

fn parse_uuid(s: &str, not_a_uuid_msg: &'static str) -> Result<Uuid, RecipeError> {
    Uuid::parse_str(s).map_err(|_| RecipeError::InvalidEncoding(not_a_uuid_msg))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_capabilities::{
        AgentApproval, AllowedDestination, CredentialOperation, DnsHostPattern, NetworkPolicy,
        Protocol,
    };
    use proxenos_sandbox::{ResourceLimits, SandboxKindRequest};
    use std::time::Duration;

    fn policy() -> NetworkPolicy {
        NetworkPolicy::new(
            vec![
                AllowedDestination::new(
                    DnsHostPattern::parse("registry.npmjs.org").unwrap(),
                    vec![443],
                    vec![Protocol::Https],
                )
                .unwrap(),
                AllowedDestination::new(
                    DnsHostPattern::parse("github.com").unwrap(),
                    vec![],
                    vec![Protocol::Https],
                )
                .unwrap(),
            ],
            false,
            false,
            None,
        )
        .unwrap()
    }

    fn limits() -> ResourceLimits {
        ResourceLimits {
            memory_bytes: 4 * 1024 * 1024 * 1024,
            cpu_millicores: 2000,
            pids_max: Some(512),
            wall_time: Duration::from_secs(4 * 60 * 60),
            wasm_fuel: None,
            wasm_epoch_deadline_ms: None,
        }
    }

    fn sample() -> HarnessRecipe {
        HarnessRecipe {
            id: RecipeId(Uuid::from_u128(0x11)),
            name: "claude-code".into(),
            recipe_version: "1".into(),
            setup_command: Some(vec![
                "npm".into(),
                "install".into(),
                "-g".into(),
                "@anthropic-ai/claude-code".into(),
            ]),
            entrypoint: vec!["claude".into()],
            kind_requested: SandboxKindRequest::Unknown(1),
            limits: limits(),
            mount_spec: vec![
                RecipeMount {
                    role: MountRole::Workspace,
                    guest_path: PathBuf::from("/workspace"),
                    read_write: true,
                },
                RecipeMount {
                    role: MountRole::Harness,
                    guest_path: PathBuf::from("/harness"),
                    read_write: true,
                },
            ],
            network_policy: policy(),
            agent_brokering: false,
            agent_forward_target: None,
            agent_approval: AgentApproval::Deny,
            agent_instructions: None,
            credential_handles: vec![CredentialHandleRef {
                credential_id: CredentialId(Uuid::from_u128(0x22)),
                operation: CredentialOperation::EnvInject("GIT_TOKEN".into()),
                env_name: "GIT_TOKEN".into(),
            }],
            endpoint_config: EndpointConfig {
                base_url: "http://127.0.0.1:8080/v1".into(),
                api_flavor: ApiFlavor::Anthropic,
                model_override: Some("Qwen3.6-35B-A3B-OptiQ-4bit".into()),
            },
            lifetime: Lifetime::Session,
            extra_env: vec![RecipeEnvEntry {
                name: "NO_COLOR".into(),
                value: "1".into(),
            }],
            enabled: true,
        }
    }

    fn roundtrip(r: &HarnessRecipe) -> HarnessRecipe {
        decode_recipe(&encode_recipe(r).expect("encode")).expect("decode")
    }

    #[test]
    fn full_recipe_roundtrips() {
        let r = sample();
        assert_eq!(roundtrip(&r), r);
    }

    /// A descriptor with no kind asks for the VM and is stored as that; a number
    /// that names no kind is kept as it is.
    #[test]
    fn a_recipe_with_no_kind_is_stored_as_the_platforms_own() {
        use proxenos_proto::sandbox::SandboxKindRequestProto as P;
        for (sent, stored) in [
            (
                P::SandboxKindRequestUnspecified as i32,
                P::SandboxKindRequestNativeVm as i32,
            ),
            (1, 1),
            (99, 99),
        ] {
            let mut wire = recipe_to_proto(&sample());
            wire.kind_requested = sent;
            let decoded = proto_to_recipe(wire).unwrap();
            assert_eq!(recipe_to_proto(&decoded).kind_requested, stored, "{sent}");
        }
    }

    #[test]
    fn minimal_recipe_roundtrips() {
        let r = HarnessRecipe {
            setup_command: None,
            mount_spec: vec![],
            agent_brokering: false,
            agent_forward_target: None,
            agent_approval: AgentApproval::Deny,
            agent_instructions: None,
            credential_handles: vec![],
            extra_env: vec![],
            endpoint_config: EndpointConfig {
                base_url: "https://example.test/v1".into(),
                api_flavor: ApiFlavor::OpenAiCompatible,
                model_override: None,
            },
            lifetime: Lifetime::OneShot,
            enabled: false,
            ..sample()
        };
        assert_eq!(roundtrip(&r), r);
    }

    /// A canonical device uuid, the only spelling a recipe may carry.
    const FORWARD_TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

    /// gortyn/4.3 (P4-33): the target round-trips, and `""` on the wire is
    /// `None` in the domain — which is what makes the absent field below
    /// decode to the local upstream.
    #[test]
    fn agent_forward_target_roundtrips_and_empty_is_none() {
        let mut r = sample();
        r.agent_brokering = true;
        r.agent_forward_target = Some(FORWARD_TARGET.into());
        assert_eq!(roundtrip(&r), r);
        assert_eq!(
            recipe_to_proto(&r).agent_forward_target,
            FORWARD_TARGET,
            "the wire carries the uuid verbatim"
        );

        r.agent_forward_target = None;
        assert_eq!(roundtrip(&r), r);
        assert!(
            recipe_to_proto(&r).agent_forward_target.is_empty(),
            "absent encodes as the empty string"
        );
    }

    /// gortyn/4.3 (P4-33): **the old-descriptor pin.** Recipes are a prost
    /// BLOB re-decoded on every read, so an already-stored descriptor — one
    /// encoded before field 26 existed — must decode ABSENT and hash the
    /// same. The blob is built by encoding a recipe that does not set the
    /// field, which is byte-identical to what a pre-4.3 daemon wrote (prost
    /// omits an empty `string`), and the hash comparison is what proves no
    /// stored recipe's `content_hash` moved.
    #[test]
    fn a_descriptor_without_field_26_decodes_absent_and_hashes_unchanged() {
        let before = sample();
        assert!(before.agent_forward_target.is_none());
        let blob = encode_recipe(&before).expect("encode");
        assert!(
            !blob.windows(2).any(|w| w[0] == 0xD2 && w[1] == 0x01),
            "an absent field 26 must not appear on the wire at all"
        );

        let decoded = decode_recipe(&blob).expect("decode");
        assert_eq!(decoded.agent_forward_target, None);
        assert_eq!(decoded, before);
        assert_eq!(
            crate::content_hash(&decoded).unwrap(),
            crate::content_hash(&before).unwrap(),
            "an untouched recipe's content hash does not move"
        );

        // And a recipe that SETS the field does hash differently — otherwise
        // the assertion above would hold vacuously.
        let mut after = sample();
        after.agent_brokering = true;
        after.agent_forward_target = Some(FORWARD_TARGET.into());
        assert_ne!(
            crate::content_hash(&after).unwrap(),
            crate::content_hash(&before).unwrap()
        );
    }

    /// gortyn/phase-6 (P6-18): **the old-descriptor pin for field 27.** A
    /// recipe that says nothing about approval — every descriptor stored
    /// before the field existed — decodes to `Deny` and hashes the same,
    /// because `Deny` is the proto zero and prost omits it: the field never
    /// appears on the wire. A `Prompt` recipe round-trips and DOES hash
    /// differently, so the first half cannot hold vacuously.
    #[test]
    fn a_descriptor_without_field_27_decodes_deny_and_hashes_unchanged() {
        // SC-F03: an independent pre-field-27 wire fixture, encoded by
        // protoc with the schemas at 993236b4. Its textproto input lives
        // beside it. Comparing two current-code hashes cannot pin history.
        let legacy = include_bytes!("../tests/vectors/recipe-before-approval.bin");
        let historical = decode_recipe(legacy).expect("pre-phase-6 descriptor");
        assert_eq!(historical.agent_approval, AgentApproval::Deny);
        assert!(historical.agent_brokering);
        assert_eq!(encode_recipe(&historical).unwrap(), legacy);
        assert_eq!(
            crate::content_hash(&historical).unwrap(),
            "30eee27f5010ee6965c713dc254dad71ed1d63aaacd69d43c4cfe381ccb006ff",
            "the stored recipe's pre-phase-6 hash must not move"
        );

        let before = sample();
        assert_eq!(before.agent_approval, AgentApproval::Deny);
        let blob = encode_recipe(&before).expect("encode");
        assert!(
            !blob.windows(2).any(|w| w[0] == 0xD8 && w[1] == 0x01),
            "a deny recipe must not carry field 27 on the wire at all"
        );
        let decoded = decode_recipe(&blob).expect("decode");
        assert_eq!(decoded.agent_approval, AgentApproval::Deny);
        assert_eq!(decoded, before);
        assert_eq!(
            crate::content_hash(&decoded).unwrap(),
            crate::content_hash(&before).unwrap(),
            "an untouched recipe's content hash does not move"
        );

        let mut prompt = sample();
        prompt.agent_brokering = true;
        prompt.agent_approval = AgentApproval::Prompt;
        assert_eq!(roundtrip(&prompt), prompt);
        assert_eq!(
            recipe_to_proto(&prompt).agent_approval,
            proxenos_proto::capabilities::AgentApprovalProto::AgentApprovalPrompt as i32
        );
        let mut brokered_deny = sample();
        brokered_deny.agent_brokering = true;
        assert_ne!(
            crate::content_hash(&prompt).unwrap(),
            crate::content_hash(&brokered_deny).unwrap(),
            "the rung is part of what the hash commits to"
        );
    }

    /// future/0214: **the old-descriptor pin for field 28.** The same stored
    /// blob from before the field decodes to no instructions and keeps its bytes and
    /// its hash; a recipe that has them hashes differently.
    #[test]
    fn a_descriptor_without_field_28_decodes_to_no_instructions_and_hashes_unchanged() {
        let legacy = include_bytes!("../tests/vectors/recipe-before-approval.bin");
        let historical = decode_recipe(legacy).expect("a descriptor from before the field");
        assert_eq!(historical.agent_instructions, None);
        assert_eq!(encode_recipe(&historical).unwrap(), legacy);
        assert_eq!(
            crate::content_hash(&historical).unwrap(),
            "30eee27f5010ee6965c713dc254dad71ed1d63aaacd69d43c4cfe381ccb006ff",
        );
        let instructed = HarnessRecipe {
            agent_instructions: Some(instructions(None)),
            ..historical.clone()
        };
        assert_ne!(
            crate::content_hash(&instructed).unwrap(),
            crate::content_hash(&historical).unwrap()
        );
    }

    fn instructions(text: Option<&str>) -> AgentInstructions {
        AgentInstructions {
            command: "printf '%s\\n' \"$PROXENOS_INSTRUCTIONS\" > instructions.md\n".into(),
            text: text.map(Into::into),
            off: false,
        }
    }

    fn switched_off(text: Option<&str>) -> AgentInstructions {
        AgentInstructions {
            off: true,
            ..instructions(text)
        }
    }

    /// The default text, no text and an own text are three things on the wire
    /// and in the hash, each also when it is switched off, and none of them is a
    /// recipe without instructions.
    #[test]
    fn the_instructions_default_empty_and_own_text_stay_apart() {
        let own = "two\nlines, a \"quote\" and $HOME";
        let states = [
            None,
            Some(instructions(None)),
            Some(instructions(Some(""))),
            Some(instructions(Some(own))),
            Some(switched_off(None)),
            Some(switched_off(Some(""))),
            Some(switched_off(Some(own))),
        ];
        let mut hashes = std::collections::HashSet::new();
        for agent_instructions in states {
            let r = HarnessRecipe {
                agent_instructions: agent_instructions.clone(),
                ..sample()
            };
            assert_eq!(roundtrip(&r).agent_instructions, agent_instructions);
            assert!(
                hashes.insert(crate::content_hash(&r).unwrap()),
                "{agent_instructions:?} hashes like another state"
            );
        }
    }

    /// Instructions that are on are stored as before there was a switch, so no
    /// stored recipe's hash changes.
    #[test]
    fn instructions_that_are_on_store_no_switch() {
        let on = recipe_to_proto(&HarnessRecipe {
            agent_instructions: Some(instructions(Some("mine"))),
            ..sample()
        });
        let sent = on.agent_instructions.unwrap().encode_to_vec();
        let mut before = Vec::new();
        prost::encoding::string::encode(1, &instructions(None).command, &mut before);
        prost::encoding::string::encode(2, &"mine".to_string(), &mut before);
        assert_eq!(sent, before);
        // The field's number in the recipe, too: a new name must not move it.
        let alone = proto::HarnessRecipeProto {
            agent_instructions: recipe_to_proto(&HarnessRecipe {
                agent_instructions: Some(instructions(Some("mine"))),
                ..sample()
            })
            .agent_instructions,
            ..Default::default()
        };
        let mut field_28 = Vec::new();
        prost::encoding::bytes::encode(28, &before, &mut field_28);
        assert_eq!(alone.encode_to_vec(), field_28);
    }

    /// A rung this build does not know is refused on decode — never narrowed
    /// to `Deny`, which would launch a sandbox under a different rung than
    /// the stored recipe declares.
    #[test]
    fn decode_refuses_an_unknown_approval_rung() {
        let mut p = recipe_to_proto(&HarnessRecipe {
            agent_brokering: true,
            ..sample()
        });
        p.agent_approval = 2;
        let err = decode_recipe(&p.encode_to_vec()).expect_err("an unknown rung");
        assert!(
            err.to_string()
                .contains("agent_approval is not a known rung"),
            "{err}"
        );
    }

    #[test]
    fn setup_command_none_and_some_are_distinct() {
        let none = HarnessRecipe {
            setup_command: None,
            ..sample()
        };
        assert_eq!(roundtrip(&none).setup_command, None);
        let some = sample();
        assert_eq!(
            roundtrip(&some).setup_command.as_deref().map(<[_]>::len),
            Some(4)
        );
    }

    #[test]
    fn model_override_none_roundtrips_as_none() {
        let r = HarnessRecipe {
            endpoint_config: EndpointConfig {
                model_override: None,
                ..sample().endpoint_config
            },
            ..sample()
        };
        assert_eq!(roundtrip(&r).endpoint_config.model_override, None);
    }

    type Mutation = fn(&mut HarnessRecipe);

    #[test]
    fn encode_rejects_invalid_descriptor() {
        let cases: Vec<(Mutation, &str)> = vec![
            (|r| r.name = "  ".into(), "name is empty"),
            (|r| r.recipe_version = String::new(), "recipe_version"),
            (|r| r.setup_command = Some(vec![]), "setup_command"),
            (|r| r.entrypoint = vec![], "entrypoint is empty"),
            (
                |r| r.mount_spec[0].guest_path = PathBuf::from("relative/path"),
                "not absolute",
            ),
            (
                |r| r.mount_spec[1].guest_path = PathBuf::from("/workspace"),
                "duplicate mount",
            ),
            (
                |r| r.credential_handles[0].env_name = String::new(),
                "env_name is empty",
            ),
            (
                |r| r.endpoint_config.base_url = "ftp://example.test".into(),
                "http(s)",
            ),
            (
                |r| r.endpoint_config.base_url = "not a url".into(),
                "http(s)",
            ),
            (
                |r| r.endpoint_config.model_override = Some(String::new()),
                "model_override",
            ),
            (
                |r| {
                    r.extra_env.push(RecipeEnvEntry {
                        name: "NO_COLOR".into(),
                        value: "2".into(),
                    })
                },
                "duplicate extra_env",
            ),
            (
                |r| {
                    r.agent_instructions = Some(AgentInstructions {
                        command: " \n".into(),
                        text: None,
                        off: false,
                    })
                },
                "command is blank",
            ),
            (
                |r| {
                    r.agent_instructions = Some(AgentInstructions {
                        command: "x".repeat(crate::AGENT_INSTRUCTIONS_MAX_BYTES + 1),
                        text: None,
                        off: false,
                    })
                },
                "over 16 KiB",
            ),
            (
                |r| {
                    r.agent_instructions = Some(instructions(Some(
                        &"x".repeat(crate::AGENT_INSTRUCTIONS_MAX_BYTES + 1),
                    )))
                },
                "over 16 KiB",
            ),
            (
                |r| {
                    r.agent_instructions = Some(AgentInstructions {
                        command: "true\0".into(),
                        text: None,
                        off: false,
                    })
                },
                "NUL",
            ),
            (
                |r| r.agent_instructions = Some(instructions(Some("a\0b"))),
                "NUL",
            ),
            (
                |r| r.network_policy.allowed_destinations.clear(),
                "no destinations",
            ),
            (
                |r| r.network_policy.bandwidth_cap_bps = Some(0),
                "bandwidth_cap_bps",
            ),
            // gortyn/4.3: a forward target declares WHICH SEAT the recipe's
            // agent door reaches, so it is meaningless without the door.
            (
                |r| r.agent_forward_target = Some(FORWARD_TARGET.into()),
                "agent_forward_target requires agent_brokering",
            ),
            // Refused, not canonicalized: `content_hash` is over the encoded
            // descriptor, so rewriting a spelling would move the hash of a
            // recipe nobody edited.
            (
                |r| {
                    r.agent_brokering = true;
                    r.agent_forward_target = Some(FORWARD_TARGET.to_uppercase());
                },
                "not a canonical device uuid",
            ),
            (
                |r| {
                    r.agent_brokering = true;
                    r.agent_forward_target = Some(FORWARD_TARGET.replace('-', ""));
                },
                "not a canonical device uuid",
            ),
            (
                |r| {
                    r.agent_brokering = true;
                    r.agent_forward_target = Some("odin-dev".into());
                },
                "not a canonical device uuid",
            ),
            (
                |r| {
                    r.agent_brokering = true;
                    r.agent_forward_target = Some(String::new());
                },
                "not a canonical device uuid",
            ),
            // gortyn/phase-6 (P6-18): asking needs the local door it asks
            // through — none without brokering, and a forwarding door's
            // verdict is the key-holding seat's, whose tenant never prompts.
            (
                |r| r.agent_approval = AgentApproval::Prompt,
                "agent_approval prompt requires agent_brokering",
            ),
            (
                |r| {
                    r.agent_brokering = true;
                    r.agent_forward_target = Some(FORWARD_TARGET.into());
                    r.agent_approval = AgentApproval::Prompt;
                },
                "agent_approval prompt is refused beside agent_forward_target",
            ),
        ];
        for (mutate, expect) in cases {
            let mut r = sample();
            mutate(&mut r);
            let err = encode_recipe(&r).expect_err("expected validation failure");
            assert!(
                err.to_string().contains(expect),
                "expected error containing {expect:?}, got: {err}"
            );
        }
    }

    #[test]
    fn decode_rejects_unspecified_enums_and_missing_submessages() {
        let valid = recipe_to_proto(&sample());

        let mut p = valid.clone();
        p.lifetime = 0;
        assert!(decode_recipe(&p.encode_to_vec()).is_err());

        let mut p = valid.clone();
        p.endpoint_config.as_mut().unwrap().api_flavor = 0;
        assert!(decode_recipe(&p.encode_to_vec()).is_err());

        let mut p = valid.clone();
        p.mount_spec[0].role = 0;
        assert!(decode_recipe(&p.encode_to_vec()).is_err());

        let mut p = valid.clone();
        p.limits = None;
        assert!(decode_recipe(&p.encode_to_vec()).is_err());

        let mut p = valid.clone();
        p.network_policy = None;
        assert!(decode_recipe(&p.encode_to_vec()).is_err());

        let mut p = valid.clone();
        p.endpoint_config = None;
        assert!(decode_recipe(&p.encode_to_vec()).is_err());

        let mut p = valid.clone();
        p.id = "not-a-uuid".into();
        assert!(decode_recipe(&p.encode_to_vec()).is_err());

        let mut p = valid.clone();
        p.credential_handles[0].operation = None;
        assert!(decode_recipe(&p.encode_to_vec()).is_err());
    }
}
