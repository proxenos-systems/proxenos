// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The per-sandbox SSH client plumbing (gortyn/3.2; ADR 0037 clause 4, PRD
//! decision 9): the `ssh_config` stanza that routes every OpenSSH client
//! through the egress proxy, and a `known_hosts` DERIVED from the
//! operator's own trust store, filtered to the recipe's declared
//! `(host, port)`s. Both are written into a `DnsAllowList` sandbox's
//! control directory, which the guest sees read-only at `/run/proxenos`.
//!
//! Convenience for the unmodified client, load-bearing for nothing: the
//! egress proxy (host + port under the declared protocol) and the signing
//! broker's destination check are the controls. A user `~/.ssh/config`
//! inside the sandbox wins first-obtained over the stanza; that changes
//! nothing about what the proxy admits or the broker signs.
//!
//! The derivation mirrors decision 2's identities filter: the agent socket
//! supplies the operator's KEYS ∩ the grants; this file supplies the
//! operator's HOST TRUST ∩ the network policy. The property is: for every
//! reachable `(host, port)` and every presented key, a verdict the SOURCE
//! store refuses the derived store refuses too — the derived store is a
//! subset of the source's lines evaluated by the same client, and where
//! a dropped line could have BLOCKED a lookup path (an unresolvable
//! hashed pin turning `HOST_CHANGED` into `HOST_NEW`, which enables the
//! bare-name fallback) the trust reachable through that path is withheld
//! rather than copied. A retained line crosses with its patterns and
//! negations VERBATIM, so a broader wildcard the operator wrote
//! (`*.example` for a `*.corp.example` destination) or a negated alias on
//! the same line is disclosed to the sandbox — a metadata disclosure
//! accepted at 3.2 (the review record). An empty derivation is a state,
//! not an error: the client fails closed ("Host key verification failed")
//! and the remedy is on the host, never `StrictHostKeyChecking no`, never
//! a sandbox-side trust-on-first-use.
//!
//! A declared fleet seat (`<uuid>.mesh`, gortyn/5.2 P5-3b) is the one
//! exception to "derived from the operator's store": proxd's host-key pin
//! store is its ONLY positive source, the operator's lines contribute only
//! their `@revoked` refusals for it, and a kept operator positive that would
//! match a seat crosses with the `!<uuid>.mesh,!<uuid>.mesh.` guard (a hashed
//! one is withheld). A seat's remedy is on the host too: `ssh <uuid>.mesh`
//! there pins it, then relaunch.
//!
//! Matching is OpenSSH's own (`hostfile.c`, `match.c`, `misc.c`
//! `put_host_port`): the lookup token is the bare host on port 22 and
//! `[host]:port` otherwise, lowercased; a plain element matches by the
//! `*`/`?` glob (nothing else is special — `[` and `]` are literal, they
//! occur inside the bracket form); a `!`-negated element that matches at
//! any position makes the whole line a non-match; a hashed field is
//! `|1|<base64 salt>|<base64 HMAC-SHA1(salt, token)>` with a 20-byte
//! salt; the only markers are `@cert-authority` and `@revoked`.

use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine as _;
use hmac::{Hmac, Mac as _};
use proxenos_capabilities::{AllowedDestination, DnsHostPattern, Protocol};
use sha1::Sha1;

use crate::spec::NetworkingMode;
use proxenos_types::SandboxId;

/// The stanza's file name inside the per-sandbox control directory (the
/// container tier writes it there; the VM tiers deliver the same bytes
/// over the control channel and the guest names the file).
#[cfg_attr(
    not(target_os = "linux"),
    allow(dead_code, reason = "the container tier's writer")
)]
pub(crate) const SSH_CONFIG_FILENAME: &str = "ssh_config";
/// The derived trust store's file name inside the control directory.
#[cfg_attr(
    not(target_os = "linux"),
    allow(dead_code, reason = "the container tier's writer")
)]
pub(crate) const KNOWN_HOSTS_FILENAME: &str = "known_hosts";
/// Where the guest sees the derived trust store (the control-directory
/// bind); the stanza's `GlobalKnownHostsFile`.
const GUEST_KNOWN_HOSTS: &str = "/run/proxenos/known_hosts";
/// The helper the stanza's `ProxyCommand` runs (the base image's install
/// path; `--egress-connect` is its ssh ProxyCommand mode).
const GUEST_ENTRYPOINT: &str = "/usr/local/bin/proxenos-agent-entrypoint";

/// OpenSSH's `match_pattern_list` subpattern buffer is 1024 bytes; a
/// subpattern of this length or more makes the WHOLE hosts field a
/// non-match (`match.c`).
const MAX_SUBPATTERN_LEN: usize = 1023;
/// The salt OpenSSH's `ssh-keygen -H` uses — exactly the HMAC-SHA1 output
/// length; `extract_salt` refuses any other length, so we do too.
const HASH_SALT_LEN: usize = 20;
/// Bound the total pattern-state work at one sandbox birth. A pathological
/// local trust store must not monopolize create(), nor may an unfinished
/// revocation match disappear while an earlier trust line survives.
///
/// Calibrated 2026-09-08 (gortyn/3.2 re-review) by measurement: the search
/// costs 12–18 ns per unit, so this bound holds a pathological
/// wildcard-heavy store near one second at one create (+6 MB). The
/// concrete-name shortcut charges its worst-case backtracking per (glob
/// target, element) pair — two to four targets per declared port — so an
/// honest store of `host,ip` lines against a two-port wildcard destination
/// stays inside this budget past 25,000 lines (a 5,000-host fleet's
/// distributed `ssh_known_hosts`); at 1,000,000 the same shape emptied at
/// ~500 lines. WILDCARD source lines take the automaton path and cost
/// ~70–150k units each per target: a store of `@cert-authority
/// *.teamN.corp.example` lines against a wildcard destination empties
/// somewhere between 100 and 500 lines per declared port — the known
/// availability limit, `docs/future/0113`.
const MAX_PATTERN_MATCH_WORK: usize = 64_000_000;
/// The protocols a declared destination may carry; each contributes its
/// effective ports to the destination's token set.
const PROTOCOLS: [Protocol; 4] = [
    Protocol::Https,
    Protocol::Http,
    Protocol::Ssh,
    Protocol::Tcp,
];

/// The host's pin store, read per declared fleet seat (gortyn/5.2 P5-3b):
/// for a canonical seat uuid, its pinned `"<type> <base64>"` lines — EMPTY
/// when the seat is unpinned — or the store's fault, rendered. The daemon
/// supplies it over the kernel's `SshPinStore::pinned_keys`; a function
/// because this crate cannot name the kernel (the dependency runs the other
/// way).
///
/// It is the guest's ONLY positive trust source for a `.mesh` destination:
/// the operator's own stores contribute revocations for a seat and nothing
/// else (the Codex review's Q3, the operator's ruling).
pub type SeatPinLookup = Arc<dyn Fn(&str) -> Result<Vec<String>, String> + Send + Sync>;

/// The two files, planned for one sandbox. `None` when the sandbox has no
/// `DnsAllowList` policy — the stanza would route a client that has no
/// path off-box anyway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plumbing {
    pub ssh_config: String,
    pub known_hosts: String,
    /// Operator lines that can vouch for an ORDINARY (non-seat) declared
    /// destination — see [`Derivation::ordinary`] (the create-time log's
    /// headline, and the empty-store WARN's test).
    pub ordinary: usize,
    /// Seat pin lines — see [`Derivation::pins`].
    pub pins: usize,
    pub skipped: Vec<Skipped>,
}

/// A derivation gap the create log names so the operator can act on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Skipped {
    /// A `*.apex` destination cannot be enumerated against hashed
    /// (`|1|`) lines — the hash covers one exact name — so a store that
    /// hashes its hosts derives nothing for it. Reported once per
    /// destination, only when a hashed line was present.
    GlobAgainstHashedLines { pattern: String },
    /// A hashed revocation cannot be intersected with an infinite family.
    /// Only exact destinations are provisioned, with exact lookup tokens.
    GlobSuppressedByHashedRevocation { pattern: String },
    /// ANY wildcard destination in the policy on a non-default port,
    /// beside ANY hashed line anywhere in the store: an unresolvable
    /// hashed line may be a conflicting pin for `[member]:port` — in the
    /// source it turns the lookup into `HOST_CHANGED` (refused, no
    /// fallback); dropped, the lookup is `HOST_NEW` and the bare-name
    /// fallback would accept any bare-capable trust. So for EVERY wildcard
    /// family (the condition is whole-policy, reported once per family) a
    /// wildcard element crosses as trust only if it is BRACKET-ANCHORED
    /// (`[…]:port` — its language holds no bare name, whatever target
    /// admitted it); exact destinations are provisioned as exact tokens;
    /// every revocation still crosses. A port-22-only family in the same
    /// policy pays the same withholding: a bare-capable pattern it retained
    /// could serve the other family's fallback.
    GlobFallbackTrustWithheld { pattern: String },
    /// No trust is provisioned if pattern matching cannot finish: a later
    /// unprocessed line could revoke a key an earlier line trusted.
    PatternMatchBudgetExceeded { pattern: String },
    /// A declared fleet seat the host's pin store holds no key for
    /// (gortyn/5.2 P5-3b) — read from the STORE's state, never inferred from
    /// a missing line. Nothing vouches for the seat in the guest, and the
    /// proxy refuses its CONNECT (`mesh_seat_unpinned`, gortyn/5.3).
    MeshSeatUnpinned { uuid: String },
    /// The pin store could not be read for a declared seat — a fault, never
    /// "unpinned". Nothing vouches for the seat in the guest.
    MeshSeatPinsUnreadable { uuid: String, error: String },
}

/// The derived lines plus the gaps, from a pure function over the source
/// lines and the declared destinations.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Derivation {
    pub lines: Vec<String>,
    pub skipped: Vec<Skipped>,
    /// Emitted operator lines that can vouch for an ORDINARY declared
    /// destination: unrevoked, and matched by a non-seat lookup token. A
    /// line kept only for a seat carries the guard and vouches for nothing,
    /// so it does not count (the gortyn/5.3 security review's U8).
    pub ordinary: usize,
    /// Emitted seat pin lines (`<uuid>.mesh <type> <base64>`).
    pub pins: usize,
}

/// Plan the plumbing for a sandbox: `None` unless `networking` is
/// `DnsAllowList`; otherwise the stanza (with `IdentityAgent` iff
/// `agent_socket`) and the derivation over every readable `sources` file
/// (a missing file is an empty source — a fresh seat simply has no trust
/// yet), plus each declared fleet seat's pins from `seat_pins` — a source
/// of its OWN, never merged into the operator text (gortyn/5.2 P5-3b), read
/// once, here, at create. `None` (no pin store wired) reads as a fault for
/// every declared seat.
pub(crate) fn plan_plumbing(
    networking: &NetworkingMode,
    agent_socket: bool,
    sources: &[PathBuf],
    seat_pins: Option<&SeatPinLookup>,
) -> Option<Plumbing> {
    let NetworkingMode::DnsAllowList(policy) = networking else {
        return None;
    };
    let mut text = String::new();
    for source in sources {
        match std::fs::read_to_string(source) {
            Ok(content) => {
                text.push_str(&content);
                text.push('\n');
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                tracing::warn!(
                    path = %source.display(),
                    error = %e,
                    "known_hosts source unreadable; treating it as empty"
                );
            }
        }
    }
    let derivation =
        derive_guest_known_hosts(text.lines(), &policy.allowed_destinations, seat_pins);
    let mut known_hosts = String::from(
        "# Written by proxd for this sandbox (ADR 0037): the operator's known_hosts\n\
         # filtered to the recipe's declared destinations, and proxd's host-key pins\n\
         # for a declared fleet seat (<uuid>.mesh) - the seat's only trust source.\n\
         # Read-only. A declared host nothing here vouches for is not trusted on the\n\
         # host yet - fix it there (a seat: ssh <uuid>.mesh on the host, then\n\
         # relaunch).\n",
    );
    for line in &derivation.lines {
        known_hosts.push_str(line);
        known_hosts.push('\n');
    }
    Some(Plumbing {
        ssh_config: render_ssh_config(agent_socket),
        known_hosts,
        ordinary: derivation.ordinary,
        pins: derivation.pins,
        skipped: derivation.skipped,
    })
}

/// The stanza (ADR 0037 clause 4). `Host *` so every client — ssh, scp,
/// sftp, git's transport — is captured without recipe content; the
/// `IdentityAgent` line names the brokered socket iff the sandbox has one,
/// which survives an env-sanitizing harness dropping `SSH_AUTH_SOCK`.
pub(crate) fn render_ssh_config(agent_socket: bool) -> String {
    let mut stanza = format!(
        "# Written by proxd for this sandbox (ADR 0037). Read-only. A user\n\
         # ~/.ssh/config wins first-obtained over these keywords; that bounds\n\
         # nothing - the egress proxy and the signing broker are the controls.\n\
         Host *\n\
         \x20   ProxyCommand {GUEST_ENTRYPOINT} --egress-connect %h %p\n\
         \x20   GlobalKnownHostsFile {GUEST_KNOWN_HOSTS}\n\
         \x20   UserKnownHostsFile /dev/null\n\
         \x20   StrictHostKeyChecking yes\n"
    );
    if agent_socket {
        stanza.push_str(&format!(
            "    IdentityAgent {}\n",
            crate::agent::AGENT_GUEST_SOCKET
        ));
    }
    stanza
}

/// The guest's whole known_hosts derivation (gortyn/5.2 P5-3b): the
/// operator's lines through [`derive_known_hosts_with_budget`] (which already guards
/// them against every declared seat), then each declared seat's pins from
/// `seat_pins`, as the pin file writes them (`<uuid>.mesh <type> <base64>`
/// — the canonical spelling only, so a dotted guest lookup finds no key and
/// fails closed, as an operator's literal line does today).
///
/// The seat's pin-store STATE is queried per declared uuid whatever else
/// happens, so the unpinned and fault WARNs never depend on a line's absence.
/// Budget exhaustion empties the WHOLE file, pins included: a pin appended
/// after an exhausted pass could revive a key an unprocessed operator
/// revocation refuses.
fn derive_guest_known_hosts<'a>(
    lines: impl IntoIterator<Item = &'a str>,
    destinations: &[AllowedDestination],
    seat_pins: Option<&SeatPinLookup>,
) -> Derivation {
    derive_guest_known_hosts_with_budget(lines, destinations, seat_pins, MAX_PATTERN_MATCH_WORK)
}

fn derive_guest_known_hosts_with_budget<'a>(
    lines: impl IntoIterator<Item = &'a str>,
    destinations: &[AllowedDestination],
    seat_pins: Option<&SeatPinLookup>,
    work_left: usize,
) -> Derivation {
    let mut out = derive_known_hosts_with_budget(lines, destinations, work_left);
    let exhausted = out
        .skipped
        .iter()
        .any(|s| matches!(s, Skipped::PatternMatchBudgetExceeded { .. }));
    for seat in declared_seats(destinations) {
        let pins = match seat_pins {
            Some(lookup) => lookup(&seat),
            None => Err("no host-key pin store is wired to this backend".to_string()),
        };
        match pins {
            Ok(keys) if keys.is_empty() => {
                out.skipped.push(Skipped::MeshSeatUnpinned { uuid: seat });
            }
            Ok(keys) => {
                if exhausted {
                    continue;
                }
                for key in keys {
                    let line = format!("{seat}.mesh {key}");
                    if !out.lines.contains(&line) {
                        out.lines.push(line);
                        out.pins += 1;
                    }
                }
            }
            Err(error) => {
                out.skipped
                    .push(Skipped::MeshSeatPinsUnreadable { uuid: seat, error });
            }
        }
    }
    out
}

/// The canonical fleet seats the destinations declare, sorted. A malformed
/// `.mesh` row is not a seat here: it never reaches create (P5-1a's doors,
/// P5-12's raw refusal), and the proxy refuses every `.mesh` CONNECT for a
/// policy holding one (P5-2a).
fn declared_seats(destinations: &[AllowedDestination]) -> Vec<String> {
    destinations
        .iter()
        .filter_map(|d| d.check_mesh_shape().ok().flatten())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Whether a PLAIN hosts field — its elements as emitted — matches `token`
/// under OpenSSH's rule: some positive element matches and no negated one
/// does (both sides lowercased).
fn field_matches(elements: &[String], token: &str) -> bool {
    let mut positive = false;
    for element in elements {
        match element.strip_prefix('!') {
            Some(negated) => {
                if glob_match(&negated.to_ascii_lowercase(), token) {
                    return false;
                }
            }
            None => positive |= glob_match(&element.to_ascii_lowercase(), token),
        }
    }
    positive
}

/// [`derive_known_hosts_with_budget`] at the production budget — the tests'
/// entry point (production derives through [`derive_guest_known_hosts`],
/// which adds the seat pins).
#[cfg(test)]
pub(crate) fn derive_known_hosts<'a>(
    lines: impl IntoIterator<Item = &'a str>,
    destinations: &[AllowedDestination],
) -> Derivation {
    derive_known_hosts_with_budget(lines, destinations, MAX_PATTERN_MATCH_WORK)
}

/// Filter the operator's known_hosts to declared destinations, keeping
/// matching positive elements and every negation that constrains them.
///
/// In a policy that declares fleet seats (gortyn/5.2 P5-3b; the mechanism is
/// the operator's ruling at the Codex review's round-3 Q10): no operator
/// POSITIVE line in the output may match any accepted spelling of a declared
/// seat — `<uuid>.mesh` or `<uuid>.mesh.`, the exact pair the proxy's row 5
/// admits. Keep/drop is decided on the ORIGINAL lines exactly as before; at
/// emission a kept positive (`@cert-authority` included) that would match a
/// seat spelling crosses with `!<uuid>.mesh,!<uuid>.mesh.` appended for EVERY
/// declared seat — a GUARD, never a removal, so its trust and its blocking
/// effect on every ordinary lookup are unchanged (removing `* A` could turn
/// `HOST_CHANGED` into `HOST_NEW` and let the bare-name fallback accept a key
/// the source refused). A hashed positive naming a seat token is withheld: a
/// hashed field names one token, so no ordinary lookup changes. Negations
/// and `@revoked` lines cross as today — a seat keeps operator revocations,
/// never operator trust. A policy declaring no seat derives byte for byte as
/// before.
///
/// A hashed revocation makes wildcard destinations unprovisionable: its
/// unknown name could revoke ANY member. Exact destinations still work,
/// but their plain matches are rendered as exact tokens so a retained `*`
/// cannot accidentally provision one of the suppressed wildcard members.
/// Exhausting the bounded wildcard search empties the ENTIRE derivation;
/// dropping just an unprocessed revocation would widen operator trust.
fn derive_known_hosts_with_budget<'a>(
    lines: impl IntoIterator<Item = &'a str>,
    destinations: &[AllowedDestination],
    mut work_left: usize,
) -> Derivation {
    let targets = Target::from_destinations(destinations);
    let seat_tokens: Vec<String> = declared_seats(destinations)
        .iter()
        .flat_map(|seat| [format!("{seat}.mesh"), format!("{seat}.mesh.")])
        .collect();
    let seat_guard: Vec<String> = seat_tokens.iter().map(|t| format!("!{t}")).collect();
    // Inspect the whole store first: a revocation after an ordinary trust
    // line must change the result just as one before it does.
    let parsed: Vec<_> = lines
        .into_iter()
        .filter_map(|raw| {
            let line = parse_line(raw)?;
            let field = parse_hosts_field(line.hosts)?;
            Some((line, field))
        })
        .collect();
    let hashed_seen = parsed
        .iter()
        .any(|(_, field)| matches!(field, HostsField::Hashed { .. }));
    let hashed_revocation = parsed.iter().any(|(line, field)| {
        line.marker == Some("revoked") && matches!(field, HostsField::Hashed { .. })
    });
    let any_glob = targets
        .iter()
        .any(|target| matches!(target, Target::Glob { .. }));
    // Aggregated over the WHOLE policy, never per entry: a family split
    // across two declarations, in either order, is the same family.
    let wildcard_on_non_default_port = destinations.iter().any(|d| {
        matches!(d.host_pattern, DnsHostPattern::SubdomainGlob(_))
            && effective_ports(d).iter().any(|&p| p != 22)
    });
    let glob_policy = if !any_glob {
        GlobPolicy::Verbatim
    } else if hashed_revocation {
        GlobPolicy::Suppressed
    } else if hashed_seen && wildcard_on_non_default_port {
        GlobPolicy::BracketAnchoredOnly
    } else {
        GlobPolicy::Verbatim
    };
    let mut out = Derivation::default();
    if hashed_seen {
        let mut reported = BTreeSet::new();
        for target in &targets {
            if let Target::Glob { label, .. } = target
                && reported.insert(label)
            {
                out.skipped.push(match glob_policy {
                    GlobPolicy::Suppressed => Skipped::GlobSuppressedByHashedRevocation {
                        pattern: label.clone(),
                    },
                    _ => Skipped::GlobAgainstHashedLines {
                        pattern: label.clone(),
                    },
                });
                if glob_policy == GlobPolicy::BracketAnchoredOnly {
                    out.skipped.push(Skipped::GlobFallbackTrustWithheld {
                        pattern: label.clone(),
                    });
                }
            }
        }
    }
    let mut seen = BTreeSet::new();
    for (line, field) in parsed {
        let mut kept: Vec<String> = Vec::new();
        // Whether a kept positive answers a NON-seat lookup token — the only
        // trust an operator line can carry once the seat guard is on it.
        let mut vouches_ordinary = false;
        match &field {
            HostsField::Hashed { salt, hash } => {
                if targets.iter().any(|target| match target {
                    Target::Exact(token) => hmac_sha1(salt, token.as_bytes()) == *hash,
                    Target::Glob { .. } => false,
                }) {
                    // P5-3b: a hashed POSITIVE naming a seat token names
                    // only that token — withheld, never guarded (one
                    // salt/hash pair takes no appended negatives).
                    let seat_positive = line.marker != Some("revoked")
                        && seat_tokens
                            .iter()
                            .any(|t| hmac_sha1(salt, t.as_bytes()) == *hash);
                    if !seat_positive {
                        kept.push(line.hosts.to_string());
                        // One hash names one token, and a seat-naming
                        // positive was withheld just above.
                        vouches_ordinary = true;
                    }
                }
            }
            HostsField::Plain(elements) => {
                let negatives: Vec<&str> = elements
                    .iter()
                    .filter(|e| e.negated)
                    .map(|e| e.pattern.as_str())
                    .collect();
                let mut positives = BTreeSet::new();
                let mut glob_positives = BTreeSet::new();
                let mut exact_matches = BTreeSet::new();
                for target in &targets {
                    match target {
                        Target::Exact(token) => {
                            // A lookup token names ONE port. A negation on
                            // :22 cannot suppress this host's :2222 match.
                            if negatives.iter().any(|p| glob_match(p, token)) {
                                continue;
                            }
                            for (i, e) in elements.iter().enumerate() {
                                if !e.negated && glob_match(&e.pattern, token) {
                                    positives.insert(i);
                                    exact_matches.insert(token.clone());
                                    vouches_ordinary |= !seat_tokens.contains(token);
                                }
                            }
                        }
                        Target::Glob { token, label } if glob_policy != GlobPolicy::Suppressed => {
                            for (i, e) in elements.iter().enumerate() {
                                if e.negated {
                                    continue;
                                }
                                // Under the fallback hazard a positive crosses
                                // as TRUST only by its own reach: a pattern that
                                // can match a bare name could serve the bare-name
                                // fallback of a member whose conflicting hashed
                                // pin we dropped — whichever target admitted it.
                                // A revocation only ever refuses, so it crosses.
                                if glob_policy == GlobPolicy::BracketAnchoredOnly
                                    && line.marker != Some("revoked")
                                    && !bracket_anchored(&e.pattern)
                                {
                                    continue;
                                }
                                match patterns_intersect(
                                    token,
                                    &e.pattern,
                                    &negatives,
                                    &mut work_left,
                                ) {
                                    Some(true) => {
                                        positives.insert(i);
                                        glob_positives.insert(i);
                                        // A seat is never a glob (P5-1a).
                                        vouches_ordinary = true;
                                    }
                                    Some(false) => {}
                                    None => {
                                        out.lines.clear();
                                        out.ordinary = 0;
                                        out.skipped.push(Skipped::PatternMatchBudgetExceeded {
                                            pattern: label.clone(),
                                        });
                                        return out;
                                    }
                                }
                            }
                        }
                        Target::Glob { .. } => {}
                    }
                }
                if !positives.is_empty() {
                    // Verbatim: every matched positive. Otherwise only the
                    // positives the glob arm admitted (none when suppressed),
                    // and the exact destinations' matches PROJECTED to their
                    // exact tokens — a bare-capable pattern never crosses
                    // under the hazard through an exact neighbour either.
                    let verbatim = |i: &usize| match glob_policy {
                        GlobPolicy::Verbatim => positives.contains(i),
                        GlobPolicy::BracketAnchoredOnly => glob_positives.contains(i),
                        GlobPolicy::Suppressed => false,
                    };
                    for (i, e) in elements.iter().enumerate() {
                        if (e.negated || verbatim(&i)) && !kept.iter().any(|k| k.as_str() == e.raw)
                        {
                            kept.push(e.raw.to_string());
                        }
                    }
                    if glob_policy != GlobPolicy::Verbatim {
                        for token in exact_matches {
                            if !kept.contains(&token) {
                                kept.push(token);
                            }
                        }
                    }
                    // P5-3b: the guard, on the emitted field after today's
                    // matching, projection and suppression — never re-matched.
                    if line.marker != Some("revoked")
                        && seat_tokens.iter().any(|t| field_matches(&kept, t))
                    {
                        kept.extend(seat_guard.iter().cloned());
                    }
                }
            }
        }
        if kept.is_empty() {
            continue;
        }
        let mut emitted = String::new();
        if let Some(marker) = line.marker {
            emitted.push('@');
            emitted.push_str(marker);
            emitted.push(' ');
        }
        emitted.push_str(&kept.join(","));
        emitted.push(' ');
        emitted.push_str(line.rest);
        if seen.insert(emitted.clone()) {
            out.lines.push(emitted);
            if vouches_ordinary && line.marker != Some("revoked") {
                out.ordinary += 1;
            }
        }
    }
    out
}

/// One OpenSSH lookup token, on one effective port. A glob's token keeps
/// the wildcard, so matching intersects two pattern languages instead of
/// testing whether their textual spellings happen to be identical.
enum Target {
    Exact(String),
    Glob { token: String, label: String },
}

/// The effective ports of a declared destination across its protocols.
fn effective_ports(d: &AllowedDestination) -> BTreeSet<u16> {
    PROTOCOLS
        .iter()
        .filter(|p| d.protocols.contains(p))
        .flat_map(|&p| d.effective_ports(p))
        .collect()
}

/// A pattern whose every match starts with `[` and ends with `]:<port>`:
/// `[`, `]`, `:` and digits are literal in OpenSSH globs, so such a
/// pattern can never match a BARE hostname and never serves a bare-name
/// fallback lookup, whichever target admitted it.
fn bracket_anchored(pattern: &str) -> bool {
    pattern.starts_with('[')
        && pattern
            .rsplit_once("]:")
            .is_some_and(|(_, port)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

/// What a wildcard-derived POSITIVE element may do in the derived store.
#[derive(Clone, Copy, PartialEq, Eq)]
enum GlobPolicy {
    /// Wildcard lines cross verbatim.
    Verbatim,
    /// Any hashed line + a wildcard on a non-default port: only
    /// bracket-anchored positives cross; exact destinations are projected.
    BracketAnchoredOnly,
    /// A hashed revocation: no wildcard positive crosses; exact projection.
    Suppressed,
}

impl Target {
    /// Every lookup token OpenSSH can form for the declared destinations,
    /// on every port each host is reachable on. Two rules beyond
    /// `put_host_port` (gortyn/3.2 re-review, the door review's follow-up):
    ///
    /// - A non-default-port lookup has TWO paths: `[host]:port`, and on
    ///   `HOST_NEW` the BARE host again (`sshconnect.c` `check_host_key`,
    ///   `case HOST_NEW` with `port != SSH_DEFAULT_PORT`). A line that
    ///   matches either path — trust or revocation — is consulted, so both
    ///   spellings are tokens for such a port.
    /// - A host declared exact is reachable on every port of every
    ///   wildcard destination that matches it; its tokens cover those
    ///   ports too, because a hashed line (a revocation of
    ///   `[host]:port`, say) can only ever match an EXACT token.
    fn from_destinations(destinations: &[AllowedDestination]) -> Vec<Self> {
        let ports_of = effective_ports;
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for d in destinations {
            let (name, wildcard) = match &d.host_pattern {
                DnsHostPattern::Exact(host) => (host.clone(), false),
                DnsHostPattern::SubdomainGlob(apex) => (format!("*.{apex}"), true),
                // Unknown shapes provision nothing.
                _ => continue,
            };
            let mut ports = ports_of(d);
            if !wildcard {
                for other in destinations {
                    if matches!(other.host_pattern, DnsHostPattern::SubdomainGlob(_))
                        && other.host_pattern.matches(&name)
                    {
                        ports.extend(ports_of(other));
                    }
                }
            }
            // Network policy accepts the canonical name and ONE terminal
            // dot. OpenSSH lowercases, but default proxied lookups retain
            // that dot. Include both languages so alias revocations cannot
            // vanish.
            let dotted = format!("{name}.");
            let mut tokens = BTreeSet::new();
            for port in ports {
                for spelling in [&name, &dotted] {
                    tokens.insert(host_token(spelling, port));
                    if port != 22 {
                        // The bare fallback path of a non-default port.
                        tokens.insert(host_token(spelling, 22));
                    }
                }
            }
            for token in tokens {
                if !seen.insert((wildcard, token.clone(), name.clone())) {
                    continue;
                }
                out.push(if wildcard {
                    Self::Glob {
                        token,
                        label: name.clone(),
                    }
                } else {
                    Self::Exact(token)
                });
            }
        }
        out
    }
}

/// OpenSSH's `put_host_port`: brackets and the decimal port are literal
/// parts of a non-default-port lookup, never glob character classes.
fn host_token(host: &str, port: u16) -> String {
    if port == 22 {
        host.to_string()
    } else {
        format!("[{host}]:{port}")
    }
}

/// Is there a byte string matched by both positives and NO negative?
/// Each glob is an NFA: `*` consumes at its own position or advances
/// without consuming; `?` consumes any byte; other bytes consume themselves.
/// Search the reachable product of their deterministic state sets.
///
/// The alphabet needs each literal byte plus one representative of all
/// other bytes (`*`/`?` treat those identically), at most 256 transitions
/// per state. Every state-vector scan/allocation is charged to the shared
/// work budget. Even an exponential pattern combination therefore stops
/// after bounded work and reports uncertainty rather than losing a revoke.
fn patterns_intersect(
    target: &str,
    positive: &str,
    negatives: &[&str],
    work_left: &mut usize,
) -> Option<bool> {
    let patterns: Vec<&[u8]> = [target, positive]
        .into_iter()
        .chain(negatives.iter().copied())
        .map(str::as_bytes)
        .collect();
    let width = patterns
        .iter()
        .try_fold(0usize, |n, p| n.checked_add(p.len().checked_add(1)?))?;
    *work_left = work_left.checked_sub(width)?;
    // Ordinary known_hosts stores mostly contain concrete names. Their
    // single candidate needs no automaton search, even for a glob target.
    if !positive.contains(['*', '?']) {
        // The greedy matcher may retry a wildcard suffix at every byte
        // of this candidate. Charge its worst-case product for the
        // target and each negative before taking this shortcut.
        let candidate_width = positive.len().checked_add(1)?;
        let matcher_width = width.checked_sub(candidate_width)?;
        *work_left = work_left.checked_sub(matcher_width.checked_mul(candidate_width)?)?;
        return Some(
            glob_match(target, positive) && !negatives.iter().any(|p| glob_match(p, positive)),
        );
    }
    let mut alphabet = BTreeSet::new();
    for pattern in &patterns {
        alphabet.extend(
            pattern
                .iter()
                .copied()
                .filter(|b| !matches!(b, b'*' | b'?')),
        );
    }
    if let Some(other) = (u8::MIN..=u8::MAX).find(|b| !alphabet.contains(b)) {
        alphabet.insert(other);
    }
    let initial: Vec<Vec<usize>> = patterns
        .iter()
        .map(|pattern| pattern_step(pattern, &[0], None))
        .collect();
    let mut seen = BTreeSet::from([initial.clone()]);
    let mut pending = VecDeque::from([initial]);
    while let Some(state) = pending.pop_front() {
        let accepts = |i: usize| state[i].last() == Some(&patterns[i].len());
        if accepts(0) && accepts(1) && !(2..patterns.len()).any(accepts) {
            return Some(true);
        }
        for &byte in &alphabet {
            // Each step scans the pattern and its current positions; the
            // factor also covers constructing/storing the next state.
            *work_left = work_left.checked_sub(width.checked_mul(4)?)?;
            let next: Vec<Vec<usize>> = patterns
                .iter()
                .zip(&state)
                .map(|(pattern, positions)| pattern_step(pattern, positions, Some(byte)))
                .collect();
            if !next[0].is_empty() && !next[1].is_empty() && seen.insert(next.clone()) {
                pending.push_back(next);
            }
        }
    }
    Some(false)
}

/// One byte transition followed by epsilon closure, or just the initial
/// closure (`None`). Positions stay sorted, including the accepting end.
fn pattern_step(pattern: &[u8], positions: &[usize], byte: Option<u8>) -> Vec<usize> {
    let mut reached = vec![false; pattern.len() + 1];
    for &position in positions {
        match byte {
            None => reached[position] = true,
            Some(b) => match pattern.get(position) {
                Some(b'*') => reached[position] = true,
                Some(&p) if p == b'?' || p == b => reached[position + 1] = true,
                _ => {}
            },
        }
    }
    for i in 0..pattern.len() {
        if reached[i] && pattern[i] == b'*' {
            reached[i + 1] = true;
        }
    }
    reached
        .into_iter()
        .enumerate()
        .filter_map(|(i, yes)| yes.then_some(i))
        .collect()
}

struct Line<'a> {
    marker: Option<&'a str>,
    hosts: &'a str,
    rest: &'a str,
}

/// Split one known_hosts line into marker / hosts field / the rest, the
/// way `hostfile.c` does; `None` for anything OpenSSH would skip or
/// reject (blank, comment, an unknown or doubled marker, a truncated
/// line with no key after the hosts field).
fn parse_line(raw: &str) -> Option<Line<'_>> {
    let trimmed = raw.trim_start_matches([' ', '\t']).trim_end();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let (marker, remainder) = match trimmed.strip_prefix('@') {
        Some(after) => {
            let end = after.find([' ', '\t'])?;
            let name = &after[..end];
            if name != "cert-authority" && name != "revoked" {
                return None;
            }
            (Some(name), after[end..].trim_start_matches([' ', '\t']))
        }
        None => (None, trimmed),
    };
    if remainder.starts_with('@') {
        return None;
    }
    let end = remainder.find([' ', '\t'])?;
    let hosts = &remainder[..end];
    let rest = remainder[end..].trim_start_matches([' ', '\t']);
    // A key line is at least `<keytype> <base64>`; fewer is truncated.
    if hosts.is_empty() || rest.split_whitespace().count() < 2 {
        return None;
    }
    Some(Line {
        marker,
        hosts,
        rest,
    })
}

struct Element<'a> {
    /// The element as written (emitted verbatim).
    raw: &'a str,
    negated: bool,
    /// The pattern without its `!`, lowercased for matching.
    pattern: String,
}

enum HostsField<'a> {
    Hashed { salt: Vec<u8>, hash: Vec<u8> },
    Plain(Vec<Element<'a>>),
}

/// Parse the hosts field: one hashed token, or a comma-separated list of
/// (possibly negated, possibly glob) names. `None` for a hashed token
/// OpenSSH would call invalid (bad base64, a salt that is not 20 bytes).
fn parse_hosts_field(field: &str) -> Option<HostsField<'_>> {
    if let Some(after) = field.strip_prefix("|1|") {
        let (salt_b64, hash_b64) = after.split_once('|')?;
        let engine = base64::engine::general_purpose::STANDARD;
        let salt = engine.decode(salt_b64).ok()?;
        let hash = engine.decode(hash_b64).ok()?;
        if salt.len() != HASH_SALT_LEN || hash.len() != HASH_SALT_LEN {
            return None;
        }
        return Some(HostsField::Hashed { salt, hash });
    }
    if field.starts_with('|') {
        return None;
    }
    let elements = field
        .split(',')
        .filter(|e| !e.is_empty())
        .map(|raw| {
            let (negated, pattern) = match raw.strip_prefix('!') {
                Some(rest) => (true, rest),
                None => (false, raw),
            };
            Element {
                raw,
                negated,
                pattern: pattern.to_ascii_lowercase(),
            }
        })
        .collect::<Vec<_>>();
    if elements.is_empty() {
        return None;
    }
    // `match_pattern_list` copies a subpattern (after its `!`) into a
    // 1024-byte buffer and returns NO MATCH for the whole list once a
    // subpattern reaches 1023 bytes, so such a line vouches for nothing
    // and revokes nothing in OpenSSH. Trimming its aliases would revive it.
    if elements
        .iter()
        .any(|e| e.pattern.len() >= MAX_SUBPATTERN_LEN)
    {
        return None;
    }
    Some(HostsField::Plain(elements))
}

/// `HMAC-SHA1(key = salt, msg = token)` — `host_hash` in `hostfile.c`.
fn hmac_sha1(salt: &[u8], token: &[u8]) -> Vec<u8> {
    let mut mac = Hmac::<Sha1>::new_from_slice(salt).expect("HMAC accepts any key length");
    mac.update(token);
    mac.finalize().into_bytes().to_vec()
}

/// OpenSSH's `match_pattern`: `*` matches any run (including empty), `?`
/// any one byte, everything else itself. Both sides lowercase.
fn glob_match(pattern: &str, text: &str) -> bool {
    let p = pattern.as_bytes();
    let t = text.as_bytes();
    // Iterative wildcard matching with backtracking to the last `*`.
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star = Some((pi, ti));
            pi += 1;
        } else if let Some((sp, st)) = star {
            pi = sp + 1;
            ti = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

/// Write the planned files into `control_dir`, world-readable (the guest
/// runs as uid 0 in its user namespace; the directory bind is `ro`). The
/// container tier's delivery; the VM tiers send the same bytes as the
/// `SshClientFiles` control frame (`PendingClientFiles`, gortyn/3.3) and
/// the guest writes them.
#[cfg(unix)]
#[cfg_attr(
    not(target_os = "linux"),
    allow(dead_code, reason = "the container tier's writer")
)]
pub(crate) fn write_plumbing(
    control_dir: &std::path::Path,
    plumbing: &Plumbing,
) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    for (name, content) in [
        (SSH_CONFIG_FILENAME, &plumbing.ssh_config),
        (KNOWN_HOSTS_FILENAME, &plumbing.known_hosts),
    ] {
        let path = control_dir.join(name);
        std::fs::write(&path, content)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    }
    Ok(())
}

/// The create-time log of ONE sandbox's derivation — the same lines on
/// every tier (gortyn/3.3: the container backend writes the files into
/// the control directory; the VM backends queue them for the control
/// channel): a WARN per gap the derivation reported, each naming what the
/// operator can do about it, then the headline — the vouching counts, or
/// the empty-store WARN (ssh on the injected defaults fails closed). The
/// empty-store WARN names only ORDINARY destinations declared `Ssh` or
/// `Tcp`: its remedy (the operator's own known_hosts) cannot help a declared
/// seat, whose unpinned and unreadable-pin WARNs above name the seat's own
/// remedy, and a destination declared only `Https` is not declared for ssh
/// (the label is a declaration; CONNECT passthrough enforces host and port).
/// It fires only when `ordinary` is zero, and `ordinary` counts every
/// non-seat destination, so a line for an HTTPS-only host suppresses it
/// even when a declared ssh host has none, as `matched` did before the
/// gortyn/5.3 security review's U8. The operator left that as it is (that
/// review's Codex round, Q2): the WARN is a diagnostic, not a control, and
/// changes no trust decision. A client that keeps the stanza's
/// `StrictHostKeyChecking yes` refuses a host with no trust line; one that
/// overrides it (`future/0147`) is not stopped by the WARN either.
pub(crate) fn log_derivation(
    sandbox_id: SandboxId,
    networking: &NetworkingMode,
    plumbing: &Plumbing,
) {
    let destinations: Vec<String> = match networking {
        NetworkingMode::DnsAllowList(policy) => policy
            .allowed_destinations
            .iter()
            .map(crate::ssh_plumbing::destination_label)
            .collect(),
        _ => Vec::new(),
    };
    let ordinary_destinations: Vec<String> = match networking {
        NetworkingMode::DnsAllowList(policy) => policy
            .allowed_destinations
            .iter()
            .filter(|d| {
                !d.host_pattern.is_mesh()
                    && d.protocols
                        .iter()
                        .any(|p| matches!(p, Protocol::Ssh | Protocol::Tcp))
            })
            .map(crate::ssh_plumbing::destination_label)
            .collect(),
        _ => Vec::new(),
    };
    for skipped in &plumbing.skipped {
        match skipped {
            crate::ssh_plumbing::Skipped::GlobAgainstHashedLines { pattern } => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    pattern = %pattern,
                    "known_hosts derivation: a subdomain-glob destination cannot be \
                     matched against hashed (|1|) known_hosts lines, so hashed trust \
                     derives nothing for it; declare the exact host, or keep an \
                     unhashed entry for it in your known_hosts"
                );
            }
            crate::ssh_plumbing::Skipped::GlobSuppressedByHashedRevocation { pattern } => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    pattern = %pattern,
                    "known_hosts derivation: a hashed revocation may apply to an unknown \
                     member of this family; all wildcard trust is suppressed and exact \
                     destinations are provisioned as exact tokens; declare exact hosts"
                );
            }
            crate::ssh_plumbing::Skipped::GlobFallbackTrustWithheld { pattern } => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    pattern = %pattern,
                    "known_hosts derivation: a wildcard family in this policy is declared \
                     on a non-default port and the store has hashed lines ANYWHERE, so for \
                     EVERY wildcard family an unresolvable hashed pin could be the \
                     conflicting entry that blocks OpenSSH's bare-name fallback; only \
                     bracket-anchored wildcard trust ([*.family]:port) crosses, exact \
                     destinations are provisioned as exact tokens, and revocations cross; \
                     declare the hosts exactly, or remove hashed entries from the \
                     operator's known_hosts"
                );
            }
            crate::ssh_plumbing::Skipped::PatternMatchBudgetExceeded { pattern } => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    pattern = %pattern,
                    "known_hosts derivation: wildcard matching exhausted its work budget; \
                     the entire derived store is empty so an unchecked revocation cannot \
                     disappear; declare exact hosts or simplify known_hosts patterns"
                );
            }
            crate::ssh_plumbing::Skipped::MeshSeatUnpinned { uuid } => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    seat = %uuid,
                    "{}",
                    mesh_seat_unpinned_warning(uuid)
                );
            }
            crate::ssh_plumbing::Skipped::MeshSeatPinsUnreadable { uuid, error } => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    seat = %uuid,
                    error = %error,
                    "{}",
                    mesh_seat_pins_unreadable_warning(uuid)
                );
            }
        }
    }
    if !ordinary_destinations.is_empty() && plumbing.ordinary == 0 {
        tracing::warn!(
            sandbox_id = %sandbox_id,
            destinations = ?ordinary_destinations,
            "known_hosts derivation is empty: nothing in the operator's known_hosts \
             vouches for a declared destination, so ssh inside the sandbox fails \
             closed (\"Host key verification failed\"); connect once from the host or \
             ssh-keyscan the destination into your own known_hosts — never \
             StrictHostKeyChecking no"
        );
    } else {
        tracing::info!(
            sandbox_id = %sandbox_id,
            ordinary = plumbing.ordinary,
            pins = plumbing.pins,
            destinations = ?destinations,
            "sandbox ssh plumbing prepared (ssh_config stanza + derived known_hosts)"
        );
    }
}

/// The unpinned-seat WARN (gortyn/5.2 P5-3b), naming the one remedy: the
/// host's own first contact is the only thing that pins.
fn mesh_seat_unpinned_warning(uuid: &str) -> String {
    format!(
        "known_hosts derivation: declared fleet seat {uuid}.mesh has no pinned host key on \
         this host, so nothing vouches for it inside the sandbox (ssh fails closed) and its \
         CONNECT is refused; dial it once from the host (`ssh {uuid}.mesh`), then relaunch"
    )
}

/// The pin-store fault WARN (gortyn/5.2 P5-3b) — its own line, never the
/// unpinned one.
fn mesh_seat_pins_unreadable_warning(uuid: &str) -> String {
    format!(
        "known_hosts derivation: the host-key pin store could not be read for declared fleet \
         seat {uuid}.mesh — a fault, not an absent pin — so nothing vouches for it inside the \
         sandbox; repair the pin store (<state_dir>/ssh/host-pins), then relaunch"
    )
}

/// A destination as the create log names it.
pub(crate) fn destination_label(d: &AllowedDestination) -> String {
    match &d.host_pattern {
        DnsHostPattern::Exact(h) => h.clone(),
        DnsHostPattern::SubdomainGlob(a) => format!("*.{a}"),
        _ => "<unknown pattern>".to_string(),
    }
}

// Unix-only like the module's consumers: the writer test reads Unix modes,
// and the real-client oracle spawns `ssh`/`sshd`; the derivation has no
// Windows consumer to pin yet (the HCS tier, PRD decision 8).
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use proxenos_capabilities::NetworkPolicy;
    use std::path::Path;

    fn dest(pattern: &str, ports: &[u16], protocols: &[Protocol]) -> AllowedDestination {
        AllowedDestination::new(
            DnsHostPattern::parse(pattern).unwrap(),
            ports.to_vec(),
            protocols.to_vec(),
        )
        .unwrap()
    }

    const KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
    /// A second, distinct key (a real `ssh-keygen -t ed25519` public
    /// line, 2026-09-08) for the conflicting-pin cases.
    const KEY2: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMHcmTMk+mN+A3ncWSLOU68/cBwjsoR+YvcVl3EoEpOw";

    // Real `ssh-keygen -H` output (OpenSSH 10.3p1, 2026-09-07), each line
    // confirmed by `ssh-keygen -F <host>`; the vectors are independent of
    // this module's HMAC, so a wrong message construction (say, the
    // bracket form hashed without its port) fails here rather than
    // agreeing with a fixture computed by the code under test.
    const HASHED_GITHUB: &str = "|1|EfLrX2Zs/GMa7u1G8TUP58khLOA=|WUi8JpKQUIWt0iB1YyOPQ6xMqqU=";
    const HASHED_GITHUB_443: &str = "|1|jK7iQGXomIL/MvgNEleR9pqXt0Q=|A/S2YkSWMd/0p3UEGEPDf72h4lg=";
    const HASHED_GITLAB: &str = "|1|53n0PZNLlzzM10XG0bnAaybRNWk=|txPKdU7THLNrLkUkOmtz3/eDwEU=";
    const HASHED_API_GITHUB: &str = "|1|b6LkCfl1ak6Milqg0v4MRJwy7Ng=|qqpjVCBRQLoNDkpPGB1a2Jm5bIk=";

    /// Each row: (name, source lines, destinations, expected lines,
    /// expected skipped).
    #[test]
    fn derive_known_hosts_table() {
        use Protocol::{Https, Ssh};
        let plain_gh = format!("github.com {KEY}");
        let bracket_gh = format!("[github.com]:443 {KEY}");
        let hashed_gh = format!("{HASHED_GITHUB} {KEY}");
        let hashed_gh_443 = format!("{HASHED_GITHUB_443} {KEY}");
        let hashed_gitlab = format!("{HASHED_GITLAB} {KEY}");
        let hashed_api_gh = format!("{HASHED_API_GITHUB} {KEY}");
        let mut wrong_hash = hashed_gh.clone();
        // Flip one hash character so the HMAC no longer matches.
        let idx = wrong_hash.rfind('|').unwrap() + 1;
        let c = wrong_hash.as_bytes()[idx];
        wrong_hash.replace_range(idx..idx + 1, if c == b'A' { "B" } else { "A" });
        let short_salt = {
            let engine = base64::engine::general_purpose::STANDARD;
            format!(
                "|1|{}|{} {KEY}",
                engine.encode([1u8; 19]),
                engine.encode([2u8; 20])
            )
        };
        type Row<'a> = (
            &'a str,
            Vec<String>,
            Vec<AllowedDestination>,
            Vec<String>,
            Vec<Skipped>,
        );
        let rows: Vec<Row<'_>> = vec![
            (
                "plain exact host on the default port",
                vec![plain_gh.clone()],
                vec![dest("github.com", &[], &[Ssh])],
                vec![plain_gh.clone()],
                vec![],
            ),
            (
                "a plain host line IS consulted for a non-22 port: the bare-name fallback",
                vec![plain_gh.clone()],
                vec![dest("github.com", &[443], &[Ssh])],
                vec![plain_gh.clone()],
                vec![],
            ),
            (
                "bracket form matches the declared non-22 port",
                vec![bracket_gh.clone()],
                vec![dest("github.com", &[443], &[Ssh])],
                vec![bracket_gh.clone()],
                vec![],
            ),
            (
                "tokens cover every effective port across the declared protocols",
                vec![plain_gh.clone(), bracket_gh.clone()],
                vec![dest("github.com", &[], &[Https, Ssh])],
                vec![plain_gh.clone(), bracket_gh.clone()],
                vec![],
            ),
            (
                "hashed line matched by HMAC-SHA1 over the declared exact name",
                vec![hashed_gh.clone()],
                vec![dest("github.com", &[], &[Ssh])],
                vec![hashed_gh.clone()],
                vec![],
            ),
            (
                "hashed bracket form for a non-22 port",
                vec![hashed_gh_443.clone()],
                vec![dest("github.com", &[443], &[Ssh])],
                vec![hashed_gh_443.clone()],
                vec![],
            ),
            (
                "a bare-host hash IS consulted for :443: the bare-name fallback",
                vec![hashed_gh.clone()],
                vec![dest("github.com", &[443], &[Ssh])],
                vec![hashed_gh.clone()],
                vec![],
            ),
            (
                "hashed line with a mismatched HMAC is not derived",
                vec![wrong_hash.clone()],
                vec![dest("github.com", &[], &[Ssh])],
                vec![],
                vec![],
            ),
            (
                "hashed line with a 19-byte salt is invalid and skipped",
                vec![short_salt.clone()],
                vec![dest("github.com", &[], &[Ssh])],
                vec![],
                vec![],
            ),
            (
                "hashed line for an undeclared host never crosses",
                vec![hashed_gitlab.clone()],
                vec![dest("github.com", &[], &[Ssh])],
                vec![],
                vec![],
            ),
            (
                "glob line vouches for an exact destination",
                vec![format!("*.github.com {KEY}")],
                vec![dest("api.github.com", &[], &[Ssh])],
                vec![format!("*.github.com {KEY}")],
                vec![],
            ),
            (
                "question-mark glob, and brackets are literal",
                vec![format!("[git?.example]:2222 {KEY}")],
                vec![dest("git1.example", &[2222], &[Ssh])],
                vec![format!("[git?.example]:2222 {KEY}")],
                vec![],
            ),
            (
                "cert-authority for everything vouches for a subdomain glob",
                vec![format!("@cert-authority * {KEY}")],
                vec![dest("*.corp.example", &[], &[Ssh])],
                vec![format!("@cert-authority * {KEY}")],
                vec![],
            ),
            (
                "cert-authority for the family vouches for a subdomain glob",
                vec![format!("@cert-authority *.corp.example {KEY}")],
                vec![dest("*.corp.example", &[], &[Ssh])],
                vec![format!("@cert-authority *.corp.example {KEY}")],
                vec![],
            ),
            (
                "a narrower glob line vouches for its members of the declared family",
                vec![format!("*.eu.corp.example {KEY}")],
                vec![dest("*.corp.example", &[], &[Ssh])],
                vec![format!("*.eu.corp.example {KEY}")],
                vec![],
            ),
            (
                "a concrete subdomain line vouches for a subdomain glob, apex excluded",
                vec![
                    format!("git.corp.example {KEY}"),
                    format!("corp.example {KEY}"),
                ],
                vec![dest("*.corp.example", &[], &[Ssh])],
                vec![format!("git.corp.example {KEY}")],
                vec![],
            ),
            (
                "revoked marker copied verbatim",
                vec![format!("@revoked github.com {KEY}")],
                vec![dest("github.com", &[], &[Ssh])],
                vec![format!("@revoked github.com {KEY}")],
                vec![],
            ),
            (
                "an unknown marker is invalid and skipped",
                vec![format!("@bogus github.com {KEY}")],
                vec![dest("github.com", &[], &[Ssh])],
                vec![],
                vec![],
            ),
            (
                "a negated element that matches excludes the line",
                vec![format!("!api.github.com,*.github.com {KEY}")],
                vec![dest("api.github.com", &[], &[Ssh])],
                vec![],
                vec![],
            ),
            (
                "negations travel with a matched glob",
                vec![format!("*.corp.example,!internal.corp.example {KEY}")],
                vec![dest("*.corp.example", &[], &[Ssh])],
                vec![format!("*.corp.example,!internal.corp.example {KEY}")],
                vec![],
            ),
            (
                "a negated family excludes the family destination",
                vec![format!("*,!*.corp.example,!*.corp.example. {KEY}")],
                vec![dest("*.corp.example", &[], &[Ssh])],
                vec![],
                vec![],
            ),
            (
                "exclusion is per destination: the line still vouches for the other host",
                vec![format!("!api.github.com,*.github.com {KEY}")],
                vec![
                    dest("api.github.com", &[], &[Ssh]),
                    dest("web.github.com", &[], &[Ssh]),
                ],
                vec![format!("!api.github.com,*.github.com {KEY}")],
                vec![],
            ),
            (
                "an undeclared alias on the same line is trimmed",
                vec![format!("github.com,140.82.112.3,gitlab.com {KEY}")],
                vec![dest("github.com", &[], &[Ssh])],
                vec![format!("github.com {KEY}")],
                vec![],
            ),
            (
                "matching is case-insensitive; the element is emitted verbatim",
                vec![format!("GitHub.COM {KEY}")],
                vec![dest("github.com", &[], &[Ssh])],
                vec![format!("GitHub.COM {KEY}")],
                vec![],
            ),
            (
                "a subdomain-glob destination against a hashed store derives nothing and says so",
                vec![hashed_api_gh.clone()],
                vec![dest("*.github.com", &[], &[Ssh])],
                vec![],
                vec![Skipped::GlobAgainstHashedLines {
                    pattern: "*.github.com".into(),
                }],
            ),
            (
                "no hashed line, no glob report",
                vec![plain_gh.clone()],
                vec![dest("*.github.com", &[], &[Ssh])],
                vec![],
                vec![],
            ),
            (
                "comments, blanks, truncated and malformed lines are dropped",
                vec![
                    "# a comment".to_string(),
                    String::new(),
                    "github.com".to_string(),
                    "github.com ssh-ed25519".to_string(),
                    "|1|not-base64!|zzz ssh-ed25519 AAAA".to_string(),
                    plain_gh.clone(),
                ],
                vec![dest("github.com", &[], &[Ssh])],
                vec![plain_gh.clone()],
                vec![],
            ),
            (
                "duplicate lines are emitted once",
                vec![plain_gh.clone(), plain_gh.clone()],
                vec![dest("github.com", &[], &[Ssh])],
                vec![plain_gh.clone()],
                vec![],
            ),
        ];
        for (name, lines, dests, expected_lines, expected_skipped) in rows {
            let got = derive_known_hosts(lines.iter().map(String::as_str), &dests);
            assert_eq!(got.lines, expected_lines, "{name}: lines");
            assert_eq!(got.skipped, expected_skipped, "{name}: skipped");
        }
    }

    #[test]
    fn derive_known_hosts_negation_is_per_lookup_token() {
        for (pattern, ports, hosts) in [
            (
                "github.com",
                vec![22, 2222],
                "!github.com,[github.com]:2222",
            ),
            ("github.com", vec![22, 443], "!github.com,[github.com]:443"),
            (
                "*.corp.example",
                vec![22, 2222],
                "!*.corp.example,[*.corp.example]:2222",
            ),
        ] {
            for marker in ["", "@revoked "] {
                let line = format!("{marker}{hosts} {KEY}");
                let got =
                    derive_known_hosts([line.as_str()], &[dest(pattern, &ports, &[Protocol::Ssh])]);
                assert_eq!(got.lines, [line], "{pattern} {ports:?} {marker}");
            }
        }
        // The effective-port union of multiple protocols has the same
        // per-token semantics as an explicit two-port declaration.
        let line = format!("@revoked !github.com,[github.com]:443 {KEY}");
        let got = derive_known_hosts(
            [line.as_str()],
            &[dest("github.com", &[], &[Protocol::Ssh, Protocol::Https])],
        );
        assert_eq!(got.lines, [line]);
    }

    #[test]
    fn derive_known_hosts_preserves_intersecting_revocations() {
        // For each kept row, a real lookup has both the ordinary trust
        // and the revocation. Losing the latter would turn a revoked key
        // back into an accepted key. Negatives are part of the language,
        // not a reason to discard every other member of the family.
        for (hosts, port, keep) in [
            ("*.example", 22, true),
            ("*.eu.corp.example", 22, true),
            ("git?.corp.example", 22, true),
            ("git??.corp.example,!gitab.corp.example", 22, true),
            ("*.example,!*.corp.example", 22, false),
            ("git?.corp.example,!git*.corp.example", 22, false),
            ("*.other.example", 22, false),
            ("[git?.corp.example]:2222", 2222, true),
            // A bare revocation is consulted on the port's bare-name
            // fallback path, so it crosses with the bracketed trust.
            ("*.corp.example", 2222, true),
            ("[*.corp.example]:2222", 22, false),
        ] {
            let ordinary = format!("{} {KEY}", host_token("*.corp.example", port));
            let revoked = format!("@revoked {hosts} {KEY}");
            let got = derive_known_hosts(
                [ordinary.as_str(), revoked.as_str()],
                &[dest("*.corp.example", &[port], &[Protocol::Ssh])],
            );
            let expected = if keep {
                vec![ordinary, revoked]
            } else {
                vec![ordinary]
            };
            assert_eq!(got.lines, expected, "{hosts} on {port}");
        }
    }

    #[test]
    fn derive_known_hosts_preserves_terminal_dot_lookup_aliases() {
        // Policy matching strips one terminal dot, while default proxied
        // OpenSSH keeps it in its known_hosts lookup token. Both spellings
        // must retain revocations, on every effective port.
        for pattern in ["*.github.com", "api.github.com"] {
            for port in [22, 2222] {
                let ordinary = format!("* {KEY}");
                let revoked = format!("@revoked {} {KEY}", host_token("api.github.com.", port));
                let got = derive_known_hosts(
                    [ordinary.as_str(), revoked.as_str()],
                    &[dest(pattern, &[port], &[Protocol::Ssh])],
                );
                assert_eq!(got.lines, [ordinary, revoked], "{pattern} on {port}");

                // Two terminal dots are not normalized by the policy.
                let outside = format!("@revoked {} {KEY}", host_token("api.github.com..", port));
                let got = derive_known_hosts(
                    [outside.as_str()],
                    &[dest(pattern, &[port], &[Protocol::Ssh])],
                );
                assert!(got.lines.is_empty(), "two dots: {pattern} on {port}");
            }
        }

        // Independently generated by ssh-keygen -H and checked with -F
        // for api.github.com. and [api.github.com.]:2222 respectively.
        for (port, hashed) in [
            (
                22,
                "|1|HLC1b+IMYvQv5wX6U5MySRALsyE=|5mxFG0v8+EleuxMUMLqMQkPs1gw=",
            ),
            (
                2222,
                "|1|+CnEnh/tM/tsstS5Yj38lr4Hw8I=|W2Qy8FDjbmzFncm4IicyqSPIVfU=",
            ),
        ] {
            let ordinary = format!("* {KEY}");
            let revoked = format!("@revoked {hashed} {KEY}");
            let got = derive_known_hosts(
                [ordinary.as_str(), revoked.as_str()],
                &[dest("api.github.com", &[port], &[Protocol::Ssh])],
            );
            assert_eq!(got.lines, [ordinary, revoked], "hashed alias on {port}");
        }

        // A canonical-name exclusion does not exclude its dotted alias.
        // Keeping the source's negatives preserves that distinction.
        for (pattern, exclusion) in [
            ("api.github.com", "api.github.com"),
            ("*.github.com", "*.github.com"),
        ] {
            let partial = format!("*,!{exclusion} {KEY}");
            let got =
                derive_known_hosts([partial.as_str()], &[dest(pattern, &[], &[Protocol::Ssh])]);
            assert_eq!(got.lines, [partial], "dotted alias remains: {pattern}");
            let complete = format!("*,!{exclusion},!{exclusion}. {KEY}");
            let got =
                derive_known_hosts([complete.as_str()], &[dest(pattern, &[], &[Protocol::Ssh])]);
            assert!(got.lines.is_empty(), "both aliases excluded: {pattern}");
        }
    }

    #[test]
    fn derive_known_hosts_hashed_revocation_suppresses_globs_without_widening_exact_trust() {
        let broad = format!("* {KEY}");
        let revoked = format!("@revoked {HASHED_API_GITHUB} {KEY}");
        let glob = dest("*.github.com", &[], &[Protocol::Ssh]);
        for reverse in [false, true] {
            let sources = if reverse {
                [revoked.as_str(), broad.as_str()]
            } else {
                [broad.as_str(), revoked.as_str()]
            };
            let got = derive_known_hosts(sources, std::slice::from_ref(&glob));
            assert!(
                got.lines.is_empty(),
                "unknown revoked member must not be trusted"
            );
            assert!(!got.skipped.is_empty(), "suppression must be visible");

            // Keeping '*' for the exact target would silently trust the
            // suppressed wildcard members too. Emit only the exact token.
            let exact = dest("github.com", &[22, 2222], &[Protocol::Ssh]);
            let got = derive_known_hosts(sources, &[glob.clone(), exact]);
            assert_eq!(
                got.lines,
                [format!(
                    "[github.com.]:2222,[github.com]:2222,github.com,github.com. {KEY}"
                )]
            );

            // A fully identified revocation still crosses for its exact
            // destination, even when a wildcard in the same policy cannot
            // be provisioned. The source order remains unchanged.
            let exact = dest("api.github.com", &[], &[Protocol::Ssh]);
            let got = derive_known_hosts(sources, &[glob.clone(), exact]);
            let exact_trust = format!("api.github.com,api.github.com. {KEY}");
            let expected = if reverse {
                vec![revoked.clone(), exact_trust]
            } else {
                vec![exact_trust, revoked.clone()]
            };
            assert_eq!(got.lines, expected);
        }

        // Ordinary hashed trust is the existing enumeration limitation;
        // it does not make independently provisioned plain trust unsafe.
        let hashed_trust = format!("{HASHED_API_GITHUB} {KEY}");
        let got = derive_known_hosts(
            [broad.as_str(), hashed_trust.as_str()],
            std::slice::from_ref(&glob),
        );
        assert_eq!(got.lines.as_slice(), std::slice::from_ref(&broad));

        // A malformed hash is not an OpenSSH revocation and must not
        // suppress a valid family declaration.
        let malformed = format!("@revoked |1|invalid|invalid {KEY}");
        let got = derive_known_hosts([broad.as_str(), malformed.as_str()], &[glob]);
        assert_eq!(got.lines, [broad]);
    }

    #[test]
    fn derive_known_hosts_pattern_budget_exhaustion_discards_all_trust() {
        let exact = format!("{HASHED_GITHUB} {KEY}");
        let broad = format!("* {KEY}");
        let got = derive_known_hosts_with_budget(
            [exact.as_str(), broad.as_str()],
            &[
                dest("github.com", &[], &[Protocol::Ssh]),
                dest("*.corp.example", &[], &[Protocol::Ssh]),
            ],
            0,
        );
        assert!(
            got.lines.is_empty(),
            "even previously selected exact trust must be discarded"
        );
        assert!(got.skipped.iter().any(|gap| matches!(
            gap,
            Skipped::PatternMatchBudgetExceeded { pattern } if pattern == "*.corp.example"
        )));
    }

    /// The budget must admit an honest fleet-sized store: 20,000 realistic
    /// `host,ip` lines against a two-port wildcard destination derive in
    /// full (the unmatched IP alias trimmed off each), where the original
    /// 1,000,000-unit budget emptied the whole derivation below 500 lines
    /// and 8,000,000 below 5,000.
    #[test]
    fn derive_known_hosts_budget_admits_a_fleet_sized_store() {
        let lines: Vec<String> = (0..20_000)
            .map(|i| {
                format!(
                    "host{i:05}.corp.example,192.168.{}.{} {KEY}",
                    (i / 256) % 256,
                    i % 256
                )
            })
            .collect();
        let got = derive_known_hosts(
            lines.iter().map(String::as_str),
            &[dest("*.corp.example", &[22, 2222], &[Protocol::Ssh])],
        );
        assert!(got.skipped.is_empty(), "{:?}", got.skipped);
        assert_eq!(got.lines.len(), 20_000);
        for (i, line) in got.lines.iter().enumerate() {
            assert_eq!(*line, format!("host{i:05}.corp.example {KEY}"));
        }
    }

    #[test]
    fn patterns_intersect_matches_an_exhaustive_small_language() {
        // These patterns can match strings of length at most three.
        // Enumerate every such string over the literal alphabet plus an
        // 'other' representative; the ordinary matcher's concrete lookup
        // is an independent oracle for intersection AND union-negation.
        let patterns = ["", "a", "b", "?", "a?", "?b", "???"];
        let negatives = [vec![], vec!["a*"], vec!["?b", "b*"], vec!["a*", "b*", "x*"]];
        let mut texts = vec![String::new()];
        let mut layer = vec![String::new()];
        for _ in 0..3 {
            layer = layer
                .iter()
                .flat_map(|prefix| {
                    ['a', 'b', 'x', 'y']
                        .into_iter()
                        .map(move |c| format!("{prefix}{c}"))
                })
                .collect();
            texts.extend(layer.iter().cloned());
        }
        for target in patterns {
            for positive in patterns {
                for negative in &negatives {
                    let expected = texts.iter().any(|text| {
                        glob_match(target, text)
                            && glob_match(positive, text)
                            && !negative.iter().any(|p| glob_match(p, text))
                    });
                    let mut budget = MAX_PATTERN_MATCH_WORK;
                    assert_eq!(
                        patterns_intersect(target, positive, negative, &mut budget),
                        Some(expected),
                        "{target:?} {positive:?} {negative:?}"
                    );
                }
            }
        }
        for (target, positive, negatives, expected) in [
            ("*", "*", vec![""], true),
            ("a*", "*b", vec!["a?b"], true),
            ("a*", "*b", vec!["a*"], false),
            ("a?", "?b", vec!["ab"], false),
            ("a*", "*b", vec!["ab", "a?*b"], false),
        ] {
            let mut budget = MAX_PATTERN_MATCH_WORK;
            assert_eq!(
                patterns_intersect(target, positive, &negatives, &mut budget),
                Some(expected)
            );
        }
    }

    #[test]
    fn concrete_positive_matching_is_charged_for_worst_case_backtracking() {
        // Sized against the 64M budget: the widths (~98k) fit the
        // state-vector charge, but the greedy matcher's worst case —
        // retrying the long negative at each `a` — is ~2.1G units.
        let positive = format!("{}.example", "a".repeat(65_536));
        let negative = format!("*{}b", "a".repeat(32_768));
        let mut budget = MAX_PATTERN_MATCH_WORK;
        assert_eq!(
            patterns_intersect("*.example", &positive, &[&negative], &mut budget),
            None,
            "a concrete positive cannot bypass the shared matching budget",
        );

        let mut budget = MAX_PATTERN_MATCH_WORK;
        assert_eq!(
            patterns_intersect("*.example", "api.example", &["*b"], &mut budget),
            Some(true),
            "ordinary concrete names still use the fast path",
        );
    }

    /// Real `ssh-keygen -H` of `[api.corp.example]:2222` (OpenSSH 10.3p1,
    /// 2026-09-08, the door review's follow-up), confirmed by `-F` on the
    /// bracket token and a non-match on the bare name.
    const HASHED_API_CORP_2222: &str =
        "|1|aZJWtDw7BSsGeAK15eEuLhi/4Ts=|2vbCUSzBw2T09zyPaTqlzb8MynA=";

    /// OpenSSH retries the BARE host when a non-default-port lookup is
    /// `HOST_NEW`, so a bare-name revocation applies to `host:2222` and
    /// must cross with the trust that reaches the same host — for an
    /// exact destination, and for a wildcard one. The same fallback makes
    /// bare trust reachable on the non-default port (the last row): the
    /// derived store copies exactly what the client would consult.
    #[test]
    fn derive_known_hosts_keeps_bare_name_lines_for_non_default_port_lookups() {
        let broad = format!("*.example {KEY}");
        let revoked = format!("@revoked api.corp.example {KEY}");
        let bare_trust = format!("api.corp.example {KEY}");
        for (name, dests, source, expected) in [
            (
                "exact non-default port beside a port-22 neighbour",
                vec![
                    dest("api.corp.example", &[2222], &[Protocol::Ssh]),
                    dest("helper.example", &[22], &[Protocol::Ssh]),
                ],
                vec![broad.clone(), revoked.clone()],
                vec![broad.clone(), revoked.clone()],
            ),
            (
                "wildcard destination on a non-default port",
                vec![dest("*.corp.example", &[2222], &[Protocol::Ssh])],
                vec![broad.clone(), revoked.clone()],
                vec![broad.clone(), revoked.clone()],
            ),
            (
                "bare trust reaches the non-default port through the fallback",
                vec![dest("api.corp.example", &[2222], &[Protocol::Ssh])],
                vec![bare_trust.clone()],
                vec![bare_trust.clone()],
            ),
        ] {
            let got = derive_known_hosts(source.iter().map(String::as_str), &dests);
            assert_eq!(got.lines, expected, "{name}");
            assert!(got.skipped.is_empty(), "{name}: {:?}", got.skipped);
        }
    }

    /// A host declared exact on one port is reachable on every port of a
    /// wildcard destination that matches it. A hashed revocation of
    /// `[host]:port` can only match an exact token, so the exact host's
    /// tokens must cover the wildcard's ports too — otherwise the
    /// revocation is dropped while the bare trust survives and the
    /// client's bare-name fallback accepts the revoked key.
    #[test]
    fn derive_known_hosts_exact_hosts_inherit_the_ports_of_overlapping_wildcards() {
        let trust = format!("api.corp.example {KEY}");
        let revoked = format!("@revoked {HASHED_API_CORP_2222} {KEY}");
        let dests = [
            dest("api.corp.example", &[22], &[Protocol::Ssh]),
            dest("*.corp.example", &[2222], &[Protocol::Ssh]),
        ];
        let got = derive_known_hosts([trust.as_str(), revoked.as_str()], &dests);
        assert_eq!(got.lines, [trust, revoked]);
        assert!(got.skipped.iter().any(|gap| matches!(
            gap,
            Skipped::GlobSuppressedByHashedRevocation { pattern } if pattern == "*.corp.example"
        )));
    }

    /// `match_pattern_list` refuses the WHOLE hosts field once a
    /// subpattern reaches 1023 bytes, so such a line matches nothing in
    /// OpenSSH; trimming its aliases must not revive it. The boundary is
    /// checked against `ssh-keygen -F` where OpenSSH is installed.
    #[test]
    fn parse_hosts_field_refuses_an_overlong_subpattern_like_openssh() {
        let ok = format!("helper.example,{}", "a".repeat(1022));
        let too_long = format!("helper.example,{}", "a".repeat(1023));
        let negated_ok = format!("helper.example,!{}", "a".repeat(1022));
        assert!(parse_hosts_field(&ok).is_some());
        assert!(parse_hosts_field(&negated_ok).is_some());
        assert!(parse_hosts_field(&too_long).is_none());

        let dests = [dest("helper.example", &[22], &[Protocol::Ssh])];
        let revived = format!("{too_long} {KEY}");
        assert!(
            derive_known_hosts([revived.as_str()], &dests)
                .lines
                .is_empty(),
            "an alias OpenSSH ignores must not be trimmed into a usable line"
        );
        let kept = format!("{ok} {KEY}");
        assert_eq!(
            derive_known_hosts([kept.as_str()], &dests).lines,
            [format!("helper.example {KEY}")]
        );

        if which_binary("ssh-keygen").is_none() {
            require_ssh_tools("the ssh-keygen -F boundary check", "ssh-keygen not found");
            eprintln!("skipping the ssh-keygen -F boundary check: ssh-keygen not found");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        // Probe before judging: a confined ssh-keygen that cannot read a
        // file in this tempdir (a host whose SELinux policy confines it, as
        // a self-hosted CI runner's did until 2026-10-10; it also refused to
        // WRITE a key there) would fail the positive control for a reason
        // unrelated to the boundary.
        let probe = dir.path().join("probe");
        std::fs::write(&probe, format!("helper.example {KEY}\n")).unwrap();
        let probe_ok = std::process::Command::new("ssh-keygen")
            .args(["-F", "helper.example", "-f"])
            .arg(&probe)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success();
        if !probe_ok {
            require_ssh_tools(
                "the ssh-keygen -F boundary check",
                "ssh-keygen cannot read a known_hosts file in this tempdir",
            );
            eprintln!(
                "skipping the ssh-keygen -F boundary check: ssh-keygen cannot read a known_hosts \
                 file in this tempdir (a confined runner)"
            );
            return;
        }
        for (field, matches) in [(&ok, true), (&too_long, false)] {
            let path = dir.path().join("known_hosts");
            std::fs::write(&path, format!("{field} {KEY}\n")).unwrap();
            let status = std::process::Command::new("ssh-keygen")
                .args(["-F", "helper.example", "-f"])
                .arg(&path)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap();
            assert_eq!(
                status.success(),
                matches,
                "ssh-keygen -F disagrees at a {}-byte subpattern",
                field.len() - "helper.example,".len()
            );
        }
    }

    /// Every OpenSSH self-skip in this module runs through here first: a
    /// failure where `PROXENOS_REQUIRE_SSH_TOOLS` is set (ci.yml's `linux`
    /// job, on both runner kinds), so CI never passes these by skipping.
    #[track_caller]
    fn require_ssh_tools(check: &str, why: &str) {
        assert!(
            std::env::var_os("PROXENOS_REQUIRE_SSH_TOOLS").is_none(),
            "PROXENOS_REQUIRE_SSH_TOOLS is set, but {check} could not run: {why}"
        );
    }

    fn which_binary(name: &str) -> Option<PathBuf> {
        let extra = [
            "/usr/sbin",
            "/usr/local/sbin",
            "/opt/homebrew/sbin",
            "/usr/bin",
            "/bin",
        ];
        std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .chain(extra.iter().map(PathBuf::from))
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    }

    /// An unresolvable hashed line may be the conflicting pin that turns
    /// a member's bracketed lookup into `HOST_CHANGED` in the source
    /// store (refused; no fallback); dropped, the lookup is `HOST_NEW`
    /// and the bare-name fallback would accept the family's bare trust.
    /// So beside ANY hashed line a wildcard on a non-default port keeps
    /// no bare-spelling trust — bracketed trust and revocations still
    /// cross, and without hashed lines the bare trust crosses as before.
    #[test]
    fn derive_known_hosts_withholds_wildcard_bare_trust_beside_unresolvable_hashed_pins() {
        let bare_trust = format!("*.corp.example {KEY}");
        let bracketed_trust = format!("[*.corp.example]:2222 {KEY}");
        let pin = format!("{HASHED_API_CORP_2222} {KEY2}");
        let unrelated_hash = format!("{HASHED_GITHUB} {KEY2}");
        let bare_revoked = format!("@revoked api.corp.example {KEY}");
        let glob_2222 = dest("*.corp.example", &[2222], &[Protocol::Ssh]);
        let glob_both = dest("*.corp.example", &[22, 2222], &[Protocol::Ssh]);
        for (name, dests, source, expected, withheld) in [
            (
                "a conflicting hashed pin: the bare trust is withheld",
                vec![glob_2222.clone()],
                vec![bare_trust.clone(), pin.clone()],
                vec![],
                true,
            ),
            (
                "any hashed line withholds it, related or not",
                vec![glob_2222.clone()],
                vec![bare_trust.clone(), unrelated_hash.clone()],
                vec![],
                true,
            ),
            (
                "bracketed trust is consulted directly and crosses",
                vec![glob_2222.clone()],
                vec![bracketed_trust.clone(), pin.clone()],
                vec![bracketed_trust.clone()],
                true,
            ),
            (
                "a revocation only refuses, so it crosses",
                vec![glob_2222.clone()],
                vec![bare_trust.clone(), bare_revoked.clone(), pin.clone()],
                vec![bare_revoked.clone()],
                true,
            ),
            (
                "port 22 declared too: the bare spelling still serves the fallback",
                vec![glob_both.clone()],
                vec![bare_trust.clone(), pin.clone()],
                vec![],
                true,
            ),
            (
                "no hashed line: the bare trust crosses",
                vec![glob_2222.clone()],
                vec![bare_trust.clone()],
                vec![bare_trust.clone()],
                false,
            ),
            (
                "port 22 only: no fallback path, the bare trust crosses beside a hash",
                vec![dest("*.corp.example", &[22], &[Protocol::Ssh])],
                vec![bare_trust.clone(), unrelated_hash.clone()],
                vec![bare_trust.clone()],
                false,
            ),
        ] {
            let got = derive_known_hosts(source.iter().map(String::as_str), &dests);
            assert_eq!(got.lines, expected, "{name}");
            assert_eq!(
                got.skipped.iter().any(|gap| matches!(
                    gap,
                    Skipped::GlobFallbackTrustWithheld { pattern } if pattern == "*.corp.example"
                )),
                withheld,
                "{name}: {:?}",
                got.skipped
            );
        }
    }

    /// The reach of an EMITTED pattern is what matters, not the target
    /// that admitted it (the door review's third follow-up): a
    /// bare-capable wildcard retained through an exact neighbour, a
    /// broader family, or a `*` with a bracket-specific negative still
    /// serves the bare-name fallback of the member whose conflicting
    /// hashed pin was dropped. Under the hazard only bracket-anchored
    /// positives cross verbatim; exact neighbours are projected; and the
    /// policy is judged as a whole, so a family split across two
    /// declarations derives the same in either order.
    #[test]
    fn derive_known_hosts_holds_bare_capable_wildcard_patterns_by_their_reach() {
        let family_bare = format!("*.corp.example {KEY}");
        let broad_bare = format!("*.example {KEY}");
        let star_minus_api = format!("*,![api.corp.example]:2222 {KEY}");
        let bracket_star_minus_api = format!("[*]:2222,![api.corp.example]:2222 {KEY}");
        let pin = format!("{HASHED_API_CORP_2222} {KEY2}");
        let family_2222 = dest("*.corp.example", &[2222], &[Protocol::Ssh]);
        let family_22 = dest("*.corp.example", &[22], &[Protocol::Ssh]);
        let family_both = dest("*.corp.example", &[22, 2222], &[Protocol::Ssh]);
        let helper_22 = dest("helper.corp.example", &[22], &[Protocol::Ssh]);
        let broad_22 = dest("*.example", &[22], &[Protocol::Ssh]);
        for (name, dests, source, expected) in [
            (
                "D: an exact neighbour projects, it does not revive the family",
                vec![family_2222.clone(), helper_22.clone()],
                vec![family_bare.clone(), pin.clone()],
                vec![format!("helper.corp.example {KEY}")],
            ),
            (
                "D': a broader port-22 family does not revive it either",
                vec![broad_22.clone(), family_2222.clone()],
                vec![broad_bare.clone(), pin.clone()],
                vec![],
            ),
            (
                "E: a `*` with a bracket-specific negative is bare-capable",
                vec![family_2222.clone()],
                vec![star_minus_api.clone(), pin.clone()],
                vec![],
            ),
            (
                "E': the bracket-anchored form of the same line crosses",
                vec![family_2222.clone()],
                vec![bracket_star_minus_api.clone(), pin.clone()],
                vec![bracket_star_minus_api.clone()],
            ),
            (
                "F: the family split 22-then-2222",
                vec![family_22.clone(), family_2222.clone()],
                vec![family_bare.clone(), pin.clone()],
                vec![],
            ),
            (
                "F: the family split 2222-then-22",
                vec![family_2222.clone(), family_22.clone()],
                vec![family_bare.clone(), pin.clone()],
                vec![],
            ),
            (
                "F: the family declared once with both ports",
                vec![family_both.clone()],
                vec![family_bare.clone(), pin.clone()],
                vec![],
            ),
            (
                "membership is per ELEMENT: a bracket-anchored alias crosses, its bare sibling on the same line does not",
                vec![family_2222.clone()],
                vec![
                    format!("[helper.corp.example]:2222,*.corp.example {KEY}"),
                    pin.clone(),
                ],
                vec![format!("[helper.corp.example]:2222 {KEY}")],
            ),
        ] {
            let got = derive_known_hosts(source.iter().map(String::as_str), &dests);
            assert_eq!(got.lines, expected, "{name}");
            assert!(
                got.skipped.iter().any(|gap| matches!(
                    gap,
                    Skipped::GlobFallbackTrustWithheld { pattern } if pattern == "*.corp.example"
                )),
                "{name}: {:?}",
                got.skipped
            );
        }
    }

    /// What the unmodified client concluded about the host key, read off
    /// its own words — each verdict requires its banner AND the matching
    /// stage (a refusal never reaches "Permission denied"; a verified key
    /// never prints "Host key verification failed"), so a helper that
    /// silently stopped checking cannot be classified as refusing.
    #[derive(Debug, PartialEq, Clone, Copy)]
    enum HostKeyVerdict {
        Revoked,
        Changed,
        Unknown,
        VerifiedThenAuthRefused,
    }

    /// An unmodified `ssh` against an inetd-mode `sshd` over the
    /// ProxyCommand's stdio (no listener, no port, this user), with the
    /// given store as the only known_hosts.
    fn real_client_verdict(
        ssh: &Path,
        sshd: &Path,
        sshd_config: &Path,
        store: &Path,
        port: u16,
    ) -> HostKeyVerdict {
        let proxy = format!(
            "ProxyCommand={} -i -e -f {}",
            sshd.display(),
            sshd_config.display()
        );
        let output = std::process::Command::new(ssh)
            .args(["-F", "/dev/null", "-p", &port.to_string(), "-o", &proxy])
            .arg("-o")
            .arg(format!("UserKnownHostsFile={}", store.display()))
            .args([
                "-o",
                "GlobalKnownHostsFile=/dev/null",
                "-o",
                "StrictHostKeyChecking=yes",
                "-o",
                "BatchMode=yes",
                "-o",
                "IdentitiesOnly=yes",
                "-o",
                "IdentityAgent=none",
                "-o",
                "UpdateHostKeys=no",
                "-o",
                "ConnectTimeout=15",
                "nobody@api.corp.example",
                "true",
            ])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        let refused = stderr.contains("Host key verification failed");
        let authed = stderr.contains("Permission denied");
        let revoked = stderr.contains("REVOKED");
        let changed = stderr.contains("IDENTIFICATION HAS CHANGED");
        match (refused, authed, revoked, changed) {
            (true, false, true, false) => HostKeyVerdict::Revoked,
            (true, false, false, true) => HostKeyVerdict::Changed,
            (true, false, false, false) => HostKeyVerdict::Unknown,
            (false, true, false, false) => HostKeyVerdict::VerifiedThenAuthRefused,
            _ => panic!(
                "unclassifiable ssh outcome for {}: {stderr}",
                store.display()
            ),
        }
    }

    /// The real client is the oracle: for every case the source store's
    /// verdict is what the operator's own `ssh` would conclude, and the
    /// derived store must reach the SAME refusal wherever the source
    /// refuses — revoked for a revocation on either lookup path, refused
    /// (unknown, fail-closed) where the source's conflicting hashed pin
    /// would have said "changed" — and the same verification where the
    /// source verifies. `sshd -i` runs as this user over the
    /// ProxyCommand's stdio. Self-skips without OpenSSH's three binaries
    /// or where `ssh-keygen` cannot write a key (a confined host), except
    /// under `PROXENOS_REQUIRE_SSH_TOOLS`, where either fails.
    #[test]
    fn derived_store_reaches_the_source_store_verdict_under_a_real_client() {
        let (Some(ssh), Some(sshd), Some(keygen)) = (
            which_binary("ssh"),
            which_binary("sshd"),
            which_binary("ssh-keygen"),
        ) else {
            require_ssh_tools(
                "the real-client oracle",
                "ssh, sshd or ssh-keygen not found",
            );
            eprintln!("skipping the real-client oracle: ssh, sshd or ssh-keygen not found");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let keygen_into = |name: &str| -> Option<String> {
            let path = dir.path().join(name);
            let out = std::process::Command::new(&keygen)
                .args(["-q", "-t", "ed25519", "-N", ""])
                .arg("-f")
                .arg(&path)
                .output()
                .unwrap();
            if !out.status.success() {
                let why = format!(
                    "ssh-keygen cannot write a key here: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
                require_ssh_tools("the real-client oracle", &why);
                eprintln!("skipping the real-client oracle: {why}");
                return None;
            }
            let pub_line = std::fs::read_to_string(dir.path().join(format!("{name}.pub"))).unwrap();
            Some(
                pub_line
                    .split_whitespace()
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        };
        let (Some(key), Some(other_key)) = (keygen_into("host"), keygen_into("other")) else {
            return;
        };
        let host_key = dir.path().join("host");
        let sshd_config = dir.path().join("sshd_config");
        std::fs::write(
            &sshd_config,
            format!(
                "HostKey {}\nPidFile {}\nUsePAM no\nPasswordAuthentication no\n\
                 KbdInteractiveAuthentication no\nPubkeyAuthentication no\n\
                 HostbasedAuthentication no\nPermitEmptyPasswords no\nLogLevel ERROR\n",
                host_key.display(),
                dir.path().join("sshd.pid").display()
            ),
        )
        .unwrap();

        use HostKeyVerdict::*;
        let broad = format!("*.example {key}");
        let bare_revoked = format!("@revoked api.corp.example {key}");
        let bare_trust = format!("api.corp.example {key}");
        let hashed_revoked = format!("@revoked {HASHED_API_CORP_2222} {key}");
        let family_trust = format!("*.corp.example {key}");
        let family_bracketed = format!("[*.corp.example]:2222 {key}");
        let star_minus_api = format!("*,![api.corp.example]:2222 {key}");
        let conflicting_pin = format!("{HASHED_API_CORP_2222} {other_key}");
        let unrelated_hash = format!("{HASHED_GITHUB} {other_key}");
        let exact_2222 = dest("api.corp.example", &[2222], &[Protocol::Ssh]);
        let exact_22 = dest("api.corp.example", &[22], &[Protocol::Ssh]);
        let helper = dest("helper.example", &[22], &[Protocol::Ssh]);
        let helper_corp = dest("helper.corp.example", &[22], &[Protocol::Ssh]);
        let family_2222 = dest("*.corp.example", &[2222], &[Protocol::Ssh]);
        let cases = [
            (
                "D: an exact neighbour must not revive the family's bare trust",
                vec![family_2222.clone(), helper_corp.clone()],
                vec![family_trust.clone(), conflicting_pin.clone()],
                Changed,
                Unknown,
            ),
            (
                "E: a `*` with a bracket-specific negative is bare-capable",
                vec![family_2222.clone()],
                vec![star_minus_api.clone(), conflicting_pin.clone()],
                Changed,
                Unknown,
            ),
            (
                "positive control: bracketed family trust beside the conflicting pin verifies on both",
                vec![family_2222.clone()],
                vec![family_bracketed.clone(), conflicting_pin.clone()],
                VerifiedThenAuthRefused,
                VerifiedThenAuthRefused,
            ),
            (
                "A: bare-name revocation, exact non-default port",
                vec![exact_2222.clone(), helper.clone()],
                vec![broad.clone(), bare_revoked.clone()],
                Revoked,
                Revoked,
            ),
            (
                "B: hashed bracket revocation reachable through a wildcard's port",
                vec![exact_22.clone(), family_2222.clone()],
                vec![bare_trust.clone(), hashed_revoked.clone()],
                Revoked,
                Revoked,
            ),
            (
                "C: a conflicting hashed pin blocks the fallback in the source; the derived store fails closed",
                vec![family_2222.clone()],
                vec![family_trust.clone(), conflicting_pin.clone()],
                Changed,
                Unknown,
            ),
            (
                "positive control: no revocation, no hashed line",
                vec![exact_2222.clone(), helper.clone()],
                vec![broad.clone()],
                VerifiedThenAuthRefused,
                VerifiedThenAuthRefused,
            ),
            (
                "positive control beside a hashed line: bracketed family trust crosses",
                vec![family_2222.clone()],
                vec![family_bracketed.clone(), unrelated_hash.clone()],
                VerifiedThenAuthRefused,
                VerifiedThenAuthRefused,
            ),
        ];
        for (name, dests, source, expected_source, expected_derived) in cases {
            let derived = derive_known_hosts(source.iter().map(String::as_str), &dests);
            let source_store = dir.path().join("source");
            let derived_store = dir.path().join("derived");
            std::fs::write(&source_store, source.join("\n") + "\n").unwrap();
            std::fs::write(&derived_store, derived.lines.join("\n") + "\n").unwrap();
            let from_source = real_client_verdict(&ssh, &sshd, &sshd_config, &source_store, 2222);
            let from_derived = real_client_verdict(&ssh, &sshd, &sshd_config, &derived_store, 2222);
            assert_eq!(
                from_source, expected_source,
                "{name}: the source store is the oracle"
            );
            assert_eq!(
                from_derived, expected_derived,
                "{name}: derived {:?} vs source {source:?}",
                derived.lines
            );
        }
    }

    #[test]
    fn glob_match_is_openssh_star_and_question_only() {
        assert!(glob_match("*", ""));
        assert!(glob_match("*.github.com", "api.github.com"));
        assert!(!glob_match("*.github.com", "github.com"));
        assert!(glob_match("git?.example", "git1.example"));
        assert!(!glob_match("git?.example", "git12.example"));
        assert!(glob_match("[github.com]:443", "[github.com]:443"));
        assert!(!glob_match("[github.com]:443", "g"));
        assert!(glob_match("a*b*c", "axxbyyc"));
        assert!(!glob_match("a*b*c", "axxbyy"));
    }

    #[test]
    fn render_ssh_config_injects_identity_agent_iff_present() {
        let with = render_ssh_config(true);
        let without = render_ssh_config(false);
        for stanza in [&with, &without] {
            assert!(stanza.starts_with('#'));
            assert!(stanza.contains("\nHost *\n"));
            assert!(stanza.contains(
                "    ProxyCommand /usr/local/bin/proxenos-agent-entrypoint --egress-connect %h %p\n"
            ));
            assert!(stanza.contains("    GlobalKnownHostsFile /run/proxenos/known_hosts\n"));
            assert!(stanza.contains("    UserKnownHostsFile /dev/null\n"));
            assert!(stanza.contains("    StrictHostKeyChecking yes\n"));
        }
        assert!(with.ends_with("    IdentityAgent /run/proxenos/agent.sock\n"));
        assert!(!without.contains("IdentityAgent"));
    }

    /// The injection table (ADR 0037 D2): `DnsAllowList` → both files;
    /// every other mode → nothing; the `IdentityAgent` line iff the
    /// sandbox carries the agent socket.
    #[test]
    fn plan_plumbing_injection_table() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("known_hosts");
        std::fs::write(&source, format!("github.com {KEY}\ngitlab.com {KEY}\n")).unwrap();
        let missing = dir.path().join("absent");
        let sources = vec![source, missing];
        let policy = NetworkPolicy::new(
            vec![dest("github.com", &[], &[Protocol::Ssh])],
            false,
            false,
            None,
        )
        .unwrap();

        for mode in [
            NetworkingMode::None,
            NetworkingMode::DaemonOnly,
            NetworkingMode::Host,
        ] {
            assert_eq!(plan_plumbing(&mode, true, &sources, None), None, "{mode:?}");
        }

        let with_agent = plan_plumbing(
            &NetworkingMode::DnsAllowList(policy.clone()),
            true,
            &sources,
            None,
        )
        .unwrap();
        assert_eq!(with_agent.ordinary, 1);
        assert_eq!(with_agent.pins, 0);
        assert!(with_agent.skipped.is_empty());

        // The headline carries the derivation's counts, not the line count:
        // a seat's pin is a pin, and an operator line kept for the seat alone
        // (guarded) vouches for nothing.
        const SEAT: &str = "c41d6486-5f89-4b3e-9e51-357baef8e1da";
        let seat_source = dir.path().join("seat_known_hosts");
        std::fs::write(&seat_source, format!("* {KEY}\n{SEAT}.mesh {KEY}\n")).unwrap();
        let seat_dest = dest(&format!("{SEAT}.mesh"), &[], &[Protocol::Ssh]);
        let pin: SeatPinLookup = Arc::new(|_| {
            Ok(vec![
                "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAISeatKPinned".into(),
            ])
        });
        let mixed = plan_plumbing(
            &NetworkingMode::DnsAllowList(
                NetworkPolicy::new(
                    vec![dest("github.com", &[], &[Protocol::Ssh]), seat_dest.clone()],
                    false,
                    false,
                    None,
                )
                .unwrap(),
            ),
            false,
            std::slice::from_ref(&seat_source),
            Some(&pin),
        )
        .unwrap();
        assert_eq!((mixed.ordinary, mixed.pins), (1, 1));
        let seat_only = plan_plumbing(
            &NetworkingMode::DnsAllowList(
                NetworkPolicy::new(vec![seat_dest], false, false, None).unwrap(),
            ),
            false,
            std::slice::from_ref(&seat_source),
            Some(&pin),
        )
        .unwrap();
        assert_eq!((seat_only.ordinary, seat_only.pins), (0, 1));
        assert!(
            with_agent
                .known_hosts
                .contains(&format!("\ngithub.com {KEY}\n"))
        );
        assert!(!with_agent.known_hosts.contains("gitlab.com"));
        assert!(
            with_agent
                .ssh_config
                .contains("IdentityAgent /run/proxenos/agent.sock")
        );

        let without_agent =
            plan_plumbing(&NetworkingMode::DnsAllowList(policy), false, &sources, None).unwrap();
        assert!(!without_agent.ssh_config.contains("IdentityAgent"));
        assert_eq!(without_agent.known_hosts, with_agent.known_hosts);

        // Written files are world-readable and carry the planned bytes.
        let control = dir.path().join("control");
        std::fs::create_dir(&control).unwrap();
        write_plumbing(&control, &with_agent).unwrap();
        assert_eq!(
            std::fs::read_to_string(control.join(SSH_CONFIG_FILENAME)).unwrap(),
            with_agent.ssh_config
        );
        assert_eq!(
            std::fs::read_to_string(control.join(KNOWN_HOSTS_FILENAME)).unwrap(),
            with_agent.known_hosts
        );
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(control.join(KNOWN_HOSTS_FILENAME))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o644);
    }

    // =========================================================================
    // gortyn/5.2 P5-3b — the pin store is the guest's only positive source for
    // a fleet seat, and the whole emitted file keeps every ordinary verdict.
    // =========================================================================

    const SEAT_K: &str = "c41d6486-5f89-4b3e-9e51-357baef8e1da";
    const SEAT_J: &str = "6060a0f4-f377-446e-bf5f-0258acbb48f4";
    const PIN_K: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAISeatKPinned";
    const PIN_J: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAISeatJPinned";
    const OP_A: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOperatorA";
    const OP_B: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOperatorB";
    const OP_CA: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOperatorCA";
    const REVOKED_1: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIRevokedOne";
    const REVOKED_2: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIRevokedTwo";

    fn seat(uuid: &str) -> AllowedDestination {
        dest(&format!("{uuid}.mesh"), &[], &[Protocol::Ssh])
    }

    /// A pin store answering from `table`: each seat's pinned lines, empty
    /// for any other uuid.
    fn pin_table(table: &[(&str, &str)]) -> SeatPinLookup {
        let table: Vec<(String, String)> = table
            .iter()
            .map(|(u, k)| (u.to_string(), k.to_string()))
            .collect();
        Arc::new(move |uuid| {
            Ok(table
                .iter()
                .filter(|(u, _)| u == uuid)
                .map(|(_, k)| k.clone())
                .collect())
        })
    }

    /// A `|1|salt|hash` field naming exactly `token`.
    fn hashed(token: &str) -> String {
        let engine = base64::engine::general_purpose::STANDARD;
        let salt = [0x5au8; HASH_SALT_LEN];
        format!(
            "|1|{}|{}",
            engine.encode(salt),
            engine.encode(hmac_sha1(&salt, token.as_bytes()))
        )
    }

    /// Every key each marker class holds for ONE lookup token, under the
    /// derivation's own OpenSSH-equivalent matching: a plain field matches
    /// when some positive element does and no negated one does, a hashed
    /// field when its HMAC names the token.
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Lookup {
        trust: BTreeSet<String>,
        revoked: BTreeSet<String>,
        ca: BTreeSet<String>,
    }

    fn lookup(lines: &[String], token: &str) -> Lookup {
        let mut out = Lookup::default();
        for raw in lines {
            let Some(line) = parse_line(raw) else {
                continue;
            };
            let field = parse_hosts_field(line.hosts)
                .unwrap_or_else(|| panic!("an emitted host field must parse: {raw}"));
            let hit = match &field {
                HostsField::Hashed { salt, hash } => hmac_sha1(salt, token.as_bytes()) == *hash,
                HostsField::Plain(elements) => {
                    elements
                        .iter()
                        .any(|e| !e.negated && glob_match(&e.pattern, token))
                        && !elements
                            .iter()
                            .any(|e| e.negated && glob_match(&e.pattern, token))
                }
            };
            if !hit {
                continue;
            }
            let key = line
                .rest
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ");
            match line.marker {
                None => out.trust.insert(key),
                Some("revoked") => out.revoked.insert(key),
                Some(_) => out.ca.insert(key),
            };
        }
        out
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Verdict {
        Revoked,
        Verified,
        Changed,
        Unknown,
    }

    /// OpenSSH's host-key decision for a plain key: revoked on either lookup
    /// path refuses; then the primary token decides — OK, CHANGED (a same-type
    /// key differs), or NEW — and only a NEW on a non-default port falls back
    /// to the bare name.
    fn verdict(lines: &[String], host: &str, port: u16, key: &str) -> Verdict {
        let host = host.to_ascii_lowercase();
        let primary = lookup(lines, &host_token(&host, port));
        let fallback = (port != 22).then(|| lookup(lines, &host));
        if primary.revoked.contains(key)
            || fallback.as_ref().is_some_and(|b| b.revoked.contains(key))
        {
            return Verdict::Revoked;
        }
        let key_type = key.split_whitespace().next().unwrap();
        let status = |l: &Lookup| {
            if l.trust.contains(key) {
                Some(Verdict::Verified)
            } else if l
                .trust
                .iter()
                .any(|k| k.split_whitespace().next() == Some(key_type))
            {
                Some(Verdict::Changed)
            } else {
                None
            }
        };
        status(&primary)
            .or_else(|| fallback.as_ref().and_then(status))
            .unwrap_or(Verdict::Unknown)
    }

    /// The two spellings the proxy admits for a seat.
    fn seat_tokens(uuid: &str) -> [String; 2] {
        [format!("{uuid}.mesh"), format!("{uuid}.mesh.")]
    }

    fn keys(ks: &[&str]) -> BTreeSet<String> {
        ks.iter().map(|k| k.to_string()).collect()
    }

    /// The derivation rows: a declared, pinned seat gets exactly its pins; an
    /// undeclared pinned seat gets no pin line; a declared, unpinned seat gets
    /// nothing and the STORE's state names it; a store fault — or no store
    /// wired — is its own gap, never "unpinned". In every row the operator's
    /// `K.mesh`, `*` and `@cert-authority *` lines give K no trust and add no
    /// key beside its pin, while the ordinary destination keeps them.
    #[test]
    fn a_declared_seat_is_trusted_by_its_pins_alone() {
        let operator = [
            format!("github.com {OP_B}"),
            format!("{SEAT_K}.mesh {OP_B}"),
            format!("* {OP_A}"),
            format!("@cert-authority * {OP_CA}"),
        ];
        let lines = || operator.iter().map(String::as_str);
        let github = dest("github.com", &[], &[Protocol::Ssh]);
        let dests = [github.clone(), seat(SEAT_K)];
        let baseline = derive_known_hosts(lines(), std::slice::from_ref(&github));

        let pinned = derive_guest_known_hosts(
            lines(),
            &dests,
            Some(&pin_table(&[(SEAT_K, PIN_K), (SEAT_J, PIN_J)])),
        );
        let [k, k_dot] = seat_tokens(SEAT_K);
        assert_eq!(
            lookup(&pinned.lines, &k).trust,
            keys(&[PIN_K]),
            "{pinned:?}"
        );
        assert!(lookup(&pinned.lines, &k).ca.is_empty());
        assert_eq!(lookup(&pinned.lines, &k_dot), Lookup::default());
        assert!(
            !pinned.lines.iter().any(|l| l.starts_with(SEAT_J)),
            "an undeclared pinned seat is absent: {pinned:?}"
        );
        assert_eq!(
            lookup(&pinned.lines, "github.com"),
            lookup(&baseline.lines, "github.com"),
            "the ordinary destination keeps the operator's trust"
        );
        assert!(pinned.skipped.is_empty(), "{:?}", pinned.skipped);

        let unpinned = derive_guest_known_hosts(lines(), &dests, Some(&pin_table(&[])));
        assert_eq!(lookup(&unpinned.lines, &k), Lookup::default());
        assert_eq!(
            unpinned.skipped,
            vec![Skipped::MeshSeatUnpinned {
                uuid: SEAT_K.into()
            }]
        );

        let broken: SeatPinLookup = Arc::new(|_| Err("pin file malformed at line 3".into()));
        let faulted = derive_guest_known_hosts(lines(), &dests, Some(&broken));
        assert_eq!(lookup(&faulted.lines, &k), Lookup::default());
        assert_eq!(
            faulted.skipped,
            vec![Skipped::MeshSeatPinsUnreadable {
                uuid: SEAT_K.into(),
                error: "pin file malformed at line 3".into()
            }]
        );
        let unwired = derive_guest_known_hosts(lines(), &dests, None);
        assert!(matches!(
            unwired.skipped.as_slice(),
            [Skipped::MeshSeatPinsUnreadable { uuid, .. }] if uuid == SEAT_K
        ));
    }

    /// An operator `@revoked` for a pinned key reaches the guest file, and the
    /// composed file REFUSES that key — a seat keeps operator revocations.
    #[test]
    fn an_operator_revocation_refuses_a_pinned_seat_key() {
        let pins = pin_table(&[(SEAT_K, PIN_K)]);
        let dests = [seat(SEAT_K)];
        let clean = derive_guest_known_hosts(std::iter::empty(), &dests, Some(&pins));
        assert_eq!(
            verdict(&clean.lines, &format!("{SEAT_K}.mesh"), 22, PIN_K),
            Verdict::Verified
        );
        for revocation in [
            format!("@revoked {SEAT_K}.mesh {PIN_K}"),
            format!("@revoked * {PIN_K}"),
            format!("@revoked {} {PIN_K}", hashed(&format!("{SEAT_K}.mesh"))),
        ] {
            let got = derive_guest_known_hosts([revocation.as_str()], &dests, Some(&pins));
            assert_eq!(
                verdict(&got.lines, &format!("{SEAT_K}.mesh"), 22, PIN_K),
                Verdict::Revoked,
                "{revocation}: {got:?}"
            );
        }
    }

    /// Q7 + Q10, judged over the WHOLE file: a policy declaring seat K beside
    /// an ordinary ssh destination — exact and glob, on 22 and 2222, in both
    /// declaration orders — against operator lines that would each vouch for
    /// K if copied verbatim. K gets EXACTLY its pins on `K.mesh` and NO key on
    /// `K.mesh.`; no CA vouches for either; an operator revocation for either
    /// spelling still reaches the file; the seat's hashed positives are
    /// absent; every emitted field parses; and every ordinary lookup token —
    /// canonical, dotted, the non-22 bracketed primary and its bare fallback —
    /// keeps exactly the key sets the same policy WITHOUT the seat derives.
    #[test]
    fn mixed_destinations_keep_every_ordinary_lookup_and_trust_seats_only_by_pins() {
        let [k, k_dot] = seat_tokens(SEAT_K);
        let operator = [
            format!("* {OP_B}"),
            format!("*,!{SEAT_K}.mesh {OP_B}"),
            format!("@cert-authority * {OP_CA}"),
            format!("{} {OP_B}", hashed(&k)),
            format!("{} {OP_B}", hashed(&k_dot)),
            format!("@revoked {k} {REVOKED_1}"),
            format!("@revoked {k_dot} {REVOKED_2}"),
            format!("api.corp.example,{SEAT_K}.mesh,other.example {OP_A}"),
        ];
        let pins = pin_table(&[(SEAT_K, PIN_K)]);
        for ordinary in ["api.corp.example", "*.corp.example"] {
            for port in [22u16, 2222] {
                let ordinary_dest = dest(ordinary, &[port], &[Protocol::Ssh]);
                for seat_first in [true, false] {
                    let case = format!("{ordinary}:{port} seat_first={seat_first}");
                    let dests = if seat_first {
                        vec![seat(SEAT_K), ordinary_dest.clone()]
                    } else {
                        vec![ordinary_dest.clone(), seat(SEAT_K)]
                    };
                    let lines = operator.iter().map(String::as_str);
                    let got = derive_guest_known_hosts(lines.clone(), &dests, Some(&pins));
                    let baseline = derive_known_hosts(lines, std::slice::from_ref(&ordinary_dest));

                    let at_k = lookup(&got.lines, &k);
                    assert_eq!(at_k.trust, keys(&[PIN_K]), "{case}: {:?}", got.lines);
                    assert!(at_k.ca.is_empty(), "{case}");
                    assert_eq!(at_k.revoked, keys(&[REVOKED_1]), "{case}");
                    let at_k_dot = lookup(&got.lines, &k_dot);
                    assert!(at_k_dot.trust.is_empty(), "{case}: {:?}", got.lines);
                    assert!(at_k_dot.ca.is_empty(), "{case}");
                    assert_eq!(at_k_dot.revoked, keys(&[REVOKED_2]), "{case}");
                    for spelling in [&k, &k_dot] {
                        let positive = format!("{} {OP_B}", hashed(spelling));
                        assert!(!got.lines.contains(&positive), "{case}: {spelling}");
                    }

                    let member = "api.corp.example";
                    let mut tokens = vec![];
                    for name in [member.to_string(), format!("{member}.")] {
                        tokens.push(host_token(&name, port));
                        tokens.push(name);
                    }
                    for token in tokens {
                        assert_eq!(
                            lookup(&got.lines, &token),
                            lookup(&baseline.lines, &token),
                            "{case}: ordinary token {token}"
                        );
                    }
                }
            }
        }
    }

    /// The verdict pin (Q10): no hashes, a non-22 glob, distinct same-type
    /// keys. The source refuses `api.corp.example:2222` presenting B — `* A`
    /// makes the bracketed lookup CHANGED, which blocks the bare fallback to
    /// `*.corp.example B` — and so must the derived file. Withholding `* A`
    /// instead of guarding it would turn CHANGED into NEW and accept B.
    #[test]
    fn a_guarded_line_keeps_blocking_the_bare_fallback() {
        let source = vec![format!("* {OP_A}"), format!("*.corp.example {OP_B}")];
        let dests = [
            seat(SEAT_K),
            dest("*.corp.example", &[2222], &[Protocol::Ssh]),
        ];
        let got = derive_guest_known_hosts(
            source.iter().map(String::as_str),
            &dests,
            Some(&pin_table(&[(SEAT_K, PIN_K)])),
        );
        assert_eq!(
            verdict(&source, "api.corp.example", 2222, OP_B),
            Verdict::Changed,
            "the source refuses"
        );
        assert_eq!(
            verdict(&got.lines, "api.corp.example", 2222, OP_B),
            Verdict::Changed,
            "the derived file refuses too: {:?}",
            got.lines
        );
        assert_eq!(
            lookup(&got.lines, &format!("{SEAT_K}.mesh")).trust,
            keys(&[PIN_K])
        );
    }

    /// Round-4 fixtures that catch cheaper wrong builds: two seats in both
    /// orders, every spelling of each; and a star-free `?` pattern whose
    /// language holds an ordinary exact destination AND a seat.
    #[test]
    fn two_seats_and_a_question_mark_pattern_stay_pins_only() {
        let pins = pin_table(&[(SEAT_K, PIN_K), (SEAT_J, PIN_J)]);
        let operator = [format!("* {OP_A}")];
        for seats in [[SEAT_K, SEAT_J], [SEAT_J, SEAT_K]] {
            let dests = [seat(seats[0]), seat(seats[1])];
            let got =
                derive_guest_known_hosts(operator.iter().map(String::as_str), &dests, Some(&pins));
            for (uuid, pin) in [(SEAT_K, PIN_K), (SEAT_J, PIN_J)] {
                let [canonical, dotted] = seat_tokens(uuid);
                assert_eq!(
                    lookup(&got.lines, &canonical).trust,
                    keys(&[pin]),
                    "{seats:?}"
                );
                assert_eq!(lookup(&got.lines, &dotted), Lookup::default(), "{seats:?}");
            }
        }

        let question = format!("{SEAT_K}.mes? {OP_B}");
        let mesa = dest(&format!("{SEAT_K}.mesa"), &[], &[Protocol::Ssh]);
        let got = derive_guest_known_hosts(
            [question.as_str()],
            &[mesa.clone(), seat(SEAT_K)],
            Some(&pin_table(&[(SEAT_K, PIN_K)])),
        );
        assert_eq!(
            lookup(&got.lines, &format!("{SEAT_K}.mesa")).trust,
            keys(&[OP_B]),
            "the ordinary exact destination keeps B: {:?}",
            got.lines
        );
        assert_eq!(
            lookup(&got.lines, &format!("{SEAT_K}.mesh")).trust,
            keys(&[PIN_K])
        );
    }

    /// Under the hazard modes — `BracketAnchoredOnly` (a hashed line beside a
    /// non-22 wildcard) and `Suppressed` (a hashed revocation beside a
    /// wildcard) — a declared seat must not loosen today's ordinary output,
    /// and a projected seat token is guarded like any plain positive.
    #[test]
    fn hazard_modes_do_not_loosen_beside_a_seat() {
        let family = dest("*.corp.example", &[2222], &[Protocol::Ssh]);
        let exact = dest("api.github.com", &[], &[Protocol::Ssh]);
        for extra in [
            format!("{HASHED_GITHUB} {OP_A}"),
            format!("@revoked {HASHED_GITLAB} {OP_A}"),
        ] {
            let operator = [
                format!("* {OP_B}"),
                format!("[*.corp.example]:2222 {OP_B}"),
                extra.clone(),
            ];
            let lines = operator.iter().map(String::as_str);
            let got = derive_guest_known_hosts(
                lines.clone(),
                &[family.clone(), exact.clone(), seat(SEAT_K)],
                Some(&pin_table(&[(SEAT_K, PIN_K)])),
            );
            let baseline = derive_known_hosts(lines, &[family.clone(), exact.clone()]);
            for token in [
                "[api.corp.example]:2222",
                "api.corp.example",
                "api.github.com",
                "api.github.com.",
            ] {
                assert_eq!(
                    lookup(&got.lines, token),
                    lookup(&baseline.lines, token),
                    "{extra}: {token}"
                );
            }
            let [k, k_dot] = seat_tokens(SEAT_K);
            assert_eq!(
                lookup(&got.lines, &k).trust,
                keys(&[PIN_K]),
                "{extra}: {:?}",
                got.lines
            );
            assert!(lookup(&got.lines, &k_dot).trust.is_empty(), "{extra}");
        }
    }

    /// A policy declaring no seat derives byte for byte as before — the pin
    /// source is never even consulted.
    #[test]
    fn a_policy_without_a_seat_is_unchanged_and_never_reads_the_pins() {
        let operator = [
            format!("* {OP_B}"),
            format!("@cert-authority *.example {OP_CA}"),
            format!("@revoked github.com {OP_A}"),
            format!("{HASHED_GITHUB} {OP_A}"),
        ];
        let dests = [
            dest("github.com", &[], &[Protocol::Ssh]),
            dest("*.corp.example", &[2222], &[Protocol::Ssh]),
        ];
        let untouchable: SeatPinLookup = Arc::new(|uuid| panic!("pins read for {uuid}"));
        let lines = operator.iter().map(String::as_str);
        assert_eq!(
            derive_guest_known_hosts(lines.clone(), &dests, Some(&untouchable)),
            derive_known_hosts(lines, &dests)
        );
    }

    /// Budget exhaustion empties the WHOLE file, pins included — with the
    /// seat declared before and after the wildcard that exhausts it.
    #[test]
    fn budget_exhaustion_withholds_the_pins_too() {
        let pins = pin_table(&[(SEAT_K, PIN_K)]);
        let broad = format!("* {OP_A}");
        let glob = dest("*.corp.example", &[], &[Protocol::Ssh]);
        for dests in [
            vec![seat(SEAT_K), glob.clone()],
            vec![glob.clone(), seat(SEAT_K)],
        ] {
            let got =
                derive_guest_known_hosts_with_budget([broad.as_str()], &dests, Some(&pins), 0);
            assert!(got.lines.is_empty(), "no trust entry at all: {got:?}");
            assert!(
                got.skipped
                    .iter()
                    .any(|g| matches!(g, Skipped::PatternMatchBudgetExceeded { .. }))
            );
        }
    }

    /// The seat WARNs: one per gap at WARN, attributed to the sandbox; the
    /// unpinned one names its remedy, and the fault one is its own text.
    #[test]
    fn the_seat_warnings_name_the_remedy() {
        assert!(mesh_seat_unpinned_warning(SEAT_K).ends_with(&format!(
            "dial it once from the host (`ssh {SEAT_K}.mesh`), then relaunch"
        )));
        let fault = mesh_seat_pins_unreadable_warning(SEAT_K);
        assert!(fault.contains("a fault, not an absent pin"), "{fault}");

        let events = Arc::new(crate::test_support::SandboxEvents::for_tests_module(
            module_path!(),
        ));
        let id = SandboxId(uuid::Uuid::new_v4());
        let networking = NetworkingMode::DnsAllowList(
            NetworkPolicy::new(vec![seat(SEAT_K)], false, false, None).unwrap(),
        );
        let plumbing = Plumbing {
            ssh_config: String::new(),
            known_hosts: String::new(),
            ordinary: 0,
            pins: 1,
            skipped: vec![
                Skipped::MeshSeatUnpinned {
                    uuid: SEAT_K.into(),
                },
                Skipped::MeshSeatPinsUnreadable {
                    uuid: SEAT_J.into(),
                    error: "boom".into(),
                },
            ],
        };
        tracing::subscriber::with_default(events.clone(), || {
            log_derivation(id, &networking, &plumbing);
        });
        let warns: Vec<_> = events
            .snapshot()
            .into_iter()
            .filter(|(level, _)| *level == tracing::Level::WARN)
            .collect();
        assert_eq!(
            warns,
            vec![
                (tracing::Level::WARN, id.to_string()),
                (tracing::Level::WARN, id.to_string())
            ]
        );
    }

    /// The headline counts only lines that can VOUCH (the 5.3 security
    /// review's U8): an operator line kept for a seat alone carries the guard
    /// and vouches for nothing, so it is not "matched"; a guarded line kept for
    /// an ordinary destination still vouches for it; a pin counts as a pin.
    #[test]
    fn the_headline_counts_only_lines_that_can_vouch() {
        let none = pin_table(&[]);
        let pinned = pin_table(&[(SEAT_K, PIN_K)]);
        let broad = format!("* {OP_A}");
        let literal_seat = format!("{SEAT_K}.mesh {OP_A}");
        let github = dest("github.com", &[], &[Protocol::Ssh]);

        // A seat alone: the broad line crosses guarded and vouches for nothing.
        let got = derive_guest_known_hosts([broad.as_str()], &[seat(SEAT_K)], Some(&none));
        assert_eq!(got.lines.len(), 1, "kept, guarded: {:?}", got.lines);
        assert_eq!((got.ordinary, got.pins), (0, 0));
        let got = derive_guest_known_hosts([broad.as_str()], &[seat(SEAT_K)], Some(&pinned));
        assert_eq!((got.ordinary, got.pins), (0, 1));

        // A seat plus an ordinary host: the broad line vouches for github.com
        // (guarded against the seat); a literal seat line vouches for nothing.
        let dests = [github.clone(), seat(SEAT_K)];
        let got = derive_guest_known_hosts([broad.as_str()], &dests, Some(&none));
        assert_eq!((got.ordinary, got.pins), (1, 0));
        let got = derive_guest_known_hosts([literal_seat.as_str()], &dests, Some(&none));
        assert_eq!(got.lines.len(), 1, "kept, guarded: {:?}", got.lines);
        assert_eq!((got.ordinary, got.pins), (0, 0));
        // A revocation refuses; it never vouches.
        let revoked = format!("@revoked github.com {OP_A}");
        let got = derive_guest_known_hosts([revoked.as_str()], &dests, Some(&none));
        assert_eq!(got.ordinary, 0);

        // The hashed arm: a hashed line naming the ordinary host vouches; one
        // naming the seat is withheld and counts nothing.
        let hashed_github = format!("{} {OP_A}", hashed("github.com"));
        let got = derive_guest_known_hosts([hashed_github.as_str()], &dests, Some(&none));
        assert_eq!((got.lines.len(), got.ordinary), (1, 1), "{:?}", got.lines);
        let hashed_seat = format!("{} {OP_A}", hashed(&format!("{SEAT_K}.mesh")));
        let got = derive_guest_known_hosts([hashed_seat.as_str()], &dests, Some(&none));
        assert_eq!((got.lines.len(), got.ordinary), (0, 0), "{:?}", got.lines);

        // The glob arm: a line matched through a wildcard destination vouches.
        let glob_line = format!("*.corp.example {OP_A}");
        let glob_dests = [dest("*.corp.example", &[], &[Protocol::Ssh]), seat(SEAT_K)];
        let got = derive_guest_known_hosts([glob_line.as_str()], &glob_dests, Some(&none));
        assert_eq!((got.lines.len(), got.ordinary), (1, 1), "{:?}", got.lines);
    }

    /// The empty-store WARN names ORDINARY destinations declared Ssh or Tcp:
    /// a seat-only policy gets only its seat WARN (whose remedy works),
    /// never the operator-known_hosts remedy that cannot; a mixed policy with
    /// nothing vouching for its ordinary host gets the WARN naming that host
    /// alone; an HTTPS-only host beside a pinned seat gets none.
    #[test]
    fn the_empty_store_warning_names_only_ordinary_destinations() {
        let events = Arc::new(crate::test_support::SandboxEvents::for_tests_module(
            module_path!(),
        ));
        let empty = |skipped| Plumbing {
            ssh_config: String::new(),
            known_hosts: String::new(),
            ordinary: 0,
            pins: 0,
            skipped,
        };
        let seat_only = SandboxId(uuid::Uuid::new_v4());
        let mixed = SandboxId(uuid::Uuid::new_v4());
        let https_beside_seat = SandboxId(uuid::Uuid::new_v4());
        let unpinned = || {
            vec![Skipped::MeshSeatUnpinned {
                uuid: SEAT_K.into(),
            }]
        };
        tracing::subscriber::with_default(events.clone(), || {
            log_derivation(
                seat_only,
                &NetworkingMode::DnsAllowList(
                    NetworkPolicy::new(vec![seat(SEAT_K)], false, false, None).unwrap(),
                ),
                &empty(unpinned()),
            );
            log_derivation(
                mixed,
                &NetworkingMode::DnsAllowList(
                    NetworkPolicy::new(
                        vec![dest("github.com", &[], &[Protocol::Ssh]), seat(SEAT_K)],
                        false,
                        false,
                        None,
                    )
                    .unwrap(),
                ),
                &empty(unpinned()),
            );
            log_derivation(
                https_beside_seat,
                &NetworkingMode::DnsAllowList(
                    NetworkPolicy::new(
                        vec![dest("api.example", &[], &[Protocol::Https]), seat(SEAT_K)],
                        false,
                        false,
                        None,
                    )
                    .unwrap(),
                ),
                &Plumbing {
                    pins: 1,
                    ..empty(vec![])
                },
            );
        });
        let warns = |id: SandboxId| events.fields_for(tracing::Level::WARN, &id.to_string());
        let seat_warns = warns(seat_only);
        assert_eq!(seat_warns.len(), 1, "the seat WARN alone: {seat_warns:?}");
        assert!(seat_warns[0]["message"].contains(&format!("ssh {SEAT_K}.mesh")));
        let mixed_warns = warns(mixed);
        assert_eq!(mixed_warns.len(), 2, "{mixed_warns:?}");
        let empty_store = &mixed_warns[1];
        assert!(empty_store["message"].contains("known_hosts derivation is empty"));
        assert!(empty_store["destinations"].contains("github.com"));
        assert!(
            !empty_store["destinations"].contains(".mesh"),
            "the seat is not the operator store's to fix: {}",
            empty_store["destinations"]
        );
        assert!(
            warns(https_beside_seat).is_empty(),
            "an HTTPS-only declaration gets no empty-store WARN: {:?}",
            warns(https_beside_seat)
        );
    }
}
