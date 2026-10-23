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
//! first `Host`/`Match` block of `config`, and before any top-level
//! directive (a top-level `IdentityAgent` would win first): that placement buys the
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
    /// the order the CLI documents them; empty when none was given. `windows`
    /// is the platform the hooks are written for ([`hook_pipe_value`] spells
    /// the `--pipe` value for it), a parameter so a table runs both on every
    /// lane.
    fn render(&self, windows: bool) -> Result<String> {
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
        let pipe = self
            .pipe
            .as_deref()
            .map(|pipe| hook_pipe_value(pipe, windows))
            .transpose()?;
        push("--state-dir", state_dir.as_deref())?;
        push("--socket", socket.as_deref())?;
        push("--pipe", pipe.as_deref())?;
        Ok(out)
    }
}

/// The `--pipe` value as the hooks carry it (gortyn/phase-8 code security
/// review, W38). On Windows: the pipe's fold-proof `//./pipe/<name>` spelling,
/// the one `IdentityAgent` uses ([`identity_agent_pipe_form`]). The pipe's own
/// `\\.\pipe\<name>` spelling does not survive KnownHostsCommand:
/// OpenSSH's `argv_split` folds `\\` to `\` (the M0 measurement, on the
/// same tokenizer), so `known-hosts` would open `\.\pipe\<name>`, a path on
/// the current drive. A value that is not a local pipe path, or names a pipe
/// Win32's open would rewrite, refuses: neither hook could reach the daemon
/// through it, and the client refuses it too ([`pipe_from_flag`]). Elsewhere
/// the value is written as given (`--pipe` is a Windows flag; [`quoted_arg`]
/// still judges it).
fn hook_pipe_value(pipe: &str, windows: bool) -> Result<String> {
    if !windows {
        return Ok(pipe.to_owned());
    }
    pipe_from_flag(pipe)
        .and_then(|local| identity_agent_pipe_form(Path::new(&local)))
        .with_context(|| {
            format!(
                "refusing to write an OpenSSH command for --pipe {pipe:?}: it must be a local \
                 pipe path (`\\\\.\\pipe\\<name>`) whose name Windows opens as written (no \
                 `/`, no trailing dot or space). The hooks spell it `//./pipe/<name>`, because \
                 OpenSSH's KnownHostsCommand parser folds `\\\\` to `\\`"
            )
        })
}

/// The local pipe path a `--pipe` value names (gortyn/phase-8 code security
/// review, W38): the value itself when it is a local pipe path
/// (`proxenos_ipc::is_local_pipe_path`), or the `\\.\pipe\<name>` a
/// `//./pipe/<name>` value spells — the form the hooks carry
/// ([`hook_pipe_value`]), which Win32 opens as the same pipe. `None` for
/// anything else: a drive path, a relative one, a remote pipe. The client's
/// ONE reading of `--pipe` (`resolve_pipe_name`), so no hook can open a file
/// as "the daemon". Pure, so its table runs on every lane.
///
/// The MAPPED name must also be one Win32 opens as written
/// (`proxenos_ipc::local_pipe_name_opened_as_written`, W2's predicate on
/// the upstream): the prefix test reads the text, the open reads it normalized,
/// and a `/` with its `.` / `..` segments climbs out of `pipe\` —
/// `//./pipe/../x` maps to `\\.\pipe\../x`, which passes the prefix test
/// and resolves outside it (`\\.\pipe\x/../../UNC/h/p/n` resolves to
/// `\\.\UNC\h\p\n`, a remote pipe: `GetFullPathNameW` on mjolnir,
/// 2026-10-16). Refused, never rewritten.
pub fn pipe_from_flag(value: &str) -> Option<String> {
    const SLASH_PREFIX: &str = "//./pipe/";
    let local = match value.get(..SLASH_PREFIX.len()) {
        Some(prefix) if prefix.eq_ignore_ascii_case(SLASH_PREFIX) => {
            format!(r"\\.\pipe\{}", &value[SLASH_PREFIX.len()..])
        }
        _ => value.to_owned(),
    };
    proxenos_ipc::local_pipe_name_opened_as_written(Path::new(&local))
        .is_some()
        .then_some(local)
}

/// A path-valued daemon flag, rendered as the hooks will read it. ssh spawns
/// ProxyCommand with the user's CURRENT DIRECTORY as cwd and does not expand
/// `~` inside the quotes, so a relative path — or a tilde the shell never got
/// to expand, as in `--state-dir '~/.proxenos/selfhost/state'` — produces an
/// include that works from one directory and refuses `unavailable` from every
/// other. On Unix, `client_exe` canonicalizes its discovered executable; flag
/// paths are instead required to be absolute, then preserved exactly for
/// stable reruns whether or not the target exists yet.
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
    embedded_hook(include).map(|(_, flags, _)| flags.trim().to_owned())
}

/// The `(exe, flags, form)` a generated include's ProxyCommand hook line
/// carries: `flags` EXACTLY as rendered — leading space included — so
/// [`unedited_generated_form`] can rebuild the text byte for byte, and the
/// [`IncludeForm`] whose hook argument the line ends with. Every form's is
/// read, whichever platform wrote it. The form read here describes the hook
/// LINE only: whether the whole file is that form, unedited, is the
/// rebuild's question, not this parse's.
fn embedded_hook(include: &str) -> Option<(String, String, IncludeForm)> {
    let line = include
        .lines()
        .find(|line| line.trim_start().starts_with("ProxyCommand \""))?;
    let open = line.find("ProxyCommand \"")? + "ProxyCommand \"".len();
    let close = open + line[open..].find('"')?;
    let tail = &line[close + 1..];
    IncludeForm::ALL.into_iter().find_map(|form| {
        let flags = tail.strip_suffix(form.host_arg())?.strip_suffix(" dial ")?;
        Some((line[open..close].to_owned(), flags.to_owned(), form))
    })
}

/// Does this file REPRODUCE from what we read out of it?
///
/// This is the whole recognition test, and it replaced four rounds of trying
/// to recognize every spelling OpenSSH accepts. Rebuild the include from the
/// exe, flags and door parsed out of it; if the bytes come back identical it
/// is one of ours, unedited, and the precise warnings are sound. If ANY part
/// was misread the rebuild differs, so a parse this tool cannot do can only
/// make it MORE cautious — never silent. A hand edit, a foreign file, or a
/// directive spelling this build does not know all land in the same arm.
///
/// The forms [`IncludeForm::recognized`] lists count as ours, and the answer
/// names which one reproduced: what this build writes on this platform, or a
/// stale form an earlier proxenos-ssh wrote — so a forced regenerate over a
/// stale include gets the precise warnings, not the neutral "did not write"
/// notice, and is told it was updated. `None` for anything else. `on_windows`
/// is passed IN, so a table renders both platforms' forms on every lane.
fn unedited_generated_form(existing: &str, on_windows: bool) -> Option<IncludeForm> {
    let (exe, flags, _) = embedded_hook(existing)?;
    let door = embedded_identity_agent(existing);
    IncludeForm::recognized(on_windows)
        .find(|&form| render_include_parts(&exe, &flags, door.as_deref(), form) == existing)
}

/// What a rewrite of a stale include says (after `warning: <path>`), naming
/// the risk the update closed — the stale form's own
/// [`IncludeForm::stale_reason`]. Said whenever the file reproduced under a
/// stale form: by a plain `enable` for exactly the parts it writes, and
/// beside the flag or door warning under `--force` for other ones. An
/// include older than 0.27.0 reproduces under no form this build knows, so
/// `--force` replaces it under the neutral notice instead.
fn upgraded_notice(reason: &str) -> String {
    format!(
        "was written by an earlier proxenos-ssh, in a form in which {reason}; it has been updated"
    )
}

/// The include `enable` writes, under `ssh_dir` — the ONE derivation `enable`
/// writes to and `dial` checks.
pub fn include_path(ssh_dir: &Path) -> PathBuf {
    ssh_dir.join("config.d").join("proxenos")
}

/// The one stderr line `dial` prints when the include at `path` carries a
/// ProxyCommand hook line in a form this build no longer writes, or `None`.
///
/// Judged from the hook LINE, not the whole file, so a hand-edited old
/// include still warns; a missing, unreadable or current include, or one
/// whose hook line this build cannot read, says nothing. Best effort by
/// design: nothing here can fail a dial. `dial` cannot know whether the
/// operator's ssh config still includes the file, so the line says "if".
///
/// The line names the exact command, with the daemon flags the hook line
/// carries and `--identity-agent` when the file has a live `IdentityAgent`
/// line (every platform since gortyn/8.3). It adds `--force` unless
/// a plain `enable` will update the file: the file must be, byte for byte,
/// what an earlier build wrote for those parts ([`unedited_generated_form`])
/// with the executable `current_exe` names. Under ssh that is the include's
/// own executable, so the check matters for a `dial` run by hand; the
/// command says a bare `proxenos-ssh`, whichever one PATH runs. A door that
/// moved away from `current_door` is [`moved_door_warning`]'s line; here it
/// only adds `--force`, since a plain `enable` cannot update to another door.
/// Where the plain update cannot apply after all, `enable`
/// refuses and names `--force` itself. A later template change gets this for
/// free by giving its old form a [`IncludeForm::stale_reason`]. The form is
/// read from the hook line, so a hand-edited stale include warns too — as long
/// as that form's hook argument differs from every form this build writes
/// (pinned in `each_quoting_form_renders_its_own_hook_argument_and_match_line`).
/// A stale form that shares one ([`IncludeForm::WindowsOldDoorNote`], whose
/// only difference is a comment) is found by reproducing the whole file, so
/// only an unedited one warns.
pub fn stale_include_warning(
    path: &Path,
    current_exe: Option<&Path>,
    current_door: Option<&Path>,
    on_windows: bool,
) -> Option<String> {
    let existing = std::fs::read_to_string(path).ok()?;
    let (exe, flags, hook_form) = embedded_hook(&existing)?;
    // A stale form whose hook argument is a current one's
    // ([`IncludeForm::WindowsOldDoorNote`]) is found by reproduction only.
    let form = if hook_form.stale_reason().is_some() {
        hook_form
    } else {
        unedited_generated_form(&existing, on_windows)
            .filter(|form| form.stale_reason().is_some())?
    };
    let door = embedded_identity_agent(&existing).is_some();
    let identity_agent = if door { " --identity-agent" } else { "" };
    let plain_update = unedited_generated_form(&existing, on_windows) == Some(form)
        && current_exe.and_then(Path::to_str) == Some(exe.as_str())
        && moved_door(&existing, current_door).is_none();
    let force = if plain_update { "" } else { " --force" };
    Some(format!(
        "proxenos-ssh: warning: {} (if your ssh config includes it) was written by an earlier \
         proxenos-ssh; re-run: proxenos-ssh{flags} enable{identity_agent}{force}",
        path.display()
    ))
}

/// The one stderr line `dial` prints when the include at `path` has a live
/// `IdentityAgent` line naming a door other than `current_door`, or `None`.
///
/// `current_door` is the door the daemon's CURRENT socket path derives
/// (`proxenos_ipc::agent_door_socket_path`, the derivation `enable` wrote the
/// line from); `None` where there is none to derive — no readable discovery
/// file (the dial then fails naming it), a socket path without a door sibling,
/// or Windows, which has no socket path and refuses `--identity-agent`. The
/// line is frozen at `enable` time while the hooks follow the socket path, so
/// a daemon started under another runtime directory leaves it naming nothing,
/// and ssh does NOT fall back to the operator's own agent (measured, gortyn/4.4
/// probe 2): every `.mesh` key vanishes without a word. Best effort, like
/// [`stale_include_warning`]: it reads the `HOME` include, which need not be
/// the one ssh read (`docs/future/0139`), and cannot see an earlier
/// `IdentityAgent` of the operator's that wins; a missing include, an
/// unreadable hook line or no live line says nothing. "Would now be at":
/// `current_door` is derived, never observed, and the door may not exist yet
/// (proxd opens it only while `ssh_agent_forward_seat` is set). Then the
/// command refuses naming that key, so the line also names the way out that
/// needs no door: `enable --force` without the flag drops the line. Both
/// clauses are unconditional, since checking the door's existence is the
/// `lstat` the warning leaves out. The command carries the hook line's own
/// daemon flags. Under ssh those are also the flags `dial` ran
/// with, so `current_door` is that daemon's; a `dial` run by HAND with other
/// flags compares against another daemon's door and can warn falsely — its
/// command, carrying the include's flags, then rewrites the same door.
pub fn moved_door_warning(path: &Path, current_door: Option<&Path>) -> Option<String> {
    let existing = std::fs::read_to_string(path).ok()?;
    let (_, flags, _) = embedded_hook(&existing)?;
    let (frozen, current) = moved_door(&existing, current_door)?;
    Some(format!(
        "proxenos-ssh: warning: {} (if your ssh config includes it) points IdentityAgent at \
         {frozen}, but proxd's host agent door would now be at {}: ssh offers `.mesh` hosts \
         no keys through the old path; re-run: proxenos-ssh{flags} enable --force \
         --identity-agent (or `enable --force` without the flag to drop the line)",
        path.display(),
        current.display()
    ))
}

/// The include's live door and `current_door`, when they differ. Compared as
/// paths, never resolved: `enable` writes the door un-canonicalized from the
/// discovery text (see [`absolute_flag_path`]), so one daemon gives one
/// spelling, and following a symlink is what the door standard refuses. Only
/// an absolute value is a door `enable` could have written; a hand-set
/// `none`, `SSH_AUTH_SOCK` or `~/…` is the operator's choice, and the warning's
/// command would overwrite it. Judged by the leading `/`, not
/// `Path::is_absolute`, so the table means the same on every lane.
fn moved_door<'a>(include: &str, current_door: Option<&'a Path>) -> Option<(String, &'a Path)> {
    let frozen = embedded_identity_agent(include).filter(|door| door.starts_with('/'))?;
    let current = current_door?;
    (Path::new(&frozen) != current).then_some((frozen, current))
}

/// The command that arms the host agent door — the daemon's own
/// `ARM_COMMAND`, which it prints when an unarmed door is asked. `enable`
/// cannot know the SEAT: it lives only in the daemon's launch defaults, which
/// R1 rules `enable` never reads, so the seat is a placeholder here.
const ARM_COMMAND: &str = "proxenos-test-client cap arm-agent-forward";

/// The host agent door `--identity-agent` will point OpenSSH at: the SIBLING
/// of the daemon's IPC socket (`proxenos_ipc::agent_door_socket_path`, the one
/// derivation the daemon binds by), which must EXIST as a socket.
///
/// `socket_path` is the path `enable` already resolves — `--socket`, else what
/// the daemon WROTE into `<state_dir>/socket-path`. Never re-derived from this
/// process's environment: the daemon's runtime directory is not the caller's
/// (a launchd job and a login shell see different `TMPDIR`s).
///
/// The check is an `lstat`, never a connect and never a read of the daemon's
/// config: by P4-48 the daemon opens that socket iff it RESOLVED the forward
/// key as set — flag, env or file — so it covers all three legs and fails
/// closed in the window that matters (key written, proxd not yet restarted),
/// where a config read would write exactly the dangling line this refusal
/// exists to prevent. `symlink_metadata`, so a symlink to a socket is judged
/// as the link it is.
///
/// "A socket is there" is NOT "the daemon put it there", so the check holds
/// the door to the standard the daemon BINDS it by (`host_door::verify_parent`
/// and `chmod_and_verify`): the socket is this user's at exactly 0600, inside a
/// real directory that is this user's with no group or other bits. Without
/// that, wherever the daemon's socket fell back to a world-writable directory
/// (`/tmp`, with neither XDG_RUNTIME_DIR nor TMPDIR set — the IPC listener
/// binds there unverified) ANOTHER local uid could plant the sibling socket,
/// and `enable` would point this user's ssh at that uid's agent: every
/// `.mesh` sign request, and the identity list, handed to someone else. The
/// DIRECTORY check is what closes it — no other uid can place anything in a
/// private directory of this user's — and, judged first, it is also what makes
/// the refusal name the real problem. The socket's own owner and mode check is
/// belt-and-braces behind it (and the mode half is what refuses a socket the
/// daemon has bound but not yet chmodded).
///
/// What it CANNOT see is a socket file a crashed daemon left behind: that is
/// documented, not detected — detecting it means connecting.
#[cfg(unix)]
pub fn identity_agent_door(socket_path: &Path) -> Result<PathBuf> {
    identity_agent_door_for(socket_path, rustix::process::geteuid().as_raw())
}

/// [`identity_agent_door`] with the user's uid as a PARAMETER, so a test can be
/// another uid without running as one (the daemon's `bind_door_socket` idiom).
#[cfg(unix)]
fn identity_agent_door_for(socket_path: &Path, uid: u32) -> Result<PathBuf> {
    use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _, PermissionsExt as _};

    let door = proxenos_ipc::agent_door_socket_path(socket_path).with_context(|| {
        format!(
            "the daemon's socket path {} does not end in a file name, so there is no host \
             agent door beside it",
            socket_path.display()
        )
    })?;
    let door_meta = std::fs::symlink_metadata(&door).ok();
    let Some(door_meta) = door_meta.filter(|meta| meta.file_type().is_socket()) else {
        bail!(
            "the host agent door's socket {} does not exist. proxd opens it only while \
             `ssh_agent_forward_seat` is set, so an `IdentityAgent` line written now would \
             point at nothing and HIDE your own agent's keys from every `.mesh` host. Set the \
             key, restart proxd, and re-run.",
            door.display()
        );
    };
    // The daemon's own standard for this path, judged from the outside.
    let runtime_dir = door.parent().context("the door path has no parent")?;
    let dir_meta = std::fs::symlink_metadata(runtime_dir)
        .with_context(|| format!("inspect {}", runtime_dir.display()))?;
    let dir_mode = dir_meta.permissions().mode() & 0o7777;
    if !is_private_dir_of(
        uid,
        dir_meta.file_type().is_symlink(),
        dir_meta.is_dir(),
        dir_meta.uid(),
        dir_mode,
    ) {
        bail!(
            "the directory holding the host agent door, {}, is not a private directory of \
             this user (it is {}, owned by uid {}, mode {dir_mode:o}). proxd refuses to open \
             the door there, so the socket at {} is NOT proxd's — in a directory other users \
             can write, anyone can place one. Refusing to point ssh at it. Run proxd with \
             XDG_RUNTIME_DIR (or TMPDIR) set to a directory of yours at mode 0700.",
            runtime_dir.display(),
            if dir_meta.file_type().is_symlink() {
                "a symlink"
            } else if dir_meta.is_dir() {
                "a directory"
            } else {
                "not a directory"
            },
            dir_meta.uid(),
            door.display()
        );
    }
    let door_mode = door_meta.permissions().mode() & 0o777;
    if !is_door_socket_of(uid, door_meta.uid(), door_mode) {
        bail!(
            "the socket at {} is owned by uid {} at mode {door_mode:o}; proxd's host agent \
             door is this user's (uid {uid}) at exactly 600. Refusing to point ssh at a \
             socket proxd did not open.",
            door.display(),
            door_meta.uid()
        );
    }
    Ok(door)
}

/// The door's DIRECTORY standard (the daemon's `verify_parent`): a real,
/// non-symlink directory owned by `uid` with no group or other bits. Pure, so
/// each arm has its own table row — a real foreign uid is not needed.
#[cfg(unix)]
fn is_private_dir_of(uid: u32, is_symlink: bool, is_dir: bool, owner: u32, mode: u32) -> bool {
    !is_symlink && is_dir && owner == uid && mode & 0o077 == 0
}

/// The door SOCKET's standard (the daemon's `chmod_and_verify`): owned by
/// `uid` at exactly 0600. Pure for the same reason: through the filesystem a
/// foreign-owned socket can only be reached behind a foreign directory, which
/// [`is_private_dir_of`] refuses first, so this arm is untestable end to end.
#[cfg(unix)]
fn is_door_socket_of(uid: u32, owner: u32, mode: u32) -> bool {
    owner == uid && mode == 0o600
}

/// The `IdentityAgent` value `enable` writes for the Windows host agent door
/// (gortyn/8.3, P8-20): the pipe as `//./pipe/<name>`.
///
/// MEASURED on mjolnir 2026-10-14 with OpenSSH_for_Windows_9.5p2 (the M8.3
/// transcript, M0): OpenSSH's config parser folds `\\` to `\` even inside
/// double quotes, so `IdentityAgent "\\.\pipe\<name>"` — the pipe's own
/// spelling — reaches `\.\pipe\<name>`, a path on the current drive, and the
/// agent connection fails (Win32 error 3); bare and single-quoted, the same.
/// Forward slashes have no escape meaning to that parser, and Win32 turns `/`
/// into `\` for every path not prefixed `\\?\`: `"//./pipe/<name>"` parsed
/// verbatim and listed the agent's key. (`"\\\\.\\pipe\\<name>"` worked too,
/// and reads badly in `ssh -G` and in the notice.)
///
/// `None` for a path that is not a local pipe, and for a name Win32's open
/// would rewrite (`proxenos_ipc::local_pipe_name_opened_as_written`): the existence
/// check reads the name as given, verbatim under `\\?\`, while OpenSSH opens
/// `//./pipe/<name>` through the rewrite, so for such a name the line could
/// reach a different pipe than the one checked. `enable` passes the twin
/// from `proxenos_ipc::agent_door_pipe_name`, which already refuses such a
/// name (D4); the check is repeated here so that no input, from any caller,
/// can break that agreement (gortyn/8.3 review, N3).
///
/// The hooks' `--pipe` value takes the same form, for the same fold
/// ([`hook_pipe_value`], review W38).
pub fn identity_agent_pipe_form(door: &Path) -> Option<String> {
    let name = proxenos_ipc::local_pipe_name_opened_as_written(door)?;
    Some(format!("//./pipe/{name}"))
}

/// The Windows host agent door `--identity-agent` will point OpenSSH at
/// (gortyn/8.3, P8-20): the `-agent` twin of the daemon's pipe, which must
/// EXIST — returned in the form `enable` writes ([`identity_agent_pipe_form`]).
///
/// `daemon_pipe` is the pipe `enable` already resolves (`--pipe`, else the
/// default), and the twin is `proxenos_ipc::agent_door_pipe_name`'s — the ONE
/// derivation the daemon binds by.
///
/// The check NEVER connects: opening a pipe takes one of its instances, and at
/// the door that would raise a request on the owner's behalf — the reason the
/// Unix check is an `lstat`. It lists the pipe namespace instead
/// (`proxenos_ipc::pipe_exists`), and so establishes "a pipe of that name
/// exists", NOT "proxd's door": with no handle there is no owner to read (the
/// gortyn/phase-8 PRD's Q-2, accepted). The compensators are the daemon's
/// first-instance bind and startup refusal, so another process can hold the
/// name while proxd is down. It can also take it while proxd runs: proxd's
/// pipe listener drops the instance in hand when it cannot stand the next one
/// up (a resource failure), which frees the name if no other connection is
/// open, and a name taken in that gap stays taken (`docs/future/0262`). A
/// holder sees this user's `.mesh` sign requests and holds none of the keys
/// behind them. Like the Unix check, it cannot see whether the door is ARMED.
#[cfg(windows)]
pub fn identity_agent_door_pipe(daemon_pipe: &Path) -> Result<PathBuf> {
    identity_agent_door_pipe_with(daemon_pipe, proxenos_ipc::pipe_exists)
}

/// `identity_agent_door_pipe` (Windows) with the existence check as a
/// PARAMETER, so a table runs every answer on every lane.
#[cfg_attr(not(windows), allow(dead_code))]
fn identity_agent_door_pipe_with(
    daemon_pipe: &Path,
    exists: impl FnOnce(&Path) -> std::io::Result<bool>,
) -> Result<PathBuf> {
    let door = proxenos_ipc::agent_door_pipe_name(daemon_pipe).with_context(|| {
        format!(
            "the daemon's pipe {} is not a local pipe name Windows opens as written (a `/`, \
             or a trailing dot or space, is rewritten), so there is no host agent door beside \
             it to point ssh at",
            daemon_pipe.display()
        )
    })?;
    match exists(&door) {
        Ok(true) => {}
        Ok(false) => bail!(
            "the host agent door's pipe {} does not exist. proxd opens it only while \
             `ssh_agent_forward_seat` is set, so an `IdentityAgent` line written now would \
             point at nothing and HIDE your own agent's keys from every `.mesh` host. Set the \
             key, restart proxd, and re-run.",
            door.display()
        ),
        Err(error) => bail!(
            "could not list the pipe namespace to check for the host agent door's pipe {}: \
             {error}. Refusing rather than writing a line that may point at nothing.",
            door.display()
        ),
    }
    let form = identity_agent_pipe_form(&door).context("the door's twin is a local pipe")?;
    Ok(PathBuf::from(form))
}

/// Recognize the directive in OpenSSH's keyword syntax, including an
/// operator's case, quoting or whitespace edit. Best effort by design: what
/// decides whether `enable` gives the PRECISE warnings is
/// [`unedited_generated_form`]'s byte comparison, not this; its other uses
/// only shape hedged advice (`replaced_notice`'s list of live lines, `dial`'s
/// suggested command via [`embedded_identity_agent`]).
fn identity_agent_value(line: &str) -> Option<&str> {
    let (keyword, value) = keyword_and_value(line)?;
    // An EMPTY value is not a live setting: MEASURED, ssh refuses the whole
    // file ("no argument after keyword \"identityagent\"").
    if value.is_empty() {
        return None;
    }
    keyword
        .eq_ignore_ascii_case("IdentityAgent")
        .then_some(value)
}

/// The door value a generated include's `IdentityAgent` line carries, best
/// effort — `None` for no recognizable live line.
///
/// Best effort is SAFE here because `enable` acts on it only behind
/// [`unedited_generated_form`], which rebuilds the file from this value and
/// compares bytes: a value read wrongly, or missed, fails that comparison and
/// the neutral notice fires instead. `dial`'s [`stale_include_warning`] also
/// reads it, to decide whether the suggested command carries
/// `--identity-agent` — a misread changes only the suggestion, and `enable`
/// then judges the file by the byte comparison.
fn embedded_identity_agent(include: &str) -> Option<String> {
    include.lines().map(str::trim).find_map(|line| {
        let value = identity_agent_value(line)?;
        Some(
            value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(value)
                .to_owned(),
        )
    })
}

/// What a forced regenerate does to the `IdentityAgent` line, as the warning
/// it must print — or `None` when nothing about it changes. BOTH directions
/// are named: comment→live replaces the operator's agent for `.mesh` hosts,
/// and live→comment is what the documented bare `enable --force` upgrade step
/// would otherwise do in silence. A moved door is the third: the hooks re-read
/// the daemon's socket path on every dial, but this value is frozen at
/// `enable` time. The same on every platform since gortyn/8.3 (P8-21): until
/// then Windows refused `--identity-agent`, and a Windows arm here never
/// advised it (gortyn/4.6 review F-42).
fn identity_agent_flip(before: Option<&str>, after: Option<&str>) -> Option<String> {
    match (before, after) {
        (None, Some(door)) => Some(format!(
            "now points OpenSSH at the Proxenos host agent door for hosts named `*.mesh` \
             (IdentityAgent {door:?}): your own ssh-agent no longer serves those hosts"
        )),
        (Some(was), None) => Some(format!(
            "regenerated WITHOUT --identity-agent: the IdentityAgent line ({was:?}) is gone \
             and your own ssh-agent serves `*.mesh` hosts again. Re-run with \
             --identity-agent if that was not intended"
        )),
        (Some(was), Some(door)) if was != door => Some(format!(
            "regenerated with a DIFFERENT host agent door: {was:?} -> {door:?}"
        )),
        _ => None,
    }
}

/// The notice for a forced regenerate over an include that does NOT
/// reproduce from its own contents: a hand edit, a foreign file, a spelling
/// this build cannot read — or an include a build older than 0.27.0 wrote,
/// whose template differs. Four review rounds found four directive forms OpenSSH
/// accepts and this tool did not, each one a live setting it would have
/// replaced in silence — so the notice does not depend on recognizing them. It
/// states what this call wrote and leaves the rest to `ssh -G`.
///
/// What it DID recognize it names, hedged: the live `IdentityAgent` lines, and
/// (gortyn/4.6 review F-41) the daemon flags an older build's hook line
/// carried — the documented upgrade step is a bare `enable --force`, and main's
/// include never reproduces under this template, so without this a dropped
/// `--state-dir` would go unnamed. The `--identity-agent` advice is every
/// platform's since gortyn/8.3 (F-42 dropped it on Windows, which then refused
/// the flag).
fn replaced_notice(existing: &str, wrote_flags: &str, wrote_door: Option<&str>) -> String {
    let wrote_line = match wrote_door {
        Some(door) => format!("IdentityAgent {door:?}"),
        None => "no IdentityAgent line".to_owned(),
    };
    let flags_were = match embedded_flags(existing) {
        Some(before) if before != wrote_flags => {
            format!(" Its hook line carried DIFFERENT daemon flags: {before:?}.")
        }
        Some(_) => " Its hook line carried the same daemon flags.".to_owned(),
        None => String::new(),
    };
    let seen: Vec<&str> = existing
        .lines()
        .map(str::trim)
        .filter(|line| identity_agent_value(line).is_some())
        .collect();
    let carried = match seen.as_slice() {
        [] => String::new(),
        lines => format!(
            " It carried, among anything this tool could not recognize: `{}`.",
            lines.join("`, `")
        ),
    };
    let rerun = "Re-run with the flags this seat needs, and with --identity-agent, if either \
                 was not intended";
    format!(
        "replaced content this tool did not write, or could not read back exactly. What \
         this call wrote: daemon flags {wrote_flags:?}, and {wrote_line}. The previous \
         contents were replaced, whatever they were.{flags_were}{carried} `ssh -G \
         <host>.mesh` shows what ssh uses now. {rerun}"
    )
}

/// The lines `enable --identity-agent` says on success, for stderr: two on
/// Unix, three on Windows. `windows` is the platform the line was written
/// for, a parameter so a table runs both on every lane.
///
/// On Windows the door is a pipe NAME (gortyn/phase-8 code security review):
/// once proxd stops serving it, another local account can hold that name and
/// would receive this user's `.mesh` agent requests (W37), and the check that
/// found it read the name only, never the owner (W32) — where Unix's door
/// sits in this user's private runtime directory and is checked for owner
/// and mode, so a stale line there points at nothing.
pub fn identity_agent_notice(door: &Path, windows: bool) -> String {
    let once_gone = if windows {
        "once the door is gone this line names a pipe ANOTHER local account can hold, which \
         would then receive your `.mesh` ssh clients' agent requests (the key list and each \
         sign request), and ssh does not fall back to your own agent."
    } else {
        "once the door is gone this line points at nothing, and ssh does not fall back to \
         your own agent."
    };
    let by_name = if windows {
        "\nenable: the door's pipe was found BY NAME only: its owner was not checked (Windows \
         lists a pipe without opening it), so a pipe another process holds under that name \
         passes this check too."
    } else {
        ""
    };
    format!(
        "enable: hosts named `*.mesh` now use the Proxenos host agent door {} instead of your \
         own ssh-agent (only the keys the key-holding seat's grant covers are offered). A short \
         alias still uses an `IdentityAgent` you set earlier — typically under `Host *` — unless \
         its own Host block carries this line above it. Re-run `enable --force \
         --identity-agent` if proxd's socket path or pipe name ever changes. To turn it off, \
         regenerate \
         WITHOUT the flag (`enable --force`) BEFORE unsetting the daemon's forward seat: \
         {once_gone}\n\
         enable: `enable` cannot verify the door is ARMED — arming is a separate capability \
         step. Arm it with: {ARM_COMMAND} <SEAT_UUID>   (the seat is the daemon's \
         `ssh_agent_forward_seat`; proxd logs this exact command when an unarmed door is \
         asked){by_name}",
        door.display()
    )
}

/// The golden include text for a client at `exe` reaching the daemon
/// `flags` name. `identity_agent` is the host agent door's socket when the
/// live `IdentityAgent` line was asked for, already proved to exist.
/// Test-only: `enable` validates ONCE and renders both forms it compares
/// against from the same [`IncludeParts`].
#[cfg(test)]
fn render_include(
    exe: &Path,
    flags: &DaemonFlags,
    identity_agent: Option<&Path>,
) -> Result<String> {
    Ok(IncludeParts::validate(exe, flags, identity_agent)?
        .render(IncludeForm::for_platform(cfg!(windows))))
}

/// The three values every render of the include takes, validated once: the
/// executable as the hooks name it, the daemon flags as rendered (leading
/// space included) and the door path, if any.
struct IncludeParts {
    exe: String,
    flags: String,
    door: Option<String>,
}

impl IncludeParts {
    fn validate(exe: &Path, flags: &DaemonFlags, identity_agent: Option<&Path>) -> Result<Self> {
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
        let flags = flags.render(cfg!(windows))?;
        // The door path sits inside double quotes like every other value here,
        // and `IdentityAgent` EXPANDS `%h`-style tokens, `${VAR}` and a leading
        // `~` (measured, OpenSSH 10.3) — so it takes the same two refusals the
        // flag paths take: absolute and tilde-free, then nothing quote-active.
        let door = identity_agent
            .map(|door| absolute_flag_path("--identity-agent", door))
            .transpose()?;
        if let Some(door) = door.as_deref() {
            quoted_arg("host agent door path", door)?;
        }
        Ok(IncludeParts {
            exe: exe.to_owned(),
            flags,
            door,
        })
    }

    fn render(&self, form: IncludeForm) -> String {
        render_include_parts(&self.exe, &self.flags, self.door.as_deref(), form)
    }
}

/// Which form an include is in: what this build writes on each platform, and
/// every form an earlier proxenos-ssh wrote that this build still RECOGNIZES.
/// The forms differ in how the hooks quote ssh's `%h` — and so which
/// hostnames the Match line must keep away from them — and in one header
/// paragraph. A later template change appends its old form as one more
/// variant, adds it to [`IncludeForm::ALL`], and the exhaustive matches —
/// [`IncludeForm::host_arg`], [`IncludeForm::stale_reason`] (the risk its
/// update closes) and `render_include_parts` — make it decide the rest; the
/// plain-`enable` update, the precise `--force` warnings and `dial`'s
/// stale-include warning then cover it for free, provided its hook argument
/// differs from every current form's (`dial` reads the form from the hook
/// line).
///
/// The trust boundary (operator ruling on PR #565): the Match line filters
/// the name ssh is GIVEN — the command line, or `-o HostName=`. MEASURED:
/// every client measured refuses `"`, `'` and a space in a command-line
/// hostname ("hostname contains invalid characters", rc 255: 8.9p1, 9.2p1,
/// 9.6p1, 10.0p2, 10.3p1 and Windows 9.5p2), and the `-o` parser strips
/// quotes (`-o 'HostName=x"|true|".mesh'` resolves to `x|true|.mesh`). That
/// is the CVE-2023-51385 check, upstream since 9.6p1; the Ubuntu 22.04
/// 8.9p1 and Debian 12 9.2p1 builds carry it as distro backports, and
/// vanilla 8.5–9.5 and Windows OpenSSH before 9.5 accept those characters on
/// the command line (on Unix the `!*'*` exclusion still holds there; on
/// Windows a command-line `"` can split `"%h"`, and `--` is the defence). A
/// HostName LINE in the operator's own ssh config is trusted like a
/// ProxyCommand they wrote: pass one matches a `.mesh` ALIAS by its name,
/// before a HostName declared below the Include is read, so that HostName
/// reaches `%h` unfiltered (the final pass, which hooks a short alias, does
/// see it). Nothing here claims more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IncludeForm {
    /// `-- '%h'`. OpenSSH runs ProxyCommand through `$SHELL -c`, and inside
    /// single quotes POSIX sh reads `$`, backticks, `"` and `\` literally;
    /// only `'` ends them, so the Match line excludes `'` (and keeps the
    /// `$`/backtick exclusions as defense in depth). KnownHostsCommand is
    /// split by OpenSSH's own `argv_split`, which strips the quotes, and
    /// expanded per argument afterwards: one literal argument either way.
    /// The `--` is [`IncludeForm::Windows`]'s, kept here too so no hostname
    /// is ever read as an option on either platform. proxenos-ssh's own
    /// host-argument check cannot help `dial` here: the shell runs first.
    /// It does NOT exclude `"`: MEASURED on OpenSSH 8.9p1, 9.2p1 and 9.6p1,
    /// the old Match parser truncates the pattern list at an escaped `\"`,
    /// so keeping that exclusion would silently drop the `'` one after it —
    /// the one that matters here.
    Unix,
    /// `-- "%h"`, the pre-fix Match line. Windows OpenSSH starts ProxyCommand
    /// directly, with no shell (MEASURED, 9.5p2: an injected `&` command did
    /// not run), and single quotes are not quotes to Windows argument
    /// parsing — they would reach proxenos-ssh literally. Its `"` exclusion
    /// is dead on that parser too, so a `"` HostName splits the argv, and
    /// clap reads a global flag AFTER the subcommand: MEASURED on Windows
    /// OpenSSH 9.5p2 with the 0.29.0 client, a HostName ending
    /// `.mesh" --state-dir=C:/probe-nx.mesh` had `dial "%h"` accept the
    /// appended flag (a `--pipe=` would redirect the dial). After `--`, a
    /// split HostName either becomes a second argument (a usage error, exit
    /// 2: measured) or — Windows argument parsing joins adjacent quoted runs,
    /// so paired quotes vanish — loses its quotes and stays one argument; it
    /// is never read as an option. A plain one dials as before (measured).
    Windows,
    /// What 0.27.0 through 0.29.0 wrote, on both platforms (the template is
    /// byte-stable from gortyn/4.4's e263b8cb to this fix): `"%h"` with no
    /// `--`, which a HostName holding `"` breaks out of — into the shell on
    /// Unix (OpenSSH 8.5–9.8), into extra arguments on Windows. STALE:
    /// recognized, never written — `enable` updates a file that is exactly
    /// this render of what it would write, [`unedited_generated_form`]
    /// rebuilds with it so a forced regenerate over one is told precisely
    /// what it changed, and `dial` warns while a hook line in this form is on
    /// disk. An include from 0.26.0 or earlier reproduces under no form here,
    /// but its hook line (` dial "%h"`) reads as this form, so `dial` warns
    /// about it too (with `--force`).
    Legacy,
    /// [`IncludeForm::Windows`] as this build's predecessors on the phase-8
    /// branch wrote it (through `e00a5240`): the same hooks and Match line,
    /// but the live `IdentityAgent` line's comment carried the Unix text — a
    /// stale line "points at nothing" — where a Windows door is a pipe NAME
    /// another local account can hold (gortyn/phase-8 review W37). STALE, and
    /// only on Windows, where it was written. It differs from
    /// [`IncludeForm::Windows`] only under a door: without one the two render
    /// the same bytes, and [`IncludeForm::ALL`] lists the current form first,
    /// so such a file reads as current. Its hook argument IS the current
    /// Windows one, so `dial` cannot read it from the hook line: it finds it
    /// by reproduction instead ([`stale_include_warning`]), so a hand-edited
    /// one draws no `dial` warning (the #667 round).
    WindowsOldDoorNote,
}

impl IncludeForm {
    /// Every form, in ONE place: the hook-line reader, recognition and the
    /// stale checks all iterate this. A new form goes here; the exhaustive
    /// matches below make it decide the rest.
    /// [`IncludeForm::Windows`] precedes [`IncludeForm::WindowsOldDoorNote`]:
    /// the hook-line reader and recognition take the first match.
    const ALL: [IncludeForm; 4] = [
        IncludeForm::Unix,
        IncludeForm::Windows,
        IncludeForm::Legacy,
        IncludeForm::WindowsOldDoorNote,
    ];

    /// The form this build writes. Pure, with `cfg!(windows)` passed IN at
    /// the call site, so a table renders both arms on every lane.
    fn for_platform(on_windows: bool) -> Self {
        if on_windows {
            IncludeForm::Windows
        } else {
            IncludeForm::Unix
        }
    }

    /// Every form this build recognizes as one a proxenos-ssh wrote on this
    /// platform: the form it writes, and each stale one written there.
    fn recognized(on_windows: bool) -> impl Iterator<Item = Self> {
        let current = Self::for_platform(on_windows);
        Self::ALL
            .into_iter()
            .filter(move |&form| form == current || form.stale_on(on_windows))
    }

    /// Whether this is a stale form an earlier proxenos-ssh wrote on this
    /// platform: [`IncludeForm::Legacy`] on both,
    /// [`IncludeForm::WindowsOldDoorNote`] on Windows only. Exhaustive, so a
    /// new form has to decide.
    fn stale_on(self, on_windows: bool) -> bool {
        match self {
            IncludeForm::Unix | IncludeForm::Windows => false,
            IncludeForm::Legacy => true,
            IncludeForm::WindowsOldDoorNote => on_windows,
        }
    }

    /// For a form this build recognizes but no longer writes, the risk its
    /// update closes, as `enable`'s notice names it; `None` for a form this
    /// build writes. Exhaustive, so a new form has to decide.
    fn stale_reason(self) -> Option<&'static str> {
        match self {
            IncludeForm::Unix | IncludeForm::Windows => None,
            IncludeForm::Legacy => Some(
                "a HostName holding `\"` could break out of the hooks' `\"%h\"` — into the \
                 shell on OpenSSH 8.5–9.8, or into extra arguments on Windows",
            ),
            IncludeForm::WindowsOldDoorNote => Some(
                "the `IdentityAgent` line's comment said a stale line points at nothing; on \
                 Windows it names a pipe ANOTHER local account can hold",
            ),
        }
    }

    /// The hooks' argument after `dial ` / `known-hosts ` — the ONE spelling
    /// both the renderer and the reader use.
    fn host_arg(self) -> &'static str {
        match self {
            IncludeForm::Unix => "-- '%h'",
            IncludeForm::Windows | IncludeForm::WindowsOldDoorNote => "-- \"%h\"",
            IncludeForm::Legacy => "\"%h\"",
        }
    }
}

/// The Match line's host patterns for the double-quoted forms. The `"`
/// exclusion is MEASURED honoured by OpenSSH 10.0p2 and 10.3p1 and ignored by
/// 8.9p1, 9.2p1, 9.6p1 and Windows 9.5p2 (see [`IncludeForm::Unix`]).
const DOUBLE_QUOTED_HOSTS: &str = r#"*.mesh,!*$*,!*`*,!*\"*"#;
/// The Match line's host patterns under `'%h'`: every byte but `'` is
/// literal inside single quotes.
const SINGLE_QUOTED_HOSTS: &str = "*.mesh,!*$*,!*`*,!*'*";

/// The header's quoting paragraph per form. [`IncludeForm::Legacy`]'s is FROZEN
/// byte for byte — it opens mid-line, after "takes this route." — because
/// recognizing an include 0.27.0–0.29.0 wrote means reproducing it.
const LEGACY_QUOTING_NOTE: &str = " OpenSSH runs
# ProxyCommand through `$SHELL -c` (KnownHostsCommand is exec'd directly,
# no shell), so the negative patterns exclude the characters that stay
# active inside ProxyCommand's double-quoted \"%h\" below.";
const UNIX_QUOTING_NOTE: &str = "
#
# Quoting: OpenSSH runs ProxyCommand through `$SHELL -c` and execs
# KnownHostsCommand directly, so both hooks take `%h` after `--`, in
# SINGLE quotes: the shell reads every byte in them literally but `'`.
# The Match patterns keep names holding `'` (and `$` or a backtick) away
# from the hooks. They guard the name ssh is GIVEN (every client measured
# also refuses `\"`, `'` or a space there: OpenSSH 9.6 or later, or a
# distro backport) -- not a HostName line in your own ssh config, which
# is trusted like a ProxyCommand you wrote: under a `.mesh` alias the
# first block matches the alias, so a HostName below reaches `%h`
# unfiltered. An include proxenos-ssh 0.27.0-0.29.0 wrote double-quoted
# `%h`, which a `\"` HostName broke out of on OpenSSH 8.5-9.8: `dial`
# warns about one and prints the `proxenos-ssh enable` command to run.";
const WINDOWS_QUOTING_NOTE: &str = "
#
# Quoting: Windows OpenSSH starts ProxyCommand directly, with no shell,
# so both hooks take `%h` after `--`, in double quotes (a single quote
# would reach proxenos-ssh literally). OpenSSH 8.5-9.8, Windows OpenSSH
# 9.5 included, ignores the `!*\\\"*` pattern below, so a `\"` in a HostName
# line -- or, on a client older than Windows OpenSSH 9.5, in a hostname
# given on the command line -- can split `\"%h\"`: a piece becomes a second
# argument (refused) or loses its quotes, and after `--` it is never read
# as an option such as `--pipe` (measured). A HostName line in your own
# ssh config is trusted like a ProxyCommand you wrote. An include
# proxenos-ssh 0.27.0-0.29.0 wrote had no `--`: `dial` warns about one
# and prints the `proxenos-ssh enable` command to run.";

/// The include's text from already-validated parts. Split out so
/// [`unedited_generated_form`] can rebuild a file from what it read and compare
/// bytes — the same renderer, never a second copy that could drift; the
/// [`IncludeForm`] arms differ only in the hook argument, the Match patterns and
/// one header paragraph.
fn render_include_parts(
    exe: &str,
    flags: &str,
    identity_agent: Option<&str>,
    form: IncludeForm,
) -> String {
    let (hosts, quoting_note) = match form {
        IncludeForm::Unix => (SINGLE_QUOTED_HOSTS, UNIX_QUOTING_NOTE),
        IncludeForm::Windows | IncludeForm::WindowsOldDoorNote => {
            (DOUBLE_QUOTED_HOSTS, WINDOWS_QUOTING_NOTE)
        }
        IncludeForm::Legacy => (DOUBLE_QUOTED_HOSTS, LEGACY_QUOTING_NOTE),
    };
    let host_arg = form.host_arg();
    let identity_agent_line = match identity_agent {
        Some(door) => format!("    IdentityAgent \"{door}\"\n"),
        None => String::new(),
    };
    // One body, rendered twice: the two blocks below must never drift
    // apart, or a direct target and an alias would get different policy.
    // The `IdentityAgent` line is LAST, so the four directives above it are
    // byte-unchanged in both variants. In the final block ALONE it would lose
    // a direct `<uuid>.mesh` target to any earlier `IdentityAgent` of the
    // operator's (measured) — both blocks, like everything else.
    let body = format!(
        "    ProxyCommand \"{exe}\"{flags} dial {host_arg}\n\
         \x20   KnownHostsCommand \"{exe}\"{flags} known-hosts {host_arg}\n\
         \x20   StrictHostKeyChecking yes\n\
         \x20   UpdateHostKeys no\n\
         {identity_agent_line}"
    );
    // The live line's stale consequence differs by platform (gortyn/phase-8
    // code security review, W37): Unix's door sits in a private directory, so
    // a stale line points at nothing; Windows' is a pipe NAME another local
    // account can hold. Only the Windows form says so — the Unix and Legacy
    // texts stay byte-identical, so `unedited_generated_form` still reads
    // every include they wrote as ours, and the Windows include written
    // before this text is `WindowsOldDoorNote`, the Unix text under the
    // Windows hooks, byte for byte.
    let stale_door = match form {
        IncludeForm::Windows => {
            "    # and do that BEFORE unsetting the daemon's forward seat: on Windows\n\
             \x20   # this line then names a pipe ANOTHER local account can hold, which\n\
             \x20   # would get your `.mesh` agent requests, and ssh does not fall back\n\
             \x20   # to your own agent.\n"
        }
        IncludeForm::Unix | IncludeForm::Legacy | IncludeForm::WindowsOldDoorNote => {
            "    # and do that BEFORE unsetting the daemon's forward seat, or this line\n\
             \x20   # points at nothing and hides your own agent's keys from `.mesh` hosts.\n"
        }
    };
    let identity_agent_comment = if identity_agent.is_some() {
        format!(
            "    # IdentityAgent above is LIVE (`enable --identity-agent`): for hosts named\n\
             \x20   # `*.mesh`, ssh asks the Proxenos host agent door instead of your own\n\
             \x20   # agent, and only the keys the key-holding seat's grant covers are\n\
             \x20   # offered. It loses to any IdentityAgent ssh obtained EARLIER: a short\n\
             \x20   # alias under a `Host *` IdentityAgent of yours keeps your agent unless\n\
             \x20   # the alias's own block carries this line above that `Host *`. The path\n\
             \x20   # is FIXED here, unlike the hooks above, which re-read the daemon's\n\
             \x20   # socket path on every dial: re-run `enable --force --identity-agent` if\n\
             \x20   # proxd's socket path changes. Regenerate WITHOUT the flag to remove it --\n\
             {stale_door}"
        )
    } else {
        "    # IdentityAgent: not set. `proxenos-ssh enable --identity-agent` writes a\n\
         \x20   # live line here pointing ssh at this seat's host agent door, which\n\
         \x20   # forwards signing to a key-holding seat under its grant. The door's\n\
         \x20   # socket exists only while proxd runs with `ssh_agent_forward_seat` set,\n\
         \x20   # and it serves only once ARMED; a live line REPLACES your own agent for\n\
         \x20   # hosts named `*.mesh`. Until then ssh's own agent applies.\n"
            .to_owned()
    };
    format!(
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
# in `.mesh`, a real DNS name included, takes this route.{quoting_note}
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
Match host "{hosts}"
{body}Match final host "{hosts}"
{body}{identity_agent_comment}    #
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
    )
}

/// The repaired `config` text (or `None` when already covered globally) and
/// whether an existing exact Proxenos line was moved. Absent → the one line;
/// no covering `Include` → prepend it; a covering line BURIED below any
/// directive other than an `Include` — a `Host`/`Match` block start, or a
/// top-level setting — moves only when it has one exact pattern. A glob or
/// mixed line stays where it is and gets a separate exact Include on top, so
/// no operator-owned pattern changes scope.
///
/// A top-level directive buries it too (gortyn/4.6 review F-40): ssh keeps
/// the FIRST value it obtains, so a top-level `IdentityAgent` above
/// `Include config.d/*` wins every `.mesh` host, and `enable --identity-agent`
/// would have printed a success that was false. Any non-`Include` directive
/// counts, not only the keywords this file sets today — a later template
/// line must not reopen the hole. A preceding `Include` of ANOTHER file is not
/// read (what it sets is outside this file's view).
fn repair_include(existing: Option<&str>) -> (Option<String>, bool) {
    let Some(text) = existing else {
        return (Some(format!("{INCLUDE_LINE}\n")), false);
    };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let include = lines.iter().position(|l| is_covering_include(l));
    let buried = |i: usize| {
        lines[..i].iter().any(|l| {
            matches!(keyword_and_value(l), Some((keyword, _))
                if !keyword.eq_ignore_ascii_case("Include"))
        })
    };
    match include {
        None => (Some(format!("{INCLUDE_LINE}\n{text}")), false),
        Some(i) if buried(i) && is_movable_include(lines[i]) => {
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
        Some(i) if buried(i) => (Some(format!("{INCLUDE_LINE}\n{text}")), false),
        Some(_) => (None, false),
    }
}

/// ssh_config's `keyword value` / `keyword=value` split; `None` for blank
/// and comment lines.
fn keyword_and_value(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let split_at = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let (keyword, rest) = line.split_at(split_at);
    // ssh accepts a QUOTED keyword: `"IdentityAgent" "/a/s.sock"` and
    // `"Host" p` are both live (MEASURED, OpenSSH_10.3p1, and the quoted
    // `Host` really does scope its block). Reading the quotes as part of the
    // keyword made both unrecognizable — a live directive this tool then
    // replaced in silence, and an Include under a quoted `Host` read as
    // global.
    let keyword = keyword
        .strip_prefix('"')
        .and_then(|k| k.strip_suffix('"'))
        .unwrap_or(keyword);
    // The separator is whitespace*, AT MOST ONE `=`, whitespace* — and a
    // second `=` belongs to the value. MEASURED on OpenSSH_10.3p1:
    // `IdentityAgent ==/v` and `IdentityAgent==/v` both resolve to `=/v`,
    // while `IdentityAgent   =   /v` resolves to `/v`. Consuming the RUN ate
    // that leading `=`, and a moved door whose old value carried one then
    // compared EQUAL to the new one and went unannounced — the same shape as
    // the trailing `=` below.
    let rest = match rest.strip_prefix('=') {
        // `split_at` landed on the `=`: our one separator is spent.
        Some(after) => after.trim_start(),
        None => {
            let rest = rest.trim_start();
            rest.strip_prefix('=').unwrap_or(rest).trim_start()
        }
    };
    // Then cut a trailing comment, and nothing else. MEASURED: a trailing `=`
    // belongs to the value (`/a/sock=` stays), and `#` opens a comment only
    // when whitespace precedes it AND it is outside quotes (`/a/sock#b` keeps
    // the hash, `/a/sock #b` does not, `"/a/so#ck"` keeps it).
    let mut quoted = false;
    let mut previous = ' ';
    let mut end = rest.len();
    for (at, character) in rest.char_indices() {
        match character {
            '"' => quoted = !quoted,
            '#' if !quoted && previous.is_whitespace() => {
                end = at;
                break;
            }
            _ => {}
        }
        previous = character;
    }
    Some((keyword, rest[..end].trim_end()))
}

/// Test-only since F-40: `repair_include` now treats ANY non-`Include`
/// directive as burying the Include, a block start included; this stays as
/// the pin that a quoted `"Host"` still reads as the keyword.
#[cfg(test)]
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
    identity_agent: Option<&Path>,
    force: bool,
) -> Result<Vec<Written>> {
    // Validate the hook commands BEFORE touching ~/.ssh. OpenSSH runs
    // ProxyCommand through the user's shell and exec's KnownHostsCommand
    // directly after `argv_split`; a path or flag value we cannot represent
    // literally in BOTH must fail without partial setup.
    let parts = IncludeParts::validate(exe, flags, identity_agent)?;
    let golden = parts.render(IncludeForm::for_platform(cfg!(windows)));
    let include_path = include_path(ssh_dir);
    let config_d = include_path
        .parent()
        .context("the include path has no parent")?
        .to_owned();
    let include_existing = read_optional(&include_path)?;
    // What a rewrite CHANGED, said only once it has: a refused or
    // failed `enable` must not tell the operator their `IdentityAgent` line is
    // gone when the file on disk still carries it.
    let mut changes: Vec<String> = Vec::new();
    // The one content change a plain `enable` makes: the include an earlier
    // proxenos-ssh wrote for EXACTLY this exe, these flags and this door, in a
    // stale form (rendered only once the golden comparison has missed).
    // Nothing the operator chose differs — the bytes say so — so the update
    // needs no `--force`, and re-running `enable` is the whole remedy. Any
    // other difference, a hand edit included, still refuses below.
    let stale_form = include_existing
        .as_deref()
        .filter(|existing| *existing != golden)
        .and_then(|existing| {
            IncludeForm::recognized(cfg!(windows))
                .find(|&form| form.stale_reason().is_some() && existing == parts.render(form))
        });
    let (include, write_include) = match (include_existing.as_deref(), stale_form) {
        (Some(existing), _) if existing == golden => (Outcome::Unchanged, false),
        (Some(_), Some(form)) => {
            if let Some(reason) = form.stale_reason() {
                changes.push(upgraded_notice(reason));
            }
            (Outcome::Wrote, true)
        }
        (Some(_), None) if !force => bail!(
            "{} exists with different content; re-run with --force to overwrite it",
            include_path.display()
        ),
        // A forced regenerate must SAY when it changes the daemon flags. The
        // documented upgrade step is a bare `enable --force`, and silently
        // dropping a `--state-dir` reintroduces exactly the failure C2 closed:
        // every later dial looks for proxd at the default state dir and
        // refuses `unavailable`. The header's "regenerate with the SAME flags"
        // is prose the operator has to have read; this is the mechanism.
        (Some(existing), None) => {
            let wrote_flags = parts.flags.trim();
            let wrote_door = parts.door.as_deref();
            if let Some(form) = unedited_generated_form(existing, cfg!(windows)) {
                // One of ours, rebuilt byte for byte from its own contents —
                // so every value below was read correctly and the precise
                // warnings mean what they say.
                if let Some(reason) = form.stale_reason() {
                    changes.push(upgraded_notice(reason));
                }
                if let Some(before) = embedded_flags(existing)
                    && before != wrote_flags
                {
                    changes.push(format!(
                        "regenerated with DIFFERENT daemon flags: {before:?} -> {wrote_flags:?}. \
                         The hooks reach the daemon these flags name; re-run with the flags \
                         this seat needs if that was not intended"
                    ));
                }
                if let Some(flip) =
                    identity_agent_flip(embedded_identity_agent(existing).as_deref(), wrote_door)
                {
                    changes.push(flip);
                }
            } else {
                changes.push(replaced_notice(existing, wrote_flags, wrote_door));
            }
            (Outcome::Wrote, true)
        }
        (None, _) => (Outcome::Wrote, true),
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
    // These changes belong to the include's completed rename. A later config
    // repair can fail while the include already affects the operator's ssh.
    for change in changes {
        eprintln!("warning: {} {change}.", include_path.display());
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

    /// `%h` as the hooks this platform's build writes it: after `--`, in
    /// single quotes under Unix's `$SHELL -c`, double for Windows' spawn.
    #[cfg(not(windows))]
    const HOST_ARG: &str = "-- '%h'";
    #[cfg(windows)]
    const HOST_ARG: &str = "-- \"%h\"";
    /// The Match line's host patterns this platform's build writes.
    #[cfg(not(windows))]
    const MATCH_HOSTS: &str = "\"*.mesh,!*$*,!*`*,!*'*\"";
    #[cfg(windows)]
    const MATCH_HOSTS: &str = "\"*.mesh,!*$*,!*`*,!*\\\"*\"";

    #[test]
    fn the_golden_include_names_the_two_hooks_with_the_quoted_absolute_exe() {
        let text = render_include(&exe(), &DaemonFlags::default(), None).unwrap();
        // The first-pass block precedes the final-pass block, and both
        // carry the SAME four directives: an operator's later `Host *`
        // must not win the transport for a direct target, and an alias
        // resolved on the final pass must get the same policy.
        let first = text
            .find(&format!("Match host {MATCH_HOSTS}\n"))
            .expect("the first-pass Match line");
        let last = text
            .find(&format!("Match final host {MATCH_HOSTS}\n"))
            .expect("the final-pass Match line");
        assert!(first < last, "the first-pass block comes first");
        for directive in [
            format!("    ProxyCommand \"{EXE}\" dial {HOST_ARG}\n"),
            format!("    KnownHostsCommand \"{EXE}\" known-hosts {HOST_ARG}\n"),
            "    StrictHostKeyChecking yes\n".to_owned(),
            "    UpdateHostKeys no\n".to_owned(),
        ] {
            assert_eq!(text.matches(&directive).count(), 2, "{directive:?}");
        }
        // The quoting rule, for this platform, in the header.
        let quoting = if cfg!(windows) {
            "# Quoting: Windows OpenSSH starts ProxyCommand directly, with no shell,"
        } else {
            "# Quoting: OpenSSH runs ProxyCommand through `$SHELL -c` and execs"
        };
        assert!(text.contains(quoting), "missing {quoting:?}");
        // The OpenSSH floor, the precedence costs, the host-key policy, the
        // reserved slot, the mux note, the glob caveat, the alias template
        // — each present, each as a comment.
        for needle in [
            "# Requires OpenSSH >= 8.5",
            "twice per ssh",
            "nothing beats `Host *` on a pass-1 name",
            "# Host keys: proxd is the authority",
            "# IdentityAgent: not set. `proxenos-ssh enable --identity-agent`",
            "serves only once ARMED",
            "REPLACES your own agent for\n    # hosts named `*.mesh`",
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

    /// Every [`IncludeForm`] arm on every lane: what each renders for the hook
    /// argument and the Match line, that the three differ ONLY there and in
    /// the header's quoting paragraph, and which arm each platform writes.
    /// The legacy arm's bytes are pinned against the frozen pre-fix include in
    /// `tests/cli.rs`; this table pins the arms against each other.
    #[test]
    fn each_quoting_form_renders_its_own_hook_argument_and_match_line() {
        assert_eq!(IncludeForm::for_platform(false), IncludeForm::Unix);
        assert_eq!(IncludeForm::for_platform(true), IncludeForm::Windows);
        // Each platform recognizes the form it writes and the stale ones
        // written there, its current form FIRST; only the forms no build
        // writes are stale, each naming the risk it closed.
        assert_eq!(
            IncludeForm::recognized(false).collect::<Vec<_>>(),
            [IncludeForm::Unix, IncludeForm::Legacy]
        );
        assert_eq!(
            IncludeForm::recognized(true).collect::<Vec<_>>(),
            [
                IncludeForm::Windows,
                IncludeForm::Legacy,
                IncludeForm::WindowsOldDoorNote
            ]
        );
        for form in IncludeForm::ALL {
            assert_eq!(
                form.stale_reason().is_some(),
                matches!(form, IncludeForm::Legacy | IncludeForm::WindowsOldDoorNote),
                "{form:?}"
            );
            assert_eq!(
                form.stale_reason().is_some(),
                form.stale_on(true),
                "{form:?}: every stale form was written on Windows"
            );
        }
        assert!(
            IncludeForm::Legacy
                .stale_reason()
                .is_some_and(|reason| reason.contains("could break out of")),
        );
        assert!(
            IncludeForm::WindowsOldDoorNote
                .stale_reason()
                .is_some_and(|reason| reason.contains("ANOTHER local account can hold")),
        );
        // (form, hook argument, Match patterns, a phrase of its paragraph)
        let rows = [
            (
                IncludeForm::Unix,
                "-- '%h'",
                "\"*.mesh,!*$*,!*`*,!*'*\"",
                "both hooks take `%h` after `--`, in\n# SINGLE quotes",
            ),
            (
                IncludeForm::Windows,
                "-- \"%h\"",
                "\"*.mesh,!*$*,!*`*,!*\\\"*\"",
                "ignores the `!*\\\"*` pattern below",
            ),
            (
                IncludeForm::Legacy,
                "\"%h\"",
                "\"*.mesh,!*$*,!*`*,!*\\\"*\"",
                "takes this route. OpenSSH runs\n# ProxyCommand through `$SHELL -c`",
            ),
            (
                IncludeForm::WindowsOldDoorNote,
                "-- \"%h\"",
                "\"*.mesh,!*$*,!*`*,!*\\\"*\"",
                "ignores the `!*\\\"*` pattern below",
            ),
        ];
        assert_eq!(rows.map(|row| row.0), IncludeForm::ALL, "one row per form");
        // `dial`'s stale-include warning reads the form from the hook line, so
        // no stale form may share its hook argument with a current one — but
        // the ONE listed here, which differs from the current Windows form
        // only in a comment, and which `dial` finds by reproduction instead
        // (`dial_warns_about_an_unedited_old_door_note_include`).
        let found_by_reproduction = [IncludeForm::WindowsOldDoorNote];
        for stale in IncludeForm::ALL
            .into_iter()
            .filter(|f| f.stale_reason().is_some() && !found_by_reproduction.contains(f))
        {
            for current in IncludeForm::ALL
                .into_iter()
                .filter(|f| f.stale_reason().is_none())
            {
                assert_ne!(
                    stale.host_arg(),
                    current.host_arg(),
                    "{stale:?} vs {current:?}"
                );
            }
        }
        let mut skeletons = Vec::new();
        for (form, arg, hosts, phrase) in rows {
            let text = render_include_parts(EXE, "", None, form);
            for line in [
                format!("Match host {hosts}\n"),
                format!("Match final host {hosts}\n"),
                format!("    ProxyCommand \"{EXE}\" dial {arg}\n"),
                format!("    KnownHostsCommand \"{EXE}\" known-hosts {arg}\n"),
            ] {
                let want = if line.starts_with("Match") { 1 } else { 2 };
                assert_eq!(text.matches(&line).count(), want, "{form:?}: {line:?}");
            }
            assert!(text.contains(phrase), "{form:?}: missing {phrase:?}");
            // `"` must not be excluded beside `'`: on OpenSSH 8.5-9.8 the
            // Match parser truncates at an escaped `\"`, which would silently
            // drop the `'` exclusion after it (measured).
            if form == IncludeForm::Unix {
                assert!(!text.contains("\\\"*"), "{form:?} excludes `\"`");
                assert!(!text.contains("\"%h\""), "{form:?} double-quotes %h");
            } else {
                assert!(!text.contains("'%h'"), "{form:?} single-quotes %h");
            }
            // `--` ends the options in both forms this build writes, and the
            // frozen legacy form never had it.
            assert_eq!(
                text.contains(" dial -- ") && text.contains(" known-hosts -- "),
                form != IncludeForm::Legacy,
                "{form:?}"
            );
            // Everything else is shared: blank out the three differences and
            // the texts must agree byte for byte.
            let (_, paragraph) = text
                .split_once("takes this route.")
                .and_then(|(head, rest)| Some((head, rest.split_once("\n#\n# Two blocks")?.0)))
                .expect("the quoting paragraph's bounds");
            skeletons.push(
                text.replace(paragraph, "<PARAGRAPH>")
                    .replace(hosts, "<HOSTS>")
                    .replace(arg, "<ARG>"),
            );
        }
        assert_eq!(skeletons[0], skeletons[1], "Unix vs Windows");
        assert_eq!(skeletons[1], skeletons[2], "Windows vs Legacy");
        // Doorless, the old door note IS the Windows form, byte for byte.
        assert_eq!(skeletons[1], skeletons[3], "Windows vs WindowsOldDoorNote");
    }

    /// The same golden text under `--identity-agent`. Unix-only because its door
    /// is a Unix socket path, which is not even ABSOLUTE on Windows, so the
    /// render refuses it there — correctly. The Windows door's measured form is
    /// `the_include_carries_the_windows_door_in_the_measured_form`'s.
    #[cfg(unix)]
    #[test]
    fn the_golden_include_under_identity_agent_gains_one_live_line_per_block() {
        let text = render_include(&exe(), &DaemonFlags::default(), None).unwrap();
        // Under `--identity-agent` the SAME text gains exactly one live
        // directive per block — a fifth, LAST, so the four above it are
        // byte-unchanged — and the comment says what is now true.
        let door = Path::new("/run/user/1000/proxenos-1000-agent.sock");
        let flagged = render_include(&exe(), &DaemonFlags::default(), Some(door)).unwrap();
        let directive = "    UpdateHostKeys no\n    IdentityAgent \"/run/user/1000/proxenos-1000-agent.sock\"\n";
        assert_eq!(flagged.matches(directive).count(), 2, "both blocks, last");
        for needle in [
            "# IdentityAgent above is LIVE (`enable --identity-agent`)",
            "loses to any IdentityAgent ssh obtained EARLIER",
            "re-run `enable --force --identity-agent` if\n    # proxd's socket path changes",
            "Regenerate WITHOUT the flag to remove it",
        ] {
            assert!(flagged.contains(needle), "missing {needle:?}");
        }
        assert!(!flagged.contains("# IdentityAgent: not set"));
        let live_flagged: Vec<&str> = flagged
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        assert_eq!(live_flagged.len(), 12, "{live_flagged:?}");
        // Nothing else moved: drop the two live lines and the variant comment
        // and the two texts agree up to that comment.
        let up_to_comment = |text: &str| {
            text.split("    # IdentityAgent").next().unwrap().replace(
                "    IdentityAgent \"/run/user/1000/proxenos-1000-agent.sock\"\n",
                "",
            )
        };
        assert_eq!(up_to_comment(&flagged), up_to_comment(&text));
    }

    /// gortyn/8.3 (P8-20): the Windows door is the daemon pipe's `-agent` twin,
    /// asked about by NAME (the listing the existence check is), and written in
    /// the measured form. Absent and an unlistable namespace both refuse —
    /// before anything is written — and a daemon name that is not a pipe never
    /// reaches the listing. The existence answer is injected, so every row runs
    /// on every lane.
    #[test]
    fn the_windows_door_is_the_pipes_twin_checked_by_name_and_written_measured() {
        let daemon = Path::new(r"\\.\pipe\proxenos");
        let mut asked = None;
        let door = identity_agent_door_pipe_with(daemon, |door| {
            asked = Some(door.to_path_buf());
            Ok(true)
        })
        .expect("a listed twin is the door");
        assert_eq!(
            asked.as_deref(),
            Some(Path::new(r"\\.\pipe\proxenos-agent"))
        );
        assert_eq!(
            door,
            Path::new("//./pipe/proxenos-agent"),
            "the measured form"
        );

        let absent = identity_agent_door_pipe_with(daemon, |_| Ok(false))
            .expect_err("an absent door refuses")
            .to_string();
        assert!(absent.contains("does not exist"), "{absent}");
        assert!(absent.contains(r"\\.\pipe\proxenos-agent"), "{absent}");
        let unlisted =
            identity_agent_door_pipe_with(daemon, |_| Err(std::io::Error::other("no listing")))
                .expect_err("an unlistable namespace refuses")
                .to_string();
        assert!(unlisted.contains("could not list"), "{unlisted}");
        let mut listed = false;
        identity_agent_door_pipe_with(Path::new("/run/user/501/proxenos.sock"), |_| {
            listed = true;
            Ok(true)
        })
        .expect_err("a daemon name that is not a pipe has no twin");
        assert!(!listed, "no twin, no listing");

        // A name Win32's open rewrites has no twin (review F2, moved to the
        // derivation at D4), so it refuses before anything is listed.
        for daemon in [
            r"\\?\pipe\a/../proxenos",
            r"\\.\pipe\x/proxenos",
            r"\\.\pipe\proxenos.",
        ] {
            let mut listed = false;
            let refused = identity_agent_door_pipe_with(Path::new(daemon), |_| {
                listed = true;
                Ok(true)
            })
            .expect_err("a rewritten name refuses")
            .to_string();
            assert!(refused.contains("opens as written"), "{daemon}: {refused}");
            assert!(!listed, "{daemon}: refused before any listing");
        }

        // The form, for both local prefixes and any case — and nothing else:
        // never a name the open's rewrite would change, under either prefix,
        // whoever the caller (review N3; these rows were F2's, dropped at D4).
        for (door, form) in [
            (r"\\.\pipe\proxenos-agent", Some("//./pipe/proxenos-agent")),
            (r"\\?\PIPE\Proxenos-Agent", Some("//./pipe/Proxenos-Agent")),
            (r"\\?\pipe\a/../proxenos-agent", None),
            (r"\\.\pipe\x/proxenos-agent", None),
            (r"\\?\pipe\proxenos-agent.", None),
            (r"\\.\pipe\proxenos-agent ", None),
            (r"\\?\pipe\..", None),
            (r"\\.\pipe\proxenos.agent", Some("//./pipe/proxenos.agent")),
            ("//./pipe/proxenos-agent", None),
            ("/run/user/501/proxenos-501-agent.sock", None),
        ] {
            assert_eq!(
                identity_agent_pipe_form(Path::new(door)).as_deref(),
                form,
                "{door}"
            );
        }
    }

    /// gortyn/8.3 (P8-20): the quoting forms gain the pipe door. The measured
    /// form rides the template's own `IdentityAgent "{door}"` line in BOTH
    /// blocks, reads back as itself, and the include reproduces from its own
    /// contents — so a plain re-run is a no-op and `--force` names a flip
    /// precisely. Rendered from parts, so it runs on every lane.
    #[test]
    fn the_include_carries_the_windows_door_in_the_measured_form() {
        let door = "//./pipe/proxenos-agent";
        for form in [IncludeForm::Windows, IncludeForm::Unix] {
            let text = render_include_parts("C:/px/proxenos-ssh.exe", "", Some(door), form);
            assert_eq!(
                text.matches(&format!("    IdentityAgent \"{door}\"\n"))
                    .count(),
                2,
                "{form:?}: one live line per block\n{text}"
            );
            assert_eq!(embedded_identity_agent(&text).as_deref(), Some(door));
            assert_eq!(
                unedited_generated_form(&text, form == IncludeForm::Windows),
                Some(form),
                "{form:?}: the include reproduces from its own contents"
            );
        }
    }

    /// On Windows the written value passes `enable`'s own validation: a
    /// device path is absolute there (`//./` is the `\\.\` prefix, slashes and
    /// all), and it carries nothing `quoted_arg` refuses.
    #[cfg(windows)]
    #[test]
    fn the_measured_pipe_form_passes_enables_validation_on_windows() {
        let parts = IncludeParts::validate(
            Path::new(r"C:\px\proxenos-ssh.exe"),
            &DaemonFlags::default(),
            Some(Path::new("//./pipe/proxenos-agent")),
        )
        .expect("the measured form is a valid door value");
        assert!(
            parts
                .render(IncludeForm::Windows)
                .contains("    IdentityAgent \"//./pipe/proxenos-agent\"\n")
        );
    }

    /// The door check: the IPC socket's SIBLING must exist AS A SOCKET, by
    /// `lstat`. A regular file, a directory, a symlink to a live socket and an
    /// absent path all refuse — and a socket path with no file name has no
    /// sibling at all.
    #[cfg(unix)]
    #[test]
    fn identity_agent_needs_the_doors_socket_beside_the_ipc_socket() {
        let dir = private_runtime_dir();
        let ipc = dir.path().join("proxenos-501.sock");
        let door = dir.path().join("proxenos-501-agent.sock");

        let absent = identity_agent_door(&ipc)
            .expect_err("no door yet")
            .to_string();
        assert!(absent.contains("does not exist"), "{absent}");
        assert!(absent.contains("HIDE your own agent's keys"), "{absent}");

        std::fs::write(&door, b"not a socket").unwrap();
        identity_agent_door(&ipc).expect_err("a regular file is not a door");
        std::fs::remove_file(&door).unwrap();

        std::fs::create_dir(&door).unwrap();
        identity_agent_door(&ipc).expect_err("a directory is not a door");
        std::fs::remove_dir(&door).unwrap();

        // A symlink to a LIVE socket: `metadata` would follow it and say
        // "socket"; `symlink_metadata` judges the link.
        let elsewhere = dir.path().join("elsewhere.sock");
        let live = std::os::unix::net::UnixListener::bind(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &door).unwrap();
        identity_agent_door(&ipc).expect_err("a symlink to a socket is not a door");
        std::fs::remove_file(&door).unwrap();
        drop(live);

        // The door itself. A leftover (bound, then dropped — std does not
        // unlink) passes too, and that is R1's documented limit: telling it
        // from a live door means connecting, which `enable` never does.
        bind_a_door(&door);
        assert_eq!(identity_agent_door(&ipc).unwrap(), door);

        // No file name ⇒ no sibling: a trailing `/` would otherwise name a
        // sibling of the DIRECTORY, outside it.
        for nameless in ["/", "/run/user/1000/", "/run/user/1000/."] {
            let refused = identity_agent_door(Path::new(nameless))
                .expect_err(nameless)
                .to_string();
            assert!(refused.contains("does not end in a file name"), "{refused}");
        }
    }

    /// A runtime directory as the daemon requires it: this user's, at 0700.
    /// (`tempfile` creates at the umask's mode, 0755, which now refuses.)
    #[cfg(unix)]
    fn private_runtime_dir() -> tempfile::TempDir {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }

    /// A socket file at `door` as proxd leaves one: bound, at exactly 0600.
    /// The listener is dropped — std does not unlink — so this is also the
    /// LEFTOVER shape, which an `lstat` cannot tell from a live door.
    #[cfg(unix)]
    fn bind_a_door(door: &Path) {
        use std::os::unix::fs::PermissionsExt as _;
        drop(std::os::unix::net::UnixListener::bind(door).unwrap());
        std::fs::set_permissions(door, std::fs::Permissions::from_mode(0o600)).unwrap();
    }

    /// "A socket is there" is not "proxd put it there". The door is held to the
    /// standard the daemon BINDS it by — this user's, exactly 0600, in a
    /// private directory of this user's — because where the daemon's socket
    /// fell back to a world-writable directory ANOTHER uid can plant the
    /// sibling, and `enable` would hand this user's `.mesh` agent traffic to it.
    #[cfg(unix)]
    #[test]
    fn identity_agent_refuses_a_door_proxd_did_not_open() {
        use std::os::unix::fs::PermissionsExt as _;
        let me = rustix::process::geteuid().as_raw();

        // The control: a private directory, this user's door at 0600.
        let dir = private_runtime_dir();
        let ipc = dir.path().join("proxenos-501.sock");
        let door = dir.path().join("proxenos-501-agent.sock");
        bind_a_door(&door);
        assert_eq!(identity_agent_door_for(&ipc, me).unwrap(), door);

        // ANOTHER user's socket — without being another user: the uid is a
        // parameter. (In a sticky `/tmp` nobody but its owner could remove it.)
        let foreign = identity_agent_door_for(&ipc, me.wrapping_add(1))
            .expect_err("a door owned by another uid")
            .to_string();
        assert!(foreign.contains("not a private directory of"), "{foreign}");

        // A WIDE directory refuses whoever owns the socket in it, and names
        // the remedy: this is the `/tmp` fallback's shape.
        for wide in [0o755, 0o770, 0o1777] {
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(wide)).unwrap();
            let refused = identity_agent_door_for(&ipc, me)
                .expect_err("a wide runtime directory")
                .to_string();
            assert!(
                refused.contains("anyone can place one") && refused.contains("XDG_RUNTIME_DIR"),
                "{wide:o}: {refused}"
            );
        }
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();

        // A socket at any mode but proxd's 0600 is not proxd's door: a fresh
        // bind sits at the umask's mode until the daemon's chmod.
        for mode in [0o755, 0o666, 0o700] {
            std::fs::set_permissions(&door, std::fs::Permissions::from_mode(mode)).unwrap();
            let refused = identity_agent_door_for(&ipc, me)
                .expect_err("a door at the wrong mode")
                .to_string();
            assert!(refused.contains("exactly 600"), "{mode:o}: {refused}");
        }

        // A symlinked runtime directory refuses too, even though the door's
        // own lstat resolves through it. (The socket's OWNER arm cannot be
        // reached here — a foreign uid fails the directory first — so it is
        // pinned on the pure predicates: `door_standard_predicates_table`.)
        std::fs::set_permissions(&door, std::fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(dir.path(), &link).unwrap();
        let via_link = identity_agent_door_for(&link.join("proxenos-501.sock"), me);
        // `link/` resolves for the door's own lstat, but the DIRECTORY named
        // is a symlink, which the daemon refuses to bind under.
        assert!(
            via_link
                .expect_err("a symlinked runtime directory")
                .to_string()
                .contains("a symlink")
        );
    }

    /// gortyn/4.6 review F-73, round 2: the tables below pin the predicates,
    /// but only the CALL decides what they are handed. The socket's owner
    /// arm cannot be reached through the real function without a second real
    /// uid (a foreign uid fails the directory first), so a call passing `uid`
    /// as the owner would stay green everywhere else — pin the calls' text.
    #[cfg(unix)]
    #[test]
    fn the_door_check_hands_the_predicates_the_lstat_facts() {
        let source = include_str!("enable.rs");
        let production = &source[..source
            .find(concat!("#[cfg(test)]\n", "mod tests {"))
            .expect("the test module moved")];
        let squashed: String = production
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .replace(",)", ")");
        for (predicate, call) in [
            (
                concat!("is_door_socket", "_of("),
                concat!("is_door_socket", "_of(uid,door_meta.uid(),door_mode)"),
            ),
            (
                concat!("is_private_dir", "_of("),
                concat!(
                    "is_private_dir",
                    "_of(uid,dir_meta.file_type().is_symlink(),dir_meta.is_dir(),dir_meta.uid(),dir_mode)"
                ),
            ),
        ] {
            let calls = squashed.matches(predicate).count() - 1; // minus the `fn`
            assert_eq!(calls, 1, "exactly one production call of {predicate}");
            assert!(
                squashed.contains(call),
                "the production call must hand {predicate} the lstat's OWNER (`*_meta.uid()`), \
                 never `uid` twice: expected `{call}`"
            );
        }
    }

    /// gortyn/4.6 review F-73: one row per arm of each half of the door
    /// standard, the socket's OWNER arm included — the one the filesystem test
    /// above cannot isolate.
    #[cfg(unix)]
    #[test]
    fn door_standard_predicates_table() {
        const ME: u32 = 501;
        // (label, is_symlink, is_dir, owner, mode, private)
        let dirs = [
            ("the control", false, true, ME, 0o700, true),
            ("a symlink", true, true, ME, 0o700, false),
            ("not a directory", false, false, ME, 0o700, false),
            ("another uid's", false, true, ME + 1, 0o700, false),
            ("group-readable", false, true, ME, 0o740, false),
            ("other-executable", false, true, ME, 0o701, false),
            ("sticky, world-writable", false, true, ME, 0o1777, false),
            ("setgid, private", false, true, ME, 0o2700, true),
        ];
        for (label, is_symlink, is_dir, owner, mode, private) in dirs {
            assert_eq!(
                is_private_dir_of(ME, is_symlink, is_dir, owner, mode),
                private,
                "directory: {label}"
            );
        }
        // (label, owner, mode, proxd's)
        let sockets = [
            ("the control", ME, 0o600, true),
            ("another uid's, at 0600", ME + 1, 0o600, false),
            ("root's, at 0600", 0, 0o600, false),
            ("the umask's mode", ME, 0o755, false),
            ("owner-only but executable", ME, 0o700, false),
            ("owner read-only", ME, 0o400, false),
        ];
        for (label, owner, mode, ours) in sockets {
            assert_eq!(is_door_socket_of(ME, owner, mode), ours, "socket: {label}");
        }
    }

    /// future/0129: the frozen door against the one the current socket path
    /// derives, compared as paths and never resolved. Every lane: the
    /// comparison is pure, though only Unix ever has a current door.
    #[test]
    fn moved_door_table() {
        const DOOR: &str = "/run/user/1000/proxenos-1000-agent.sock";
        let hook = "    ProxyCommand \"/x\" dial -- '%h'\n";
        let live = format!("{hook}    IdentityAgent \"{DOOR}\"\n");
        let commented = format!("{hook}    # IdentityAgent: not set.\n");
        let hand_set = |value: &str| format!("{hook}    IdentityAgent {value}\n");
        let none = hand_set("none");
        let env = hand_set("SSH_AUTH_SOCK");
        let tilde = hand_set("\"~/.ssh/agent.sock\"");
        // (label, include, current door, moved)
        let rows: [(&str, &str, Option<&str>, bool); 9] = [
            ("the same door", &live, Some(DOOR), false),
            (
                "another runtime dir",
                &live,
                Some("/tmp/proxenos-1000-agent.sock"),
                true,
            ),
            (
                "the same path, spelled with `//`",
                &live,
                Some("/run/user//1000/proxenos-1000-agent.sock"),
                false,
            ),
            // Lexical: a symlinked spelling (`/var` → `/private/var`) warns.
            (
                "a symlinked spelling",
                &live,
                Some("/private/run/user/1000/proxenos-1000-agent.sock"),
                true,
            ),
            ("no live line", &commented, Some("/tmp/a.sock"), false),
            ("no current door", &live, None, false),
            // The operator's own value, never one `enable` writes.
            ("a hand-set `none`", &none, Some(DOOR), false),
            ("a hand-set `SSH_AUTH_SOCK`", &env, Some(DOOR), false),
            ("a hand-set `~` path", &tilde, Some(DOOR), false),
        ];
        for (label, include, current, moved) in rows {
            assert_eq!(
                moved_door(include, current.map(Path::new)).is_some(),
                moved,
                "{label}"
            );
        }
    }

    /// The table's symlinked row names paths that do not exist, so a
    /// comparison that resolved them with a fallback would still pass it.
    /// Here both spellings reach ONE real file through a real symlink, and
    /// the comparison must still call it moved: it never follows a link.
    #[cfg(unix)]
    #[test]
    fn moved_door_never_follows_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        std::fs::create_dir(&real).unwrap();
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        std::fs::write(real.join("proxenos-1000-agent.sock"), "").unwrap();
        let frozen = alias.join("proxenos-1000-agent.sock");
        let current = real.join("proxenos-1000-agent.sock");
        assert_eq!(
            std::fs::canonicalize(&frozen).unwrap(),
            std::fs::canonicalize(&current).unwrap(),
            "the control: one file, two spellings"
        );
        let include = format!(
            "    ProxyCommand \"/x\" dial -- '%h'\n    IdentityAgent \"{}\"\n",
            frozen.display()
        );
        assert!(moved_door(&include, Some(&current)).is_some());
    }

    /// The stale line's `--force` follows the door: a plain `enable` cannot
    /// update to another door, so a moved one needs `--force`; the same door,
    /// or none to compare (Windows), keeps the plain update. Every lane, with
    /// the Unix arm passed in — the end-to-end twin is Unix-only.
    #[test]
    fn a_stale_include_asks_for_force_only_when_its_door_moved() {
        const DOOR: &str = "/run/user/1000/proxenos-1000-agent.sock";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("proxenos");
        std::fs::write(
            &path,
            render_include_parts(EXE, "", Some(DOOR), IncludeForm::Legacy),
        )
        .unwrap();
        // (label, current door, the command's tail)
        let rows: [(&str, Option<&str>, &str); 3] = [
            ("not moved", Some(DOOR), "enable --identity-agent"),
            (
                "moved",
                Some("/tmp/proxenos-1000-agent.sock"),
                "enable --identity-agent --force",
            ),
            ("no current door", None, "enable --identity-agent"),
        ];
        for (label, current, tail) in rows {
            let warning =
                stale_include_warning(&path, Some(Path::new(EXE)), current.map(Path::new), false)
                    .unwrap();
            assert!(warning.ends_with(tail), "{label}: {warning}");
        }
    }

    /// A forced regenerate's warnings are printed only once the file is
    /// WRITTEN, and an include this build cannot parse still has its live
    /// `IdentityAgent` line named when the regenerate drops it.
    #[test]
    fn a_refused_regenerate_says_nothing_and_an_unreadable_include_names_its_live_line() {
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        let include = ssh.join("config.d").join("proxenos");
        std::fs::create_dir_all(include.parent().unwrap()).unwrap();
        // A hand-edited hook line makes the include unreadable for its flags;
        // its live IdentityAgent line is still there.
        let hand_edited = "Match host \"*.mesh\"\n    ProxyCommand=/opt/x dial %h\n    IdentityAgent \"/run/user/1000/proxenos-1000-agent.sock\"\n";
        std::fs::write(&include, hand_edited).unwrap();
        // The pure half of what the writer would say. The flags are
        // unreadable, and — the part that decides whether the operator is
        // told — the file does not reproduce from its own contents, so a
        // forced regenerate owes the neutral notice rather than silence.
        assert_eq!(embedded_flags(hand_edited), None);
        assert_eq!(unedited_generated_form(hand_edited, cfg!(windows)), None);
        // Without --force nothing is written — and so nothing may be claimed.
        enable(&ssh, &exe(), &DaemonFlags::default(), None, false).expect_err("needs --force");
        assert_eq!(std::fs::read_to_string(&include).unwrap(), hand_edited);
    }

    /// `IdentityAgent` EXPANDS `%h`-style tokens, `${VAR}` and a leading `~`,
    /// and an unquoted space splits the line (all measured, OpenSSH 10.3). The
    /// pin is on the RENDER: the value's own predicates are pinned elsewhere,
    /// and what could go wrong here is a door path that skips them. Unix-only:
    /// the accepted rows are Unix socket paths, which Windows does not call
    /// absolute.
    #[cfg(unix)]
    #[test]
    fn an_identity_agent_path_openssh_would_expand_or_split_is_refused() {
        let render =
            |door: &str| render_include(&exe(), &DaemonFlags::default(), Some(Path::new(door)));
        for accepted in [
            "/run/user/1000/proxenos-1000-agent.sock",
            "/var/folders/pz/sd1r5zk92lx7wcg55pz8h__r0000gn/T/proxenos-501-agent.sock",
            // A space AND an apostrophe are literal inside double quotes.
            "/var/folders/o'brien dir/T/proxenos-501-agent.sock",
            "/tmp/a#b/proxenos-501-agent.sock",
        ] {
            let text = render(accepted).unwrap_or_else(|e| panic!("{accepted}: {e}"));
            assert_eq!(
                text.matches(&format!("    IdentityAgent \"{accepted}\"\n"))
                    .count(),
                2,
                "{accepted}"
            );
        }
        for (refused, needle) in [
            ("/tmp/%h/proxenos-501-agent.sock", "unsafe"),
            ("/tmp/100%/proxenos-501-agent.sock", "unsafe"),
            ("${HOME}/proxenos-501-agent.sock", "relative"),
            ("/tmp/${HOME}/proxenos-501-agent.sock", "unsafe"),
            ("/tmp/a\"b/proxenos-501-agent.sock", "unsafe"),
            // A newline INSIDE the stem survives the derivation verbatim, and
            // `<state_dir>/socket-path` is a file any same-uid process can
            // write: unrefused, this is a directive injected into ssh config.
            (
                "/tmp/a\n    ProxyCommand evil\n/proxenos-501-agent.sock",
                "unsafe",
            ),
            ("/tmp/a\rb/proxenos-501-agent.sock", "unsafe"),
            ("~/proxenos-501-agent.sock", "unexpanded tilde"),
            ("proxenos-501-agent.sock", "relative"),
        ] {
            let error = render(refused).expect_err(refused).to_string();
            assert!(error.contains(needle), "{refused:?}: {error}");
        }
        // `\` is argv_split's escape on Unix only; ssh eats it silently, so a
        // path carrying one would be CORRUPTED rather than refused.
        #[cfg(unix)]
        render("/tmp/a\\b/proxenos-501-agent.sock").expect_err("a Unix backslash");
    }

    /// A forced regenerate NAMES an `IdentityAgent` flip, in both directions
    /// and when the door moved — and says nothing when nothing changed.
    /// Unix-only, because it RENDERS a door path; the flip's own arms are pure
    /// and have an every-lane twin below.
    #[cfg(unix)]
    #[test]
    fn a_forced_regenerate_names_an_identity_agent_flip_in_both_directions() {
        let door = Path::new("/run/user/1000/proxenos-1000-agent.sock");
        let live = render_include(&exe(), &DaemonFlags::default(), Some(door)).unwrap();
        let comment = render_include(&exe(), &DaemonFlags::default(), None).unwrap();
        // Only a LIVE line counts: both variants' comments name the keyword.
        assert_eq!(
            embedded_identity_agent(&live),
            Some(door.to_str().unwrap().to_owned())
        );
        assert_eq!(embedded_identity_agent(&comment), None);
        // Both are ours, and both reproduce.
        assert_eq!(
            unedited_generated_form(&live, false),
            Some(IncludeForm::Unix)
        );
        assert_eq!(
            unedited_generated_form(&comment, false),
            Some(IncludeForm::Unix)
        );
        assert_eq!(
            unedited_generated_form("nothing like a hook line", false),
            None
        );

        let door = door.to_str().unwrap();
        let on = identity_agent_flip(None, Some(door)).expect("-> live");
        assert!(on.contains("no longer serves") && on.contains(door), "{on}");
        let off = identity_agent_flip(Some(door), None).expect("live -> comment");
        assert!(
            off.contains("WITHOUT --identity-agent") && off.contains(door),
            "{off}"
        );
        let moved = identity_agent_flip(Some(door), Some("/tmp/x-agent.sock")).expect("moved");
        assert!(
            moved.contains("DIFFERENT") && moved.contains("/tmp/x-agent.sock"),
            "{moved}"
        );
        // No cry-wolf.
        assert_eq!(identity_agent_flip(None, None), None);
        assert_eq!(identity_agent_flip(Some(door), Some(door)), None);

        // And the writer: switching variants is a content change to a managed
        // file, so it needs `--force` — in BOTH directions.
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        let include = ssh.join("config.d").join("proxenos");
        enable(&ssh, &exe(), &DaemonFlags::default(), None, false).unwrap();
        enable(
            &ssh,
            &exe(),
            &DaemonFlags::default(),
            Some(Path::new(door)),
            false,
        )
        .expect_err("comment -> live without --force");
        assert_eq!(std::fs::read_to_string(&include).unwrap(), comment);
        enable(
            &ssh,
            &exe(),
            &DaemonFlags::default(),
            Some(Path::new(door)),
            true,
        )
        .unwrap();
        assert_eq!(std::fs::read_to_string(&include).unwrap(), live);
        enable(&ssh, &exe(), &DaemonFlags::default(), None, false)
            .expect_err("live -> comment without --force");
        assert_eq!(std::fs::read_to_string(&include).unwrap(), live);
        enable(&ssh, &exe(), &DaemonFlags::default(), None, true).unwrap();
        assert_eq!(std::fs::read_to_string(&include).unwrap(), comment);
    }

    /// The flip's arms, with no path rendered — so they run on the Windows lane
    /// too, with a socket door and with the Windows door's measured form.
    #[test]
    fn the_identity_agent_flip_names_each_direction_and_never_cries_wolf() {
        for door in [
            "/run/user/1000/proxenos-1000-agent.sock",
            "//./pipe/proxenos-agent",
        ] {
            assert!(identity_agent_flip(None, Some(door)).is_some_and(|f| f.contains(door)));
            assert!(
                identity_agent_flip(Some(door), None)
                    .is_some_and(|f| f.contains("WITHOUT") && f.contains(door))
            );
            assert!(
                identity_agent_flip(Some(door), Some("/tmp/x-agent.sock"))
                    .is_some_and(|f| f.contains("DIFFERENT"))
            );
            assert_eq!(identity_agent_flip(None, None), None);
            assert_eq!(identity_agent_flip(Some(door), Some(door)), None);
            // gortyn/8.3 (P8-21): the live -> none flip advises re-running with
            // `--identity-agent` everywhere — Windows has the flag now (it
            // never advised it while Windows refused the flag, F-42).
            let off = identity_agent_flip(Some(door), None).unwrap();
            assert!(off.contains("Re-run with --identity-agent"), "{off}");
        }
        let door = "/run/user/1000/proxenos-1000-agent.sock";
        // Only a LIVE line counts.
        let hook = "    ProxyCommand \"/x\" dial \"%h\"\n";
        assert_eq!(
            embedded_identity_agent(&format!("{hook}    IdentityAgent \"{door}\"\n")),
            Some(door.to_owned())
        );
        assert_eq!(
            embedded_identity_agent(&format!("{hook}    # IdentityAgent: not set.\n")),
            None
        );
    }

    /// gortyn/4.6 review F-41: the neutral notice names the daemon flags a
    /// non-reproducing include's hook line carried (main's include never
    /// reproduces under this template, so a dropped `--state-dir` must be named
    /// here), and advises `--identity-agent` on every platform since
    /// gortyn/8.3 (F-42 kept it off Windows while Windows refused the flag).
    #[test]
    fn the_replaced_notice_names_the_old_flags_and_advises_the_door_flag() {
        let old =
            "    ProxyCommand \"/opt/px/proxenos-ssh\" --state-dir \"/srv/proxd\" dial \"%h\"\n";
        // (existing, wrote_flags, must contain, must not contain)
        type Row<'a> = (&'a str, &'a str, &'a [&'a str], &'a [&'a str]);
        let rows: [Row; 3] = [
            (
                old,
                "",
                &[
                    "DIFFERENT daemon flags: \"--state-dir \\\"/srv/proxd\\\"\"",
                    "--identity-agent",
                ],
                &[],
            ),
            (
                old,
                "--state-dir \"/srv/proxd\"",
                &["the same daemon flags"],
                &["DIFFERENT"],
            ),
            // A hook line this build cannot parse names no flags at all.
            (
                "Match host *.mesh\n    ProxyCommand custom %h\n",
                "",
                &["replaced content", "and with --identity-agent"],
                &["daemon flags: ", "same daemon flags"],
            ),
        ];
        for (existing, wrote_flags, want, never) in rows {
            let notice = replaced_notice(existing, wrote_flags, None);
            for needle in want {
                assert!(notice.contains(needle), "want {needle:?}: {notice}");
            }
            for needle in never {
                assert!(!notice.contains(needle), "never {needle:?}: {notice}");
            }
        }
    }

    /// The recognition test, which is what decides whether `enable` tells the
    /// operator anything: a file REPRODUCES from its own contents, or it does not.
    ///
    /// Four review rounds found four directive spellings OpenSSH accepts and
    /// this tool did not — a quoted keyword, a leading `=`, single quotes, an
    /// escaped space — each one a live setting a bare `--force` would have
    /// removed in silence. This replaces recognizing them: any of them makes
    /// the rebuild differ, so a parse this tool cannot do makes it MORE
    /// cautious, never silent.
    #[cfg(unix)]
    #[test]
    fn an_include_that_does_not_reproduce_from_its_own_contents_is_never_read_as_ours() {
        let door = Path::new("/run/user/1000/proxenos-1000-agent.sock");
        // Everything this renderer produces reproduces — including the paths
        // that cost the earlier rounds: an apostrophe, which `quoted_arg`
        // never refused.
        for path in [
            Some(door),
            None,
            Some(Path::new("/runtime/o'brien/proxenos-501-agent.sock")),
        ] {
            let golden = render_include(&exe(), &DaemonFlags::default(), path).unwrap();
            assert!(
                unedited_generated_form(&golden, false) == Some(IncludeForm::Unix),
                "this renderer's own output must reproduce: {path:?}"
            );
        }

        let golden = render_include(&exe(), &DaemonFlags::default(), Some(door)).unwrap();
        let ours = format!("    IdentityAgent \"{}\"\n", door.display());
        assert!(golden.contains(&ours));
        // Each edit is a form ssh reads as LIVE and this tool does not write.
        // MEASURED on OpenSSH_10.3p1: `ssh -G` resolves every one of them.
        for (case, replacement) in [
            (
                "a quoted keyword",
                "    \"IdentityAgent\" \"/other/agent.sock\"\n",
            ),
            ("single quotes", "    IdentityAgent '/other/agent.sock'\n"),
            (
                "an escaped space",
                "    IdentityAgent /other/ag\\ ent.sock\n",
            ),
            ("a leading `=`", "    IdentityAgent ==/other/agent.sock\n"),
            (
                "a lowercase keyword",
                "    identityagent /other/agent.sock\n",
            ),
            (
                "a second directive",
                "    IdentityAgent \"/a.sock\"\n    IdentityAgent \"/b.sock\"\n",
            ),
            (
                "an unrelated hand edit",
                "    IdentityAgent \"/run/user/1000/proxenos-1000-agent.sock\"\n    User someone\n",
            ),
        ] {
            let edited = golden.replacen(&ours, replacement, 1);
            assert_ne!(edited, golden, "{case}: the fixture must actually edit");
            assert!(
                unedited_generated_form(&edited, false).is_none(),
                "{case}: an edited include must never be read as ours"
            );
        }
        // And a file that is not ours at all.
        assert_eq!(
            unedited_generated_form("nothing like a hook line", false),
            None
        );
    }

    /// The include 0.27.0 through 0.29.0 wrote — `"%h"` with no `--`, under the
    /// `!*\"*` Match line, which a `"` HostName breaks out of — is still read
    /// as OURS on both platforms, door or not, so a forced regenerate over one
    /// written for OTHER parts takes the precise path (no "did not write"
    /// notice). One edited byte still is not ours, and each platform's current
    /// form is ours only where this build writes it. Every lane: the door is
    /// only rendered from parts, never validated.
    #[test]
    fn a_pre_fix_include_is_read_as_ours_on_both_platforms() {
        let flags = DaemonFlags {
            state_dir: Some(PathBuf::from(ABS_STATE)),
            ..DaemonFlags::default()
        };
        let rendered = flags.render(cfg!(windows)).unwrap();
        for door in [None, Some("/run/user/1000/proxenos-1000-agent.sock")] {
            let legacy = render_include_parts(EXE, &rendered, door, IncludeForm::Legacy);
            assert!(legacy.contains(" dial \"%h\"\n") && legacy.contains("!*\\\"*\"\n"));
            let edited = legacy.replacen("UpdateHostKeys no", "UpdateHostKeys  no", 1);
            assert_ne!(edited, legacy, "the fixture must actually edit");
            for on_windows in [false, true] {
                assert_eq!(
                    unedited_generated_form(&legacy, on_windows),
                    Some(IncludeForm::Legacy),
                    "door {door:?}, windows {on_windows}: the pre-fix include is ours"
                );
                assert_eq!(
                    unedited_generated_form(&edited, on_windows),
                    None,
                    "{door:?}"
                );
            }
        }
        let unix = render_include_parts(EXE, "", None, IncludeForm::Unix);
        let windows = render_include_parts(EXE, "", None, IncludeForm::Windows);
        assert_eq!(
            unedited_generated_form(&unix, false),
            Some(IncludeForm::Unix)
        );
        assert_eq!(unedited_generated_form(&unix, true), None);
        assert_eq!(
            unedited_generated_form(&windows, true),
            Some(IncludeForm::Windows)
        );
        assert_eq!(unedited_generated_form(&windows, false), None);
    }

    /// A plain `enable` upgrades a pre-fix include iff it is EXACTLY the legacy
    /// render of the exe, flags and door this call writes; every other
    /// difference still needs `--force` — other flags, dropped flags, a door
    /// this call does not write, a hand edit. The door rows render a Unix
    /// socket path, which only Unix calls absolute; the rest run everywhere.
    #[test]
    fn a_plain_enable_upgrades_only_the_exact_pre_fix_include_it_would_write() {
        let state = DaemonFlags {
            state_dir: Some(PathBuf::from(ABS_STATE)),
            ..DaemonFlags::default()
        };
        let socket = DaemonFlags {
            socket: Some(PathBuf::from(ABS_SOCKET)),
            ..DaemonFlags::default()
        };
        let none = DaemonFlags::default();
        // (row, the legacy file's flags + door, this call's flags + door,
        // upgraded without --force)
        type Row<'a> = (
            &'a str,
            &'a DaemonFlags,
            Option<&'a Path>,
            &'a DaemonFlags,
            Option<&'a Path>,
            bool,
        );
        let rows: Vec<Row> = vec![
            ("bare", &none, None, &none, None, true),
            ("--state-dir", &state, None, &state, None, true),
            ("different flags", &socket, None, &state, None, false),
            ("flags dropped", &state, None, &none, None, false),
        ];
        // Shadowed rather than pushed: a `let mut` only Unix mutates is an
        // unused-mut error on the Windows clippy lane.
        #[cfg(unix)]
        let rows = {
            let door = Some(Path::new("/run/user/1000/proxenos-1000-agent.sock"));
            let mut rows = rows;
            rows.push(("--identity-agent", &none, door, &none, door, true));
            rows.push(("a door this call drops", &none, door, &none, None, false));
            rows
        };
        for (row, file_flags, file_door, flags, door, upgraded) in rows {
            let dir = tempfile::tempdir().unwrap();
            let ssh = dir.path().join(".ssh");
            let include = ssh.join("config.d").join("proxenos");
            std::fs::create_dir_all(include.parent().unwrap()).unwrap();
            let legacy = IncludeParts::validate(&exe(), file_flags, file_door)
                .unwrap()
                .render(IncludeForm::Legacy);
            std::fs::write(&include, &legacy).unwrap();
            let result = enable(&ssh, &exe(), flags, door, false);
            if upgraded {
                let written = result.unwrap_or_else(|e| panic!("{row}: {e}"));
                assert_eq!(written[0].outcome, Outcome::Wrote, "{row}");
                assert_eq!(
                    std::fs::read_to_string(&include).unwrap(),
                    render_include(&exe(), flags, door).unwrap(),
                    "{row}: upgraded to the current golden"
                );
            } else {
                let err = result.expect_err(row).to_string();
                assert!(err.contains("--force"), "{row}: {err}");
                assert_eq!(std::fs::read_to_string(&include).unwrap(), legacy, "{row}");
            }
        }

        // A hand edit to the exact legacy render is not ours: refused.
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        let include = ssh.join("config.d").join("proxenos");
        std::fs::create_dir_all(include.parent().unwrap()).unwrap();
        let edited = IncludeParts::validate(&exe(), &state, None)
            .unwrap()
            .render(IncludeForm::Legacy)
            .replacen("UpdateHostKeys no", "UpdateHostKeys  no", 1);
        std::fs::write(&include, &edited).unwrap();
        let err = enable(&ssh, &exe(), &state, None, false)
            .expect_err("a hand-edited pre-fix include")
            .to_string();
        assert!(err.contains("--force"), "{err}");
        assert_eq!(std::fs::read_to_string(&include).unwrap(), edited);
    }

    /// The arm command `enable` prints is the daemon's, byte for byte: the
    /// daemon's const is read from ITS source, so a rename there reds here.
    #[test]
    fn the_arm_command_enable_prints_is_the_daemons() {
        let host_door =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../proxenos-daemon/src/agent/host_door.rs");
        let source = std::fs::read_to_string(&host_door)
            .unwrap_or_else(|e| panic!("read {}: {e}", host_door.display()));
        assert!(
            source.contains(&format!("const ARM_COMMAND: &str = \"{ARM_COMMAND}\";")),
            "the daemon's ARM_COMMAND is no longer {ARM_COMMAND:?}"
        );
        let notice =
            identity_agent_notice(Path::new("/run/user/1000/proxenos-1000-agent.sock"), false);
        assert!(
            notice.contains(&format!("{ARM_COMMAND} <SEAT_UUID>")),
            "{notice}"
        );
        assert!(
            notice.contains("cannot verify the door is ARMED"),
            "{notice}"
        );
        assert!(notice.contains("hosts named `*.mesh`"), "{notice}");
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
        let text = render_include(&exe(), &flags, None).unwrap();
        for hook in ["dial", "known-hosts"] {
            let line = format!("\"{EXE}\" --state-dir \"{state}\" {hook} {HOST_ARG}\n");
            assert_eq!(text.matches(&line).count(), 2, "{line:?} in {text}");
        }
        // `--pipe` is a pipe path on Windows, where the hooks spell it
        // `//./pipe/<name>` (review W38; `the_hooks_carry_the_pipe_fold_proof`).
        #[cfg(not(windows))]
        let (pipe, written) = ("proxenos-dev", "proxenos-dev");
        #[cfg(windows)]
        let (pipe, written) = (r"\\.\pipe\proxenos-dev", "//./pipe/proxenos-dev");
        let flags = DaemonFlags {
            state_dir: None,
            socket: Some(PathBuf::from(ABS_SOCKET)),
            pipe: Some(pipe.to_owned()),
        };
        let text = render_include(&exe(), &flags, None).unwrap();
        let line =
            format!("\"{EXE}\" --socket \"{ABS_SOCKET}\" --pipe \"{written}\" dial {HOST_ARG}\n");
        assert_eq!(text.matches(&line).count(), 2, "{text}");
        // No flags: the hook lines are exactly the pre-2.4 shape.
        let bare = render_include(&exe(), &DaemonFlags::default(), None).unwrap();
        assert_eq!(
            bare.matches(&format!("\"{EXE}\" dial {HOST_ARG}\n"))
                .count(),
            2,
            "{bare}"
        );
        let bad = DaemonFlags {
            state_dir: Some(PathBuf::from(format!("{ABS_STATE}quo\"te"))),
            ..DaemonFlags::default()
        };
        let err = render_include(&exe(), &bad, None).unwrap_err().to_string();
        assert!(err.contains("unsafe --state-dir"), "{err}");
    }

    /// gortyn/phase-8 code security review, W38: on Windows the hooks carry
    /// `--pipe` as `//./pipe/<name>` — the `IdentityAgent` form — never the
    /// pipe's own `\\.\pipe\<name>`, which KnownHostsCommand's `argv_split`
    /// folds to the drive path `\.\pipe\<name>`. Every spelling of a local
    /// pipe renders the same; anything else refuses before anything is
    /// written. Elsewhere the value is written as given. Every lane: the
    /// platform is a parameter.
    #[test]
    fn the_hooks_carry_the_pipe_fold_proof() {
        for given in [
            r"\\.\pipe\proxenos-dev",
            r"\\?\pipe\proxenos-dev",
            r"\\.\PIPE\proxenos-dev",
            "//./pipe/proxenos-dev",
            "//./PIPE/proxenos-dev",
        ] {
            let flags = DaemonFlags {
                pipe: Some(given.to_owned()),
                ..DaemonFlags::default()
            };
            let rendered = flags.render(true).unwrap();
            assert_eq!(rendered, " --pipe \"//./pipe/proxenos-dev\"", "{given}");
            let text = render_include_parts(EXE, &rendered, None, IncludeForm::Windows);
            for hook in ["dial", "known-hosts"] {
                let line = format!("\"{EXE}\" --pipe \"//./pipe/proxenos-dev\" {hook} -- \"%h\"\n");
                assert_eq!(
                    text.matches(&line).count(),
                    2,
                    "{given}: {line:?} in {text}"
                );
            }
            assert!(
                !text.contains(r"\pipe\"),
                "{given}: no backslash pipe spelling: {text}"
            );
        }
        for refused in [
            "proxenos-dev",
            r"C:\pipe\proxenos-dev",
            r"\.\pipe\proxenos-dev",
            r"\\server\pipe\proxenos-dev",
            r"\\.\pipe\proxenos-dev.",
            r"\\.\pipe\proxenos-dev ",
            r"\\.\pipe\a/b",
            "//./pipe/a/b",
            r"//./pipe/a\b",
            "//./pipe/",
            r"\\.\pipe\",
            "//?/pipe/proxenos-dev",
        ] {
            let flags = DaemonFlags {
                pipe: Some(refused.to_owned()),
                ..DaemonFlags::default()
            };
            let err = flags.render(true).unwrap_err().to_string();
            assert!(err.contains("--pipe"), "{refused}: {err}");
            assert!(err.contains("//./pipe/<name>"), "{refused}: {err}");
        }
        let flags = DaemonFlags {
            pipe: Some("proxenos-dev".to_owned()),
            ..DaemonFlags::default()
        };
        assert_eq!(
            flags.render(false).unwrap(),
            " --pipe \"proxenos-dev\"",
            "off Windows the value is written as given"
        );
    }

    /// W38's client half: `--pipe` as the hooks carry it maps back to the
    /// pipe, a local pipe path passes as given, and anything else — the drive
    /// path the fold leaves, a file, a remote pipe, a name Win32's open
    /// rewrites (`/` with `.` / `..`, a trailing dot or space) — is refused,
    /// so no hook can open a file, or a pipe outside `pipe\`, as the daemon.
    /// Every lane: pure string work.
    #[test]
    fn pipe_from_flag_maps_the_hook_form_and_refuses_the_rest() {
        for (given, local) in [
            ("//./pipe/proxenos", r"\\.\pipe\proxenos"),
            ("//./PIPE/proxenos-dev", r"\\.\pipe\proxenos-dev"),
            (
                "//./pipe/proxenos-dev-agent",
                r"\\.\pipe\proxenos-dev-agent",
            ),
            ("//./pipe/proxenos-e2e-7", r"\\.\pipe\proxenos-e2e-7"),
            ("//./pipe/pro.xenos", r"\\.\pipe\pro.xenos"),
            (r"\\.\pipe\proxenos", r"\\.\pipe\proxenos"),
            (r"\\.\pipe\proxenos-agent", r"\\.\pipe\proxenos-agent"),
            (
                r"\\.\pipe\proxenos-hcs-helper",
                r"\\.\pipe\proxenos-hcs-helper",
            ),
            (
                r"\\.\pipe\proxenos-test-owner-w1-4242-1760000000",
                r"\\.\pipe\proxenos-test-owner-w1-4242-1760000000",
            ),
            (r"\\?\pipe\proxenos", r"\\?\pipe\proxenos"),
            (r"\\?\pipe\proxenos-agent", r"\\?\pipe\proxenos-agent"),
            (r"\\.\PIPE\proxenos", r"\\.\PIPE\proxenos"),
        ] {
            assert_eq!(pipe_from_flag(given).as_deref(), Some(local), "{given}");
        }
        // The MAPPED name passes the prefix test alone, so each row is refused
        // by `pipe_name_opens_as_written` and by nothing else: Win32 resolves
        // a `/` with its `.` / `..` segments, and drops a trailing dot or
        // space, so the name opened is not the name checked.
        for (given, mapped) in [
            ("//./pipe/../x", r"\\.\pipe\../x"),
            ("//./PIPE/../x", r"\\.\pipe\../x"),
            ("//./pipe/x/../y", r"\\.\pipe\x/../y"),
            ("//./pipe/./x", r"\\.\pipe\./x"),
            ("//./pipe/x/..", r"\\.\pipe\x/.."),
            ("//./pipe/x/y", r"\\.\pipe\x/y"),
            ("//./pipe/x/../../UNC/h/p/n", r"\\.\pipe\x/../../UNC/h/p/n"),
            ("//./pipe/x.", r"\\.\pipe\x."),
            ("//./pipe/x ", r"\\.\pipe\x "),
            (r"\\.\pipe\x/..", r"\\.\pipe\x/.."),
            (r"\\.\pipe\x/y", r"\\.\pipe\x/y"),
            (r"\\.\pipe\../x", r"\\.\pipe\../x"),
            (r"\\?\pipe\a/../x", r"\\?\pipe\a/../x"),
            (r"\\.\pipe\proxenos.", r"\\.\pipe\proxenos."),
            (r"\\.\pipe\proxenos ", r"\\.\pipe\proxenos "),
        ] {
            assert!(
                proxenos_ipc::is_local_pipe_path(Path::new(mapped)),
                "{given}: the prefix test alone admits {mapped:?}"
            );
            assert_eq!(pipe_from_flag(given), None, "{given}");
        }
        // Mixed slashes the mapping does not take (`//./pipe/` exactly, any
        // case) and the prefix test refuses as written: pinned here so the
        // spellings stay refused, though not by the predicate above.
        for given in [
            "//?/pipe/x",
            r"//./pipe\x",
            r"\\./pipe/x",
            r"//.\pipe/x",
            r"\\.\pipe/x/..",
        ] {
            assert!(
                !proxenos_ipc::is_local_pipe_path(Path::new(given)),
                "{given}: the prefix test refuses it as written"
            );
            assert_eq!(pipe_from_flag(given), None, "{given}");
        }
        for refused in [
            r"\.\pipe\proxenos",
            r"C:\pipe\proxenos",
            "proxenos",
            r"pipe\proxenos",
            r"\\server\pipe\proxenos",
            "//server/pipe/proxenos",
            "//?/pipe/proxenos",
            "//./pipe/",
            r"//./pipe/a\b",
            "",
        ] {
            assert_eq!(pipe_from_flag(refused), None, "{refused}");
        }
    }

    /// W38's call sites in `main.rs`, which the table above cannot see: BOTH
    /// doors that open the daemon's pipe — `connector` and `enable
    /// --identity-agent`'s door check — read `--pipe` through
    /// `resolve_pipe_name`, whose flag arm is `pipe_from_flag` with its `None`
    /// a refusal (never a fallback to the raw value), and `main.rs` reads
    /// `args.pipe` nowhere else but the hook writer's pass-through. The doors
    /// are `cfg(windows)`, so a scrape is their only every-lane pin. Comment
    /// lines dropped, CRLF normalized (a Windows checkout).
    #[test]
    fn both_doors_read_the_pipe_flag_through_pipe_from_flag() {
        let code: String = include_str!("main.rs")
            .replace("\r\n", "\n")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .map(|line| format!("{line}\n"))
            .collect();
        let resolve = code
            .split_once("fn resolve_pipe_name(args: &cli::Args) -> anyhow::Result<String> {\n")
            .expect("main.rs has no `resolve_pipe_name`")
            .1
            .split_once("\n}\n")
            .expect("`resolve_pipe_name` is unclosed")
            .0;
        assert!(
            resolve.contains("Some(value) => enable::pipe_from_flag(value).with_context("),
            "the flag arm is pipe_from_flag, refused on None: {resolve}"
        );
        assert!(
            !resolve.contains("unwrap_or"),
            "no fallback to the raw value: {resolve}"
        );
        assert!(
            code.contains(
                "enable::identity_agent_door_pipe(std::path::Path::new(&resolve_pipe_name(args)?))"
            ),
            "the identity-agent door reads the resolved pipe"
        );
        assert_eq!(
            code.matches("let pipe_name = resolve_pipe_name(args)?;")
                .count(),
            1,
            "the connector reads the resolved pipe"
        );
        assert_eq!(
            code.matches("connect_pipe(").count(),
            code.matches("connect_pipe(&pipe_name)").count(),
            "every dial is of the resolved pipe"
        );
        assert_eq!(
            code.matches("args.pipe").count(),
            2,
            "`args.pipe` is read by resolve_pipe_name and the hook writer only"
        );
    }

    /// gortyn/phase-8 code security review, W37 + W32: the Windows success
    /// notice says a stale line names a pipe ANOTHER account can hold — never
    /// "points at nothing", which is Unix's (a private directory) — and that
    /// the door was found by name, its owner unchecked. Every lane.
    #[test]
    fn the_windows_notice_names_a_holdable_pipe_and_an_unchecked_owner() {
        let windows = identity_agent_notice(Path::new("//./pipe/proxenos-agent"), true);
        assert!(
            windows.contains("ANOTHER local account can hold"),
            "{windows}"
        );
        assert!(windows.contains("agent requests"), "{windows}");
        assert!(!windows.contains("points at nothing"), "{windows}");
        assert!(windows.contains("found BY NAME only"), "{windows}");
        assert!(windows.contains("owner was not checked"), "{windows}");
        assert_eq!(windows.lines().count(), 3, "{windows}");
        let unix =
            identity_agent_notice(Path::new("/run/user/1000/proxenos-1000-agent.sock"), false);
        assert!(unix.contains("points at nothing"), "{unix}");
        assert!(!unix.contains("BY NAME"), "{unix}");
        assert!(!unix.contains("ANOTHER local account"), "{unix}");
        assert_eq!(unix.lines().count(), 2, "{unix}");
    }

    /// W37: the live line's include comment says the same per form. Only the
    /// Windows form changed; the Unix and Legacy texts keep "points at
    /// nothing" byte for byte (so `unedited_generated_form` still reads what
    /// they wrote). Every lane.
    #[test]
    fn the_windows_include_comment_names_a_holdable_pipe() {
        let door = Some("//./pipe/proxenos-agent");
        let windows = render_include_parts(EXE, "", door, IncludeForm::Windows);
        assert!(
            windows.contains("this line then names a pipe ANOTHER local account can hold"),
            "{windows}"
        );
        assert!(!windows.contains("points at nothing"), "{windows}");
        for form in [IncludeForm::Unix, IncludeForm::Legacy] {
            let text = render_include_parts(EXE, "", door, form);
            assert!(
                text.contains(
                    "    # and do that BEFORE unsetting the daemon's forward seat, or this line\n\
                     \x20   # points at nothing and hides your own agent's keys from `.mesh` hosts.\n"
                ),
                "{form:?}: {text}"
            );
        }
    }

    /// The Windows include an `--identity-agent` seat holds from before the
    /// W37 comment: the current Windows render with the live line's last
    /// paragraph in its `e00a5240` text (the Unix one; `render_include_parts`
    /// differed from this build only there). Built by swapping that paragraph
    /// back, so the fixture never comes from the arm under test.
    fn old_door_note_windows_include(door: &str) -> String {
        const NEW: &str = "    # and do that BEFORE unsetting the daemon's forward seat: on Windows\n\
             \x20   # this line then names a pipe ANOTHER local account can hold, which\n\
             \x20   # would get your `.mesh` agent requests, and ssh does not fall back\n\
             \x20   # to your own agent.\n";
        const OLD: &str = "    # and do that BEFORE unsetting the daemon's forward seat, or this line\n\
             \x20   # points at nothing and hides your own agent's keys from `.mesh` hosts.\n";
        let current = render_include_parts(EXE, "", Some(door), IncludeForm::Windows);
        assert_eq!(current.matches(NEW).count(), 1, "{current}");
        current.replace(NEW, OLD)
    }

    /// The #667 round: the include a Windows seat got from `enable
    /// --identity-agent` before the W37 comment is still OURS on Windows —
    /// the stale `WindowsOldDoorNote`, so a plain `enable` updates it and
    /// names why — and one edited byte is a hand edit again. It is not
    /// Unix's (never written there), a doorless Windows include reads as the
    /// CURRENT form (the bytes are the same), and the current Windows
    /// include with a door stays current. Every lane: `on_windows` is passed.
    #[test]
    fn an_old_door_note_windows_include_is_ours_and_stale() {
        let door = "//./pipe/proxenos-agent";
        let old = old_door_note_windows_include(door);
        assert_eq!(
            render_include_parts(EXE, "", Some(door), IncludeForm::WindowsOldDoorNote),
            old
        );
        assert_eq!(
            unedited_generated_form(&old, true),
            Some(IncludeForm::WindowsOldDoorNote)
        );
        assert!(IncludeForm::WindowsOldDoorNote.stale_reason().is_some());
        assert_eq!(unedited_generated_form(&old, false), None);
        for edited in [
            old.replacen("UpdateHostKeys no", "UpdateHostKeys  no", 1),
            old.replacen("points at nothing", "points at  nothing", 1),
        ] {
            assert_ne!(edited, old, "the fixture must actually edit");
            assert_eq!(unedited_generated_form(&edited, true), None, "{edited}");
        }
        let current = render_include_parts(EXE, "", Some(door), IncludeForm::Windows);
        assert_eq!(
            unedited_generated_form(&current, true),
            Some(IncludeForm::Windows)
        );
        let doorless = render_include_parts(EXE, "", None, IncludeForm::Windows);
        assert_eq!(
            render_include_parts(EXE, "", None, IncludeForm::WindowsOldDoorNote),
            doorless
        );
        assert_eq!(
            unedited_generated_form(&doorless, true),
            Some(IncludeForm::Windows)
        );
    }

    /// `dial`'s warning finds the old door-note include by reproduction (its
    /// hook line is the current Windows one): unedited, it warns with the
    /// plain `enable --identity-agent` when the exe is the include's, and
    /// adds `--force` when it is not; edited, or current, or doorless, it is
    /// silent; on Unix it is not one of ours. Every lane.
    #[test]
    fn dial_warns_about_an_unedited_old_door_note_include() {
        let door = "//./pipe/proxenos-agent";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("proxenos");
        let warn = |text: &str, exe: &str, on_windows: bool| {
            std::fs::write(&path, text).unwrap();
            stale_include_warning(&path, Some(Path::new(exe)), None, on_windows)
        };
        let old = old_door_note_windows_include(door);
        let warning = warn(&old, EXE, true).expect("the old door note warns");
        assert!(warning.ends_with(" enable --identity-agent"), "{warning}");
        let warning = warn(&old, "/elsewhere/proxenos-ssh", true).expect("warns");
        assert!(
            warning.ends_with(" enable --identity-agent --force"),
            "{warning}"
        );
        let edited = old.replacen("points at nothing", "points at  nothing", 1);
        assert_eq!(warn(&edited, EXE, true), None);
        assert_eq!(warn(&old, EXE, false), None);
        let current = render_include_parts(EXE, "", Some(door), IncludeForm::Windows);
        assert_eq!(warn(&current, EXE, true), None);
        let doorless = render_include_parts(EXE, "", None, IncludeForm::Windows);
        assert_eq!(warn(&doorless, EXE, true), None);
    }

    /// The plain-`enable` half on the Windows lane, where `enable` writes the
    /// Windows form: the old door-note include for exactly this exe and door
    /// is updated to the golden without `--force`; one edited byte still
    /// refuses and leaves the file alone.
    #[cfg(windows)]
    #[test]
    fn a_plain_enable_updates_the_old_door_note_include_on_windows() {
        let exe = Path::new(r"C:\px\proxenos-ssh.exe");
        let door = Path::new("//./pipe/proxenos-agent");
        let flags = DaemonFlags::default();
        let parts = IncludeParts::validate(exe, &flags, Some(door)).unwrap();
        let golden = parts.render(IncludeForm::Windows);
        let old = parts.render(IncludeForm::WindowsOldDoorNote);
        assert_ne!(old, golden);
        for (row, text, updated) in [
            ("unedited", old.clone(), true),
            (
                "edited",
                old.replacen("points at nothing", "points at  nothing", 1),
                false,
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let ssh = dir.path().join(".ssh");
            let include = ssh.join("config.d").join("proxenos");
            std::fs::create_dir_all(include.parent().unwrap()).unwrap();
            std::fs::write(&include, &text).unwrap();
            let result = enable(&ssh, exe, &flags, Some(door), false);
            if updated {
                let written = result.unwrap_or_else(|e| panic!("{row}: {e}"));
                assert_eq!(written[0].outcome, Outcome::Wrote, "{row}");
                assert_eq!(std::fs::read_to_string(&include).unwrap(), golden, "{row}");
            } else {
                let err = result.expect_err(row).to_string();
                assert!(err.contains("--force"), "{row}: {err}");
                assert_eq!(std::fs::read_to_string(&include).unwrap(), text, "{row}");
            }
        }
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
            let err = render_include(&exe(), &flags, None)
                .unwrap_err()
                .to_string();
            assert!(err.contains(needle), "{value}: {err}");
        }
        // A relative --socket is refused by the same rule.
        let flags = DaemonFlags {
            socket: Some(PathBuf::from("proxd.sock")),
            ..DaemonFlags::default()
        };
        let err = render_include(&exe(), &flags, None)
            .unwrap_err()
            .to_string();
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
            let text = render_include(&exe(), &flags, None).unwrap();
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
        let before = render_include(&exe(), &flags, None).unwrap();
        std::fs::create_dir(&fresh).unwrap();
        assert_eq!(before, render_include(&exe(), &flags, None).unwrap());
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
        let with = render_include(&exe(), &flags, None).unwrap();
        let without = render_include(&exe(), &DaemonFlags::default(), None).unwrap();
        let rendered = flags.render(cfg!(windows)).unwrap();
        assert_eq!(embedded_flags(&with).as_deref(), Some(rendered.trim()));
        assert_eq!(embedded_flags(&without).as_deref(), Some(""));
        // Unreadable is None, NOT Some("") — conflating them would silence
        // the warning at a format boundary, which is where it matters most.
        assert_eq!(embedded_flags("nothing like a hook line"), None);
        assert_eq!(
            embedded_flags("    ProxyCommand \"/bin/echo\" dial %h\n"),
            None
        );
        // Every form's hook argument reads, so the flags of an include an
        // earlier build wrote are named too.
        for arg in ["-- '%h'", "-- \"%h\"", "\"%h\""] {
            assert_eq!(
                embedded_flags(&format!(
                    "    ProxyCommand \"/x\" --state-dir \"/s\" dial {arg}\n"
                ))
                .as_deref(),
                Some("--state-dir \"/s\""),
                "{arg}"
            );
        }

        // The downgrade this guards: an include that carried the flag,
        // regenerated with none, is a CHANGE the operator must be told about.
        assert_ne!(embedded_flags(&with), embedded_flags(&without));

        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        enable(&ssh, &exe(), &flags, None, false).unwrap();
        let forced = enable(&ssh, &exe(), &DaemonFlags::default(), None, true).unwrap();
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
            render_include(Path::new("/bin/echo"), &DaemonFlags::default(), None).unwrap(),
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
            "\"/bin/echo\" dial -- '%h'",
            "the later Host * ProxyCommand won the direct target: {rendered}"
        );
        assert_eq!(
            value("knownhostscommand"),
            "\"/bin/echo\" known-hosts -- '%h'"
        );
        // `ssh -G` spells the multistate booleans `true`/`false`.
        assert_eq!(value("stricthostkeychecking"), "true", "{rendered}");
        assert_eq!(value("updatehostkeys"), "false", "{rendered}");
    }

    /// `identityagent` as `ssh -G` resolved it for `host`, or `None`.
    #[cfg(unix)]
    fn resolved_identity_agent(config: &Path, host: &str) -> Option<String> {
        ssh_g(config, host)
            .lines()
            .find_map(|line| line.strip_prefix("identityagent "))
            .map(str::to_owned)
    }

    /// A door path WITH a space and an apostrophe reads back byte-equal, and a
    /// host that is not `*.mesh` gets no `IdentityAgent` from this file at all.
    #[cfg(unix)]
    #[test]
    fn openssh_reads_the_identity_agent_path_back_verbatim() {
        if !openssh_can_parse_the_include() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        let door = "/var/folders/o'brien dir/T/proxenos-501-agent.sock";
        std::fs::write(
            &config,
            render_include(
                Path::new("/bin/echo"),
                &DaemonFlags::default(),
                Some(Path::new(door)),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            resolved_identity_agent(&config, "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh")
                .as_deref(),
            Some(door)
        );
        assert_eq!(resolved_identity_agent(&config, "example.com"), None);
    }

    /// The MEASURED precedence table (gortyn/4.4 R1; OpenSSH 10.3p1), as a
    /// regression pin. ssh keeps the FIRST value it obtains and evaluates
    /// `Match final` on a second pass, so: a direct `<uuid>.mesh` name gets the
    /// door when the Include sits above the operator's `Host *`; a SHORT ALIAS
    /// under that `Host *` keeps the operator's agent — the documented limit —
    /// unless its own block carries the line ABOVE the `Host *`; and the line in
    /// the final block ALONE would lose even the direct name. Rows 1, 3, 6, 7
    /// and the two no-operator-agent rows are about what THIS file renders;
    /// rows 2, 4 and 5 state OpenSSH's own rule, and if a future ssh changes
    /// them the client docs change with this test.
    #[cfg(unix)]
    #[test]
    fn openssh_identity_agent_precedence_direct_name_versus_short_alias() {
        if !openssh_can_parse_the_include() {
            return;
        }
        const SEAT: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh";
        const DOOR: &str = "/run/user/1000/proxenos-1000-agent.sock";
        const OPERATOR: &str = "/tmp/operator-agent.sock";
        let dir = tempfile::tempdir().unwrap();
        let include = dir.path().join("proxenos");
        let golden = render_include(
            Path::new("/bin/echo"),
            &DaemonFlags::default(),
            Some(Path::new(DOOR)),
        )
        .unwrap();
        std::fs::write(&include, &golden).unwrap();
        // The variant this pin guards against: the line in `Match final` only.
        let final_only = dir.path().join("proxenos-final-only");
        let (first_block, final_block) = golden.split_once("Match final host").unwrap();
        std::fs::write(
            &final_only,
            format!(
                "{}Match final host{final_block}",
                first_block.replace(&format!("    IdentityAgent \"{DOOR}\"\n"), "")
            ),
        )
        .unwrap();

        let include_line = format!("Include \"{}\"\n", include.display());
        let operator = format!("Host *\n    IdentityAgent {OPERATOR}\n");
        let alias = format!("Host odin\n    HostName {SEAT}\n");
        let alias_with_line = format!("{alias}    IdentityAgent \"{DOOR}\"\n");
        // (row, the config, the host asked for, what ssh resolves)
        let rows: [(&str, String, &str, Option<&str>); 10] = [
            (
                "1 direct name, Include above Host *",
                format!("{include_line}{operator}"),
                SEAT,
                Some(DOOR),
            ),
            (
                "2 short alias under Host *",
                format!("{include_line}{alias}{operator}"),
                "odin",
                Some(OPERATOR),
            ),
            (
                "3 alias carrying the line ABOVE Host *",
                format!("{include_line}{alias_with_line}{operator}"),
                "odin",
                Some(DOOR),
            ),
            (
                "4 alias carrying the line BELOW Host *",
                format!("{include_line}{operator}{alias_with_line}"),
                "odin",
                Some(OPERATOR),
            ),
            (
                "5 Host * above the Include",
                format!("{operator}{include_line}"),
                SEAT,
                Some(OPERATOR),
            ),
            (
                "6 the line in Match final ONLY",
                format!("Include \"{}\"\n{operator}", final_only.display()),
                SEAT,
                Some(OPERATOR),
            ),
            (
                "7 not a .mesh host",
                format!("{include_line}{operator}"),
                "example.com",
                Some(OPERATOR),
            ),
            (
                "8 short alias, no operator IdentityAgent",
                format!("{include_line}{alias}"),
                "odin",
                Some(DOOR),
            ),
            (
                "9 not a .mesh host, no operator IdentityAgent",
                include_line.clone(),
                "example.com",
                None,
            ),
            // gortyn/4.6 review F-40: OpenSSH's rule that makes a TOP-LEVEL
            // directive bury the Include (`repair_include` now moves it up).
            (
                "10 a top-level IdentityAgent above the Include",
                format!("IdentityAgent {OPERATOR}\n{include_line}"),
                SEAT,
                Some(OPERATOR),
            ),
        ];
        for (row, text, host, expected) in rows {
            let config = dir.path().join("config");
            std::fs::write(&config, text).unwrap();
            assert_eq!(
                resolved_identity_agent(&config, host).as_deref(),
                expected,
                "row {row}"
            );
        }
    }

    /// gortyn/4.6 review F-40, end to end through real OpenSSH: a top-level
    /// `IdentityAgent` above a covering glob Include wins every `.mesh` host
    /// (row 10 above) — until `enable` puts its exact Include on top.
    #[cfg(unix)]
    #[test]
    fn openssh_enable_takes_the_door_back_from_a_top_level_identity_agent() {
        if !openssh_can_parse_the_include() {
            return;
        }
        const SEAT: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh";
        const DOOR: &str = "/run/user/1000/proxenos-1000-agent.sock";
        const OPERATOR: &str = "/tmp/operator-agent.sock";
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        let config = ssh.join("config");
        std::fs::write(
            &config,
            format!("IdentityAgent {OPERATOR}\nInclude config.d/*\n"),
        )
        .unwrap();
        enable(
            &ssh,
            Path::new("/bin/echo"),
            &DaemonFlags::default(),
            Some(Path::new(DOOR)),
            false,
        )
        .unwrap();
        // ssh resolves a relative Include against the REAL `~/.ssh`, so read
        // what `enable` wrote through a copy whose Includes are absolute.
        let absolute = dir.path().join("config-absolute");
        std::fs::write(
            &absolute,
            std::fs::read_to_string(&config).unwrap().replace(
                "Include config.d/",
                &format!("Include {}/config.d/", ssh.display()),
            ),
        )
        .unwrap();
        assert_eq!(
            resolved_identity_agent(&absolute, SEAT).as_deref(),
            Some(DOOR),
            "the operator's top-level IdentityAgent still wins: {}",
            std::fs::read_to_string(&config).unwrap()
        );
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
            render_include(Path::new("/bin/echo"), &DaemonFlags::default(), None).unwrap(),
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
                .any(|line| line.starts_with("proxycommand ") && line.contains(" dial -- '%h'")),
            "the later alias did not acquire ProxyCommand: {rendered}"
        );
        assert!(
            rendered.lines().any(|line| {
                line.starts_with("knownhostscommand ") && line.contains(" known-hosts -- '%h'")
            }),
            "the later alias did not acquire KnownHostsCommand: {rendered}"
        );
    }

    /// The quoting rule through REAL OpenSSH, on whichever version the lane
    /// has (GitHub's ubuntu-24.04 ships 9.6p1, whose Match parser ignored the
    /// pre-fix `!*\"*` and so let a `"` HostName break out of `"%h"`). Each
    /// hostile `HostName` either gets NO hook — `$`, a backtick and `'` are
    /// excluded by the Match line — or gets hooks whose `%h` is single-quoted
    /// and therefore inert.
    ///
    /// The second half is not read off `ssh -G`: ssh itself is RUN, so OpenSSH
    /// expands `%h` and runs ProxyCommand through `$SHELL -c` exactly as in
    /// use, with the executable an argv-recording stub that exits at once (ssh
    /// then fails at the banner, before any key exchange). A hostname that
    /// broke out would run its own `touch pwned` in ssh's cwd, or hand the
    /// stub more than `dial -- <hostname>`. The control row is the instrument
    /// firing on a plain seat name.
    ///
    /// Every table alias is a SHORT name, hooked on the final pass, where the
    /// Match line sees the resolved HostName. A `.mesh` ALIAS is hooked on pass
    /// one, where it sees the alias name and not a HostName declared below the
    /// Include — the documented trust boundary (a HostName line in your own
    /// config is trusted like a ProxyCommand you wrote). Its row is benign by
    /// design: it proves pass one hooks such an alias (beating a later
    /// `Host *` ProxyCommand) and that `%h` is then the HostName.
    #[cfg(unix)]
    #[test]
    fn openssh_match_rejects_shell_active_hostnames_before_hook_expansion() {
        use std::os::unix::fs::PermissionsExt as _;
        if !openssh_can_parse_the_include() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let recorded = dir.path().join("argv");
        let stub = dir.path().join("record-argv");
        std::fs::write(
            &stub,
            format!(
                "#!/bin/sh\nprintf '%s\\0' \"$@\" > \"{}\"\n",
                recorded.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        let include = dir.path().join("proxenos");
        std::fs::write(
            &include,
            render_include(&stub, &DaemonFlags::default(), None).unwrap(),
        )
        .unwrap();
        // (alias, HostName as ssh_config spells it, as ssh resolves it,
        // hooked). Every name is lowercase: ssh lowercases the HostName.
        let rows: [(&str, &str, &str, bool); 8] = [
            (
                "control",
                "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh",
                "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh",
                true,
            ),
            (
                "dollar",
                r#""$(touch pwned).mesh""#,
                "$(touch pwned).mesh",
                false,
            ),
            (
                "backtick",
                r#""`touch pwned`.mesh""#,
                "`touch pwned`.mesh",
                false,
            ),
            ("apostrophe", r#""a'b.mesh""#, "a'b.mesh", false),
            (
                "apostrophe-breakout",
                r#""x'|touch pwned|'.mesh""#,
                "x'|touch pwned|'.mesh",
                false,
            ),
            ("quote", r#""a\"b.mesh""#, "a\"b.mesh", true),
            ("space", r#""a b.mesh""#, "a b.mesh", true),
            (
                "quote-breakout",
                r#""x\"|touch pwned|\".mesh""#,
                "x\"|touch pwned|\".mesh",
                true,
            ),
        ];
        let mut text = format!("Include \"{}\"\n", include.display());
        for (alias, written, _, _) in rows {
            text.push_str(&format!("Host {alias}\n    HostName {written}\n"));
        }
        let config = dir.path().join("config");
        std::fs::write(&config, text).unwrap();

        let stub = stub.display();
        let check = |config: &Path, alias: &str, hostname: &str, hooked: bool| {
            let rendered = ssh_g(config, alias);
            let value = |keyword: &str| {
                rendered
                    .lines()
                    .find_map(|line| line.strip_prefix(keyword).and_then(|v| v.strip_prefix(' ')))
            };
            assert_eq!(value("hostname"), Some(hostname), "{alias}: {rendered}");
            if !hooked {
                assert_eq!(
                    value("proxycommand"),
                    None,
                    "{alias} got a hook: {rendered}"
                );
                assert_eq!(value("knownhostscommand"), None, "{alias}: {rendered}");
                return;
            }
            let want_proxy = format!("\"{stub}\" dial -- '%h'");
            assert_eq!(value("proxycommand"), Some(want_proxy.as_str()), "{alias}");
            let want_known = format!("\"{stub}\" known-hosts -- '%h'");
            assert_eq!(
                value("knownhostscommand"),
                Some(want_known.as_str()),
                "{alias}"
            );

            let _ = std::fs::remove_file(&recorded);
            let run = std::process::Command::new("ssh")
                .args(["-F".as_ref(), config.as_os_str()])
                .args(["-o", "BatchMode=yes", alias, "true"])
                .env("SHELL", "/bin/sh")
                .current_dir(dir.path())
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap_or_else(|e| panic!("run ssh for {alias}: {e}"));
            assert_eq!(
                run.status.code(),
                Some(255),
                "{alias}: the stub serves no SSH"
            );
            let argv = std::fs::read(&recorded)
                .unwrap_or_else(|e| panic!("{alias}: the ProxyCommand stub never ran: {e}"));
            // Lossy is exact here: the expected values are valid UTF-8 with no
            // U+FFFD, so only identical bytes compare equal.
            let argv: Vec<String> = argv
                .strip_suffix(b"\0")
                .expect("NUL-terminated")
                .split(|b| *b == 0)
                .map(|arg| String::from_utf8_lossy(arg).into_owned())
                .collect();
            assert_eq!(
                argv,
                ["dial", "--", hostname],
                "{alias}: the hostname must reach the stub as ONE literal argument"
            );
        };
        for (alias, _, hostname, hooked) in rows {
            check(&config, alias, hostname, hooked);
        }
        assert!(
            !dir.path().join("pwned").exists(),
            "a hostile HostName ran its own command"
        );

        // The `.mesh` alias, through its own config: a later `Host *` would win
        // the transport if pass one did not hook the alias by its NAME.
        let seat = "11111111-2222-4333-8444-555555555555.mesh";
        let alias_config = dir.path().join("config-mesh-alias");
        std::fs::write(
            &alias_config,
            format!(
                "Include \"{}\"\nHost box.mesh\n    HostName {seat}\n\
                 Host *\n    ProxyCommand /bin/false\n",
                include.display()
            ),
        )
        .unwrap();
        check(&alias_config, "box.mesh", seat, true);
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
            let err = enable(&ssh, &path, &DaemonFlags::default(), None, false)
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
            let text = render_include(Path::new(path), &DaemonFlags::default(), None)
                .unwrap_or_else(|e| panic!("{path}: {e}"));
            assert_eq!(
                text.matches(&format!("    ProxyCommand \"{path}\" dial {HOST_ARG}\n"))
                    .count(),
                2,
                "{path}: {text}"
            );
            assert_eq!(
                text.matches(&format!(
                    "    KnownHostsCommand \"{path}\" known-hosts {HOST_ARG}\n"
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
        let rows: [(&str, Option<(&str, &str)>); 18] = [
            ("Host a", Some(("Host", "a"))),
            // MEASURED on OpenSSH_10.3p1 — every row below is `ssh -G`'s own
            // answer for the same line. A trailing `=` is part of the VALUE;
            // a `#` opens a comment only after whitespace and outside quotes.
            (
                "IdentityAgent /a/sock=",
                Some(("IdentityAgent", "/a/sock=")),
            ),
            (
                "IdentityAgent /a/sock#b",
                Some(("IdentityAgent", "/a/sock#b")),
            ),
            (
                "IdentityAgent /a/sock #b",
                Some(("IdentityAgent", "/a/sock")),
            ),
            (
                "IdentityAgent \"/a/so#ck\"",
                Some(("IdentityAgent", "\"/a/so#ck\"")),
            ),
            (
                "IdentityAgent \"/a/sock\" # note",
                Some(("IdentityAgent", "\"/a/sock\"")),
            ),
            ("IdentityAgent ", None),
            // At most ONE `=` is the separator; a second belongs to the value.
            (
                "Include ==config.d/proxenos",
                Some(("Include", "=config.d/proxenos")),
            ),
            (
                "Include==config.d/proxenos",
                Some(("Include", "=config.d/proxenos")),
            ),
            (
                "Include   =   config.d/proxenos",
                Some(("Include", "config.d/proxenos")),
            ),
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
        // And the consequence for the one predicate that acts on the value:
        // ssh reads this pattern as `=config.d/proxenos`, which does not name
        // the managed file, so it does NOT cover it.
        assert!(is_covering_include("Include config.d/proxenos"));
        assert!(!is_covering_include("Include ==config.d/proxenos"));
        assert!(!is_movable_include("Include ==config.d/proxenos"));
        assert!(!is_block_start("# Host a"));
        assert!(!is_block_start("User me"));
        assert!(is_block_start("host a"));
        assert!(is_block_start("  MATCH all"));
        // A keyword with no argument is not a live setting: ssh refuses the
        // whole file for it, so there is nothing to warn about.
        assert_eq!(identity_agent_value("IdentityAgent "), None);
        assert_eq!(identity_agent_value("IdentityAgent"), None);
    }

    /// The reader compares the OLD value against the door being written, so a
    /// byte it silently drops is a moved door that goes unannounced. A
    /// trailing `=` is the case: `ssh -G` keeps it (MEASURED, OpenSSH_10.3p1),
    /// and trimming it made `…-agent.sock=` compare EQUAL to `…-agent.sock`.
    #[test]
    fn a_value_byte_openssh_keeps_is_never_dropped_before_the_comparison() {
        let door = "/runtime/proxenos-501-agent.sock";
        for old in [
            format!("{door}="),
            format!("{door}#b"),
            "/somewhere/else.sock".to_owned(),
        ] {
            assert_eq!(
                identity_agent_value(&format!("IdentityAgent {old}")),
                Some(old.as_str()),
                "the value's bytes must reach the comparison unchanged"
            );
            // …and in this tool's OWN spelling those bytes are exactly what it
            // vouches for, so a door differing by one of them is announced.
            assert!(
                identity_agent_flip(Some(&old), Some(door))
                    .is_some_and(|flip| flip.contains("DIFFERENT host agent door")),
                "{old:?} -> {door:?} is a moved door and must be announced"
            );
        }
        // And the door that did NOT move still never cries wolf, including
        // when the operator left a trailing comment ssh itself discards.
        assert_eq!(identity_agent_flip(Some(door), Some(door)), None);
        assert_eq!(
            identity_agent_value(&format!("IdentityAgent {door} # mine")),
            Some(door)
        );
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
            enable(&ssh, &exe(), &DaemonFlags::default(), None, false).unwrap_err()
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

        let err = enable(&ssh, &exe(), &DaemonFlags::default(), None, false)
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

        let err = enable(&ssh, &exe(), &DaemonFlags::default(), None, false)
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

        let err = enable(&ssh, &exe(), &DaemonFlags::default(), None, true)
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
            render_include(&exe(), &DaemonFlags::default(), None).unwrap(),
        )
        .unwrap();
        let include = config_d.join("proxenos");
        symlink(&include_target, &include).unwrap();

        let written = enable(&ssh, &exe(), &DaemonFlags::default(), None, false).unwrap();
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
            render_include(&exe(), &DaemonFlags::default(), None).unwrap()
        );
    }

    #[test]
    fn repair_include_table() {
        let host_first = "Host *\n    ServerAliveInterval 30\nInclude config.d/proxenos\n";
        let match_first = "Match all\n  Include ~/.ssh/config.d/*\nHost x\n  User y\n";
        let mixed = "Host work\n  Include work.conf config.d/proxenos\n";
        let rows: [(Option<&str>, Option<&str>); 17] = [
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
            // gortyn/4.6 review F-40: a TOP-LEVEL directive above the covering
            // Include buries it too (first value wins): a glob gets the exact
            // line on top, an exact line moves.
            (
                Some("IdentityAgent /tmp/mine.sock\nInclude config.d/*\n"),
                Some(
                    "Include config.d/proxenos\nIdentityAgent /tmp/mine.sock\nInclude config.d/*\n",
                ),
            ),
            (
                Some("ServerAliveInterval 30\nInclude config.d/proxenos\nHost a\n"),
                Some("Include config.d/proxenos\nServerAliveInterval 30\nHost a\n"),
            ),
            (
                Some("\"IdentityAgent\" /tmp/mine.sock\nInclude ~/.ssh/config.d/*\n"),
                Some(
                    "Include config.d/proxenos\n\"IdentityAgent\" /tmp/mine.sock\nInclude ~/.ssh/config.d/*\n",
                ),
            ),
            // Review round 2: the directive is NEITHER the first line NOR the
            // line directly above the Include — a comment header above it, a
            // comment and a blank gap below it — so a `buried` that looked
            // only at `.first()` or `.last()` of the lines above goes red.
            (
                Some("# my header\nIdentityAgent /tmp/mine.sock\n# gap\n\nInclude config.d/*\n"),
                Some(
                    "Include config.d/proxenos\n# my header\nIdentityAgent /tmp/mine.sock\n# gap\n\nInclude config.d/*\n",
                ),
            ),
            (
                Some("# my header\n\nServerAliveInterval 30\n\n# gap\nInclude config.d/proxenos\n"),
                Some("Include config.d/proxenos\n# my header\n\nServerAliveInterval 30\n\n# gap\n"),
            ),
            // Only comments, blank lines and other Includes above it: global.
            (
                Some("# mine\nInclude config.d/work\n\nInclude config.d/*\nIdentityAgent /x\n"),
                None,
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

        let written = enable(&ssh, &exe(), &DaemonFlags::default(), None, false).unwrap();
        assert_eq!(written[1].outcome, Outcome::Wrote);
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            format!("{INCLUDE_LINE}\n{original}")
        );
    }

    /// ssh accepts a QUOTED keyword, and `"Host" work` really does scope its
    /// block — MEASURED on OpenSSH_10.3p1: a non-matching host gets nothing
    /// from inside it. Reading the quotes as part of the keyword made the
    /// scanner miss the block start, so an Include buried inside it counted as
    /// global and `enable` would have left `~/.ssh/config` without one.
    #[test]
    fn a_quoted_host_keyword_still_opens_a_block() {
        assert!(is_block_start("\"Host\" work"));
        assert!(is_block_start("  \"Match\" all"));
        assert!(is_covering_include("\"Include\" config.d/proxenos"));

        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        let config = ssh.join("config");
        let original = "\"Host\" work\n  Include config.d/*\n";
        std::fs::write(&config, original).unwrap();

        enable(&ssh, &exe(), &DaemonFlags::default(), None, false).unwrap();
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            format!("{INCLUDE_LINE}\n{original}"),
            "an Include under a quoted Host block is NOT global"
        );
    }

    #[test]
    fn enable_writes_then_reports_unchanged_and_refuses_a_drifted_include_without_force() {
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        let include = ssh.join("config.d").join("proxenos");
        let config = ssh.join("config");

        let first = enable(&ssh, &exe(), &DaemonFlags::default(), None, false).unwrap();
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
            render_include(&exe(), &DaemonFlags::default(), None).unwrap()
        );
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            "Include config.d/proxenos\n"
        );

        let second = enable(&ssh, &exe(), &DaemonFlags::default(), None, false).unwrap();
        assert!(
            second.iter().all(|w| w.outcome == Outcome::Unchanged),
            "{second:?}"
        );

        std::fs::write(&include, "# hand-edited\n").unwrap();
        let err = enable(&ssh, &exe(), &DaemonFlags::default(), None, false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("--force"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&include).unwrap(),
            "# hand-edited\n"
        );

        let forced = enable(&ssh, &exe(), &DaemonFlags::default(), None, true).unwrap();
        assert_eq!(forced[0].outcome, Outcome::Wrote);
        assert_eq!(forced[1].outcome, Outcome::Unchanged);
        assert_eq!(
            std::fs::read_to_string(&include).unwrap(),
            render_include(&exe(), &DaemonFlags::default(), None).unwrap()
        );
    }

    #[test]
    fn enable_moves_a_buried_include_and_leaves_the_rest_of_config_alone() {
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        let config = ssh.join("config");
        std::fs::write(&config, "Host *\n  User me\n  Include config.d/proxenos\n").unwrap();

        let written = enable(&ssh, &exe(), &DaemonFlags::default(), None, false).unwrap();
        assert_eq!(written[1].outcome, Outcome::MovedInclude);
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            "  Include config.d/proxenos\nHost *\n  User me\n"
        );
        // `--force` never applies to config: a second run with it is a
        // no-op on the now-global Include.
        let again = enable(&ssh, &exe(), &DaemonFlags::default(), None, true).unwrap();
        assert_eq!(again[1].outcome, Outcome::Unchanged);
    }

    #[cfg(unix)]
    #[test]
    fn enable_creates_owner_only_paths_and_preserves_an_existing_config_mode() {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;

        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        let written = enable(&ssh, &exe(), &DaemonFlags::default(), None, false).unwrap();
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
        let written = enable(&ssh, &exe(), &DaemonFlags::default(), None, false).unwrap();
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
