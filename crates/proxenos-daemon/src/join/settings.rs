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
            Some(_) => {
                Err("an entitlement address was given, but this machine uses no relay".into())
            }
        };
    }
    if set.relays().is_empty() {
        return Err("a coordinator was given, but the snapshot signs no relay".into());
    }
    let Some(hint) = hint else {
        return Err(NO_COORDINATOR.into());
    };
    let Some(id) = decode_hex32(&hint.endpoint_id) else {
        return Err("the coordinator's id is not 64 hex characters".into());
    };
    if &id == this_machine {
        return Err(THIS_MACHINE.into());
    }
    if !set.contains(&id) {
        return Err("the coordinator given is not a member of the verified snapshot".into());
    }
    let signed = set.relays().iter().map(|r| r.url.as_str());
    let Some(relay) = signed
        .into_iter()
        .find(|url| same_url(url, &hint.relay_url))
    else {
        return Err("the coordinator's relay is not one the snapshot signs".into());
    };
    if !effective.contains(&relay) {
        return Err(
            "the coordinator's relay is not selected by this machine's relay_selection".into(),
        );
    }
    let built_in = crate::entitlement::built_in_pair();
    let on_built_in = |url: &str| relay_url_is_managed(url, &built_in.managed_suffixes);
    let entitlement = if on_built_in(relay) {
        if given.is_some_and(|given| *given != built_in) {
            return Err(
                "the entitlement address and suffix given are not those of the coordinator's \
                 relay: leave the two arguments out"
                    .into(),
            );
        }
        Some(built_in)
    } else if effective.iter().any(|url| on_built_in(url)) {
        return Err(
            "the coordinator's relay is not one of Proxenos's, but another selected relay is"
                .into(),
        );
    } else {
        if given.is_some_and(|given| !relay_url_is_managed(relay, &given.managed_suffixes)) {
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

/// The signed relays that `relay_selection` names, all of them when it is absent.
fn relays_in_use<'a>(set: &'a AuthorizedSet, relay_selection: Option<&[String]>) -> Vec<&'a str> {
    set.relays()
        .iter()
        .filter(|r| relay_selection.is_none_or(|names| names.contains(&r.name)))
        .map(|r| r.url.as_str())
        .collect()
}

/// What a join that writes no settings says of the pair that the person gave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UnsavedPair {
    /// Its suffix covers no relay that this machine uses.
    CoversNone,
    /// It covers no relay but the built-in pair's, which no setting has to name.
    NotNeeded,
    /// It covers a relay that this machine uses, and a relay of the built-in pair is
    /// in use too.
    OnlyOne,
    /// It covers a relay that this machine uses, and none of the built-in pair's is
    /// in use: the person decides.
    MayBeNeeded,
}

/// Judged by the pair and the relays that this machine uses alone, never by the
/// reason for writing no settings: [`resolve`] can end before it looks at the pair.
pub fn unsaved_pair(
    set: &AuthorizedSet,
    relay_selection: Option<&[String]>,
    given: &Entitlement,
) -> UnsavedPair {
    let in_use = relays_in_use(set, relay_selection);
    let built_in = crate::entitlement::built_in_pair();
    let covers = |pair: &Entitlement, url: &str| relay_url_is_managed(url, &pair.managed_suffixes);
    let (proxenos, others): (Vec<&str>, Vec<&str>) =
        in_use.into_iter().partition(|url| covers(&built_in, url));
    if others.iter().any(|url| covers(given, url)) {
        if proxenos.is_empty() {
            UnsavedPair::MayBeNeeded
        } else {
            UnsavedPair::OnlyOne
        }
    } else if proxenos.iter().any(|url| covers(given, url)) {
        UnsavedPair::NotNeeded
    } else {
        UnsavedPair::CoversNone
    }
}

/// Parsed-URL equality, the seat's own comparison for relay addresses.
fn same_url(a: &str, b: &str) -> bool {
    matches!((url::Url::parse(a), url::Url::parse(b)), (Ok(a), Ok(b)) if a == b)
}

#[cfg(test)]
#[path = "settings_rules_tests.rs"]
mod tests;
