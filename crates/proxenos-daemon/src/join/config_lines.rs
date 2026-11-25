// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `config.toml` lines a join PRINTS for the person to paste (goal 6 as
//! print only; the join writes nothing to `config.toml`). The printed lines
//! apply the checks the later settings write will (rr-join-j2-plan-2 Q6): a
//! coordinator entry is printed only when the verified snapshot confirms it,
//! and mixed rings or missing coordinates print no coordinator at all, saying
//! why. The coordinator's id and relay come from the block's UNSIGNED hint;
//! the relay address printed is the signed set's own string.
//!
//! **Rings.** Relays are sorted by this machine's relay-subscription
//! settings, the managed suffixes of its own `[mesh.entitlement]` (the
//! daemon's default, production's, when the table is absent), as the daemon
//! will sort them. No `[mesh.entitlement]` table is ever printed. For a relay
//! outside those settings the person is pointed at that relay's notice, the
//! tester notice for the beta relays (Q6 (a): no beta constant on `main`). A
//! suffix match classifies which subscription settings apply, never who
//! operates a host, so no text here says who runs a relay.

use std::fmt::Write as _;

use proxenos_mesh_cert::AuthorizedSet;

use super::intake::CoordinatorHint;

/// What the join prints about `config.toml`: the lines, or why a coordinator
/// entry is not among them.
#[derive(Debug, PartialEq)]
pub struct Printed {
    pub text: String,
    /// `Some(reason)` when no coordinator entry was printed although the
    /// snapshot signs relays (the refusal the later write will make).
    pub unresolved: Option<String>,
    /// A coordinator hint was given but the snapshot signs no relay: the
    /// signed record decides, so the no-relay lines printed and the hint was
    /// ignored ([`IGNORED_HINT`] says so).
    pub ignored_hint: bool,
}

/// What `proxd join` says, on its own line after the printed lines, when it
/// ignored a coordinator hint because the snapshot signs no relay
/// (rr-join-j2-strings-3).
pub const IGNORED_HINT: &str = "The coordinator named in the join block was ignored: this mesh's \
                                snapshot signs no relay, so the lines above find its machines on \
                                the local network instead.";

/// The lines for this machine. `relay_selection` is `config.toml`'s, as the
/// daemon will apply it: the effective relays are the signed ones it names
/// (all of them when absent). `managed_suffixes` are the ones the daemon
/// resolves from `config.toml`'s `[mesh.entitlement]`.
pub fn printed(
    set: &AuthorizedSet,
    hint: Option<&CoordinatorHint>,
    relay_selection: Option<&[String]>,
    managed_suffixes: &[String],
    this_machine: &[u8; 32],
) -> Printed {
    let signed = set.relays();
    let effective: Vec<&str> = signed
        .iter()
        .filter(|r| relay_selection.is_none_or(|names| names.contains(&r.name)))
        .map(|r| r.url.as_str())
        .collect();
    let mut text = String::from("[mesh]\n");

    // The signed record decides: a snapshot that signs no relay always gets
    // the no-relay lines, and an unsigned hint cannot take them away.
    if signed.is_empty() {
        return Printed {
            text: no_relay_lines(set, this_machine, text, cfg!(target_os = "macos")),
            unresolved: None,
            ignored_hint: hint.is_some(),
        };
    }
    let coordinator = match coordinator_entry(
        signed,
        &effective,
        hint,
        set,
        managed_suffixes,
        this_machine,
    ) {
        Ok(entry) => entry,
        Err(reason) => {
            return Printed {
                text,
                unresolved: Some(reason),
                ignored_hint: false,
            };
        }
    };
    let _ = write!(
        text,
        "\n[[mesh.coordinators]]\nendpoint_id = \"{}\"\nrelay_url = \"{}\"\n",
        coordinator.endpoint_id, coordinator.relay_url
    );
    // The suffix match says which subscription settings apply, never who
    // runs the relay (the PRD's own caution): say only the former.
    if !is_managed(&coordinator.relay_url, managed_suffixes) {
        text.push_str(
            "\n# This relay is outside this machine's relay-subscription settings. \
             If it needs a\n# subscription, add the [mesh.entitlement] lines its notice \
             gives (for the beta\n# relays, the tester notice).\n",
        );
    }
    Printed {
        text,
        unresolved: None,
        ignored_hint: false,
    }
}

/// The checks the coordinator hint must pass before its entry is printed; the
/// error is the reason, for the person.
fn coordinator_entry(
    signed: &[proxenos_mesh_cert::RelayEntry],
    effective: &[&str],
    hint: Option<&CoordinatorHint>,
    set: &AuthorizedSet,
    managed_suffixes: &[String],
    this_machine: &[u8; 32],
) -> Result<CoordinatorHint, String> {
    let Some(hint) = hint else {
        return Err(
            "the snapshot signs relays but no coordinator was given (the phone's join \
                    block carries one)"
                .into(),
        );
    };
    let Some(id) = decode_hex32(&hint.endpoint_id) else {
        return Err("the coordinator's id is not 64 hex characters".into());
    };
    if &id == this_machine {
        return Err("the coordinator given is this machine".into());
    }
    if !set.contains(&id) {
        return Err("the coordinator given is not a member of the verified snapshot".into());
    }
    let Some(signed_url) = signed
        .iter()
        .map(|r| r.url.as_str())
        .find(|url| same_url(url, &hint.relay_url))
    else {
        return Err("the coordinator's relay is not one the snapshot signs".into());
    };
    if !effective.contains(&signed_url) {
        return Err(
            "the coordinator's relay is not selected by this machine's relay_selection".into(),
        );
    }
    // Two rings either way round (rr-join-q1b-1): whichever ring the
    // coordinator's relay is on, a selected relay on the other is a mix.
    if effective
        .iter()
        .any(|url| is_managed(url, managed_suffixes))
        && effective
            .iter()
            .any(|url| !is_managed(url, managed_suffixes))
    {
        return Err(
            "the selected relays mix relays under this machine's relay-subscription \
                    settings with relays outside them"
                .into(),
        );
    }
    Ok(CoordinatorHint {
        endpoint_id: proxenos_types::hex(&id),
        relay_url: signed_url.to_string(),
    })
}

/// A mesh with no relay: LAN discovery on (rr-join-j2-lan-1), one
/// `[[mesh.peers]]` entry per other member for this machine, and this
/// machine's entry for each of them. With no relay a peer's address comes only
/// from LAN discovery or a `direct_hints` entry, and the printed entries carry
/// no hints (proxd binds no fixed port), so the line is printed on every
/// platform: on Linux and Windows it is already the default; on a Mac
/// (`is_mac`) it is off by default for its cost to the Mac's own discovery
/// (`future/0054`), which the comment names where the line is pasted, with
/// the Local Network permission macOS asks for.
fn no_relay_lines(
    set: &AuthorizedSet,
    this_machine: &[u8; 32],
    mut text: String,
    is_mac: bool,
) -> String {
    if is_mac {
        text.push_str(
            "# On a Mac this turns on LAN discovery, which a mesh with no relay needs to find \
             its peers.\n# While proxd runs, it can disrupt the Mac's own discovery (AirPrint, \
             AirPlay, .local names).\n# macOS will ask whether proxd may find devices on the \
             local network: choose Allow.\n# If it was refused: System Settings > Privacy & \
             Security > Local Network.\n",
        );
    }
    text.push_str("lan_discovery = true\n");
    let mut others: Vec<String> = set
        .member_ids()
        .filter(|id| *id != this_machine)
        .map(|id| proxenos_types::hex(id))
        .collect();
    others.sort();
    for id in &others {
        let _ = write!(text, "\n[[mesh.peers]]\nendpoint_id = \"{id}\"\n");
    }
    let _ = write!(
        text,
        "\n# This mesh has no relay. On EACH other machine, add this machine to its \
         config.toml (and\n# `lan_discovery = true` under [mesh] if that machine is a Mac), \
         and let this machine's address\n# through that machine's firewall:\n#\n\
         # [[mesh.peers]]\n# endpoint_id = \"{}\"\n",
        proxenos_types::hex(this_machine)
    );
    text
}

/// Parsed-URL equality, the seat's own comparison for relay addresses.
fn same_url(a: &str, b: &str) -> bool {
    matches!((url::Url::parse(a), url::Url::parse(b)), (Ok(a), Ok(b)) if a == b)
}

/// Whether `url` is under this machine's relay-subscription settings: the
/// daemon's own managed-relay rule over the suffixes it resolved.
fn is_managed(url: &str, managed_suffixes: &[String]) -> bool {
    proxenos_mesh::relay_url_is_managed(url, managed_suffixes)
}

fn decode_hex32(text: &str) -> Option<[u8; 32]> {
    // Every character a hex digit: `from_str_radix` alone takes a leading `+`.
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..64)
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect();
    bytes?.try_into().ok()
}

#[cfg(test)]
mod tests {
    /// The coordinator id from the join block is 64 hex digits, nothing
    /// else: "+1" x 32 is 64 characters a radix parse would take.
    #[test]
    fn a_coordinator_id_that_is_not_all_hex_digits_is_not_an_id() {
        assert_eq!(super::decode_hex32(&"+1".repeat(32)), None);
        assert!(super::decode_hex32(&"01".repeat(32)).is_some());
    }

    use super::*;
    use crate::join::rig::{Member, Rig};

    /// rr-join-j2-lan-1 on every lane, both platforms' forms: the line under
    /// `[mesh]` before any peer entry, the Mac comment only for a Mac, and the
    /// other machines told a Mac among them needs the line too.
    #[test]
    fn the_no_relay_lines_turn_on_lan_discovery_with_the_mac_comment_only_on_a_mac() {
        use prost::Message as _;
        let rig = Rig::new();
        let bytes = rig.plain_snapshot();
        let set = AuthorizedSet::from_snapshot(
            &proxenos_mesh_cert::SignedSnapshot::decode(bytes.as_slice()).unwrap(),
            &rig.root_pub(),
            crate::join::now_unix(),
            proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let mac_comment = "# On a Mac this turns on LAN discovery, which a mesh with no relay \
                           needs to find its peers.\n# While proxd runs, it can disrupt the \
                           Mac's own discovery (AirPrint, AirPlay, .local names).\n# macOS \
                           will ask whether proxd may find devices on the local network: \
                           choose Allow.\n# If it was refused: System Settings > Privacy & \
                           Security > Local Network.\n";
        for is_mac in [true, false] {
            let text = no_relay_lines(&set, &rig.me.endpoint_id, "[mesh]\n".into(), is_mac);
            let head = if is_mac {
                format!("[mesh]\n{mac_comment}lan_discovery = true\n\n[[mesh.peers]]\n")
            } else {
                "[mesh]\nlan_discovery = true\n\n[[mesh.peers]]\n".to_string()
            };
            assert!(text.starts_with(&head), "is_mac={is_mac}:\n{text}");
            assert_eq!(text.matches("lan_discovery = true\n").count(), 1, "{text}");
            assert!(
                text.contains(&format!(
                    "endpoint_id = \"{}\"",
                    proxenos_types::hex(&Member::other(1).endpoint_id)
                )),
                "{text}"
            );
            assert!(
                text.contains(
                    "(and\n# `lan_discovery = true` under [mesh] if that machine is a Mac)"
                ),
                "{text}"
            );
        }
    }
}
