// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Which settings a join may write: at most one coordinator and one entitlement
//! pair, each checked against the member list that stays installed. The phone's
//! coordinates are unsigned, so they only choose among the relays that the list
//! signs; where this mesh's root key is sent is a built-in pair, chosen by such a
//! relay, or a pair that the person typed. Settings that do not add up are refused
//! whole.

use anyhow::{Context, Result, ensure};
use proxenos_mesh::relay_url_is_managed;
use proxenos_mesh_cert::AuthorizedSet;

use super::intake::CoordinatorHint;
use crate::join_file::{Coordinator, Entitlement, decode_hex32};

/// [`resolve`]'s reason on the coordinator's own machine, which gets its own words
/// (`config_lines.rs`).
pub const THIS_MACHINE: &str = "the coordinator given is this machine";

/// [`resolve`]'s reason when nothing named a coordinator, as the two files never do.
pub const NO_COORDINATOR: &str = "the snapshot signs relays but no coordinator was given";

/// [`resolve`]'s reason when a coordinator was named on a mesh with no relay. A join that
/// names none writes its settings there.
pub const NO_SIGNED_RELAY: &str = "a coordinator was given, but the snapshot signs no relay";

/// [`resolve`]'s reasons that hang on which relays this machine uses. What the join says
/// names the setting that decides it.
pub const NOT_SELECTED: &str =
    "the coordinator's relay is not selected by this machine's relay_selection";
pub const BOTH_RINGS: &str = "this machine uses managed beta relays and managed production \
                              relays, and it can have only one entitlement address";
pub const RING_BESIDE_OWN: &str =
    "the coordinator's relay is not a managed relay, but another selected relay is";
pub const NONE_SELECTED: &str = "an entitlement address was given, but this machine uses no \
                                 relay: relay_selection names none of the relays that the \
                                 snapshot signs";

/// The checked settings, for the join's file.
#[derive(Debug, Default, PartialEq)]
pub struct Settings {
    pub coordinator: Option<Coordinator>,
    pub entitlement: Option<Entitlement>,
}

/// The pair that the person gave as arguments: an `https` origin and the relay
/// suffix that its vouchers go to.
pub fn given_pair(url: &str, suffix: &str) -> Result<Entitlement> {
    let parsed = url::Url::parse(url).context("--entitlement-url is not an address")?;
    ensure!(
        parsed.scheme() == "https"
            && parsed.host_str().is_some()
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed.path() == "/"
            && parsed.query().is_none()
            && parsed.fragment().is_none(),
        "--entitlement-url must be https://, a host and, if needed, a port, and nothing else"
    );
    let as_host = url::Url::parse(&format!("https://{suffix}/"));
    let host = as_host.as_ref().ok().and_then(|u| u.host_str());
    // An empty label too (a dot at either end) is a host name to `url`; the daemon
    // would match no relay with one at the end, and say nothing.
    ensure!(
        host.is_some_and(|h| h == suffix) && !suffix.split('.').any(str::is_empty),
        "--managed-suffix must be a host name in lower case, such as relay.example.org"
    );
    Ok(Entitlement {
        url: parsed.origin().ascii_serialization(),
        managed_suffixes: vec![suffix.to_string()],
    })
}

/// The settings for this machine, or why there are none. `relay_selection` is
/// `config.toml`'s: the effective relays are the signed ones that it names, all of
/// them when it is absent. A pair that the person gave is returned as it is; the
/// caller has them confirm it.
pub fn resolve(
    set: &AuthorizedSet,
    hint: Option<&CoordinatorHint>,
    relay_selection: Option<&[String]>,
    given: Option<&Entitlement>,
    this_machine: &[u8; 32],
) -> Result<Settings, String> {
    let effective = relays_in_use(set, relay_selection);
    if effective.is_empty() && hint.is_none() {
        return match given {
            None => Ok(Settings::default()),
            Some(_) if set.relays().is_empty() => {
                Err("an entitlement address was given, but this machine uses no relay".into())
            }
            Some(_) => Err(NONE_SELECTED.into()),
        };
    }
    if set.relays().is_empty() {
        return Err(NO_SIGNED_RELAY.into());
    }
    let id = hint.and_then(|hint| decode_hex32(&hint.endpoint_id));
    if id.as_ref() == Some(this_machine) {
        return Err(THIS_MACHINE.into());
    }
    // Before the coordinator is judged: with both rings in use none is right, and the join
    // must not ask for one.
    if both_rings_in_use(set, relay_selection) {
        return Err(BOTH_RINGS.into());
    }
    let rings = crate::entitlement::built_in_pairs();
    let in_use = |ring: &Entitlement| effective.iter().any(|url| covers(ring, url));
    let Some(hint) = hint else {
        return Err(NO_COORDINATOR.into());
    };
    let Some(id) = id else {
        return Err("the coordinator's id is not 64 hex characters".into());
    };
    if !set.contains(&id) {
        return Err("the coordinator given is not a member of the verified snapshot".into());
    }
    let Some(relay) = signed_relay(set, hint) else {
        return Err("the coordinator's relay is not one the snapshot signs".into());
    };
    if !effective.contains(&relay) {
        return Err(NOT_SELECTED.into());
    }
    let entitlement = if let Some(ring) = rings.iter().find(|ring| covers(ring, relay)) {
        if given.is_some_and(|given| given != ring) {
            return Err(
                "the entitlement address and suffix given are not those of the coordinator's \
                 relay: leave the two arguments out"
                    .into(),
            );
        }
        Some(ring.clone())
    } else if rings.iter().any(in_use) {
        return Err(RING_BESIDE_OWN.into());
    } else {
        if given.is_some_and(|given| !covers(given, relay)) {
            return Err("the coordinator's relay is not under the suffix given".into());
        }
        given.cloned()
    };
    Ok(Settings {
        coordinator: Some(Coordinator {
            endpoint_id: proxenos_types::hex(&id),
            relay_url: relay.to_string(),
        }),
        entitlement,
    })
}

/// The signed list's own spelling of the coordinator's relay.
fn signed_relay<'a>(set: &'a AuthorizedSet, hint: &CoordinatorHint) -> Option<&'a str> {
    let mut signed = set.relays().iter().map(|r| r.url.as_str());
    signed.find(|url| same_url(url, &hint.relay_url))
}

fn covers(pair: &Entitlement, url: &str) -> bool {
    relay_url_is_managed(url, &pair.managed_suffixes)
}

/// The signed relays that `relay_selection` names, all of them when it is absent.
fn relays_in_use<'a>(set: &'a AuthorizedSet, relay_selection: Option<&[String]>) -> Vec<&'a str> {
    set.relays()
        .iter()
        .filter(|r| relay_selection.is_none_or(|names| names.contains(&r.name)))
        .map(|r| r.url.as_str())
        .collect()
}

/// Whether this machine uses relays of both built-in rings, for which no one pair is right.
pub fn both_rings_in_use(set: &AuthorizedSet, relay_selection: Option<&[String]>) -> bool {
    let in_use = relays_in_use(set, relay_selection);
    crate::entitlement::built_in_pairs()
        .iter()
        .all(|ring| in_use.iter().any(|url| covers(ring, url)))
}

/// What a join that writes no settings says of the pair that the person gave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UnsavedPair {
    /// This machine uses no relay.
    NoRelay,
    /// Its suffix covers a signed relay, which `relay_selection` leaves out.
    NotSelected,
    /// Its suffix covers no signed relay.
    CoversNone,
    /// It covers a relay that this machine uses, but not that of the coordinator, which is
    /// another machine.
    NotCoordinators,
    /// It covers a relay of a built-in ring, and the pair in force serves a relay of that
    /// ring: no address of the person's own is needed.
    NotNeeded,
    /// It covers a relay of a built-in ring, and the join prints that ring's pair to set
    /// ([`ring_pair_to_set`]).
    Printed,
    /// It covers a relay that this machine uses, and a relay of a built-in ring is in use
    /// beside one that needs another pair.
    OnlyOne,
    /// It covers a relay that this machine uses, and every relay in use is outside the
    /// built-in rings: the person decides.
    MayBeNeeded,
}

/// What the pair in force gets for one relay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Vouchers {
    Right,
    /// Those of another service. A relay of a built-in ring takes the ones of its own
    /// ring's service alone, so its suffix beside another address, or beside the default
    /// one, is not enough.
    WrongAddress,
    None,
}

pub fn vouchers(in_force: &crate::entitlement::Settings, url: &str) -> Vouchers {
    let rings = crate::entitlement::built_in_pairs();
    let ring = rings.iter().find(|ring| covers(ring, url));
    if !relay_url_is_managed(url, &in_force.managed_suffixes) {
        Vouchers::None
    } else if ring.is_none_or(|ring| same_url(&in_force.url, &ring.url)) {
        Vouchers::Right
    } else {
        Vouchers::WrongAddress
    }
}

fn serves(in_force: &crate::entitlement::Settings, url: &str) -> bool {
    vouchers(in_force, url) == Vouchers::Right
}

/// The pair of the one built-in ring in use, if the daemon would get no voucher for any
/// relay in use. `in_force`: the pair that the daemon would use as things stand. A join
/// that writes no settings prints the ring's pair, as the daemon never chooses between the
/// rings: with no settings it uses production's. A pair in force that serves a relay in use
/// is not to be replaced, and with both rings in use no one pair is right.
pub fn ring_pair_to_set(
    set: &AuthorizedSet,
    relay_selection: Option<&[String]>,
    in_force: &crate::entitlement::Settings,
) -> Option<Entitlement> {
    let in_use = relays_in_use(set, relay_selection);
    if in_use.iter().any(|url| serves(in_force, url)) {
        return None;
    }
    let mut rings = crate::entitlement::built_in_pairs()
        .into_iter()
        .filter(|ring| in_use.iter().any(|url| covers(ring, url)));
    let ring = rings.next()?;
    rings.next().is_none().then_some(ring)
}

/// Judged by the pair, the relays that this machine uses and the pair in force alone,
/// never by the reason for writing no settings: [`resolve`] can end before it looks at
/// the pair.
pub fn unsaved_pair(
    set: &AuthorizedSet,
    relay_selection: Option<&[String]>,
    hint: Option<&CoordinatorHint>,
    given: &Entitlement,
    in_force: &crate::entitlement::Settings,
    this_machine: &[u8; 32],
) -> UnsavedPair {
    let in_use = relays_in_use(set, relay_selection);
    let rings = crate::entitlement::built_in_pairs();
    let on_a_ring = |url: &&str| rings.iter().any(|ring| covers(ring, url));
    let both_rings = both_rings_in_use(set, relay_selection);
    let ring_served = in_use
        .iter()
        .any(|url| on_a_ring(url) && serves(in_force, url));
    let (covered, left_out): (Vec<&str>, Vec<&str>) =
        in_use.into_iter().partition(|url| covers(given, url));
    // This machine as the coordinator saves no pair at all, whichever relay it named.
    let coordinators = hint
        .filter(|hint| decode_hex32(&hint.endpoint_id).as_ref() != Some(this_machine))
        .and_then(|hint| signed_relay(set, hint));
    if covered.is_empty() {
        if set.relays().iter().any(|relay| covers(given, &relay.url)) {
            UnsavedPair::NotSelected
        } else if left_out.is_empty() {
            UnsavedPair::NoRelay
        } else {
            UnsavedPair::CoversNone
        }
    } else if !covered.iter().any(on_a_ring) {
        if left_out.iter().any(on_a_ring) {
            UnsavedPair::OnlyOne
        } else if coordinators.is_some_and(|relay| left_out.contains(&relay)) {
            UnsavedPair::NotCoordinators
        } else {
            UnsavedPair::MayBeNeeded
        }
    } else if both_rings {
        UnsavedPair::OnlyOne
    } else if ring_pair_to_set(set, relay_selection, in_force).is_some() {
        UnsavedPair::Printed
    } else if ring_served && covered.iter().all(on_a_ring) {
        // The ring's own pair serves all its relays, so no other address is needed. A typed
        // table can still leave one of them out.
        UnsavedPair::NotNeeded
    } else {
        UnsavedPair::OnlyOne
    }
}

/// Parsed-URL equality, the seat's own comparison for relay addresses.
fn same_url(a: &str, b: &str) -> bool {
    matches!((url::Url::parse(a), url::Url::parse(b)), (Ok(a), Ok(b)) if a == b)
}

#[cfg(test)]
#[path = "settings_rules_tests.rs"]
mod tests;
