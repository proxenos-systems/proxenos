// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The client's daemon-free surface from OUTSIDE: clap usage, `--help`,
//! and the token-parse paths that answer before any connect. This file
//! also exists for a structural reason: cargo builds a package's plain
//! binary under `cargo test` ONLY when the package has an integration
//! test, and the daemon's two-`proxd` ssh e2e locates
//! `target/<profile>/proxenos-ssh` beside `proxd` (the test-client's
//! `tests/cli_help.rs` precedent) — without this file that e2e would
//! self-skip under the workspace gate.

use std::path::Path;
use std::process::Command;

/// Always under a fresh, empty HOME: `dial` reads `~/.ssh/config.d/proxenos`
/// for its stale-include warning, and this machine's own include must never
/// reach a test.
fn run(args: &[&str]) -> (i32, String, String) {
    let home = tempfile::tempdir().unwrap();
    run_with_home(home.path(), args)
}

fn output(command: &mut Command) -> (i32, String, String) {
    let out = command.output().expect("spawn proxenos-ssh");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn run_with_home(home: &Path, args: &[&str]) -> (i32, String, String) {
    output(
        Command::new(env!("CARGO_BIN_EXE_proxenos-ssh"))
            .args(args)
            // Both variables are set because ssh_dir deliberately supports
            // Unix HOME and the Windows USERPROFILE fallback.
            .env("HOME", home)
            .env("USERPROFILE", home),
    )
}

#[test]
fn help_names_the_three_hooks() {
    let (code, stdout, _) = run(&["--help"]);
    assert_eq!(code, 0);
    for sub in ["dial", "known-hosts", "enable"] {
        assert!(stdout.contains(sub), "--help lacks {sub}: {stdout}");
    }
}

#[test]
fn usage_errors_exit_2() {
    assert_eq!(run(&[]).0, 2, "no subcommand");
    assert_eq!(run(&["dial"]).0, 2, "dial without a host");
    assert_eq!(run(&["dial", "--"]).0, 2, "dial -- without a host");
    assert_eq!(
        run(&["--socket", "/x", "--state-dir", "/y", "dial", "h"]).0,
        2,
        "--socket conflicts with --state-dir"
    );
}

/// The include passes `%h` after `--` (`dial -- '%h'`); every host-argument
/// test runs both spellings, so the end-of-options marker changes nothing for
/// a host it reads.
const HOST_SPELLINGS: [&[&str]; 2] = [&[], &["--"]];

#[test]
fn a_non_uuid_token_answers_before_any_connect() {
    for end in HOST_SPELLINGS {
        // No daemon anywhere near `/nonexistent`: these must not try to reach one.
        let args = [
            &["--state-dir", "/nonexistent", "dial"],
            end,
            &["mac-dev.mesh"],
        ]
        .concat();
        let (code, stdout, stderr) = run(&args);
        assert_eq!(code, 255, "{args:?}");
        assert!(stdout.is_empty());
        assert!(stderr.starts_with("proxenos-ssh: "), "{stderr}");
        assert!(
            stderr.contains("put `HostName <uuid>.mesh` in your alias"),
            "{stderr}"
        );
        assert_eq!(stderr.lines().count(), 1, "ONE line: {stderr}");

        let args = [
            &["--state-dir", "/nonexistent", "known-hosts"],
            end,
            &["mac-dev.mesh"],
        ]
        .concat();
        let (code, stdout, stderr) = run(&args);
        assert_eq!(
            code, 0,
            "{args:?}: not ours is an honest empty answer, never a failure"
        );
        assert!(stdout.is_empty());
        assert!(stderr.contains("no pins from proxenos"), "{stderr}");
    }
}

#[test]
fn an_unreachable_daemon_is_loud_on_both_doors() {
    let uuid = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
    #[cfg(unix)]
    let (flag, endpoint, needle) = (
        "--state-dir",
        "/nonexistent".to_owned(),
        "/nonexistent/socket-path".to_owned(),
    );
    #[cfg(windows)]
    let (flag, endpoint, needle) = {
        let pipe = format!(r"\\.\pipe\proxenos-nonexistent-{}", std::process::id());
        ("--pipe", pipe.clone(), pipe)
    };
    let host = format!("{uuid}.mesh");
    for sub in ["dial", "known-hosts"] {
        for end in HOST_SPELLINGS {
            let args = [&[flag, endpoint.as_str(), sub], end, &[host.as_str()]].concat();
            let (code, stdout, stderr) = run(&args);
            assert_eq!(code, 255, "{args:?}");
            assert!(stdout.is_empty(), "{args:?}");
            assert!(stderr.starts_with("proxenos-ssh: "), "{args:?}: {stderr}");
            assert!(stderr.contains(&needle), "{args:?}: {stderr}");
        }
    }
}

/// gortyn/phase-8 code security review, W38, through the binary: both doors
/// read `--pipe` as the hooks carry it (`//./pipe/<name>`, mapped back to the
/// pipe — the connect then names `\\.\pipe\<name>`), and refuse, LOUD and
/// before any open, the drive path KnownHostsCommand's fold used to hand
/// `known-hosts` (`\.\pipe\<name>`) or any other non-pipe value.
#[cfg(windows)]
#[test]
fn both_doors_read_the_hook_pipe_form_and_refuse_a_non_pipe() {
    let uuid = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh";
    let stem = format!("proxenos-nonexistent-w38-{}", std::process::id());
    let slash = format!("//./pipe/{stem}");
    let local = format!(r"\\.\pipe\{stem}");
    let folded = format!(r"\.\pipe\{stem}");
    // A `..` that resolves out of `pipe\` passes the prefix test once mapped
    // (`\\.\pipe\../<stem>`); W38's follow-up refuses it before the dial.
    let climbs = format!("//./pipe/../{stem}");
    for sub in ["dial", "known-hosts"] {
        let (code, stdout, stderr) = run(&["--pipe", &slash, sub, "--", uuid]);
        assert_eq!(code, 255, "{sub}: {stderr}");
        assert!(stdout.is_empty(), "{sub}");
        assert!(
            stderr.contains(&local),
            "{sub}: the mapped pipe is dialed: {stderr}"
        );
        assert!(!stderr.contains("not a local pipe path"), "{sub}: {stderr}");
        for refused in [
            folded.as_str(),
            climbs.as_str(),
            r"C:\Windows\win.ini",
            "proxenos",
        ] {
            let (code, stdout, stderr) = run(&["--pipe", refused, sub, "--", uuid]);
            assert_eq!(code, 255, "{sub} {refused}: {stderr}");
            assert!(stdout.is_empty(), "{sub} {refused}");
            assert!(
                stderr.contains("is not a local pipe path"),
                "{sub} {refused}: {stderr}"
            );
        }
    }
}

#[test]
fn force_names_a_daemon_flag_change_on_the_cli_stderr() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("selfhost-state");
    let state = state.to_str().unwrap();

    let (code, _, stderr) = run_with_home(dir.path(), &["--state-dir", state, "enable"]);
    assert_eq!(code, 0, "initial enable: {stderr}");
    assert!(stderr.is_empty(), "initial enable: {stderr}");

    // A forced rewrite that keeps the SAME flags is silent. A byte-identical
    // include short-circuits before the comparison, so the include is made to
    // differ the way it really differs in the field — a MOVED BINARY, from a
    // bundle update — while its flags stay. The file still reproduces from
    // its own contents (the old exe is read back out of it), so the precise
    // comparison runs and must not cry wolf (the `before == after` guard; a
    // mutant that drops it survived the sweep).
    let include = dir.path().join(".ssh/config.d/proxenos");
    let generated = std::fs::read_to_string(&include).unwrap();
    let open = generated.find("ProxyCommand \"").unwrap() + "ProxyCommand \"".len();
    let exe_path = &generated[open..open + generated[open..].find('"').unwrap()];
    let moved = generated.replace(exe_path, "/opt/proxenos/bin/proxenos-ssh");
    assert_ne!(
        moved, generated,
        "the fixture must actually move the binary"
    );
    std::fs::write(&include, &moved).unwrap();
    let (code, _, stderr) = run_with_home(dir.path(), &["--state-dir", state, "enable", "--force"]);
    assert_eq!(code, 0, "forced enable, same flags: {stderr}");
    assert!(stderr.is_empty(), "forced enable, same flags: {stderr}");

    // But content this tool did NOT write is never replaced in silence —
    // whatever the operator put there, and whether or not this build can
    // recognize it.
    let mut hand_edited = std::fs::read_to_string(&include).unwrap();
    hand_edited.push_str("# a local note the operator added\n");
    std::fs::write(&include, hand_edited).unwrap();
    let (code, _, stderr) = run_with_home(dir.path(), &["--state-dir", state, "enable", "--force"]);
    assert_eq!(code, 0, "forced enable over a hand edit: {stderr}");
    assert!(
        stderr.contains("replaced content this tool did not write"),
        "a hand-edited include must never be replaced in silence: {stderr}"
    );

    let (code, _, stderr) = run_with_home(dir.path(), &["enable", "--force"]);
    assert_eq!(code, 0, "forced enable: {stderr}");
    assert!(
        stderr.contains("regenerated with DIFFERENT daemon flags"),
        "{stderr}"
    );
    assert!(stderr.contains("--state-dir"), "{stderr}");
    // The warning renders both flag strings with `{:?}`, which escapes a
    // Windows path's backslashes; match the rendering, not the raw path.
    let rendered = format!("{state:?}");
    assert!(stderr.contains(rendered.trim_matches('"')), "{stderr}");

    // The second classification: an include this build cannot read (a
    // foreign file at that path) is replaced under a warning that says so,
    // never treated as "no flags" and dropped in silence.
    std::fs::write(dir.path().join(".ssh/config.d/proxenos"), "Host foreign\n").unwrap();
    let (code, _, stderr) = run_with_home(dir.path(), &["enable", "--force"]);
    assert_eq!(code, 0, "forced enable over a foreign include: {stderr}");
    assert!(
        stderr.contains("replaced content this tool did not write")
            && stderr.contains("daemon flags"),
        "a foreign include is replaced under a notice that says what was written: {stderr}"
    );
}

/// The include's rename can succeed before the config repair fails. The
/// operator must still hear about the agent change that already landed.
#[test]
fn a_failed_config_repair_reports_the_identity_agent_change_that_landed() {
    let home = tempfile::tempdir().unwrap();
    let (code, _, stderr) = run_with_home(home.path(), &["enable"]);
    assert_eq!(code, 0, "initial enable: {stderr}");

    let ssh = home.path().join(".ssh");
    let include = ssh.join("config.d/proxenos");
    // Only READ this Unix-looking value, even on Windows: no door is bound or
    // rendered. This is a managed include carried over from another seat.
    let old = std::fs::read_to_string(&include).unwrap().replace(
        "    UpdateHostKeys no\n",
        "    UpdateHostKeys no\n    IdentityAgent \"/old/agent.sock\"\n",
    );
    assert_eq!(old.matches("    IdentityAgent ").count(), 2);
    std::fs::write(&include, &old).unwrap();
    let config = ssh.join("config");
    let scoped = "Host *.mesh\n    Include config.d/proxenos\n";
    std::fs::write(&config, scoped).unwrap();
    // A directory cannot be removed as the stale temporary FILE. Both final
    // files pass preflight; only the second write meets this obstacle.
    std::fs::create_dir(ssh.join(".config.proxenos-tmp")).unwrap();

    let (code, _, stderr) = run_with_home(home.path(), &["enable", "--force"]);
    assert_eq!(code, 1, "the config repair must fail: {stderr}");
    assert!(stderr.contains(".config.proxenos-tmp"), "{stderr}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), scoped);
    let after = std::fs::read_to_string(&include).unwrap();
    assert_ne!(after, old, "the include was already replaced");
    assert!(!after.contains("    IdentityAgent "));
    // The include was hand-edited, so the notice is the neutral one — but it
    // still NAMES the value that is gone, and, the property under test, it is
    // printed BEFORE the config-repair error rather than being lost with it.
    let named = stderr
        .find("/old/agent.sock")
        .unwrap_or_else(|| panic!("the removed value must be named: {stderr}"));
    let failed = stderr
        .find(".config.proxenos-tmp")
        .expect("the config repair must report its failure");
    assert!(
        named < failed,
        "a later config failure must not hide the include's completed change: {stderr}"
    );
}

/// OpenSSH accepts each spelling. Regeneration must report a removed live
/// line even when the operator edited its formatting or the transport hook.
#[test]
fn force_reports_live_identity_agent_lines_in_openssh_syntax() {
    let home = tempfile::tempdir().unwrap();
    let (code, _, stderr) = run_with_home(home.path(), &["enable"]);
    assert_eq!(code, 0, "{stderr}");
    let include = home.path().join(".ssh/config.d/proxenos");
    let golden = std::fs::read_to_string(&include).unwrap();
    // As in the partial-write pin, these old values are only read as TEXT.
    // No Unix path is rendered and no ssh executable is needed on Windows.
    for line in [
        "identityagent \"/old/agent.sock\"",
        "IdentityAgent\t\"/old/agent.sock\"",
        "IdentityAgent=/old/agent.sock",
        "IdentityAgent /old/agent.sock",
        "IdentityAgent \"/old/agent.sock\"  # operator's comment",
    ] {
        for unreadable_hook in [false, true] {
            let existing = if unreadable_hook {
                format!("Match host *.mesh\n    ProxyCommand custom-transport %h\n    {line}\n")
            } else {
                golden.replace(
                    "    UpdateHostKeys no\n",
                    &format!("    UpdateHostKeys no\n    {line}\n"),
                )
            };
            std::fs::write(&include, existing).unwrap();
            let (code, _, stderr) = run_with_home(home.path(), &["enable", "--force"]);
            assert_eq!(code, 0, "{line:?}, unreadable={unreadable_hook}: {stderr}");
            assert_eq!(std::fs::read_to_string(&include).unwrap(), golden);
            assert!(
                stderr.contains("/old/agent.sock"),
                "the removed live line must be named: {line:?}, unreadable={unreadable_hook}: {stderr}"
            );
            // The re-run advice names `--identity-agent` on every platform
            // since gortyn/8.3 (F-42 kept it off Windows while the flag was
            // refused there).
            assert!(
                stderr.contains("--identity-agent"),
                "{line:?}, unreadable={unreadable_hook}: {stderr}"
            );
        }
    }
}

/// gortyn/8.3 (P8-20): `enable --identity-agent` on Windows, end to end
/// through the binary. The door is the daemon pipe's `-agent` twin: absent, it
/// refuses before `~/.ssh` is touched; present, it writes the MEASURED form in
/// both blocks and says what it did — and the pipe server at the door's name
/// counts ZERO connects, because the existence check lists the namespace and
/// never opens the pipe (a connect would be a request on the owner's behalf).
#[cfg(windows)]
#[test]
fn identity_agent_on_windows_checks_the_door_pipe_by_name_and_writes_the_measured_form() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let home = tempfile::tempdir().unwrap();
    let stem = format!("proxenos-cli-door-{}", std::process::id());
    let daemon = format!(r"\\.\pipe\{stem}");
    let door = format!("{daemon}-agent");
    let include = home.path().join(".ssh").join("config.d").join("proxenos");

    // proxd running WITHOUT the forward seat: no twin.
    let (code, _, stderr) = run_with_home(
        home.path(),
        &["--pipe", &daemon, "enable", "--identity-agent"],
    );
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("does not exist"), "{stderr}");
    assert!(stderr.contains(&door), "{stderr}");
    assert!(
        !home.path().join(".ssh").exists(),
        "refused before touching ~/.ssh"
    );

    // A server at the door's name that COUNTS connects, on its own runtime.
    let count = Arc::new(AtomicUsize::new(0));
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let counted = count.clone();
    let server_door = door.clone();
    let server = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let server = tokio::net::windows::named_pipe::ServerOptions::new()
                .first_pipe_instance(true)
                .create(&server_door)
                .unwrap();
            ready_tx.send(()).unwrap();
            // Long enough for a cold `enable` (Defender scans a fresh binary).
            if tokio::time::timeout(std::time::Duration::from_secs(60), server.connect())
                .await
                .is_ok_and(|connected| connected.is_ok())
            {
                counted.fetch_add(1, Ordering::SeqCst);
            }
        });
    });
    ready_rx.recv().unwrap();

    let (code, _, stderr) = run_with_home(
        home.path(),
        &["--pipe", &daemon, "enable", "--identity-agent"],
    );
    assert_eq!(code, 0, "{stderr}");
    let measured = format!("    IdentityAgent \"//./pipe/{stem}-agent\"\n");
    let text = std::fs::read_to_string(&include).unwrap();
    assert_eq!(text.matches(&measured).count(), 2, "{text}");
    // gortyn/phase-8 code security review, W38: both hooks in both blocks
    // carry the daemon pipe fold-proof, never the `\\.\pipe\` spelling
    // KnownHostsCommand's tokenizer would fold to a drive path.
    let hook_pipe = format!(" --pipe \"//./pipe/{stem}\" ");
    assert_eq!(text.matches(&hook_pipe).count(), 4, "{text}");
    assert!(!text.contains(&daemon), "{text}");
    // W32: the Windows success notice says the owner went unchecked.
    assert!(stderr.contains("owner was not checked"), "{stderr}");
    assert!(
        stderr.contains(&format!("//./pipe/{stem}-agent")),
        "the notice names the pipe ssh now points at: {stderr}"
    );
    assert!(
        stderr.contains("proxenos-test-client cap arm-agent-forward <SEAT_UUID>"),
        "{stderr}"
    );
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(
        count.load(Ordering::SeqCst),
        0,
        "enable CONNECTED to the door's pipe"
    );
    // Release the server (its connect wait ends on the timeout or this open)
    // and prove the counter counts: one real open is one count.
    let _client = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&door)
        .expect("the counting server accepts a real open");
    server.join().unwrap();
    assert_eq!(
        count.load(Ordering::SeqCst),
        1,
        "the instrument counts a real open"
    );
}

/// `enable --identity-agent` end to end, through the binary: every refusal
/// comes BEFORE `~/.ssh` is touched, and success says the two things an
/// operator must be told — what was replaced, and that arming is separate.
#[cfg(unix)]
#[test]
fn identity_agent_refuses_without_a_door_and_says_what_it_did_with_one() {
    let home = tempfile::tempdir().unwrap();
    let state = home.path().join("state");
    // A PRIVATE runtime dir of its own, as on a real seat — never the state dir.
    let runtime = home.path().join("runtime");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::create_dir_all(&runtime).unwrap();
    {
        // 0700, as proxd requires of it: `create_dir_all` leaves the umask's mode.
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let state_arg = state.to_str().unwrap();
    let include = home.path().join(".ssh/config.d/proxenos");

    // proxd not running: no discovery file.
    let (code, _, stderr) = run_with_home(
        home.path(),
        &["--state-dir", state_arg, "enable", "--identity-agent"],
    );
    assert_eq!(code, 1, "{stderr}");
    assert!(
        stderr.contains("is proxd running with this state dir?"),
        "{stderr}"
    );
    assert!(
        !home.path().join(".ssh").exists(),
        "refused before touching ~/.ssh"
    );

    // proxd running WITHOUT the forward seat: a socket path, no door beside it.
    // The discovery file ends in a newline, as the daemon writes it.
    let ipc = runtime.join("proxenos-501.sock");
    std::fs::write(state.join("socket-path"), format!("{}\n", ipc.display())).unwrap();
    let (code, _, stderr) = run_with_home(
        home.path(),
        &["--state-dir", state_arg, "enable", "--identity-agent"],
    );
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("does not exist"), "{stderr}");
    assert!(
        !home.path().join(".ssh").exists(),
        "refused before touching ~/.ssh"
    );

    // The door exists: the line is written, in both blocks, and stderr carries
    // the replacement statement and the arm command.
    let door = runtime.join("proxenos-501-agent.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&door).unwrap();
    // A socket proxd did NOT open — still at the umask's mode — refuses, and
    // nothing is written: anyone who can write the directory can bind one.
    let (code, _, stderr) = run_with_home(
        home.path(),
        &["--state-dir", state_arg, "enable", "--identity-agent"],
    );
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("exactly 600"), "{stderr}");
    assert!(
        !home.path().join(".ssh").exists(),
        "refused before touching ~/.ssh"
    );
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&door, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let (code, _, stderr) = run_with_home(
        home.path(),
        &["--state-dir", state_arg, "enable", "--identity-agent"],
    );
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stderr.contains("BEFORE unsetting the daemon's forward seat"),
        "{stderr}"
    );
    let text = std::fs::read_to_string(&include).unwrap();
    assert_eq!(
        text.matches(&format!("    IdentityAgent \"{}\"\n", door.display()))
            .count(),
        2,
        "{text}"
    );
    assert!(stderr.contains("instead of your own ssh-agent"), "{stderr}");
    assert!(
        stderr.contains("proxenos-test-client cap arm-agent-forward <SEAT_UUID>"),
        "{stderr}"
    );

    // `--socket` yields the door directly — no `--state-dir` needed, and the
    // same include (the hooks differ by the flag they carry, so --force).
    let (code, _, stderr) = run_with_home(
        home.path(),
        &[
            "--socket",
            ipc.to_str().unwrap(),
            "enable",
            "--identity-agent",
            "--force",
        ],
    );
    assert_eq!(code, 0, "{stderr}");

    // The documented bare `enable --force` upgrade step would drop the live
    // line: it must SAY so.
    let (code, _, stderr) = run_with_home(
        home.path(),
        &["--state-dir", state_arg, "enable", "--force"],
    );
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.contains("WITHOUT --identity-agent"), "{stderr}");
    assert!(
        !std::fs::read_to_string(&include)
            .unwrap()
            .contains("\n    IdentityAgent \"")
    );
    // ...and turning it back on names that direction too.
    let (code, _, stderr) = run_with_home(
        home.path(),
        &[
            "--state-dir",
            state_arg,
            "enable",
            "--force",
            "--identity-agent",
        ],
    );
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.contains("no longer serves those hosts"), "{stderr}");

    // A REFUSED regenerate claims nothing. The include is now a symlink (a
    // dotfiles-managed config), which `enable` refuses to replace — after it
    // has already worked out that the live line would go. Saying "the
    // IdentityAgent line is gone" here would be false: the file still has it.
    let real = home.path().join("dotfiles-proxenos");
    std::fs::rename(&include, &real).unwrap();
    std::os::unix::fs::symlink(&real, &include).unwrap();
    let (code, _, stderr) = run_with_home(
        home.path(),
        &["--state-dir", state_arg, "enable", "--force"],
    );
    assert_eq!(code, 1, "{stderr}");
    assert!(
        stderr.contains("refusing to replace symbolic link"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("warning:"),
        "a refused run changed nothing: {stderr}"
    );
    assert!(
        std::fs::read_to_string(&real)
            .unwrap()
            .contains("\n    IdentityAgent \"")
    );
}

/// A door path this RENDERER accepts must be one the reader vouches for, and
/// the change warning must take the destination this call validated — never a
/// re-parse of our own output. Reading it back made "a value the reader does
/// not model" indistinguishable from "no line", so moving to such a door
/// announced the line as GONE while writing it.
///
/// An apostrophe is the case: `quoted_arg` does not refuse it, and inside the
/// double quotes this tool writes it is literal (MEASURED —
/// `IdentityAgent "/r/o'brien/x.sock"` resolves through `ssh -G` with the
/// apostrophe intact).
#[cfg(unix)]
#[test]
fn a_door_path_the_renderer_accepts_is_never_announced_as_a_removal() {
    use std::os::unix::fs::PermissionsExt as _;

    let home = tempfile::tempdir().unwrap();
    let state = home.path().join("state");
    std::fs::create_dir_all(&state).unwrap();
    let state_arg = state.to_str().unwrap().to_owned();
    let include = home.path().join(".ssh/config.d/proxenos");

    // Two private runtime directories; the second's NAME carries an apostrophe,
    // so the door derived beside its socket does too.
    let mut doors = Vec::new();
    for name in ["runtime", "run'time"] {
        let runtime = home.path().join(name);
        std::fs::create_dir_all(&runtime).unwrap();
        std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700)).unwrap();
        let ipc = runtime.join("proxenos-501.sock");
        std::fs::write(state.join("socket-path"), format!("{}\n", ipc.display())).unwrap();
        let door = runtime.join("proxenos-501-agent.sock");
        let listener = std::os::unix::net::UnixListener::bind(&door).unwrap();
        std::fs::set_permissions(&door, std::fs::Permissions::from_mode(0o600)).unwrap();
        doors.push((door, listener));
    }
    // `socket-path` now names the apostrophe runtime; point it back for the
    // first write, then forward again for the move.
    let ordinary = doors[0].0.clone();
    let apostrophe = doors[1].0.clone();
    assert!(
        apostrophe.to_str().unwrap().contains('\''),
        "the fixture must actually carry an apostrophe: {}",
        apostrophe.display()
    );

    let point_at = |door: &std::path::Path| {
        let ipc = door.parent().unwrap().join("proxenos-501.sock");
        std::fs::write(state.join("socket-path"), format!("{}\n", ipc.display())).unwrap();
    };

    point_at(&ordinary);
    let (code, _, stderr) = run_with_home(
        home.path(),
        &["--state-dir", &state_arg, "enable", "--identity-agent"],
    );
    assert_eq!(code, 0, "{stderr}");

    point_at(&apostrophe);
    let (code, _, stderr) = run_with_home(
        home.path(),
        &[
            "--state-dir",
            &state_arg,
            "enable",
            "--force",
            "--identity-agent",
        ],
    );
    assert_eq!(code, 0, "{stderr}");

    // The live line IS written, with the apostrophe intact...
    let written = std::fs::read_to_string(&include).unwrap();
    assert!(
        written.contains(&format!("IdentityAgent \"{}\"", apostrophe.display())),
        "the apostrophe door must be written: {written}"
    );
    // ...so the warning names a MOVE, and never a removal.
    assert!(
        stderr.contains("DIFFERENT host agent door"),
        "a moved door must be announced as a move: {stderr}"
    );
    // The removal arm's own words — not the success notice's, which
    // legitimately explains what happens once a door IS gone.
    assert!(
        !stderr.contains("regenerated WITHOUT --identity-agent")
            && !stderr.contains("the IdentityAgent line ("),
        "the line was written; announcing it as gone is false: {stderr}"
    );
    assert!(
        !stderr.contains("this tool did not write"),
        "this tool DID write it: {stderr}"
    );
}

/// gortyn/4.6 review F-41: the include MAIN wrote (the gortyn/2.2 template,
/// frozen here verbatim with its `--state-dir`) never reproduces under this
/// build's template, so the documented upgrade step — a bare `enable --force`
/// — takes the neutral arm. That arm must still NAME the `--state-dir` it is
/// dropping: without it every later dial looks for proxd at the default state
/// dir and refuses `unavailable`. The old include is only read as TEXT, so
/// this runs on every lane.
#[test]
fn a_forced_upgrade_over_mains_include_names_the_dropped_state_dir() {
    let home = tempfile::tempdir().unwrap();
    let include = home.path().join(".ssh/config.d/proxenos");
    std::fs::create_dir_all(include.parent().unwrap()).unwrap();
    std::fs::write(
        &include,
        mains_include(
            "/opt/proxenos/bin/proxenos-ssh",
            " --state-dir \"/srv/proxd-state\"",
        ),
    )
    .unwrap();
    let (code, _, stderr) = run_with_home(home.path(), &["enable", "--force"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stderr.contains("replaced content this tool did not write"),
        "main's include takes the neutral arm: {stderr}"
    );
    assert!(
        stderr.contains("DIFFERENT daemon flags") && stderr.contains("/srv/proxd-state"),
        "the dropped --state-dir must be named: {stderr}"
    );
}

/// `render_include` as main shipped it (gortyn/2.2 .. gortyn/4.3), for `exe`
/// and the rendered `flags` (leading space included).
fn mains_include(exe: &str, flags: &str) -> String {
    let body = format!(
        "    ProxyCommand \"{exe}\"{flags} dial \"%h\"\n\
         \x20   KnownHostsCommand \"{exe}\"{flags} known-hosts \"%h\"\n\
         \x20   StrictHostKeyChecking yes\n\
         \x20   UpdateHostKeys no\n"
    );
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
    )
}

/// Both doors refuse a host argument that is not a plain hostname — exit 255,
/// ONE escaped stderr line, before any daemon discovery — where `known-hosts`
/// still answers "not ours" (exit 0) for a plain name that is not a uuid
/// (`a_non_uuid_token_answers_before_any_connect`). Each row is a token a
/// hostile `HostName` could put into `%h` — or, a zoned IPv6 link-local, an
/// operator's own name under a broader Match, refused all the same by decision.
#[test]
fn a_host_argument_that_is_not_a_plain_hostname_refuses_on_both_doors() {
    let refused = [
        "a\"b.mesh",
        "x\"|touch pwned|\".mesh",
        "a'b.mesh",
        "$(id).mesh",
        "`id`.mesh",
        "a b.mesh",
        "a\\b.mesh",
        "a;b.mesh",
        "a.mesh\n",
        "ü.mesh",
        // Not `.mesh`, and refused all the same (`HostRefusal::NotPlain`).
        "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.me\"sh",
        "fe80::1%en0", // private-address: fixture
    ];
    for sub in ["dial", "known-hosts"] {
        for (host, end) in refused.iter().flat_map(|h| HOST_SPELLINGS.map(|e| (*h, e))) {
            let args = [&["--state-dir", "/nonexistent", sub], end, &[host]].concat();
            let (code, stdout, stderr) = run(&args);
            assert_eq!(code, 255, "{sub} {host:?}: {stderr}");
            assert!(stdout.is_empty(), "{sub} {host:?}: {stdout}");
            assert!(
                stderr.starts_with("proxenos-ssh: refusing host argument")
                    && stderr.contains("not a plain hostname"),
                "{sub} {host:?}: {stderr}"
            );
            assert_eq!(
                stderr.lines().count(),
                1,
                "{sub} {host:?}: ONE line: {stderr:?}"
            );
            assert!(
                !stderr.contains("socket-path") && !stderr.contains("connect"),
                "{sub} {host:?}: refused before any discovery: {stderr}"
            );
        }
    }
}

/// A second positional argument is a usage error (exit 2) on both doors. On
/// Windows, where ProxyCommand runs with no shell, a `"` in a HostName can
/// split `"%h"` into two arguments; the second must never be read as a host.
#[test]
fn a_second_host_argument_is_a_usage_error_on_both_doors() {
    let seat = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh";
    for sub in ["dial", "known-hosts"] {
        for split in [[seat, "extra"], ["x", seat]] {
            for end in HOST_SPELLINGS {
                let args = [&["--state-dir", "/nonexistent", sub], end, &split].concat();
                let (code, stdout, stderr) = run(&args);
                assert_eq!(code, 2, "{args:?}: {stderr}");
                assert!(stdout.is_empty(), "{args:?}");
                assert!(stderr.contains("unexpected argument"), "{args:?}: {stderr}");
            }
        }
    }
}

/// The Windows split, closed by `--`. MEASURED on Windows OpenSSH 9.5p2: a
/// HostName ending `.mesh" --state-dir=C:/probe-nx.mesh` splits `"%h"`, and
/// clap read the appended piece as a FLAG after a valid uuid (a `--pipe=`
/// would redirect the dial). After `--` it is a second positional: a usage
/// error on both doors, before any daemon discovery. The Unix contrast row
/// proves the instrument: without `--`, the appended flag IS honoured.
#[test]
fn after_the_end_of_options_an_appended_flag_is_a_usage_error_on_both_doors() {
    let seat = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh";
    for sub in ["dial", "known-hosts"] {
        // No leading `--state-dir` beside the appended one: were it read as a
        // flag, clap's "used multiple times" would also exit 2 — a false pass.
        for appended in ["--pipe=x", "--state-dir=/nonexistent-appended"] {
            let args = [sub, "--", seat, appended];
            let (code, stdout, stderr) = run(&args);
            assert_eq!(code, 2, "{args:?}: {stderr}");
            assert!(stdout.is_empty(), "{args:?}");
            assert!(
                stderr.contains(&format!("unexpected argument '{appended}'")),
                "{args:?}: {stderr}"
            );
            assert!(
                !stderr.contains("socket-path") && !stderr.contains("connect"),
                "{args:?}: no daemon discovery: {stderr}"
            );
        }
        #[cfg(unix)]
        {
            let (code, _, stderr) = run(&[sub, seat, "--state-dir=/nonexistent-appended"]);
            assert_eq!(code, 255, "{sub}: {stderr}");
            assert!(
                stderr.contains("/nonexistent-appended/socket-path"),
                "{sub}: without `--` the appended flag is read as one: {stderr}"
            );
        }
    }
}

/// A plain `enable` over the include 0.27.0 through 0.29.0 wrote (frozen
/// below) for EXACTLY the exe, flags and door it would write upgrades it and
/// says so in one line. The same include for other flags, with a door this
/// call does not write, or hand-edited, still refuses without `--force`;
/// `--force` then takes the precise arm for the first two — the file is read
/// as ours, so it ALSO says the quoting was upgraded, beside the flag or door
/// warning — and the neutral one for the edit. The old include is only read
/// as TEXT: every lane.
#[test]
fn a_plain_enable_upgrades_the_pre_fix_include_it_would_have_written() {
    let home = tempfile::tempdir().unwrap();
    let state = home.path().join("selfhost-state");
    let state = state.to_str().unwrap();
    // What this build writes for the same flags, from a second HOME, and the
    // exe it names: "exactly" includes the executable path.
    let fresh = tempfile::tempdir().unwrap();
    let (code, _, stderr) = run_with_home(fresh.path(), &["--state-dir", state, "enable"]);
    assert_eq!(code, 0, "{stderr}");
    let golden = std::fs::read_to_string(fresh.path().join(".ssh/config.d/proxenos")).unwrap();
    let open = golden.find("ProxyCommand \"").unwrap() + "ProxyCommand \"".len();
    let exe = &golden[open..open + golden[open..].find('"').unwrap()];

    let include = home.path().join(".ssh/config.d/proxenos");
    std::fs::create_dir_all(include.parent().unwrap()).unwrap();
    let flags = format!(" --state-dir \"{state}\"");
    let plain = ["--state-dir", state, "enable"];
    let forced = ["--state-dir", state, "enable", "--force"];

    let old = pre_fix_include(exe, &flags, None);
    std::fs::write(&include, &old).unwrap();
    let (code, _, stderr) = run_with_home(home.path(), &plain);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stderr.contains("was written by an earlier proxenos-ssh, in a form in which")
            && stderr.contains("could break out of")
            && stderr.contains("it has been updated"),
        "{stderr}"
    );
    assert_eq!(stderr.lines().count(), 1, "ONE line: {stderr}");
    assert_eq!(std::fs::read_to_string(&include).unwrap(), golden);

    // (case, the pre-fix file, what `--force` must then say)
    let cases = [
        (
            "other flags",
            pre_fix_include(exe, " --state-dir \"/srv/other-state\"", None),
            "regenerated with DIFFERENT daemon flags",
        ),
        (
            "a door this call does not write",
            pre_fix_include(exe, &flags, Some("/old/agent.sock")),
            "regenerated WITHOUT",
        ),
        (
            "a hand edit",
            old.replacen("UpdateHostKeys no", "UpdateHostKeys  no", 1),
            "replaced content this tool did not write",
        ),
    ];
    for (case, file, forced_says) in cases {
        assert_ne!(file, old, "{case}: the fixture must differ");
        std::fs::write(&include, &file).unwrap();
        let (code, _, stderr) = run_with_home(home.path(), &plain);
        assert_eq!(code, 1, "{case}: {stderr}");
        assert!(stderr.contains("--force"), "{case}: {stderr}");
        assert_eq!(std::fs::read_to_string(&include).unwrap(), file, "{case}");
        let (code, _, stderr) = run_with_home(home.path(), &forced);
        assert_eq!(code, 0, "{case}: {stderr}");
        assert!(stderr.contains(forced_says), "{case}: {stderr}");
        assert_eq!(
            stderr.contains("did not write"),
            case == "a hand edit",
            "{case}: {stderr}"
        );
        assert_eq!(
            stderr.contains("could break out of") && stderr.contains("it has been updated"),
            case != "a hand edit",
            "{case}: a pre-fix include read as ours is told it was upgraded: {stderr}"
        );
        assert_eq!(std::fs::read_to_string(&include).unwrap(), golden, "{case}");
    }
}

/// `dial` says, in ONE stderr line, when the include `enable` writes carries a
/// hook line in a form this build no longer writes — and names the exact
/// command: the include's own daemon flags, `--identity-agent` for a live
/// door line, and `--force` only where a plain `enable` will not apply
/// (another executable, a hand edit). It then dials as if nothing were
/// said (here it reaches daemon discovery, which fails: there is no daemon).
/// A current or an absent include says nothing, and `known-hosts` never
/// says it (ssh would print it twice).
#[test]
fn dial_warns_once_about_a_stale_include_and_proceeds() {
    let seat = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh";
    #[cfg(unix)]
    let (flag, endpoint, needle) = (
        "--state-dir",
        "/nonexistent".to_owned(),
        "/nonexistent/socket-path".to_owned(),
    );
    #[cfg(windows)]
    let (flag, endpoint, needle) = {
        let pipe = format!(r"\\.\pipe\proxenos-nonexistent-{}", std::process::id());
        ("--pipe", pipe.clone(), pipe)
    };
    // The executable a fresh `enable` names — what a plain update needs.
    let fresh = tempfile::tempdir().unwrap();
    let (code, _, stderr) = run_with_home(fresh.path(), &["enable"]);
    assert_eq!(code, 0, "{stderr}");
    let current = std::fs::read_to_string(fresh.path().join(".ssh/config.d/proxenos")).unwrap();
    let open = current.find("ProxyCommand \"").unwrap() + "ProxyCommand \"".len();
    let this_exe = &current[open..open + current[open..].find('"').unwrap()];

    let flags = " --state-dir \"/srv/proxd-state\"";
    let stale = pre_fix_include(this_exe, flags, None);
    let elsewhere = pre_fix_include("/opt/proxenos/bin/proxenos-ssh", flags, None);
    let hand_edited = stale.replacen("UpdateHostKeys no", "UpdateHostKeys  no", 1);
    assert_ne!(hand_edited, stale, "the fixture must actually edit");
    let with_door = pre_fix_include(this_exe, flags, Some("/old/agent.sock"));
    let command = "re-run: proxenos-ssh --state-dir \"/srv/proxd-state\" enable";
    // A door line means `--identity-agent` on every platform (gortyn/8.3).
    let door_tail = " --identity-agent";
    // (case, the include on disk, if any, the command the line ends with)
    let cases: [(&str, Option<&str>, Option<String>); 6] = [
        ("stale, this exe", Some(&stale), Some(command.to_owned())),
        (
            "stale, another exe",
            Some(&elsewhere),
            Some(format!("{command} --force")),
        ),
        (
            "stale, hand-edited",
            Some(&hand_edited),
            Some(format!("{command} --force")),
        ),
        (
            "stale, live door",
            Some(&with_door),
            Some(format!("{command}{door_tail}")),
        ),
        ("current", Some(&current), None),
        ("absent", None, None),
    ];
    for (case, include, warning) in cases {
        let home = tempfile::tempdir().unwrap();
        // Joined per component, as `enable::include_path` does: the warning
        // prints the path with Windows separators, so the expectation must too.
        let path = home.path().join(".ssh").join("config.d").join("proxenos");
        if let Some(text) = include {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        }
        let dial = [flag, endpoint.as_str(), "dial", "--", seat];
        let (code, stdout, stderr) = run_with_home(home.path(), &dial);
        assert_eq!(code, 255, "{case}: {stderr}");
        assert!(stdout.is_empty(), "{case}");
        assert!(
            stderr.contains(&needle),
            "{case}: the dial proceeds to discovery: {stderr}"
        );
        let lines: Vec<&str> = stderr.lines().collect();
        match &warning {
            Some(tail) => {
                assert_eq!(lines.len(), 2, "{case}: ONE warning line: {stderr}");
                let line = lines[0];
                assert!(
                    line.starts_with(&format!(
                        "proxenos-ssh: warning: {} (if your ssh config includes it) was \
                         written by an earlier proxenos-ssh; ",
                        path.display()
                    )),
                    "{case}: {line}"
                );
                assert!(line.ends_with(tail.as_str()), "{case}: {line} !~ {tail}");
            }
            None => assert_eq!(lines.len(), 1, "{case}: silent: {stderr}"),
        }
        let known = [flag, endpoint.as_str(), "known-hosts", "--", seat];
        let (_, _, stderr) = run_with_home(home.path(), &known);
        assert!(
            !stderr.contains("was written by an earlier"),
            "{case}: known-hosts stays silent: {stderr}"
        );
    }
}

/// future/0129: the `IdentityAgent` line is frozen at `enable` time, so a
/// daemon that restarts under another runtime directory leaves it naming
/// nothing, and ssh then offers `.mesh` hosts no keys at all. `dial` names
/// both doors and the command, once, and the dial itself is unchanged.
#[cfg(unix)]
#[test]
fn dial_warns_about_a_moved_door_and_proceeds() {
    use std::os::unix::fs::PermissionsExt as _;

    let seat = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh";
    let home = tempfile::tempdir().unwrap();
    let state = home.path().join("state");
    let before = home.path().join("before");
    let after = home.path().join("after");
    for dir in [&state, &before, &after] {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let state_arg = state.to_str().unwrap();
    let include = home.path().join(".ssh/config.d/proxenos");
    let discover = |runtime: &Path| {
        let ipc = runtime.join("proxenos-501.sock");
        std::fs::write(state.join("socket-path"), format!("{}\n", ipc.display())).unwrap();
        ipc
    };

    // The door proxd opened under `before`, as `enable` saw it.
    discover(&before);
    let door = before.join("proxenos-501-agent.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&door).unwrap();
    std::fs::set_permissions(&door, std::fs::Permissions::from_mode(0o600)).unwrap();
    let (code, _, stderr) = run_with_home(
        home.path(),
        &["--state-dir", state_arg, "enable", "--identity-agent"],
    );
    assert_eq!(code, 0, "{stderr}");
    let live = std::fs::read_to_string(&include).unwrap();
    let (code, _, stderr) = run_with_home(
        home.path(),
        &["--state-dir", state_arg, "enable", "--force"],
    );
    assert_eq!(code, 0, "{stderr}");
    let commented = std::fs::read_to_string(&include).unwrap();
    // The executable `enable` names, for the stale-template case.
    let open = live.find("ProxyCommand \"").unwrap() + "ProxyCommand \"".len();
    let this_exe = &live[open..open + live[open..].find('"').unwrap()];
    let flags = format!(" --state-dir \"{state_arg}\"");
    let stale = pre_fix_include(this_exe, &flags, Some(door.to_str().unwrap()));
    let moved = after.join("proxenos-501-agent.sock");
    // (the paths it names, the command it ends with)
    type WarningLine = (Vec<String>, String);
    // Each warning line is pinned by what it must NAME and the command it ends
    // with, never by its prose, so a re-word touches no test.
    let moved_line = (
        vec![
            include.display().to_string(),
            door.display().to_string(),
            moved.display().to_string(),
        ],
        format!(
            "re-run: proxenos-ssh{flags} enable --force --identity-agent \
             (or `enable --force` without the flag to drop the line)"
        ),
    );
    let stale_line = |tail: &str| {
        (
            vec!["was written by an earlier proxenos-ssh".to_owned()],
            format!("re-run: proxenos-ssh{flags} enable --identity-agent{tail}"),
        )
    };

    // (case, the include, the runtime dir proxd now runs under, the warning lines)
    let cases: [(&str, &str, &Path, Vec<WarningLine>); 5] = [
        ("moved", &live, &after, vec![moved_line.clone()]),
        ("not moved", &live, &before, vec![]),
        ("no live line", &commented, &after, vec![]),
        // A plain `enable` cannot update to another door, so the stale line
        // asks for `--force` too: both lines name one command.
        (
            "stale and moved",
            &stale,
            &after,
            vec![stale_line(" --force"), moved_line],
        ),
        ("stale, not moved", &stale, &before, vec![stale_line("")]),
    ];
    for (case, text, runtime, warnings) in cases {
        std::fs::write(&include, text).unwrap();
        let ipc = discover(runtime);
        let dial = ["--state-dir", state_arg, "dial", "--", seat];
        let (code, stdout, stderr) = run_with_home(home.path(), &dial);
        assert_eq!(code, 255, "{case}: {stderr}");
        assert!(stdout.is_empty(), "{case}");
        let lines: Vec<&str> = stderr.lines().collect();
        assert_eq!(lines.len(), warnings.len() + 1, "{case}: {stderr}");
        assert!(
            lines[warnings.len()].contains(&format!("connect to proxd at {}", ipc.display())),
            "{case}: the dial proceeds to the connect: {stderr}"
        );
        for (line, (names, tail)) in lines.iter().zip(&warnings) {
            assert!(
                line.starts_with("proxenos-ssh: warning: "),
                "{case}: {line}"
            );
            for name in names {
                assert!(line.contains(name.as_str()), "{case}: {line} names {name}");
            }
            assert!(line.ends_with(tail.as_str()), "{case}: {line} !~ {tail}");
        }
        let known = ["--state-dir", state_arg, "known-hosts", "--", seat];
        let (_, _, stderr) = run_with_home(home.path(), &known);
        assert!(
            !stderr.contains("warning"),
            "{case}: known-hosts stays silent: {stderr}"
        );
    }

    // No discovery file: nothing to compare, and the dial names the file.
    std::fs::write(&include, &live).unwrap();
    let empty = home.path().join("no-daemon");
    std::fs::create_dir_all(&empty).unwrap();
    let dial = ["--state-dir", empty.to_str().unwrap(), "dial", "--", seat];
    let (code, _, stderr) = run_with_home(home.path(), &dial);
    assert_eq!(code, 255, "{stderr}");
    assert_eq!(stderr.lines().count(), 1, "silent: {stderr}");
    assert!(stderr.contains("socket-path"), "{stderr}");
}

/// `render_include` as 0.27.0 through 0.29.0 wrote it (the gortyn/4.4
/// template, unchanged since e263b8cb), FROZEN from 0.29.0's own `enable` output and only
/// parameterized: `exe`, the rendered `flags` (leading space included) and an
/// optional live door. `"%h"` under the `!*\"*` Match line.
fn pre_fix_include(exe: &str, flags: &str, door: Option<&str>) -> String {
    let door_line = door
        .map(|door| format!("    IdentityAgent \"{door}\"\n"))
        .unwrap_or_default();
    let body = format!(
        "    ProxyCommand \"{exe}\"{flags} dial \"%h\"\n\
         \x20   KnownHostsCommand \"{exe}\"{flags} known-hosts \"%h\"\n\
         \x20   StrictHostKeyChecking yes\n\
         \x20   UpdateHostKeys no\n\
         {door_line}"
    );
    let comment = if door.is_some() {
        "    # IdentityAgent above is LIVE (`enable --identity-agent`): for hosts named\n\
         \x20   # `*.mesh`, ssh asks the Proxenos host agent door instead of your own\n\
         \x20   # agent, and only the keys the key-holding seat's grant covers are\n\
         \x20   # offered. It loses to any IdentityAgent ssh obtained EARLIER: a short\n\
         \x20   # alias under a `Host *` IdentityAgent of yours keeps your agent unless\n\
         \x20   # the alias's own block carries this line above that `Host *`. The path\n\
         \x20   # is FIXED here, unlike the hooks above, which re-read the daemon's\n\
         \x20   # socket path on every dial: re-run `enable --force --identity-agent` if\n\
         \x20   # proxd's socket path changes. Regenerate WITHOUT the flag to remove it --\n\
         \x20   # and do that BEFORE unsetting the daemon's forward seat, or this line\n\
         \x20   # points at nothing and hides your own agent's keys from `.mesh` hosts.\n"
    } else {
        "    # IdentityAgent: not set. `proxenos-ssh enable --identity-agent` writes a\n\
         \x20   # live line here pointing ssh at this seat's host agent door, which\n\
         \x20   # forwards signing to a key-holding seat under its grant. The door's\n\
         \x20   # socket exists only while proxd runs with `ssh_agent_forward_seat` set,\n\
         \x20   # and it serves only once ARMED; a live line REPLACES your own agent for\n\
         \x20   # hosts named `*.mesh`. Until then ssh's own agent applies.\n"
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
{body}{comment}    #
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
