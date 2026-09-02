// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxenos-ssh enable`: the `~/.ssh/config.d/proxenos` include and the
//! ONE line `~/.ssh/config` needs to reach it. Pure functions render and
//! repair; one writer touches the filesystem, owner-only, tmp+rename.
//!
//! The include is TWO `*.mesh` blocks with one body: a first-pass
//! `Match host` and a `Match final host`. ssh_config keeps the first value
//! it obtains and evaluates `Match final` blocks only on a second pass, so
//! the first-pass block wins the transport for a direct `<uuid>.mesh`
//! target even when a later operator `Host *` sets `ProxyCommand`; `final`
//! makes ssh re-read the config after resolving an operator's later
//! `Host odin` / `HostName <uuid>.mesh` alias, which the first pass sees
//! only as `odin` and silently skips. The `Include` must sit BEFORE the
//! first `Host`/`Match` block of `config`: that placement buys the
//! first-pass block its precedence AND the final-pass block its scope — an
//! Include inside a block applies only to that block, which is the other
//! silent failure `repair_include` exists to fix.

use std::ffi::OsString;
use std::fmt;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};

/// The line `~/.ssh/config` needs — relative, as ssh resolves `Include`
/// against `~/.ssh` for a user config.
pub const INCLUDE_LINE: &str = "Include config.d/proxenos";

/// What `enable` did to one path — `main` prints one line per entry.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Wrote,
    MovedInclude,
    Unchanged,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Written {
    pub path: PathBuf,
    pub outcome: Outcome,
}

impl fmt::Display for Written {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.path.display();
        match self.outcome {
            Outcome::Wrote => write!(f, "wrote {path}"),
            Outcome::MovedInclude => write!(f, "moved Include to the top of {path}"),
            Outcome::Unchanged => write!(f, "unchanged {path}"),
        }
    }
}

/// `~/.ssh` — `HOME`, else `USERPROFILE` (Windows).
pub fn ssh_dir() -> Result<PathBuf> {
    ssh_dir_from(std::env::var_os("HOME"), std::env::var_os("USERPROFILE"))
}

/// The pure half of [`ssh_dir`]: the first non-empty of the two, joined
/// with `.ssh`. Split out so both arms are testable without mutating the
/// test process's environment.
fn ssh_dir_from(home: Option<OsString>, userprofile: Option<OsString>) -> Result<PathBuf> {
    let home = home
        .filter(|h| !h.is_empty())
        .or_else(|| userprofile.filter(|h| !h.is_empty()))
        .context("neither HOME nor USERPROFILE is set")?;
    Ok(PathBuf::from(home).join(".ssh"))
}

/// This executable, as the include will name it. Canonicalized on Unix
/// (absolute, symlink-free — the include outlives a moved cwd); NOT on
/// Windows, where `canonicalize` yields a `\\?\` path ssh cannot run.
pub fn client_exe() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("locate this executable")?;
    #[cfg(unix)]
    let exe = exe
        .canonicalize()
        .with_context(|| format!("canonicalize {}", exe.display()))?;
    Ok(exe)
}

/// The daemon-discovery globals `enable` was invoked with, written into
/// BOTH hook lines so the hooks reach the same daemon `enable` was pointed
/// at. Without this a selfhost seat (state under `~/.proxenos/selfhost`)
/// gets hooks that discover the DEFAULT state dir and answer "no proxd"
/// (gortyn/2.4 C2 — the 2.2 rig papered over it with a string rewrite).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DaemonFlags {
    pub state_dir: Option<PathBuf>,
    pub socket: Option<PathBuf>,
    pub pipe: Option<String>,
}

impl DaemonFlags {
    /// `` --state-dir "<dir>"`` and friends, each with its leading space, in
    /// the order the CLI documents them; empty when none was given.
    fn render(&self) -> Result<String> {
        let mut out = String::new();
        let mut push = |flag: &str, value: Option<&str>| -> Result<()> {
            if let Some(value) = value {
                let value = quoted_arg(flag, value)?;
                out.push_str(&format!(" {flag} \"{value}\""));
            }
            Ok(())
        };
        let state_dir = self
            .state_dir
            .as_deref()
            .map(|p| absolute_flag_path("--state-dir", p))
            .transpose()?;
        let socket = self
            .socket
            .as_deref()
            .map(|p| absolute_flag_path("--socket", p))
            .transpose()?;
        push("--state-dir", state_dir.as_deref())?;
        push("--socket", socket.as_deref())?;
        push("--pipe", self.pipe.as_deref())?;
        Ok(out)
    }
}

/// A path-valued daemon flag, rendered as the hooks will read it. ssh spawns
/// ProxyCommand with the user's CURRENT DIRECTORY as cwd and does not expand
/// `~` inside the quotes, so a relative path — or a tilde the shell never got
/// to expand, as in `--state-dir '~/.proxenos/selfhost/state'` — produces an
/// include that works from one directory and refuses `unavailable` from every
/// other. `client_exe` canonicalizes for exactly this reason; the flags must
/// too. Canonicalization needs the path to exist (a state dir does; a socket
/// may not yet), so an absolute path that cannot be resolved is kept as given.
fn absolute_flag_path(flag: &str, path: &Path) -> Result<String> {
    let text = path
        .to_str()
        .with_context(|| format!("{flag} is not UTF-8"))?;
    if text.starts_with('~') {
        bail!(
            "refusing to write an OpenSSH command with an unexpanded tilde in {flag} {text:?}; \
             ssh does not expand `~` inside the hook's quotes — pass the expanded absolute path"
        );
    }
    if !path.is_absolute() {
        bail!(
            "refusing to write an OpenSSH command with a relative {flag} {text:?}; ssh runs the \
             hook with the user's current directory as cwd, so the include would resolve \
             differently per directory — pass an absolute path"
        );
    }
    // Deliberately NOT canonicalized. `client_exe` canonicalizes because it
    // must turn an argv[0] into a real path; here the value is already
    // absolute, which is the whole cwd-independence requirement. Resolving
    // further would be existence-dependent — the same flag renders one way
    // before the path exists and another after (/var vs /private/var on
    // macOS) — so an idempotent re-run would find "different content", a
    // forced regenerate would warn about two spellings of one path (training
    // operators past the one warning the C2 downgrade needs), and a Windows
    // seat would get a `\\?\` verbatim path ssh cannot use.
    Ok(text.to_owned())
}

/// A value that can sit inside the double quotes of BOTH hook lines
/// literally. Measured against OpenSSH: ProxyCommand runs through
/// `$SHELL -c`, where `$`, backticks and `\` stay active inside double
/// quotes; KnownHostsCommand is exec'd directly (`argv_split` ->
/// `subprocess`, no shell), where `\` and `"` are argv_split's own escapes.
/// `%` is the token prefix in both hooks, and a newline or CR ends the
/// config line. Spaces and apostrophes are literal inside double quotes in
/// both, so the macOS app-bundle path passes.
fn quoted_arg<'a>(what: &str, value: &'a str) -> Result<&'a str> {
    let unsafe_char = value
        .chars()
        .find(|c| matches!(c, '\n' | '\r' | '"' | '$' | '`' | '%') || cfg!(unix) && *c == '\\');
    if unsafe_char.is_some() {
        bail!(
            "refusing to write an OpenSSH command for unsafe {what} {value:?}; use a value \
             without quotes, newlines, `$`, backticks, `%`, or Unix backslashes"
        );
    }
    Ok(value)
}

/// The daemon flags an existing include's ProxyCommand line carries, exactly
/// as `DaemonFlags::render` wrote them (empty string when it carries none).
/// `None` when the line is not one this tool wrote.
fn embedded_flags(include: &str) -> Option<String> {
    let line = include
        .lines()
        .find(|line| line.trim_start().starts_with("ProxyCommand \""))?;
    let open = line.find("ProxyCommand \"")? + "ProxyCommand \"".len();
    let close = open + line[open..].find('"')?;
    let rest = line[close + 1..].strip_suffix(" dial \"%h\"")?;
    Some(rest.trim().to_owned())
}

/// The golden include text for a client at `exe` reaching the daemon
/// `flags` name.
pub fn render_include(exe: &Path, flags: &DaemonFlags) -> Result<String> {
    let exe = exe
        .to_str()
        .context("the proxenos-ssh executable path is not UTF-8")?;
    let exe = quoted_arg("executable path", exe).map_err(|_| {
        anyhow::anyhow!(
            "refusing to write an OpenSSH command for unsafe executable path {exe:?}; move \
             proxenos-ssh to a path without quotes, newlines, `$`, backticks, `%`, or Unix \
             backslashes"
        )
    })?;
    let flags = flags.render()?;
    // One body, rendered twice: the two blocks below must never drift
    // apart, or a direct target and an alias would get different policy.
    let body = format!(
        "    ProxyCommand \"{exe}\"{flags} dial \"%h\"\n\
         \x20   KnownHostsCommand \"{exe}\"{flags} known-hosts \"%h\"\n\
         \x20   StrictHostKeyChecking yes\n\
         \x20   UpdateHostKeys no\n"
    );
    Ok(format!(
        r#"# Proxenos fleet SSH -- written by `proxenos-ssh enable` (gortyn/2.2).
# Regenerate with `proxenos-ssh enable --force`; keep your own aliases in
# ~/.ssh/config, never in this file. The daemon flags `enable` was run
# with (--state-dir / --socket / --pipe) are written into both hooks, so
# regenerate with the SAME flags.
#
# Requires OpenSSH >= 8.5 on this client (KnownHostsCommand landed in 8.5,
# `Match final` in 8.0). An older ssh treats an unknown keyword as a FATAL
# error for the WHOLE config -- every host, not only `.mesh` -- so do not
# run `proxenos-ssh enable` on such a box (`ssh -V` tells).
#
# Every host ending in `.mesh` is dialed through the local proxd, over the
# encrypted fleet mesh, to a seat the local grant set admits. proxd
# resolves ONLY device uuids: name a seat `<device-uuid>.mesh`, or alias
# it (template at the bottom). `*.mesh` is a glob -- any hostname ending
# in `.mesh`, a real DNS name included, takes this route. OpenSSH runs
# ProxyCommand through `$SHELL -c` (KnownHostsCommand is exec'd directly,
# no shell), so the negative patterns exclude the characters that stay
# active inside ProxyCommand's double-quoted "%h" below.
#
# Two blocks, one body. ssh keeps the FIRST value it obtains for a keyword
# and evaluates `Match final` blocks only on a second pass, so the first
# block wins the transport for a direct `<uuid>.mesh` target even when a
# later `Host *` sets ProxyCommand, and the `final` block reaches an alias
# whose HostName resolves to `.mesh` only after the first pass. Measured
# limits (OpenSSH 10.3): a `Host *` ProxyCommand still wins pass one for a
# SHORT alias -- nothing beats `Host *` on a pass-1 name, and the final
# block cannot take it back -- and a globally included `Match final` makes
# ssh run a second config pass for EVERY host, so a `Match exec` body of
# yours runs twice per ssh.
#
# Host keys: proxd is the authority. It pins a seat's key on first connect
# and refuses a mismatch BEFORE any bytes cross; `known-hosts` answers from
# that pin. ssh's own trust-on-first-use prompt (`ask`) has nothing to add,
# and UpdateHostKeys would copy mesh keys into your real known_hosts.
Match host "*.mesh,!*$*,!*`*,!*\"*"
{body}Match final host "*.mesh,!*$*,!*`*,!*\"*"
{body}    # IdentityAgent: reserved. gortyn/phase-3 (ssh-agent brokering) will
    # broker the agent through proxd; until then ssh's own agent applies.
    #
    # Recommended: multiplex, so one mesh dial serves later sessions to
    # the same seat. Multiplexed sessions never spawn the ProxyCommand, so
    # a refused dial shows only on the MASTER's terminal.
    #ControlMaster auto
    #ControlPath ~/.ssh/proxenos-%C
    #ControlPersist 10m

# Alias template (goes in ~/.ssh/config, not here):
#Host odin
#    HostName 00000000-0000-4000-8000-000000000000.mesh
#    User operator
"#
    ))
}

/// The repaired `config` text (or `None` when already covered globally) and
/// whether an existing exact Proxenos line was moved. Absent → the one line;
/// no covering `Include` → prepend it; a covering line after the first
/// `Host`/`Match` moves only when it has one exact pattern. A glob or mixed
/// line stays scoped and gets a separate exact global Include, so no
/// operator-owned pattern changes scope.
fn repair_include(existing: Option<&str>) -> (Option<String>, bool) {
    let Some(text) = existing else {
        return (Some(format!("{INCLUDE_LINE}\n")), false);
    };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let first_block = lines.iter().position(|l| is_block_start(l));
    let include = lines.iter().position(|l| is_covering_include(l));
    match (include, first_block) {
        (None, _) => (Some(format!("{INCLUDE_LINE}\n{text}")), false),
        (Some(i), Some(b)) if i > b && is_movable_include(lines[i]) => {
            let mut out = String::with_capacity(text.len() + 1);
            out.push_str(lines[i]);
            if !lines[i].ends_with('\n') {
                out.push('\n');
            }
            for (k, line) in lines.iter().enumerate() {
                if k != i {
                    out.push_str(line);
                }
            }
            (Some(out), true)
        }
        (Some(i), Some(b)) if i > b => (Some(format!("{INCLUDE_LINE}\n{text}")), false),
        (Some(_), _) => (None, false),
    }
}

/// ssh_config's `keyword value` / `keyword=value` split; `None` for blank
/// and comment lines.
fn keyword_and_value(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (keyword, rest) = line.split_once(|c: char| c.is_whitespace() || c == '=')?;
    Some((
        keyword,
        rest.trim_matches(|c: char| c.is_whitespace() || c == '='),
    ))
}

fn is_block_start(line: &str) -> bool {
    matches!(keyword_and_value(line), Some((k, _))
        if k.eq_ignore_ascii_case("Host") || k.eq_ignore_ascii_case("Match"))
}

/// An `Include` whose patterns reach `config.d/proxenos` — the file
/// itself or the `config.d/*` glob, with or without the `~/.ssh/` prefix.
fn is_covering_include(line: &str) -> bool {
    let Some((keyword, value)) = keyword_and_value(line) else {
        return false;
    };
    keyword.eq_ignore_ascii_case("Include")
        && value.split_whitespace().any(is_covering_include_pattern)
}

fn is_covering_include_pattern(pattern: &str) -> bool {
    matches!(
        include_pattern_relative_to_ssh_dir(pattern),
        "config.d/proxenos" | "config.d/*"
    )
}

/// One Include pattern as ssh resolves it against `~/.ssh`: quotes off,
/// an explicit `~/.ssh/` prefix off.
fn include_pattern_relative_to_ssh_dir(pattern: &str) -> &str {
    let pattern = pattern.trim_matches('"');
    pattern.strip_prefix("~/.ssh/").unwrap_or(pattern)
}

/// Moving is safe only when this line names the exact managed file and
/// nothing else. A wildcard includes operator-owned files; a second pattern
/// has its own original scope. Neither may be globalized as collateral —
/// which is why this is NOT `is_covering_include_pattern` (that admits the
/// wildcard).
fn is_movable_include(line: &str) -> bool {
    let Some((keyword, value)) = keyword_and_value(line) else {
        return false;
    };
    if !keyword.eq_ignore_ascii_case("Include") {
        return false;
    }
    let mut patterns = value.split_whitespace();
    let Some(pattern) = patterns.next() else {
        return false;
    };
    patterns.next().is_none() && include_pattern_relative_to_ssh_dir(pattern) == "config.d/proxenos"
}

/// The writer. `config.d/proxenos` is refused when it exists with other
/// content unless `force`; `config` is never force-overwritten — only the
/// Include line moves or appears, and its mode is preserved.
pub fn enable(
    ssh_dir: &Path,
    exe: &Path,
    flags: &DaemonFlags,
    force: bool,
) -> Result<Vec<Written>> {
    // Validate the hook commands BEFORE touching ~/.ssh. OpenSSH runs
    // ProxyCommand through the user's shell and exec's KnownHostsCommand
    // directly after `argv_split`; a path or flag value we cannot represent
    // literally in BOTH must fail without partial setup.
    let golden = render_include(exe, flags)?;
    let config_d = ssh_dir.join("config.d");
    let include_path = config_d.join("proxenos");
    let include_existing = read_optional(&include_path)?;
    let (include, write_include) = match include_existing.as_deref() {
        Some(existing) if existing == golden => (Outcome::Unchanged, false),
        Some(_) if !force => bail!(
            "{} exists with different content; re-run with --force to overwrite it",
            include_path.display()
        ),
        // A forced regenerate must SAY when it changes the daemon flags. The
        // documented upgrade step is a bare `enable --force`, and silently
        // dropping a `--state-dir` reintroduces exactly the failure C2 closed:
        // every later dial looks for proxd at the default state dir and
        // refuses `unavailable`. The header's "regenerate with the SAME flags"
        // is prose the operator has to have read; this is the mechanism.
        Some(existing) => {
            let after = flags.render()?.trim().to_owned();
            match embedded_flags(existing) {
                Some(before) if before == after => {}
                Some(before) => eprintln!(
                    "warning: {} regenerated with DIFFERENT daemon flags: {:?} -> {:?}. The hooks \
                     reach the daemon these flags name; re-run with the flags this seat needs if \
                     that was not intended.",
                    include_path.display(),
                    before,
                    after
                ),
                // Unreadable is not "none": a hand-edited line, a foreign
                // file at that path, or an include from a format this build
                // does not know. Treating it as "no flags" would stay SILENT
                // while dropping a --state-dir it could not read — the C2
                // failure, at exactly the boundary the warning exists for.
                None => eprintln!(
                    "warning: {} could not be read for the daemon flags it carried; it is being \
                     replaced with {:?}. Verify the seat's --state-dir.",
                    include_path.display(),
                    after
                ),
            }
            (Outcome::Wrote, true)
        }
        None => (Outcome::Wrote, true),
    };

    // Preflight BOTH final files before the first mutation. In particular, a
    // hostile/non-UTF-8 config or a symlink must not be discovered only after
    // the executable hook has already landed.
    let config_path = ssh_dir.join("config");
    let existing = read_optional(&config_path)?;
    let (repaired, moved) = repair_include(existing.as_deref());
    let config = match (repaired.is_some(), moved) {
        (false, _) => Outcome::Unchanged,
        (true, true) => Outcome::MovedInclude,
        (true, false) => Outcome::Wrote,
    };
    // A symlink is refused only where a WRITE is due — the rename would
    // replace the link itself — so a dotfiles-managed config that already
    // carries the Include (and a linked, byte-identical include) is a
    // no-op, and the refusal names what to do instead.
    if write_include && let Some(target) = symlink_target(&include_path)? {
        bail!(
            "refusing to replace symbolic link {} -> {}: replace the link with a regular file \
             (or remove it) and re-run `enable --force`",
            include_path.display(),
            target.display()
        );
    }
    if repaired.is_some()
        && let Some(target) = symlink_target(&config_path)?
    {
        bail!(
            "refusing to replace symbolic link {} -> {target}: add `{INCLUDE_LINE}` as the first \
             line of {target} by hand, or replace the link with a regular file and re-run",
            config_path.display(),
            target = target.display()
        );
    }
    let config_mode = (repaired.is_some() && existing.is_some())
        .then(|| std::fs::metadata(&config_path).map(|m| m.permissions()))
        .transpose()
        .with_context(|| format!("stat {}", config_path.display()))?;

    create_private_dir(ssh_dir)?;
    create_private_dir(&config_d)?;
    if write_include {
        write_atomic(&include_path, &golden, None)?;
    }
    if let Some(repaired) = repaired {
        write_atomic(&config_path, &repaired, config_mode)?;
    }

    Ok(vec![
        Written {
            path: include_path,
            outcome: include,
        },
        Written {
            path: config_path,
            outcome: config,
        },
    ])
}

/// `mkdir -p`, 0700 when THIS call created it (an existing dir's mode is
/// the operator's).
fn create_private_dir(dir: &Path) -> Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .with_context(|| format!("chmod 0700 {}", dir.display()))?;
    }
    Ok(())
}

/// Reads THROUGH a symlink: a dotfiles-managed `config` is read like any
/// other, so an `enable` that needs no write succeeds on it. Only a write
/// asks [`symlink_target`]. Absent is a state; every other failure (a
/// directory, a path under a file, an unreadable file) is an error.
fn read_optional(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
    }
}

/// The write precondition: `write_atomic`'s rename replaces a symlink
/// ITSELF with a regular file, silently severing a dotfiles link. `Some`
/// (the link's target, for the refusal) when `path` is a symlink, dangling
/// included; `None` for a regular file or nothing at all.
fn symlink_target(path: &Path) -> Result<Option<PathBuf>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => std::fs::read_link(path)
            .map(Some)
            .with_context(|| format!("readlink {}", path.display())),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("inspect {}", path.display())),
    }
}

/// Owner-only tmp + rename (the pin store's `write_atomic` shape). `perms`
/// re-applies an existing file's mode before the rename.
fn write_atomic(path: &Path, text: &str, perms: Option<std::fs::Permissions>) -> Result<()> {
    let dir = path
        .parent()
        .with_context(|| format!("{} has no parent", path.display()))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .with_context(|| format!("{} has no file name", path.display()))?;
    let tmp = dir.join(format!(".{name}.proxenos-tmp"));
    match std::fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| format!("remove stale {}", tmp.display())),
    }
    #[cfg(unix)]
    let mut f = {
        use std::os::unix::fs::OpenOptionsExt as _;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
            .with_context(|| format!("create {}", tmp.display()))?
    };
    #[cfg(windows)]
    let mut f = proxenos_ipc::create_owner_only_file(&tmp)
        .with_context(|| format!("create {}", tmp.display()))?;
    f.write_all(text.as_bytes())
        .and_then(|()| f.sync_all())
        .with_context(|| format!("write {}", tmp.display()))?;
    if let Some(perms) = perms {
        f.set_permissions(perms)
            .with_context(|| format!("restore the mode of {}", path.display()))?;
    }
    drop(f);
    std::fs::rename(&tmp, path)
        .with_context(|| format!("rename {} → {}", tmp.display(), path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = "/opt/proxenos/bin/proxenos-ssh";

    fn exe() -> PathBuf {
        PathBuf::from(EXE)
    }

    #[test]
    fn the_golden_include_names_the_two_hooks_with_the_quoted_absolute_exe() {
        let text = render_include(&exe(), &DaemonFlags::default()).unwrap();
        // The first-pass block precedes the final-pass block, and both
        // carry the SAME four directives: an operator's later `Host *`
        // must not win the transport for a direct target, and an alias
        // resolved on the final pass must get the same policy.
        let first = text
            .find("Match host \"*.mesh,!*$*,!*`*,!*\\\"*\"\n")
            .expect("the first-pass Match line");
        let last = text
            .find("Match final host \"*.mesh,!*$*,!*`*,!*\\\"*\"\n")
            .expect("the final-pass Match line");
        assert!(first < last, "the first-pass block comes first");
        for directive in [
            format!("    ProxyCommand \"{EXE}\" dial \"%h\"\n"),
            format!("    KnownHostsCommand \"{EXE}\" known-hosts \"%h\"\n"),
            "    StrictHostKeyChecking yes\n".to_owned(),
            "    UpdateHostKeys no\n".to_owned(),
        ] {
            assert_eq!(text.matches(&directive).count(), 2, "{directive:?}");
        }
        // The OpenSSH floor, the precedence costs, the host-key policy, the
        // reserved slot, the mux note, the glob caveat, the alias template
        // — each present, each as a comment.
        for needle in [
            "# Requires OpenSSH >= 8.5",
            "twice per ssh",
            "nothing beats `Host *` on a pass-1 name",
            "# Host keys: proxd is the authority",
            "# IdentityAgent: reserved",
            "#ControlMaster auto",
            "never spawn the ProxyCommand",
            "`*.mesh` is a glob",
            "#Host odin\n#    HostName 00000000-0000-4000-8000-000000000000.mesh\n",
        ] {
            assert!(text.contains(needle), "missing {needle:?}");
        }
        // Exactly the two Match lines and their eight directives are live;
        // everything else is a comment or a blank.
        let live: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        assert_eq!(live.len(), 10, "{live:?}");
        assert!(text.ends_with('\n'));
    }

    /// The flags `enable` was invoked with land in BOTH hook lines — the
    /// selfhost case (`--state-dir ~/.proxenos/selfhost/state`) is the one
    /// the real fleet runs; `--socket` / `--pipe` render the same way; a
    /// value that cannot sit inside the double quotes refuses like an
    /// unsafe executable path, before anything is written.
    /// An absolute path ON THE HOST UNDER TEST. A leading `/` is absolute on
    /// Unix but NOT on Windows, which wants a drive or a UNC prefix — and
    /// since `render` refuses a non-absolute flag (it would make the include
    /// resolve against the invoking directory), a Unix literal here is a
    /// Windows-only failure with nothing to do with what the test is about.
    #[cfg(unix)]
    const ABS_STATE: &str = "/Users/op/.proxenos/selfhost/state";
    #[cfg(not(unix))]
    const ABS_STATE: &str = r"C:\Users\op\proxenos\selfhost\state";
    #[cfg(unix)]
    const ABS_SOCKET: &str = "/run/proxenos/proxd.sock";
    #[cfg(not(unix))]
    const ABS_SOCKET: &str = r"C:\ProgramData\proxenos\proxd.sock";

    #[test]
    fn the_include_carries_the_daemon_flags_enable_was_invoked_with() {
        let state = ABS_STATE;
        let flags = DaemonFlags {
            state_dir: Some(PathBuf::from(state)),
            ..DaemonFlags::default()
        };
        let text = render_include(&exe(), &flags).unwrap();
        for hook in ["dial", "known-hosts"] {
            let line = format!("\"{EXE}\" --state-dir \"{state}\" {hook} \"%h\"\n");
            assert_eq!(text.matches(&line).count(), 2, "{line:?} in {text}");
        }
        let flags = DaemonFlags {
            state_dir: None,
            socket: Some(PathBuf::from(ABS_SOCKET)),
            pipe: Some("proxenos-dev".to_owned()),
        };
        let text = render_include(&exe(), &flags).unwrap();
        let line =
            format!("\"{EXE}\" --socket \"{ABS_SOCKET}\" --pipe \"proxenos-dev\" dial \"%h\"\n");
        assert_eq!(text.matches(&line).count(), 2, "{text}");
        // No flags: the hook lines are exactly the pre-2.4 shape.
        let bare = render_include(&exe(), &DaemonFlags::default()).unwrap();
        assert_eq!(
            bare.matches(&format!("\"{EXE}\" dial \"%h\"\n")).count(),
            2,
            "{bare}"
        );
        let bad = DaemonFlags {
            state_dir: Some(PathBuf::from(format!("{ABS_STATE}quo\"te"))),
            ..DaemonFlags::default()
        };
        let err = render_include(&exe(), &bad).unwrap_err().to_string();
        assert!(err.contains("unsafe --state-dir"), "{err}");
    }

    /// The hooks run with the user's CURRENT DIRECTORY as cwd and ssh does
    /// not expand `~` inside their quotes, so a relative path or an
    /// unexpanded tilde would make the include resolve differently per
    /// directory — dials succeeding from one cwd and refusing `unavailable`
    /// from every other. Both are refused before anything is written; an
    /// absolute path is preserved exactly so rendering is independent of
    /// whether it exists yet.
    #[test]
    fn a_path_flag_that_would_make_the_include_cwd_dependent_is_refused() {
        for (value, needle) in [
            ("state", "relative --state-dir"),
            (
                "~/.proxenos/selfhost/state",
                "unexpanded tilde in --state-dir",
            ),
            ("./state", "relative --state-dir"),
        ] {
            let flags = DaemonFlags {
                state_dir: Some(PathBuf::from(value)),
                ..DaemonFlags::default()
            };
            let err = render_include(&exe(), &flags).unwrap_err().to_string();
            assert!(err.contains(needle), "{value}: {err}");
        }
        // A relative --socket is refused by the same rule.
        let flags = DaemonFlags {
            socket: Some(PathBuf::from("proxd.sock")),
            ..DaemonFlags::default()
        };
        let err = render_include(&exe(), &flags).unwrap_err().to_string();
        assert!(err.contains("relative --socket"), "{err}");

        // An absolute path is rendered EXACTLY as given, whether or not it
        // exists yet: resolving it would make the golden depend on the
        // filesystem's state, so the same flags would render two ways (on
        // macOS a temp dir reached through the /var -> /private/var symlink)
        // and an idempotent re-run would report "different content".
        let dir = tempfile::tempdir().unwrap();
        let indirect = dir.path().join("state");
        std::fs::create_dir(&indirect).unwrap();
        for path in [indirect.clone(), dir.path().join("not-yet.sock")] {
            let flags = DaemonFlags {
                state_dir: Some(path.clone()),
                ..DaemonFlags::default()
            };
            let text = render_include(&exe(), &flags).unwrap();
            assert!(
                text.contains(&format!("--state-dir \"{}\"", path.display())),
                "{path:?} in {text}"
            );
        }
        // The same flags render the same bytes before and after the path
        // exists — the property an idempotent `enable` re-run depends on.
        let fresh = dir.path().join("appears-later");
        let flags = DaemonFlags {
            state_dir: Some(fresh.clone()),
            ..DaemonFlags::default()
        };
        let before = render_include(&exe(), &flags).unwrap();
        std::fs::create_dir(&fresh).unwrap();
        assert_eq!(before, render_include(&exe(), &flags).unwrap());
    }

    /// The documented upgrade step is a bare `enable --force`. Running it on
    /// a seat whose include carries `--state-dir` silently rewrote the hooks
    /// to the DEFAULT state dir — the exact failure C2 closes, reintroduced
    /// with no signal but header prose. The regenerate still succeeds (force
    /// means overwrite), and now it SAYS what it changed.
    #[test]
    fn a_forced_regenerate_names_a_daemon_flag_change() {
        let state = std::env::temp_dir();
        let flags = DaemonFlags {
            state_dir: Some(state.clone()),
            ..DaemonFlags::default()
        };
        let with = render_include(&exe(), &flags).unwrap();
        let without = render_include(&exe(), &DaemonFlags::default()).unwrap();
        let rendered = flags.render().unwrap();
        assert_eq!(embedded_flags(&with).as_deref(), Some(rendered.trim()));
        assert_eq!(embedded_flags(&without).as_deref(), Some(""));
        // Unreadable is None, NOT Some("") — conflating them would silence
        // the warning at a format boundary, which is where it matters most.
        assert_eq!(embedded_flags("nothing like a hook line"), None);
        assert_eq!(
            embedded_flags("    ProxyCommand \"/bin/echo\" dial %h\n"),
            None
        );

        // The downgrade this guards: an include that carried the flag,
        // regenerated with none, is a CHANGE the operator must be told about.
        assert_ne!(embedded_flags(&with), embedded_flags(&without));

        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        enable(&ssh, &exe(), &flags, false).unwrap();
        let forced = enable(&ssh, &exe(), &DaemonFlags::default(), true).unwrap();
        assert!(
            forced.iter().any(|w| w.outcome == Outcome::Wrote),
            "{forced:?}"
        );
        assert_eq!(
            std::fs::read_to_string(ssh.join("config.d").join("proxenos")).unwrap(),
            without
        );
    }

    /// `ssh -V`'s `OpenSSH_X.Y…` as `(X, Y)`; `None` for any other banner.
    /// The Windows build says `OpenSSH_for_Windows_X.Y`, hence the skip to
    /// the first digit.
    fn parse_openssh_version(banner: &str) -> Option<(u32, u32)> {
        let rest = banner.split_once("OpenSSH_")?.1;
        let rest = rest.trim_start_matches(|c: char| !c.is_ascii_digit());
        let (major, rest) = rest.split_once('.')?;
        let minor: String = rest.chars().take_while(char::is_ascii_digit).collect();
        Some((major.parse().ok()?, minor.parse().ok()?))
    }

    #[test]
    fn parse_openssh_version_table() {
        let rows: [(&str, Option<(u32, u32)>); 6] = [
            ("OpenSSH_10.3p1, LibreSSL 3.3.6", Some((10, 3))),
            ("OpenSSH_8.5p1 Ubuntu-1, OpenSSL 1.1.1f", Some((8, 5))),
            ("OpenSSH_for_Windows_9.5p1, LibreSSL 3.8.2", Some((9, 5))),
            ("OpenSSH_7.9", Some((7, 9))),
            ("Dropbear v2022.83", None),
            ("", None),
        ];
        for (banner, want) in rows {
            assert_eq!(parse_openssh_version(banner), want, "{banner:?}");
        }
    }

    /// The `ssh -G` tests need OpenSSH >= 8.5: below that `KnownHostsCommand`
    /// is an unknown keyword and ssh dies with an opaque `Bad configuration
    /// option` before it says anything about precedence. `false` (with the
    /// reason printed) when ssh is absent or too old.
    #[cfg(unix)]
    fn openssh_can_parse_the_include() -> bool {
        let output = match std::process::Command::new("ssh").arg("-V").output() {
            Ok(output) => output,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("skip: OpenSSH is not installed");
                return false;
            }
            Err(e) => panic!("run ssh -V: {e}"),
        };
        // `-V` writes to stderr; read both streams in case a build differs.
        let banner = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        match parse_openssh_version(&banner) {
            Some(version) if version >= (8, 5) => true,
            Some((major, minor)) => {
                eprintln!("skip: OpenSSH {major}.{minor} < 8.5 (no KnownHostsCommand)");
                false
            }
            None => {
                eprintln!("skip: ssh is not OpenSSH: {}", banner.trim());
                false
            }
        }
    }

    /// `ssh -G -F <config> <host>`'s stdout, asserting ssh accepted the
    /// config.
    #[cfg(unix)]
    fn ssh_g(config: &Path, host: &str) -> String {
        let output = std::process::Command::new("ssh")
            .arg("-G")
            .arg("-F")
            .arg(config)
            .arg(host)
            .output()
            .unwrap_or_else(|e| panic!("run ssh -G for {host}: {e}"));
        assert!(
            output.status.success(),
            "ssh -G for {host} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// The F3 regression: a `Match final`-only include let an operator's
    /// LATER `Host *` / `ProxyCommand` win the transport for a direct
    /// `<uuid>.mesh` target (first-obtained-value-wins, and the final pass
    /// runs last) while our KnownHostsCommand still supplied the pins. The
    /// first-pass block takes the transport back, and the host-key policy
    /// rides in the same block.
    #[cfg(unix)]
    #[test]
    fn openssh_first_pass_block_beats_a_later_operator_proxycommand_for_a_direct_target() {
        if !openssh_can_parse_the_include() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let include = dir.path().join("proxenos");
        let config = dir.path().join("config");
        std::fs::write(
            &include,
            render_include(Path::new("/bin/echo"), &DaemonFlags::default()).unwrap(),
        )
        .unwrap();
        std::fs::write(
            &config,
            format!(
                "Include \"{}\"\nHost *\n    ProxyCommand /usr/bin/nc %h %p\n",
                include.display()
            ),
        )
        .unwrap();

        let rendered = ssh_g(&config, "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh");
        let value = |keyword: &str| {
            rendered
                .lines()
                .find_map(|line| line.strip_prefix(keyword).and_then(|v| v.strip_prefix(' ')))
                .unwrap_or_else(|| panic!("no {keyword} in: {rendered}"))
        };
        assert_eq!(
            value("proxycommand"),
            "\"/bin/echo\" dial \"%h\"",
            "the later Host * ProxyCommand won the direct target: {rendered}"
        );
        assert_eq!(
            value("knownhostscommand"),
            "\"/bin/echo\" known-hosts \"%h\""
        );
        // `ssh -G` spells the multistate booleans `true`/`false`.
        assert_eq!(value("stricthostkeychecking"), "true", "{rendered}");
        assert_eq!(value("updatehostkeys"), "false", "{rendered}");
    }

    #[cfg(unix)]
    #[test]
    fn openssh_final_pass_applies_the_global_include_to_a_later_alias() {
        if !openssh_can_parse_the_include() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let include = dir.path().join("proxenos");
        let config = dir.path().join("config");
        std::fs::write(
            &include,
            render_include(Path::new("/bin/echo"), &DaemonFlags::default()).unwrap(),
        )
        .unwrap();
        std::fs::write(
            &config,
            format!(
                "Include \"{}\"\nHost odin\n    HostName {TARGET}.mesh\n",
                include.display(),
                TARGET = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b"
            ),
        )
        .unwrap();

        let rendered = ssh_g(&config, "odin");
        assert!(
            rendered
                .lines()
                .any(|line| line.starts_with("proxycommand ") && line.contains(" dial \"%h\"")),
            "the later alias did not acquire ProxyCommand: {rendered}"
        );
        assert!(
            rendered.lines().any(|line| {
                line.starts_with("knownhostscommand ") && line.contains(" known-hosts \"%h\"")
            }),
            "the later alias did not acquire KnownHostsCommand: {rendered}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn openssh_match_rejects_shell_active_hostnames_before_hook_expansion() {
        if !openssh_can_parse_the_include() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let include = dir.path().join("proxenos");
        let config = dir.path().join("config");
        std::fs::write(
            &include,
            render_include(Path::new("/bin/echo"), &DaemonFlags::default()).unwrap(),
        )
        .unwrap();
        std::fs::write(
            &config,
            format!(
                "Include \"{}\"\n\
                 Host dollar\n    HostName \"$(printf injected).mesh\"\n\
                 Host backtick\n    HostName \"`printf injected`.mesh\"\n\
                 Host quote\n    HostName \"a\\\"b.mesh\"\n",
                include.display()
            ),
        )
        .unwrap();

        for alias in ["dollar", "backtick", "quote"] {
            let rendered = ssh_g(&config, alias);
            assert!(
                !rendered.lines().any(|line| {
                    line.starts_with("proxycommand ") || line.starts_with("knownhostscommand ")
                }),
                "shell-active alias {alias:?} acquired a hook: {rendered}"
            );
        }
    }

    #[test]
    fn enable_refuses_shell_active_executable_paths_before_touching_ssh() {
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        let paths = vec![
            PathBuf::from("/opt/$(touch marker)/proxenos-ssh"),
            PathBuf::from("/opt/`touch marker`/proxenos-ssh"),
            PathBuf::from("/opt/%h/proxenos-ssh"),
            PathBuf::from("/opt/a\"b/proxenos-ssh"),
            PathBuf::from("/opt/a\nb/proxenos-ssh"),
            PathBuf::from("/opt/a\rb/proxenos-ssh"),
        ];
        // Shadowed rather than pushed: a `let mut` that only Unix mutates
        // is an unused-mut error on the Windows clippy lane.
        #[cfg(unix)]
        let paths = {
            let mut paths = paths;
            paths.push(PathBuf::from("/opt/a\\b/proxenos-ssh"));
            paths
        };

        for path in paths {
            let err = enable(&ssh, &path, &DaemonFlags::default(), false)
                .unwrap_err()
                .to_string();
            assert!(err.contains("unsafe executable path"), "{path:?}: {err}");
            assert!(
                !ssh.exists(),
                "an unsafe path must be refused before ~/.ssh is touched: {path:?}"
            );
        }

        // Spaces and apostrophes are literal inside double quotes — for
        // `sh -c` (ProxyCommand) and for OpenSSH's own `argv_split`
        // (KnownHostsCommand) alike — so the macOS app-bundle path and a
        // name with an apostrophe are accepted and rendered quoted, verbatim.
        for path in [
            "/Users/Jane Doe/Library/Application Support/Proxenos/proxenos-ssh",
            "/Users/O'Brien/bin/proxenos-ssh",
        ] {
            let text = render_include(Path::new(path), &DaemonFlags::default())
                .unwrap_or_else(|e| panic!("{path}: {e}"));
            assert_eq!(
                text.matches(&format!("    ProxyCommand \"{path}\" dial \"%h\"\n"))
                    .count(),
                2,
                "{path}: {text}"
            );
            assert_eq!(
                text.matches(&format!(
                    "    KnownHostsCommand \"{path}\" known-hosts \"%h\"\n"
                ))
                .count(),
                2,
                "{path}: {text}"
            );
        }
    }

    #[test]
    fn written_renders_the_three_operator_lines() {
        let path = PathBuf::from("/x/.ssh/config");
        let line = |outcome| {
            Written {
                path: path.clone(),
                outcome,
            }
            .to_string()
        };
        assert_eq!(line(Outcome::Wrote), "wrote /x/.ssh/config");
        assert_eq!(
            line(Outcome::MovedInclude),
            "moved Include to the top of /x/.ssh/config"
        );
        assert_eq!(line(Outcome::Unchanged), "unchanged /x/.ssh/config");
    }

    #[test]
    fn ssh_dir_prefers_a_non_empty_home_then_userprofile_then_refuses() {
        let p = |s: &str| Some(OsString::from(s));
        assert_eq!(
            ssh_dir_from(p("/home/me"), p("C:\\Users\\me")).unwrap(),
            PathBuf::from("/home/me/.ssh")
        );
        assert_eq!(
            ssh_dir_from(p(""), p("C:\\Users\\me")).unwrap(),
            PathBuf::from("C:\\Users\\me/.ssh")
        );
        assert_eq!(
            ssh_dir_from(None, p("C:\\Users\\me")).unwrap(),
            PathBuf::from("C:\\Users\\me/.ssh")
        );
        assert!(ssh_dir_from(p(""), p("")).is_err());
        assert!(ssh_dir_from(None, None).is_err());
        // The env-reading wrapper agrees with the pure half for THIS
        // process's environment (read, never mutated).
        assert_eq!(
            ssh_dir().ok(),
            ssh_dir_from(std::env::var_os("HOME"), std::env::var_os("USERPROFILE")).ok()
        );
    }

    #[test]
    fn client_exe_is_this_absolute_existing_binary() {
        let exe = client_exe().unwrap();
        assert!(exe.is_absolute(), "{exe:?}");
        assert!(exe.is_file(), "{exe:?}");
        assert_eq!(
            exe.file_name(),
            std::env::current_exe().unwrap().file_name(),
            "the same binary, only the path shape may differ"
        );
    }

    #[test]
    fn keyword_and_value_splits_ssh_config_lines() {
        let rows: [(&str, Option<(&str, &str)>); 9] = [
            ("Host a", Some(("Host", "a"))),
            (
                "  Include config.d/proxenos  ",
                Some(("Include", "config.d/proxenos")),
            ),
            (
                "Include=config.d/proxenos",
                Some(("Include", "config.d/proxenos")),
            ),
            (
                "Include = config.d/proxenos",
                Some(("Include", "config.d/proxenos")),
            ),
            ("Match all", Some(("Match", "all"))),
            ("Host", None),
            ("", None),
            ("   ", None),
            ("# Host a", None),
        ];
        for (line, want) in rows {
            assert_eq!(keyword_and_value(line), want, "{line:?}");
        }
        assert!(!is_block_start("# Host a"));
        assert!(!is_block_start("User me"));
        assert!(is_block_start("host a"));
        assert!(is_block_start("  MATCH all"));
    }

    #[cfg(unix)]
    #[test]
    fn an_unremovable_stale_tmp_is_reported_as_such_not_as_a_create_failure() {
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        let config_d = ssh.join("config.d");
        std::fs::create_dir_all(&config_d).unwrap();
        // A DIRECTORY where the tmp file goes: remove_file fails with
        // something other than NotFound, and that is the step named.
        std::fs::create_dir(config_d.join(".proxenos.proxenos-tmp")).unwrap();
        let err = format!(
            "{:#}",
            enable(&ssh, &exe(), &DaemonFlags::default(), false).unwrap_err()
        );
        assert!(err.contains("remove stale"), "{err}");
        assert!(!config_d.join("proxenos").exists(), "nothing was written");
    }

    #[cfg(unix)]
    #[test]
    fn read_optional_passes_a_real_read_error_through() {
        let dir = tempfile::tempdir().unwrap();
        // Absent is a state; a directory where a file should be is an
        // error (EISDIR), never "absent".
        assert_eq!(read_optional(&dir.path().join("nope")).unwrap(), None);
        assert!(read_optional(dir.path()).is_err());
        // A path UNDER a file fails at open (ENOTDIR): the one error kind
        // that is "absent" is NotFound, not "anything the open refused".
        let file = dir.path().join("file");
        std::fs::write(&file, "x").unwrap();
        assert!(read_optional(&file.join("child")).is_err());
        // The same ENOTDIR through the write-precondition probe: an
        // uninspectable path is an error, never "not a symlink".
        assert!(symlink_target(&file.join("child")).is_err());
    }

    /// Both files are inspected before either can be changed. A config that
    /// cannot be decoded must therefore leave the executable hook absent;
    /// previously the include was written first and the later read error left
    /// an undisclosed partial setup behind.
    #[test]
    fn enable_preflights_an_invalid_config_before_writing_the_include() {
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::write(ssh.join("config"), [0xff, 0xfe]).unwrap();

        let err = enable(&ssh, &exe(), &DaemonFlags::default(), false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("read"), "{err}");
        assert!(
            !ssh.join("config.d/proxenos").exists(),
            "a failed config preflight must not leave an executable hook"
        );
    }

    /// Atomic rename replaces a symlink itself rather than its target. Refuse
    /// both managed final-file symlinks where a write is due: silently
    /// turning a dotfile link into an unrelated regular file loses the
    /// operator's source of truth, the include must not land before that
    /// refusal, and the refusal names the remedy and the link's target.
    #[cfg(unix)]
    #[test]
    fn enable_refuses_managed_file_symlinks_without_replacing_them() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        let config_target = dir.path().join("dotfiles-ssh-config");
        std::fs::write(&config_target, "Host mine\n").unwrap();
        let config = ssh.join("config");
        symlink(&config_target, &config).unwrap();

        let err = enable(&ssh, &exe(), &DaemonFlags::default(), false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("symbolic link"), "{err}");
        assert!(
            err.contains(&format!(
                "add `{INCLUDE_LINE}` as the first line of {} by hand, or replace the link with \
                 a regular file and re-run",
                config_target.display()
            )),
            "the config remedy names the link target: {err}"
        );
        assert!(config.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(
            std::fs::read_to_string(&config_target).unwrap(),
            "Host mine\n"
        );
        assert!(
            !ssh.join("config.d/proxenos").exists(),
            "the config refusal happens before the hook write"
        );

        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        let config_d = ssh.join("config.d");
        std::fs::create_dir_all(&config_d).unwrap();
        std::fs::write(ssh.join("config"), "# mine\n").unwrap();
        let include_target = dir.path().join("dotfiles-proxenos");
        std::fs::write(&include_target, "# hand-edited\n").unwrap();
        let include = config_d.join("proxenos");
        symlink(&include_target, &include).unwrap();

        let err = enable(&ssh, &exe(), &DaemonFlags::default(), true)
            .unwrap_err()
            .to_string();
        assert!(err.contains("symbolic link"), "{err}");
        assert!(
            err.contains(&format!(
                "{} -> {}: replace the link with a regular file (or remove it) and re-run \
                 `enable --force`",
                include.display(),
                include_target.display()
            )),
            "the include remedy names the link target: {err}"
        );
        assert!(include.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(
            std::fs::read_to_string(&include_target).unwrap(),
            "# hand-edited\n"
        );
        assert_eq!(
            std::fs::read_to_string(ssh.join("config")).unwrap(),
            "# mine\n"
        );
    }

    /// The symlink refusal is a WRITE precondition, not a read one: a
    /// dotfiles-managed config that already carries the global Include, and
    /// a linked include whose target is byte-identical, need no write, so
    /// `enable` reads through both links and reports Unchanged/Unchanged
    /// with the links intact. (Previously any final-component symlink was
    /// refused at read time, so `enable` could never succeed on such a box.)
    #[cfg(unix)]
    #[test]
    fn enable_reads_through_managed_file_symlinks_when_nothing_needs_writing() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        let config_d = ssh.join("config.d");
        std::fs::create_dir_all(&config_d).unwrap();
        let config_target = dir.path().join("dotfiles-ssh-config");
        let config_text = format!("{INCLUDE_LINE}\nHost mine\n  User me\n");
        std::fs::write(&config_target, &config_text).unwrap();
        let config = ssh.join("config");
        symlink(&config_target, &config).unwrap();
        let include_target = dir.path().join("dotfiles-proxenos");
        std::fs::write(
            &include_target,
            render_include(&exe(), &DaemonFlags::default()).unwrap(),
        )
        .unwrap();
        let include = config_d.join("proxenos");
        symlink(&include_target, &include).unwrap();

        let written = enable(&ssh, &exe(), &DaemonFlags::default(), false).unwrap();
        assert_eq!(
            written,
            vec![
                Written {
                    path: include.clone(),
                    outcome: Outcome::Unchanged
                },
                Written {
                    path: config.clone(),
                    outcome: Outcome::Unchanged
                },
            ]
        );
        for link in [&config, &include] {
            assert!(
                link.symlink_metadata().unwrap().file_type().is_symlink(),
                "{} is still a link",
                link.display()
            );
        }
        assert_eq!(
            std::fs::read_to_string(&config_target).unwrap(),
            config_text
        );
        assert_eq!(
            std::fs::read_to_string(&include_target).unwrap(),
            render_include(&exe(), &DaemonFlags::default()).unwrap()
        );
    }

    #[test]
    fn repair_include_table() {
        let host_first = "Host *\n    ServerAliveInterval 30\nInclude config.d/proxenos\n";
        let match_first = "Match all\n  Include ~/.ssh/config.d/*\nHost x\n  User y\n";
        let mixed = "Host work\n  Include work.conf config.d/proxenos\n";
        let rows: [(Option<&str>, Option<&str>); 11] = [
            (None, Some("Include config.d/proxenos\n")),
            (Some(""), Some("Include config.d/proxenos\n")),
            (
                Some("# just a comment\n"),
                Some("Include config.d/proxenos\n# just a comment\n"),
            ),
            (
                Some("Host *\n  User me\n"),
                Some("Include config.d/proxenos\nHost *\n  User me\n"),
            ),
            (
                Some(host_first),
                Some("Include config.d/proxenos\nHost *\n    ServerAliveInterval 30\n"),
            ),
            (Some("Include config.d/proxenos\nHost *\n  User me\n"), None),
            // Comments before a global Include do not make it "buried".
            (
                Some("# mine\n\nInclude config.d/proxenos\nHost *\n  User me\n"),
                None,
            ),
            (Some("include \"config.d/*\"\n\nHost a\n"), None),
            (
                Some(match_first),
                Some(
                    "Include config.d/proxenos\nMatch all\n  Include ~/.ssh/config.d/*\nHost x\n  User y\n",
                ),
            ),
            (
                Some(mixed),
                Some(
                    "Include config.d/proxenos\nHost work\n  Include work.conf config.d/proxenos\n",
                ),
            ),
            // A non-covering Include is not ours: prepend.
            (
                Some("Include config.d/work\nHost a\n"),
                Some("Include config.d/proxenos\nInclude config.d/work\nHost a\n"),
            ),
        ];
        for (existing, want) in rows {
            assert_eq!(
                repair_include(existing).0.as_deref(),
                want,
                "existing = {existing:?}"
            );
        }
    }

    #[test]
    fn a_moved_include_preserves_every_other_byte_and_terminates_the_line() {
        // The Include is the LAST line, unterminated, indented, CRLF tail
        // above it: the move keeps the tail byte-exact and adds only the
        // newline the moved line lacked.
        let existing = "Host a\r\n  User me\r\n\tInclude   config.d/proxenos";
        let got = repair_include(Some(existing)).0.unwrap();
        assert_eq!(
            got,
            "\tInclude   config.d/proxenos\nHost a\r\n  User me\r\n"
        );
        // Idempotent: the repaired text is already global.
        assert_eq!(repair_include(Some(&got)).0, None);
    }

    #[test]
    fn enable_does_not_globalize_a_buried_wildcard_include() {
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        let config = ssh.join("config");
        let original = "Host work\n  Include config.d/*\n";
        std::fs::write(&config, original).unwrap();

        let written = enable(&ssh, &exe(), &DaemonFlags::default(), false).unwrap();
        assert_eq!(written[1].outcome, Outcome::Wrote);
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            format!("{INCLUDE_LINE}\n{original}")
        );
    }

    #[test]
    fn enable_writes_then_reports_unchanged_and_refuses_a_drifted_include_without_force() {
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        let include = ssh.join("config.d").join("proxenos");
        let config = ssh.join("config");

        let first = enable(&ssh, &exe(), &DaemonFlags::default(), false).unwrap();
        assert_eq!(
            first,
            vec![
                Written {
                    path: include.clone(),
                    outcome: Outcome::Wrote
                },
                Written {
                    path: config.clone(),
                    outcome: Outcome::Wrote
                },
            ]
        );
        assert_eq!(
            std::fs::read_to_string(&include).unwrap(),
            render_include(&exe(), &DaemonFlags::default()).unwrap()
        );
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            "Include config.d/proxenos\n"
        );

        let second = enable(&ssh, &exe(), &DaemonFlags::default(), false).unwrap();
        assert!(
            second.iter().all(|w| w.outcome == Outcome::Unchanged),
            "{second:?}"
        );

        std::fs::write(&include, "# hand-edited\n").unwrap();
        let err = enable(&ssh, &exe(), &DaemonFlags::default(), false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("--force"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&include).unwrap(),
            "# hand-edited\n"
        );

        let forced = enable(&ssh, &exe(), &DaemonFlags::default(), true).unwrap();
        assert_eq!(forced[0].outcome, Outcome::Wrote);
        assert_eq!(forced[1].outcome, Outcome::Unchanged);
        assert_eq!(
            std::fs::read_to_string(&include).unwrap(),
            render_include(&exe(), &DaemonFlags::default()).unwrap()
        );
    }

    #[test]
    fn enable_moves_a_buried_include_and_leaves_the_rest_of_config_alone() {
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        let config = ssh.join("config");
        std::fs::write(&config, "Host *\n  User me\n  Include config.d/proxenos\n").unwrap();

        let written = enable(&ssh, &exe(), &DaemonFlags::default(), false).unwrap();
        assert_eq!(written[1].outcome, Outcome::MovedInclude);
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            "  Include config.d/proxenos\nHost *\n  User me\n"
        );
        // `--force` never applies to config: a second run with it is a
        // no-op on the now-global Include.
        let again = enable(&ssh, &exe(), &DaemonFlags::default(), true).unwrap();
        assert_eq!(again[1].outcome, Outcome::Unchanged);
    }

    #[cfg(unix)]
    #[test]
    fn enable_creates_owner_only_paths_and_preserves_an_existing_config_mode() {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;

        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        let written = enable(&ssh, &exe(), &DaemonFlags::default(), false).unwrap();
        assert_eq!(mode(&ssh), 0o700);
        assert_eq!(mode(&ssh.join("config.d")), 0o700);
        assert_eq!(mode(&written[0].path), 0o600);
        assert_eq!(mode(&written[1].path), 0o600, "a NEW config is owner-only");

        // An operator's 0644 config keeps its mode through the rewrite.
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        let config = ssh.join("config");
        std::fs::write(&config, "Host a\n").unwrap();
        std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o644)).unwrap();
        let written = enable(&ssh, &exe(), &DaemonFlags::default(), false).unwrap();
        assert_eq!(written[1].outcome, Outcome::Wrote);
        assert_eq!(mode(&config), 0o644);
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            "Include config.d/proxenos\nHost a\n"
        );
        // No tmp file survives.
        assert!(std::fs::read_dir(&ssh).unwrap().all(|e| {
            !e.unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".proxenos-tmp")
        }));
    }
}
