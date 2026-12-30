// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What an in-place recipe update changed: the body of `recipe.updated`
//! (release-readiness T13, `future/0268`).
//!
//! [`diff`] is pure and is the ONLY producer of the row's `changed_fields`
//! and `changes`; the registry calls it inside the update and the caller never
//! supplies it. It is a DIFF, never a verdict: nothing here says whether an
//! edit widened anything (the operator's 2026-10-19 ruling). The recorded
//! old → new values let a reader decide that.
//!
//! **Every descriptor field is classified** (`changed_fields` names it, from
//! the append-only [`VOCABULARY`]): *value-recorded* fields also carry old →
//! new values (a scalar's canonical text, or a set field's added/removed
//! member texts); *changed-only* fields carry the name alone (the agent
//! instructions as two names, their command and their text). `extra_env` is
//! changed-only with one exception: its added/removed env NAMES ride a
//! change entry, never a value (a pasted literal can be a token).
//! `endpoint_config.base_url` is recorded without its query, fragment, user name
//! and password, for the same reason. `id` is
//! outside the vocabulary: an update targets it and never changes it.
//!
//! [`diff`] destructures `HarnessRecipe`, `NetworkPolicy`, `EndpointConfig` and `AgentInstructions`
//! with no `..`, so a field added to any of them does not compile until it is
//! classified here. The other sub-values (`ResourceLimits`, mounts, credential
//! refs, env entries, the setup command) compare WHOLE through their domain
//! `PartialEq`, so a field added inside one is caught by its parent's entry.
//!
//! **Member texts are one-to-one with their records:** every component is
//! written `<byte length>:<text>` and components are joined by `;`, so two
//! distinct records never share a text (a collision would empty `added` and
//! hide a change).

use crate::types::{
    AgentInstructions, CredentialHandleRef, EndpointConfig, HarnessRecipe, RecipeMount,
};
use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy};
use proxenos_sandbox::codec::{kind_request_str, limits_to_proto};
use std::collections::BTreeSet;

/// How a vocabulary field is recorded on `recipe.updated`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldClass {
    /// The name, plus old → new values (scalar texts, or set members).
    ValueRecorded,
    /// The name only (`extra_env` adds its changed env NAMES).
    ChangedOnly,
}

/// The changed-field vocabulary, each name with its class. **Append-only**
/// like the other audit discriminant sets: a name is never renamed or
/// reused, and a field added to the descriptor adds its name here.
pub const VOCABULARY: &[(&str, FieldClass)] = &[
    ("agent_approval", FieldClass::ValueRecorded),
    ("agent_brokering", FieldClass::ValueRecorded),
    ("agent_forward_target", FieldClass::ValueRecorded),
    ("agent_instructions.command", FieldClass::ChangedOnly),
    ("agent_instructions.off", FieldClass::ValueRecorded),
    ("agent_instructions.text", FieldClass::ChangedOnly),
    ("credential_handles", FieldClass::ValueRecorded),
    ("enabled", FieldClass::ValueRecorded),
    ("endpoint_config.api_flavor", FieldClass::ChangedOnly),
    ("endpoint_config.base_url", FieldClass::ValueRecorded),
    ("endpoint_config.model_override", FieldClass::ChangedOnly),
    ("entrypoint", FieldClass::ChangedOnly),
    ("extra_env", FieldClass::ChangedOnly),
    ("kind_requested", FieldClass::ValueRecorded),
    ("lifetime", FieldClass::ChangedOnly),
    ("limits", FieldClass::ValueRecorded),
    ("mount_spec", FieldClass::ValueRecorded),
    ("name", FieldClass::ValueRecorded),
    ("network_policy.allow_http", FieldClass::ValueRecorded),
    (
        "network_policy.allowed_destinations",
        FieldClass::ValueRecorded,
    ),
    (
        "network_policy.bandwidth_cap_bps",
        FieldClass::ValueRecorded,
    ),
    ("network_policy.mitm_enabled", FieldClass::ValueRecorded),
    ("recipe_version", FieldClass::ChangedOnly),
    ("setup_command", FieldClass::ChangedOnly),
];

/// One field's recorded change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldChange {
    /// The vocabulary name.
    pub field: &'static str,
    /// A scalar's canonical text before the update (`""` = absent).
    pub old_value: String,
    /// A scalar's canonical text after the update (`""` = absent).
    pub new_value: String,
    /// A set field's member texts only the new descriptor has, sorted.
    pub added: Vec<String>,
    /// A set field's member texts only the old descriptor has, sorted.
    pub removed: Vec<String>,
}

/// What an update changed. Both lists are sorted by field name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecipeDiff {
    /// Every changed vocabulary field, sorted, no duplicates.
    pub changed_fields: Vec<&'static str>,
    /// The value-recorded fields' changes, plus `extra_env`'s changed
    /// names when there are any.
    pub changes: Vec<FieldChange>,
}

/// The diff from `old` to `new`. `id` is not compared: the registry refuses
/// an update whose body id differs from the stored row's before it gets here.
pub fn diff(old: &HarnessRecipe, new: &HarnessRecipe) -> RecipeDiff {
    let HarnessRecipe {
        id: _,
        name,
        recipe_version,
        setup_command,
        entrypoint,
        kind_requested,
        limits,
        mount_spec,
        network_policy,
        credential_handles,
        agent_brokering,
        agent_forward_target,
        agent_approval,
        agent_instructions,
        endpoint_config,
        lifetime,
        extra_env,
        enabled,
    } = new;
    let NetworkPolicy {
        allowed_destinations,
        allow_http,
        mitm_enabled,
        bandwidth_cap_bps,
    } = network_policy;
    let EndpointConfig {
        base_url,
        api_flavor,
        model_override,
    } = endpoint_config;

    let mut d = Builder::default();
    d.scalar("name", &old.name, name, Clone::clone);
    d.changed_only("recipe_version", old.recipe_version != *recipe_version);
    d.changed_only("setup_command", old.setup_command != *setup_command);
    d.changed_only("entrypoint", old.entrypoint != *entrypoint);
    d.scalar("kind_requested", &old.kind_requested, kind_requested, |k| {
        kind_request_str(*k).to_owned()
    });
    d.scalar("limits", &old.limits, limits, limits_text);
    d.set("mount_spec", &old.mount_spec, mount_spec, mount_text);
    d.set(
        "network_policy.allowed_destinations",
        &old.network_policy.allowed_destinations,
        allowed_destinations,
        destination_text,
    );
    d.scalar(
        "network_policy.allow_http",
        &old.network_policy.allow_http,
        allow_http,
        bool::to_string,
    );
    d.scalar(
        "network_policy.mitm_enabled",
        &old.network_policy.mitm_enabled,
        mitm_enabled,
        bool::to_string,
    );
    d.scalar(
        "network_policy.bandwidth_cap_bps",
        &old.network_policy.bandwidth_cap_bps,
        bandwidth_cap_bps,
        |cap| cap.map(|c| c.to_string()).unwrap_or_default(),
    );
    d.set(
        "credential_handles",
        &old.credential_handles,
        credential_handles,
        credential_text,
    );
    d.scalar(
        "agent_brokering",
        &old.agent_brokering,
        agent_brokering,
        bool::to_string,
    );
    d.scalar(
        "agent_forward_target",
        &old.agent_forward_target,
        agent_forward_target,
        |t| t.clone().unwrap_or_default(),
    );
    d.scalar("agent_approval", &old.agent_approval, agent_approval, |a| {
        a.as_str().to_owned()
    });
    // Adding instructions with the default text names only the command: there is no
    // stored text on either side.
    let parts = |i: &Option<AgentInstructions>| match i.clone() {
        Some(AgentInstructions { command, text, off }) => (Some(command), text, Some(off)),
        None => (None, None, None),
    };
    let ((old_command, old_text, old_off), (new_command, new_text, new_off)) =
        (parts(&old.agent_instructions), parts(agent_instructions));
    d.changed_only("agent_instructions.command", old_command != new_command);
    // Removing them is not switching them on: the command's name says it.
    let old_off = old_off.unwrap_or(false);
    let new_off = new_off.unwrap_or(old_off);
    d.scalar(
        "agent_instructions.off",
        &old_off,
        &new_off,
        bool::to_string,
    );
    d.changed_only("agent_instructions.text", old_text != new_text);
    d.scalar(
        "endpoint_config.base_url",
        &old.endpoint_config.base_url,
        base_url,
        |url| address_text(url),
    );
    d.changed_only(
        "endpoint_config.api_flavor",
        old.endpoint_config.api_flavor != *api_flavor,
    );
    d.changed_only(
        "endpoint_config.model_override",
        old.endpoint_config.model_override != *model_override,
    );
    d.changed_only("lifetime", old.lifetime != *lifetime);
    if old.extra_env != *extra_env {
        d.changed_only("extra_env", true);
        let names = |entries: &[crate::types::RecipeEnvEntry]| -> BTreeSet<String> {
            entries.iter().map(|e| member(&[&e.name])).collect()
        };
        let (added, removed) = set_differences(names(&old.extra_env), names(extra_env));
        if !added.is_empty() || !removed.is_empty() {
            d.changes.push(FieldChange {
                field: "extra_env",
                added,
                removed,
                ..FieldChange::default()
            });
        }
    }
    d.scalar("enabled", &old.enabled, enabled, bool::to_string);
    d.finish()
}

#[derive(Default)]
struct Builder {
    changed_fields: Vec<&'static str>,
    changes: Vec<FieldChange>,
}

impl Builder {
    fn changed_only(&mut self, field: &'static str, changed: bool) {
        if changed {
            self.changed_fields.push(field);
        }
    }

    fn scalar<T: PartialEq>(
        &mut self,
        field: &'static str,
        old: &T,
        new: &T,
        text: impl Fn(&T) -> String,
    ) {
        if old != new {
            self.changed_fields.push(field);
            self.changes.push(FieldChange {
                field,
                old_value: text(old),
                new_value: text(new),
                ..FieldChange::default()
            });
        }
    }

    fn set<T: PartialEq>(
        &mut self,
        field: &'static str,
        old: &[T],
        new: &[T],
        text: impl Fn(&T) -> String,
    ) {
        if old != new {
            self.changed_fields.push(field);
            let (added, removed) = set_differences(
                old.iter().map(&text).collect(),
                new.iter().map(&text).collect(),
            );
            self.changes.push(FieldChange {
                field,
                added,
                removed,
                ..FieldChange::default()
            });
        }
    }

    fn finish(mut self) -> RecipeDiff {
        self.changed_fields.sort_unstable();
        self.changes.sort_by_key(|c| c.field);
        RecipeDiff {
            changed_fields: self.changed_fields,
            changes: self.changes,
        }
    }
}

/// `(new − old, old − new)`, each sorted (a `BTreeSet` iterates in order).
fn set_differences(old: BTreeSet<String>, new: BTreeSet<String>) -> (Vec<String>, Vec<String>) {
    (
        new.difference(&old).cloned().collect(),
        old.difference(&new).cloned().collect(),
    )
}

/// An endpoint address for the audit chain, which cannot be edited: without its
/// query and fragment, where some services take a key, and without a user name
/// and password, which a recipe from before
/// [`HarnessRecipe::check_base_url_userinfo`] can still hold. A change of only
/// those parts is still a change of the field, with two equal texts.
fn address_text(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return "(not an address)".to_owned();
    };
    let mut bare = parsed.clone();
    bare.set_query(None);
    bare.set_fragment(None);
    // These two fail only for an address without a host, which has neither.
    let _ = bare.set_username("");
    let _ = bare.set_password(None);
    if bare == parsed {
        // As it was written: a parsed address can gain a slash.
        return url.to_owned();
    }
    bare.into()
}

/// The one-to-one member text: each component `<byte length>:<text>`,
/// joined by `;`.
pub fn member(components: &[&str]) -> String {
    components
        .iter()
        .map(|c| format!("{}:{c}", c.len()))
        .collect::<Vec<_>>()
        .join(";")
}

/// The WHOLE `ResourceLimitsProto` as stored (`0` = unset), destructured so
/// a field added to it must be added here.
fn limits_text(limits: &proxenos_sandbox::ResourceLimits) -> String {
    let proxenos_proto::sandbox::ResourceLimitsProto {
        memory_bytes,
        cpu_millicores,
        pids_max,
        wall_time_ms,
        wasm_fuel,
        wasm_epoch_deadline_ms,
    } = limits_to_proto(limits);
    format!(
        "memory_bytes={memory_bytes};cpu_millicores={cpu_millicores};pids_max={pids_max};\
         wall_time_ms={wall_time_ms};wasm_fuel={wasm_fuel};\
         wasm_epoch_deadline_ms={wasm_epoch_deadline_ms}"
    )
}

/// `<role>`, `<guest_path>`, `ro|rw`.
fn mount_text(m: &RecipeMount) -> String {
    member(&[
        crate::types::mount_role_str(m.role),
        &m.guest_path.to_string_lossy(),
        if m.read_write { "rw" } else { "ro" },
    ])
}

/// The pattern kind and body, the ports (`default` when empty), the
/// protocols, and `private` when the private-address opt-in is set. Ports
/// and protocols keep their STORED order: sorting them would give
/// `[80, 443]` and `[443, 80]` one text, so a reorder inside a record
/// reads as that record removed and re-added (an over-report, never a
/// hidden change).
fn destination_text(d: &AllowedDestination) -> String {
    let (kind, host) = match &d.host_pattern {
        DnsHostPattern::Exact(h) => ("exact", h.clone()),
        DnsHostPattern::SubdomainGlob(s) => ("glob", s.clone()),
        // `#[non_exhaustive]`: a pattern kind added later still gets a
        // distinct text (its Debug form) until it is given its own arm here.
        other => ("unknown", format!("{other:?}")),
    };
    let ports = if d.ports.is_empty() {
        "default".to_owned()
    } else {
        d.ports
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(",")
    };
    let protocols: Vec<&str> = d.protocols.iter().map(|p| p.as_str()).collect();
    let protocols = protocols.join(",");
    // The private-address opt-in (future/0158) is a fifth component, written
    // only when set: a flip is then a removed + added member, never an empty
    // diff, and a row without it keeps the text it had before the field.
    if d.allow_private_addresses {
        member(&[kind, &host, &ports, &protocols, "private"])
    } else {
        member(&[kind, &host, &ports, &protocols])
    }
}

/// `<credential id>`, the operation's append-only string, `<env name>`.
fn credential_text(c: &CredentialHandleRef) -> String {
    member(&[
        &c.credential_id.0.to_string(),
        &proxenos_credentials::operation_str(&c.operation),
        &c.env_name,
    ])
}
