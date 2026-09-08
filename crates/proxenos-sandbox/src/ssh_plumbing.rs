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
//! operator's HOST TRUST ∩ the network policy. Nothing about an
//! undeclared host crosses — not a name, not a key — and an empty
//! derivation is a state, not an error: the client fails closed ("Host
//! key verification failed") and the remedy is on the host, never
//! `StrictHostKeyChecking no`, never a sandbox-side trust-on-first-use.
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
use std::path::{Path, PathBuf};

use base64::Engine as _;
use hmac::{Hmac, Mac as _};
use proxenos_capabilities::{AllowedDestination, DnsHostPattern, Protocol};
use sha1::Sha1;

use crate::spec::NetworkingMode;

/// The stanza's file name inside the per-sandbox control directory.
pub(crate) const SSH_CONFIG_FILENAME: &str = "ssh_config";
/// The derived trust store's file name inside the control directory.
pub(crate) const KNOWN_HOSTS_FILENAME: &str = "known_hosts";
/// Where the guest sees the derived trust store (the control-directory
/// bind); the stanza's `GlobalKnownHostsFile`.
const GUEST_KNOWN_HOSTS: &str = "/run/proxenos/known_hosts";
/// The helper the stanza's `ProxyCommand` runs (the base image's install
/// path; `--egress-connect` is its ssh ProxyCommand mode).
const GUEST_ENTRYPOINT: &str = "/usr/local/bin/proxenos-agent-entrypoint";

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
/// target, element) pair — two targets per declared port — so an honest
/// store of `host,ip` lines against a two-port wildcard destination stays
/// inside this budget past 25,000 lines (a 5,000-host fleet's distributed
/// `ssh_known_hosts`); at 1,000,000 the same shape emptied at ~500 lines.
const MAX_PATTERN_MATCH_WORK: usize = 64_000_000;
/// The protocols a declared destination may carry; each contributes its
/// effective ports to the destination's token set.
const PROTOCOLS: [Protocol; 4] = [
    Protocol::Https,
    Protocol::Http,
    Protocol::Ssh,
    Protocol::Tcp,
];

/// The two files, planned for one sandbox. `None` when the sandbox has no
/// `DnsAllowList` policy — the stanza would route a client that has no
/// path off-box anyway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plumbing {
    pub ssh_config: String,
    pub known_hosts: String,
    /// Lines the derivation kept (the create-time log's headline).
    pub matched: usize,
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
    /// No trust is provisioned if pattern matching cannot finish: a later
    /// unprocessed line could revoke a key an earlier line trusted.
    PatternMatchBudgetExceeded { pattern: String },
}

/// The derived lines plus the gaps, from a pure function over the source
/// lines and the declared destinations.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Derivation {
    pub lines: Vec<String>,
    pub skipped: Vec<Skipped>,
}

/// Plan the plumbing for a sandbox: `None` unless `networking` is
/// `DnsAllowList`; otherwise the stanza (with `IdentityAgent` iff
/// `agent_socket`) and the derivation over every readable `sources` file
/// (a missing file is an empty source — a fresh seat simply has no trust
/// yet).
pub(crate) fn plan_plumbing(
    networking: &NetworkingMode,
    agent_socket: bool,
    sources: &[PathBuf],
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
    let derivation = derive_known_hosts(text.lines(), &policy.allowed_destinations);
    let mut known_hosts = String::from(
        "# Written by proxd for this sandbox (ADR 0037): the operator's known_hosts\n\
         # filtered to the recipe's declared destinations. Read-only. Empty means\n\
         # no declared host is trusted on the host yet - fix it there.\n",
    );
    for line in &derivation.lines {
        known_hosts.push_str(line);
        known_hosts.push('\n');
    }
    Some(Plumbing {
        ssh_config: render_ssh_config(agent_socket),
        known_hosts,
        matched: derivation.lines.len(),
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

/// Filter the operator's known_hosts to declared destinations, keeping
/// matching positive elements and every negation that constrains them.
///
/// A hashed revocation makes wildcard destinations unprovisionable: its
/// unknown name could revoke ANY member. Exact destinations still work,
/// but their plain matches are rendered as exact tokens so a retained `*`
/// cannot accidentally provision one of the suppressed wildcard members.
/// Exhausting the bounded wildcard search empties the ENTIRE derivation;
/// dropping just an unprocessed revocation would widen operator trust.
pub(crate) fn derive_known_hosts<'a>(
    lines: impl IntoIterator<Item = &'a str>,
    destinations: &[AllowedDestination],
) -> Derivation {
    derive_known_hosts_with_budget(lines, destinations, MAX_PATTERN_MATCH_WORK)
}

fn derive_known_hosts_with_budget<'a>(
    lines: impl IntoIterator<Item = &'a str>,
    destinations: &[AllowedDestination],
    mut work_left: usize,
) -> Derivation {
    let targets: Vec<Target> = destinations
        .iter()
        .flat_map(Target::from_destination)
        .collect();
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
    let suppress_globs = hashed_revocation
        && targets
            .iter()
            .any(|target| matches!(target, Target::Glob { .. }));
    let mut out = Derivation::default();
    if hashed_seen {
        let mut reported = BTreeSet::new();
        for target in &targets {
            if let Target::Glob { label, .. } = target
                && reported.insert(label)
            {
                out.skipped.push(if suppress_globs {
                    Skipped::GlobSuppressedByHashedRevocation {
                        pattern: label.clone(),
                    }
                } else {
                    Skipped::GlobAgainstHashedLines {
                        pattern: label.clone(),
                    }
                });
            }
        }
    }
    let mut seen = BTreeSet::new();
    for (line, field) in parsed {
        let mut kept: Vec<String> = Vec::new();
        match &field {
            HostsField::Hashed { salt, hash } => {
                if targets.iter().any(|target| match target {
                    Target::Exact(token) => hmac_sha1(salt, token.as_bytes()) == *hash,
                    Target::Glob { .. } => false,
                }) {
                    kept.push(line.hosts.to_string());
                }
            }
            HostsField::Plain(elements) => {
                let negatives: Vec<&str> = elements
                    .iter()
                    .filter(|e| e.negated)
                    .map(|e| e.pattern.as_str())
                    .collect();
                let mut positives = BTreeSet::new();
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
                                }
                            }
                        }
                        Target::Glob { token, label } if !suppress_globs => {
                            for (i, e) in elements.iter().enumerate() {
                                if e.negated {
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
                                    }
                                    Some(false) => {}
                                    None => {
                                        out.lines.clear();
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
                    kept.extend(
                        elements
                            .iter()
                            .enumerate()
                            .filter(|(i, e)| {
                                e.negated || (!suppress_globs && positives.contains(i))
                            })
                            .map(|(_, e)| e.raw.to_string()),
                    );
                    if suppress_globs {
                        kept.extend(exact_matches);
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

impl Target {
    fn from_destination(d: &AllowedDestination) -> Vec<Self> {
        let ports: BTreeSet<u16> = PROTOCOLS
            .iter()
            .filter(|p| d.protocols.contains(p))
            .flat_map(|&p| d.effective_ports(p))
            .collect();
        let (name, wildcard) = match &d.host_pattern {
            DnsHostPattern::Exact(host) => (host.clone(), false),
            DnsHostPattern::SubdomainGlob(apex) => (format!("*.{apex}"), true),
            // Unknown shapes provision nothing.
            _ => return Vec::new(),
        };
        // Network policy accepts the canonical name and ONE terminal dot.
        // OpenSSH lowercases, but default proxied lookups retain that dot.
        // Include both token languages so alias revocations cannot vanish.
        let dotted = format!("{name}.");
        ports
            .into_iter()
            .flat_map(|port| [host_token(&name, port), host_token(&dotted, port)])
            .map(|token| {
                if wildcard {
                    Self::Glob {
                        token,
                        label: name.clone(),
                    }
                } else {
                    Self::Exact(token)
                }
            })
            .collect()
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
/// runs as uid 0 in its user namespace; the directory bind is `ro`).
pub(crate) fn write_plumbing(control_dir: &Path, plumbing: &Plumbing) -> std::io::Result<()> {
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

/// A destination as the create log names it.
pub(crate) fn destination_label(d: &AllowedDestination) -> String {
    match &d.host_pattern {
        DnsHostPattern::Exact(h) => h.clone(),
        DnsHostPattern::SubdomainGlob(a) => format!("*.{a}"),
        _ => "<unknown pattern>".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_capabilities::NetworkPolicy;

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
                "plain host is NOT a match for a non-22 declared port",
                vec![plain_gh.clone()],
                vec![dest("github.com", &[443], &[Ssh])],
                vec![],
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
                "hashed lines are port-exact: the bare-host hash does not vouch for :443",
                vec![hashed_gh.clone()],
                vec![dest("github.com", &[443], &[Ssh])],
                vec![],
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
            ("*.corp.example", 2222, false),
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
            assert_eq!(plan_plumbing(&mode, true, &sources), None, "{mode:?}");
        }

        let with_agent = plan_plumbing(
            &NetworkingMode::DnsAllowList(policy.clone()),
            true,
            &sources,
        )
        .unwrap();
        assert_eq!(with_agent.matched, 1);
        assert!(with_agent.skipped.is_empty());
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
            plan_plumbing(&NetworkingMode::DnsAllowList(policy), false, &sources).unwrap();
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
}
