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

use std::collections::BTreeSet;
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

/// Filter `lines` (the operator's known_hosts, any number of files
/// concatenated) to the lines that vouch for a declared destination.
///
/// An emitted line keeps its marker, ONLY the host elements that matched
/// (an undeclared alias sharing a line never crosses) plus every negated
/// element (a `!` that constrains a matched glob must travel with it), and
/// the rest of the line verbatim. Comments, blank lines and anything
/// OpenSSH itself would reject are skipped silently; a `*.apex`
/// destination facing a hashed line is reported, not silently empty.
pub(crate) fn derive_known_hosts<'a>(
    lines: impl IntoIterator<Item = &'a str>,
    destinations: &[AllowedDestination],
) -> Derivation {
    let targets: Vec<Target> = destinations.iter().map(Target::from_destination).collect();
    let mut out = Derivation::default();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut hashed_seen = false;
    for raw in lines {
        let Some(line) = parse_line(raw) else {
            continue;
        };
        let Some(field) = parse_hosts_field(line.hosts) else {
            continue;
        };
        let mut kept: Vec<&str> = Vec::new();
        match &field {
            HostsField::Hashed { salt, hash } => {
                hashed_seen = true;
                if targets
                    .iter()
                    .flat_map(|t| t.exact_tokens.iter())
                    .any(|token| hmac_sha1(salt, token.as_bytes()) == *hash)
                {
                    kept.push(line.hosts);
                }
            }
            HostsField::Plain(elements) => {
                // OpenSSH evaluates a line per lookup host: a negated
                // element that matches THAT host makes the line a
                // non-match for it, and only for it. So exclusion is per
                // destination; the emitted line is the union of the
                // positives that vouched for some non-excluded
                // destination, plus every negation (a `!` that constrains
                // a matched glob must travel with it).
                let mut positives: BTreeSet<usize> = BTreeSet::new();
                for target in &targets {
                    if elements
                        .iter()
                        .any(|e| e.negated && target.excluded_by(&e.pattern))
                    {
                        continue;
                    }
                    for (i, e) in elements.iter().enumerate() {
                        if !e.negated && target.matches_element(&e.pattern) {
                            positives.insert(i);
                        }
                    }
                }
                if !positives.is_empty() {
                    kept.extend(
                        elements
                            .iter()
                            .enumerate()
                            .filter(|(i, e)| e.negated || positives.contains(i))
                            .map(|(_, e)| e.raw),
                    );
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
    if hashed_seen {
        for target in &targets {
            if let Some(apex) = &target.glob_apex {
                out.skipped.push(Skipped::GlobAgainstHashedLines {
                    pattern: format!("*.{apex}"),
                });
            }
        }
    }
    out
}

/// A declared destination, pre-expanded to the lookup tokens OpenSSH
/// would form for it.
struct Target {
    /// `host` / `[host]:port` for an `Exact` destination, one per
    /// effective port across its declared protocols. Empty for a glob.
    exact_tokens: Vec<String>,
    /// The apex of a `*.apex` destination (already lowercase).
    glob_apex: Option<String>,
    /// The destination's effective ports (both kinds).
    ports: BTreeSet<u16>,
}

impl Target {
    fn from_destination(d: &AllowedDestination) -> Self {
        let ports: BTreeSet<u16> = PROTOCOLS
            .iter()
            .filter(|p| d.protocols.contains(p))
            .flat_map(|&p| d.effective_ports(p))
            .collect();
        match &d.host_pattern {
            DnsHostPattern::Exact(host) => Target {
                exact_tokens: ports.iter().map(|&p| host_token(host, p)).collect(),
                glob_apex: None,
                ports,
            },
            DnsHostPattern::SubdomainGlob(apex) => Target {
                exact_tokens: Vec::new(),
                glob_apex: Some(apex.clone()),
                ports,
            },
            // `DnsHostPattern` is `#[non_exhaustive]`: a shape this code
            // does not know derives nothing (fail closed).
            _ => Target {
                exact_tokens: Vec::new(),
                glob_apex: None,
                ports,
            },
        }
    }

    /// Does a NEGATED element exclude this destination? An exact
    /// destination is excluded by any match (OpenSSH's rule for a
    /// concrete lookup host); a `*.apex` family is excluded only by a
    /// wildcard form that names the family itself — a negated concrete
    /// member (`!internal.corp.example`) constrains the family and is
    /// carried, never a reason to drop the line.
    fn excluded_by(&self, pattern: &str) -> bool {
        if self
            .exact_tokens
            .iter()
            .any(|token| glob_match(pattern, token))
        {
            return true;
        }
        self.glob_apex.is_some() && pattern.contains(['*', '?']) && self.matches_element(pattern)
    }

    /// Does a plain (possibly glob) host element vouch for this
    /// destination? `pattern` is already lowercased.
    fn matches_element(&self, pattern: &str) -> bool {
        if self
            .exact_tokens
            .iter()
            .any(|token| glob_match(pattern, token))
        {
            return true;
        }
        let Some(apex) = &self.glob_apex else {
            return false;
        };
        let glob = DnsHostPattern::SubdomainGlob(apex.clone());
        if pattern.contains(['*', '?']) {
            // A pattern vouches for a whole subdomain family only when it
            // IS that family (or everything): `*`, `*.apex`, or the
            // bracket form of `*.apex` on a declared non-22 port.
            return pattern == "*"
                || pattern == format!("*.{apex}")
                || self
                    .ports
                    .iter()
                    .filter(|&&p| p != 22)
                    .any(|p| pattern == format!("[*.{apex}]:{p}"));
        }
        // A concrete name: unwrap the bracket form and ask the same
        // predicate the proxy uses (apex excluded).
        match split_host_token(pattern) {
            Some((host, port)) => self.ports.contains(&port) && glob.matches(host),
            None => false,
        }
    }
}

/// OpenSSH's known_hosts lookup token (`put_host_port`): the bare host on
/// the default port, `[host]:port` otherwise. Lowercase in, lowercase out.
fn host_token(host: &str, port: u16) -> String {
    if port == 22 {
        host.to_string()
    } else {
        format!("[{host}]:{port}")
    }
}

/// The inverse of [`host_token`] for a concrete element: `[host]:port` →
/// `(host, port)`, a bare name → `(name, 22)`; `None` for a malformed
/// bracket form.
fn split_host_token(element: &str) -> Option<(&str, u16)> {
    if let Some(inner) = element.strip_prefix('[') {
        let (host, port) = inner.rsplit_once("]:")?;
        return Some((host, port.parse().ok()?));
    }
    Some((element, 22))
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
                "a narrower glob line does not vouch for the whole family",
                vec![format!("*.eu.corp.example {KEY}")],
                vec![dest("*.corp.example", &[], &[Ssh])],
                vec![],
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
                vec![format!("*,!*.corp.example {KEY}")],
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
