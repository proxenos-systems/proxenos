// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxd join` and `proxd leave`, in process: every refusal, the
//! confirmation's silence before a match, the root refusals, G1, the
//! exclusion, and leave's ownership checks.

use super::rig::{Member, Rig, relay, snapshot_under, tree};
use super::*;

use base64::Engine as _;

fn block(root: &[u8], snapshot: &[u8], extra: &str) -> String {
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    format!(
        "{}\nroot-pub {}\nsnapshot {}\n{extra}",
        intake::BLOCK_HEADER,
        b64(root),
        b64(snapshot)
    )
}

/// What one join run printed and returned, its error text included.
struct Run {
    result: Result<()>,
    /// stdout, then the error chain as `main` prints it, then every prompt.
    all_output: String,
    prompts: Vec<String>,
}

/// Run a join with `text` on stdin; `typed` is the unattended argument, or
/// with `None` the prompt answers `answer` (`None` = no terminal).
fn run_join(rig: &Rig, text: &str, typed: Option<&str>, answer: Option<&str>) -> Run {
    let mut out = Vec::new();
    let mut prompts = Vec::new();
    let mut prompt = |shown: &str| -> Result<Option<String>> {
        prompts.push(shown.to_string());
        Ok(answer.map(str::to_string))
    };
    let result = join(
        &rig.state_dir,
        &[Input::Stdin],
        typed,
        &mut text.as_bytes(),
        &mut prompt,
        &mut out,
    );
    let mut all_output = String::from_utf8(out).unwrap();
    if let Err(e) = &result {
        all_output.push_str(&format!("\nError: {e:?}"));
    }
    all_output.push_str(&prompts.join("\n"));
    Run {
        result,
        all_output,
        prompts,
    }
}

fn fp(root: &[u8]) -> String {
    confirm::fingerprint(root)
}

fn err_text(run: &Run) -> String {
    format!("{:#}", run.result.as_ref().expect_err("refused"))
}

/// The computed fingerprint, in every grouping a person or a log could show
/// it, appears nowhere in `output` (case-insensitive). Four-character groups
/// alone are not searched: a 64-hex endpoint id in a refusal would contain
/// one by chance about once in 270 runs.
fn assert_no_fingerprint(output: &str, root: &[u8]) {
    let spaced = fp(root);
    let bare = spaced.replace(' ', "");
    let haystack = output.to_ascii_lowercase();
    for needle in [
        spaced.as_str(),
        bare.as_str(),
        &bare[..8],
        &bare[8..],
        &spaced[..9],
        &spaced[10..],
    ] {
        assert!(
            !haystack.contains(needle),
            "the fingerprint ({needle}) was shown before a match:\n{output}"
        );
    }
}

#[test]
fn a_join_installs_prints_the_lines_and_the_join_code() {
    let rig = Rig::new();
    let snapshot = rig.plain_snapshot();
    let root = rig.root_pub();
    let run = run_join(&rig, &block(&root, &snapshot, ""), Some(&fp(&root)), None);
    run.result.unwrap();

    assert_eq!(std::fs::read(rig.path("root-pub.sec1")).unwrap(), root);
    assert_eq!(std::fs::read(rig.path("snapshot.bin")).unwrap(), snapshot);
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(rig.path("join-install.json")).unwrap()).unwrap();
    assert_eq!(record["state"], "installed");
    assert!(run.prompts.is_empty(), "the argument form asks nothing");

    let code = code::join_code(&snapshot, &rig.me.endpoint_id);
    let out = &run.all_output;
    assert!(
        out.ends_with(&format!("    {code}\n")),
        "the code comes last:\n{out}"
    );
    assert!(out.contains(&format!("Root key confirmed ({}).", fp(&root))));
    // No relay: LAN discovery on, under [mesh] and before the first peer
    // entry (rr-join-j2-lan-1); the Mac comment exactly on macOS.
    let mesh_at = out.find("[mesh]\n").expect("[mesh]");
    let lan_at = out
        .find("\nlan_discovery = true\n")
        .expect("lan_discovery printed");
    let peers_at = out.find("[[mesh.peers]]").expect("a peer entry");
    assert!(mesh_at < lan_at && lan_at < peers_at, "{out}");
    assert_eq!(
        out.contains("# On a Mac this turns on LAN discovery"),
        cfg!(target_os = "macos"),
        "{out}"
    );
    assert!(
        !out.contains(config_lines::IGNORED_HINT),
        "no hint, none ignored: {out}"
    );
    // No relay: this machine's peers, and its own entry for them.
    let other = proxenos_types::hex(&Member::other(1).endpoint_id);
    assert!(
        out.contains(&format!("[[mesh.peers]]\nendpoint_id = \"{other}\"")),
        "{out}"
    );
    assert!(out.contains(&format!(
        "# endpoint_id = \"{}\"",
        proxenos_types::hex(&rig.me.endpoint_id)
    )));
}

/// rr-join-q5-1: asked on the terminal, the person sees nothing of the
/// root before the match; after it, the fingerprint.
#[test]
fn the_prompt_shows_nothing_of_the_root_and_a_match_installs() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let typed = fp(&root).to_uppercase().replace(' ', "");
    let run = run_join(
        &rig,
        &block(&root, &rig.plain_snapshot(), ""),
        None,
        Some(&typed),
    );
    run.result.unwrap();
    assert_eq!(run.prompts, vec![confirm::PROMPT.to_string()]);
    assert_no_fingerprint(&run.prompts.join(""), &root);
    assert!(rig.path("root-pub.sec1").exists());
}

/// rr-join-q5-1's pin: a wrong entry, by argument or at the prompt, prints
/// only that it did not match: the computed fingerprint appears nowhere in
/// the output, and nothing is written.
#[test]
fn a_wrong_entry_shows_nothing_and_writes_nothing() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let text = block(&root, &rig.plain_snapshot(), "");
    let before = tree(&rig.state_dir);
    let wrong = "0000 0000 0000 0000";
    for run in [
        run_join(&rig, &text, Some(wrong), None),
        run_join(&rig, &text, None, Some(wrong)),
        run_join(&rig, &text, None, Some("")),
    ] {
        assert_eq!(err_text(&run), confirm::NO_MATCH);
        assert_no_fingerprint(&run.all_output, &root);
        assert_eq!(tree(&rig.state_dir), before, "a refused confirmation wrote");
    }
}

#[test]
fn no_terminal_and_no_argument_refuses_naming_the_argument() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let before = tree(&rig.state_dir);
    let run = run_join(&rig, &block(&root, &rig.plain_snapshot(), ""), None, None);
    assert!(
        err_text(&run).contains("--root-fingerprint"),
        "{}",
        err_text(&run)
    );
    assert_no_fingerprint(&run.all_output, &root);
    assert_eq!(tree(&rig.state_dir), before);
}

/// Every refusal before the confirmation: each names its own cause, shows
/// nothing of the received root, and changes nothing.
#[test]
fn a_snapshot_that_is_not_this_machines_refuses_before_the_prompt() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let mut swapped = rig.me.clone();
    swapped.capability_pubkey = Member::other(9).capability_pubkey;
    let mut stolen = Member::other(2);
    stolen.endpoint_id = rig.me.endpoint_id; // another device claiming this endpoint
    let other_root = proxenos_mesh_cert::MeshRoot::generate();
    let cases: Vec<(String, &str)> = vec![
        (
            block(&root, &rig.snapshot(&[Member::other(1)], &[]), ""),
            "does not name this machine",
        ),
        (
            block(&root, &rig.snapshot(&[swapped, Member::other(1)], &[]), ""),
            "binds a different capability key",
        ),
        (
            block(
                &root,
                &snapshot_under(&other_root, std::slice::from_ref(&rig.me), &[]),
                "",
            ),
            "does not verify under the root key given",
        ),
        (
            block(&root, b"not a snapshot at all", ""),
            "not a membership snapshot",
        ),
        (
            block(&root, &rig.snapshot(&[stolen], &[]), ""),
            "binds a different capability key",
        ),
    ];
    let before = tree(&rig.state_dir);
    for (text, want) in cases {
        let run = run_join(&rig, &text, None, Some(&fp(&root)));
        let err = err_text(&run);
        assert!(err.contains(want), "want {want:?}, got {err}");
        assert!(run.prompts.is_empty(), "asked before verifying: {err}");
        assert_no_fingerprint(&run.all_output, &root);
        assert_eq!(tree(&rig.state_dir), before, "{want}");
    }
}

/// A block line the sender chose to be the received root's fingerprint is
/// refused by its number: nothing of it is shown before the confirmation.
#[test]
fn an_unknown_block_line_is_refused_without_echoing_it() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let bare = fp(&root).replace(' ', "");
    let before = tree(&rig.state_dir);
    let run = run_join(
        &rig,
        &block(&root, &rig.plain_snapshot(), &format!("{bare}\n")),
        None,
        Some(&fp(&root)),
    );
    assert!(
        err_text(&run).contains("a line of the join block is not one this build reads"),
        "{}",
        err_text(&run)
    );
    assert!(run.prompts.is_empty(), "asked before refusing");
    assert_no_fingerprint(&run.all_output, &root);
    assert_eq!(tree(&rig.state_dir), before);
}

/// The unknown-line refusal names no line number: the number would count
/// blank lines the sender chose, so it could show a decimal group of the
/// root's fingerprint (here the unknown item sits on physical line 4321).
#[test]
fn an_unknown_line_refusal_names_no_number_the_sender_chose() {
    let rig = Rig::new();
    let root = rig.root_pub();
    // the header, root-pub and snapshot are lines 1-3; blank to 4320
    let text = format!(
        "{}{}unknown-item x\n",
        block(&root, &rig.plain_snapshot(), ""),
        "\n".repeat(4317)
    );
    let run = run_join(&rig, &text, Some(&fp(&root)), None);
    assert!(!err_text(&run).contains("4321"), "{}", err_text(&run));
}

/// Every decode before the confirmation (the block's base64 lines, the
/// snapshot's protobuf) refuses with its own sentence and nothing else: the
/// whole error is that sentence, so nothing of the input's bytes is shown
/// (a protobuf key of 16 decimal digits could be the root's fingerprint).
#[test]
fn a_decode_before_the_prompt_prints_nothing_of_the_input() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let mut key: u64 = 1234567890123456;
    let mut bad_snapshot = Vec::new();
    while key >= 0x80 {
        bad_snapshot.push((key as u8) | 0x80);
        key >>= 7;
    }
    bad_snapshot.push(key as u8);
    let good = block(&root, &rig.plain_snapshot(), "");
    let cases = [
        (
            block(&root, &bad_snapshot, ""),
            "the snapshot given is not a membership snapshot",
        ),
        (
            good.replacen("root-pub ", "root-pub !!", 1),
            "the join block in standard input: the `root-pub` line is not standard base64",
        ),
        (
            good.replacen("snapshot ", "snapshot A=A=", 1),
            "the join block in standard input: the `snapshot` line is not standard base64",
        ),
    ];
    for (text, whole) in cases {
        let run = run_join(&rig, &text, None, Some(&fp(&root)));
        assert_eq!(err_text(&run), whole, "more than the sentence was printed");
        assert!(run.prompts.is_empty());
        assert_no_fingerprint(&run.all_output, &root);
    }
}

#[test]
fn a_join_without_the_machines_keys_refuses() {
    let rig = Rig::new();
    let root = rig.root_pub();
    std::fs::remove_file(rig.path("capability.key")).unwrap();
    let run = run_join(
        &rig,
        &block(&root, &rig.plain_snapshot(), ""),
        Some(&fp(&root)),
        None,
    );
    assert!(err_text(&run).contains("run `proxd identity` first"));
    assert!(
        !rig.path("capability.key").exists(),
        "join never makes a key"
    );
}

/// rr-join-rebuild-1: an installed root refuses a join, the same root and a
/// different one each with its own message.
#[test]
fn an_installed_root_refuses_same_and_different_apart() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let snapshot = rig.plain_snapshot();
    run_join(&rig, &block(&root, &snapshot, ""), Some(&fp(&root)), None)
        .result
        .unwrap();
    let before = tree(&rig.state_dir);

    let same = run_join(&rig, &block(&root, &snapshot, ""), Some(&fp(&root)), None);
    let other_root = proxenos_mesh_cert::MeshRoot::generate();
    let other_pub = other_root.root_public_sec1();
    let other_snapshot = snapshot_under(&other_root, std::slice::from_ref(&rig.me), &[]);
    let different = run_join(
        &rig,
        &block(&other_pub, &other_snapshot, ""),
        Some(&fp(&other_pub)),
        None,
    );
    let refusal = |run: &Run| match run
        .result
        .as_ref()
        .unwrap_err()
        .downcast_ref::<install::RootRefusal>()
    {
        Some(install::RootRefusal::SameRoot(_)) => "same",
        Some(install::RootRefusal::DifferentRoot(_)) => "different",
        None => "not a root refusal",
    };
    assert_eq!(refusal(&same), "same");
    assert_eq!(refusal(&different), "different");
    assert_ne!(err_text(&same), err_text(&different));
    assert!(err_text(&same).contains("has no re-join"));
    assert!(err_text(&different).contains("belongs to another mesh"));
    assert_no_fingerprint(&different.all_output, &other_pub);
    assert_eq!(tree(&rig.state_dir), before);
}

/// G1: a typed trust path that is relative, elsewhere, or a symlink refuses
/// join and leave before any change; the absolute default is accepted.
#[test]
fn typed_trust_paths_other_than_the_defaults_refuse() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let text = block(&root, &rig.plain_snapshot(), "");
    let elsewhere = rig.state_dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("root-pub.sec1"), b"operator's").unwrap();
    // The symlink case is Unix-only, so off Unix nothing is pushed.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut cases = vec![
        "root_pub_path = \"mesh/root-pub.sec1\"".to_string(),
        format!(
            "snapshot_path = {:?}",
            elsewhere.join("snapshot.bin").display().to_string()
        ),
        format!(
            "root_pub_path = {:?}",
            elsewhere.join("root-pub.sec1").display().to_string()
        ),
        format!(
            "root_pub_path = {:?}",
            rig.mesh().join("other-name.sec1").display().to_string()
        ),
    ];
    #[cfg(unix)]
    {
        let link = elsewhere.join("link-to-mesh");
        std::os::unix::fs::symlink(rig.mesh().join("root-pub.sec1"), &link).unwrap();
        cases.push(format!("root_pub_path = {:?}", link.display().to_string()));
    }
    for case in cases {
        rig.config(&case);
        let before = tree(&rig.state_dir);
        let run = run_join(&rig, &text, Some(&fp(&root)), None);
        assert!(
            err_text(&run).contains("not this state directory's default"),
            "{case}: {}",
            err_text(&run)
        );
        assert_eq!(tree(&rig.state_dir), before, "{case}");
        let err = leave(&rig.state_dir, &mut Vec::new()).unwrap_err();
        assert!(format!("{err:#}").contains("not this state directory's default"));
        assert_eq!(tree(&rig.state_dir), before, "leave: {case}");
    }

    rig.config(&format!(
        "root_pub_path = {:?}\nsnapshot_path = {:?}",
        rig.path("root-pub.sec1").display().to_string(),
        rig.path("snapshot.bin").display().to_string()
    ));
    run_join(&rig, &text, Some(&fp(&root)), None)
        .result
        .unwrap();
}

/// G(b): a destination the person placed (no record) is never adopted,
/// replaced or deleted: join and leave refuse, the file byte-unchanged.
#[test]
fn an_operator_placed_snapshot_is_never_adopted_or_removed() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let snapshot = rig.plain_snapshot();
    // The SAME bytes the join would install: equal contents are not proof.
    std::fs::write(rig.path("snapshot.bin"), &snapshot).unwrap();
    let before = tree(&rig.state_dir);
    let run = run_join(&rig, &block(&root, &snapshot, ""), Some(&fp(&root)), None);
    assert!(
        err_text(&run).contains("no join record says"),
        "{}",
        err_text(&run)
    );
    assert_eq!(tree(&rig.state_dir), before);
    let err = leave(&rig.state_dir, &mut Vec::new()).unwrap_err();
    assert!(format!("{err:#}").contains("has no join record"), "{err:#}");
    // Nothing is proved the join's: no file is named for deletion (it is the
    // person's own snapshot).
    assert!(
        format!("{err:#}").contains("Nothing here is proved to be this join's"),
        "{err:#}"
    );
    assert!(!format!("{err:#}").contains(" delete "), "{err:#}");
    assert_eq!(tree(&rig.state_dir), before);

    // A root placed by hand is the root refusal, and leave keeps it too.
    std::fs::remove_file(rig.path("snapshot.bin")).unwrap();
    std::fs::write(rig.path("root-pub.sec1"), &root).unwrap();
    let before = tree(&rig.state_dir);
    assert!(
        err_text(&run_join(
            &rig,
            &block(&root, &snapshot, ""),
            Some(&fp(&root)),
            None
        ))
        .contains("has no re-join")
    );
    assert!(leave(&rig.state_dir, &mut Vec::new()).is_err());
    assert_eq!(tree(&rig.state_dir), before);
}

/// E1: join and leave refuse while another holder has the exclusion (a
/// daemon, a join, a leave), changing nothing.
#[test]
fn join_and_leave_refuse_while_the_state_dir_is_held() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let text = block(&root, &rig.plain_snapshot(), "");
    let held = exclude(&rig.state_dir).unwrap();
    let before = tree(&rig.state_dir);
    let run = run_join(&rig, &text, Some(&fp(&root)), None);
    assert!(err_text(&run).contains("is in use"), "{}", err_text(&run));
    let err = leave(&rig.state_dir, &mut Vec::new()).unwrap_err();
    assert!(format!("{err:#}").contains("is in use"));
    assert_eq!(tree(&rig.state_dir), before);
    drop(held);

    run_join(&rig, &text, Some(&fp(&root)), None)
        .result
        .unwrap();
    let held = exclude(&rig.state_dir).unwrap();
    let before = tree(&rig.state_dir);
    assert!(leave(&rig.state_dir, &mut Vec::new()).is_err());
    assert_eq!(
        tree(&rig.state_dir),
        before,
        "a busy leave removed something"
    );
    drop(held);
}

/// A daemon from an older build holds only `daemon.lock`: join and leave
/// refuse it before preparing the state directory, so its mode is unchanged.
#[cfg(unix)]
#[test]
fn a_holder_of_daemon_lock_alone_is_refused_before_any_change() {
    use std::os::unix::fs::PermissionsExt;
    let rig = Rig::new();
    let root = rig.root_pub();
    let _older = proxenos_store::StateLock::acquire(&rig.state_dir).unwrap();
    std::fs::set_permissions(&rig.state_dir, std::fs::Permissions::from_mode(0o750)).unwrap();
    let before = tree(&rig.state_dir);
    let run = run_join(
        &rig,
        &block(&root, &rig.plain_snapshot(), ""),
        Some(&fp(&root)),
        None,
    );
    assert!(err_text(&run).contains("is in use"), "{}", err_text(&run));
    let err = leave(&rig.state_dir, &mut Vec::new()).unwrap_err();
    assert!(format!("{err:#}").contains("is in use"), "{err:#}");
    let mode = std::fs::metadata(&rig.state_dir)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        mode, 0o750,
        "a busy refusal changed the state directory's mode"
    );
    assert_eq!(tree(&rig.state_dir), before);
}

/// 8a: when `daemon.lock` cannot even be looked up (the state directory
/// lost its search permission), join and leave do not take that for
/// "absent": they refuse, naming `daemon.lock`, before preparing, so an
/// older daemon holding it alone keeps the directory as it was.
#[cfg(unix)]
#[test]
fn an_unsearchable_state_dir_is_refused_before_any_change() {
    use std::os::unix::fs::PermissionsExt;
    let mode_of = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let rig = Rig::new();
    let root = rig.root_pub();
    let _older = proxenos_store::StateLock::acquire(&rig.state_dir).unwrap();
    std::fs::set_permissions(&rig.state_dir, std::fs::Permissions::from_mode(0o600)).unwrap();
    let run = run_join(
        &rig,
        &block(&root, &rig.plain_snapshot(), ""),
        Some(&fp(&root)),
        None,
    );
    let after_join = mode_of(&rig.state_dir);
    let left = leave(&rig.state_dir, &mut Vec::new());
    let after_leave = mode_of(&rig.state_dir);
    // Restored before asserting, so the rig's directory can be removed.
    std::fs::set_permissions(&rig.state_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(after_join, 0o600, "join changed the mode before refusing");
    assert_eq!(after_leave, 0o600, "leave changed the mode before refusing");
    let lock = rig.state_dir.join("daemon.lock").display().to_string();
    let join_err = err_text(&run);
    assert!(
        join_err.contains("could not open") && join_err.contains(&lock),
        "{join_err}"
    );
    let leave_err = format!("{:#}", left.unwrap_err());
    assert!(
        leave_err.contains("could not open") && leave_err.contains(&lock),
        "{leave_err}"
    );
    // The probe refuses before preparation: nothing in the state directory changed.
    assert!(
        leave_err.contains("so nothing in the state directory was changed"),
        "{leave_err}"
    );
}

/// 5: a join never installs through a linked mesh folder: with this seat's
/// `mesh` a link to another seat's folder (whose key the snapshot names),
/// the join refuses before writing, and that folder is unchanged.
#[cfg(unix)]
#[test]
fn a_join_never_installs_through_a_linked_mesh_folder() {
    let here = Rig::new();
    let there = Rig::new();
    let there_mesh = there.state_dir.join("mesh");
    let before = tree(&there_mesh);
    let here_mesh = here.state_dir.join("mesh");
    std::fs::rename(&here_mesh, here.state_dir.join("mesh-saved")).unwrap();
    std::os::unix::fs::symlink(&there_mesh, &here_mesh).unwrap();
    let root = there.root_pub();
    let run = run_join(
        &here,
        &block(&root, &there.plain_snapshot(), ""),
        Some(&fp(&root)),
        None,
    );
    assert!(
        err_text(&run).contains("is a link or not a directory"),
        "{}",
        err_text(&run)
    );
    assert_eq!(tree(&there_mesh), before);
    // After the exclusion prepared the state directory: only what is true then.
    assert!(
        err_text(&run).contains("so nothing was installed or removed:"),
        "{}",
        err_text(&run)
    );
}

/// 10: the early lock never follows a link at its name: with `daemon.lock`
/// held and the early lock's name a link to an absent file in the state
/// directory, leave refuses naming the link, and nothing is created.
#[cfg(unix)]
#[test]
fn an_early_lock_link_is_refused_and_nothing_is_created() {
    let rig = Rig::new();
    let _held = proxenos_store::StateLock::acquire(&rig.state_dir).unwrap();
    let early = proxenos_store::early_lock_path(&rig.state_dir).unwrap();
    std::fs::remove_file(&early).unwrap();
    let target = rig.state_dir.join("made-through-the-link");
    std::os::unix::fs::symlink(&target, &early).unwrap();
    let left = leave(&rig.state_dir, &mut Vec::new());
    assert!(
        !target.exists(),
        "a file was created through the link: {left:?}"
    );
    let err = format!("{:#}", left.unwrap_err());
    assert!(
        err.contains("is a symbolic link; proxd does not follow it"),
        "{err}"
    );
    // Before preparation: nothing in the state directory changed.
    assert!(
        err.contains("nothing in the state directory was changed"),
        "{err}"
    );
}

/// 3 (the last outside read): the mesh folder is judged before anything in
/// it is read. A plain file at `mesh` gets the mesh refusal, not "run `proxd
/// identity`"; a link at `mesh` refuses before the join reads its input
/// (the reader would panic if read).
#[cfg(unix)]
#[test]
fn the_mesh_folder_is_judged_before_the_keys_or_the_input_are_read() {
    struct Unread;
    impl std::io::Read for Unread {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("the join read its input before judging the mesh folder");
        }
    }
    let here = Rig::new();
    let mesh = here.state_dir.join("mesh");
    std::fs::rename(&mesh, here.state_dir.join("mesh-saved")).unwrap();
    std::fs::write(&mesh, b"not a folder").unwrap();
    let mut out = Vec::new();
    let err = join(
        &here.state_dir,
        &[Input::Stdin],
        None,
        &mut Unread,
        &mut |_: &str| Ok(None),
        &mut out,
    )
    .unwrap_err();
    assert!(
        format!("{err:#}").contains("is a link or not a directory"),
        "{err:#}"
    );

    let there = Rig::new();
    std::fs::remove_file(&mesh).unwrap();
    std::os::unix::fs::symlink(there.state_dir.join("mesh"), &mesh).unwrap();
    let err = join(
        &here.state_dir,
        &[Input::Stdin],
        None,
        &mut Unread,
        &mut |_: &str| Ok(None),
        &mut out,
    )
    .unwrap_err();
    assert!(
        format!("{err:#}").contains("is a link or not a directory"),
        "{err:#}"
    );
}

/// 4 (the last outside read): a typed trust path whose lookup fails is not
/// the default: the default root's path with a trailing `/` (ENOTDIR on a
/// file) refuses leave by G1, and nothing is removed.
#[cfg(unix)]
#[test]
fn a_trust_path_whose_lookup_fails_is_not_the_default() {
    let rig = Rig::new();
    let root = rig.root_pub();
    run_join(
        &rig,
        &block(&root, &rig.plain_snapshot(), ""),
        Some(&fp(&root)),
        None,
    )
    .result
    .unwrap();
    rig.config(&format!(
        "root_pub_path = {:?}",
        format!("{}/", rig.path("root-pub.sec1").display())
    ));
    let before = tree(&rig.state_dir);
    let err = leave(&rig.state_dir, &mut Vec::new()).unwrap_err();
    assert!(
        format!("{err:#}").contains("not this state directory's default"),
        "{err:#}"
    );
    assert_eq!(tree(&rig.state_dir), before);
}

/// D2b: `proxd identity` judges the mesh folder before anything under it:
/// with `mesh` a link to another seat's folder (whose keys exist, so no
/// exclusion would be taken) or a plain file, it refuses with the mesh
/// text, prints nothing, and the other folder is unchanged.
#[cfg(unix)]
#[test]
fn identity_never_works_through_a_linked_mesh_folder() {
    let here = Rig::new();
    let there = Rig::new();
    let there_mesh = there.state_dir.join("mesh");
    let before = tree(&there_mesh);
    let mesh = here.state_dir.join("mesh");
    std::fs::rename(&mesh, here.state_dir.join("mesh-saved")).unwrap();
    std::os::unix::fs::symlink(&there_mesh, &mesh).unwrap();
    let mut out = Vec::new();
    let err = identity(&here.state_dir, None, &mut out).unwrap_err();
    assert!(out.is_empty(), "printed: {}", String::from_utf8_lossy(&out));
    assert!(
        format!("{err:#}").contains("is a link or not a directory"),
        "{err:#}"
    );
    assert_eq!(tree(&there_mesh), before);

    std::fs::remove_file(&mesh).unwrap();
    std::fs::write(&mesh, b"not a folder").unwrap();
    let err = identity(&here.state_dir, None, &mut out).unwrap_err();
    assert!(
        format!("{err:#}").contains("is a link or not a directory"),
        "{err:#}"
    );
    // Before any exclusion, nothing at all has changed.
    assert!(
        format!("{err:#}").contains("so nothing was changed:"),
        "{err:#}"
    );
}

/// Leave removes exactly what the join installed: the keys, the identity
/// file and config.toml stay, and it says the [mesh] table must go.
#[test]
fn leave_removes_the_joins_files_and_nothing_else() {
    let rig = Rig::new();
    let root = rig.root_pub();
    run_join(
        &rig,
        &block(&root, &rig.plain_snapshot(), ""),
        Some(&fp(&root)),
        None,
    )
    .result
    .unwrap();
    let mut out = Vec::new();
    leave(&rig.state_dir, &mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    for name in ["root-pub.sec1", "snapshot.bin", "join-install.json"] {
        assert!(!rig.path(name).exists(), "{name} left behind");
        assert!(out.contains(name), "{out}");
    }
    for name in ["transport.key", "capability.key", IDENTITY_FILE] {
        assert!(rig.path(name).exists(), "{name} removed");
    }
    assert!(rig.state_dir.join("config.toml").exists());
    assert!(out.contains("still has a [mesh] table"), "{out}");
    // Joined again afterwards, from scratch.
    run_join(
        &rig,
        &block(&root, &rig.plain_snapshot(), ""),
        Some(&fp(&root)),
        None,
    )
    .result
    .unwrap();
}

/// G(b): a snapshot the courier later replaced in place, verifying under the
/// recorded root, is still the join's; a lapsed one too (expired certs drop,
/// the snapshot still verifies).
#[test]
fn leave_removes_a_snapshot_replaced_in_place_under_the_owned_root() {
    let rig = Rig::new();
    let root = rig.root_pub();
    run_join(
        &rig,
        &block(&root, &rig.plain_snapshot(), ""),
        Some(&fp(&root)),
        None,
    )
    .result
    .unwrap();
    let newer = rig.snapshot(&[rig.me.clone(), Member::other(1), Member::other(2)], &[]);
    std::fs::write(rig.path("snapshot.bin"), &newer).unwrap();
    leave(&rig.state_dir, &mut Vec::new()).unwrap();
    assert!(!rig.path("snapshot.bin").exists());
}

/// G(b): a root whose bytes differ from the recorded root refuses leave;
/// so does a snapshot that does not verify under it, and one of an
/// unsupported version (c4). Nothing is deleted; the by-hand removal is
/// named.
#[test]
fn leave_refuses_files_the_join_does_not_own() {
    let other_root = std::rc::Rc::new(proxenos_mesh_cert::MeshRoot::generate());
    let other_pub = other_root.root_public_sec1();
    let foreign_snapshot = {
        let other_root = other_root.clone();
        move |rig: &Rig| snapshot_under(&other_root, std::slice::from_ref(&rig.me), &[])
    };
    let unsupported = {
        use prost::Message as _;
        proxenos_mesh_cert::SignedSnapshot {
            payload: proxenos_mesh_cert::SnapshotPayload {
                format_version: 2,
                ..Default::default()
            }
            .encode_to_vec(),
            root_sig: vec![1; 64],
        }
        .encode_to_vec()
    };
    type Change = Box<dyn Fn(&Rig)>;
    let cases: Vec<(Change, &str)> = vec![
        (
            Box::new(move |rig: &Rig| {
                std::fs::write(rig.path("root-pub.sec1"), &other_pub).unwrap()
            }),
            "is not the root key this machine's join installed",
        ),
        (
            Box::new(move |rig: &Rig| {
                std::fs::write(rig.path("snapshot.bin"), foreign_snapshot(rig)).unwrap()
            }),
            "does not verify under the root key",
        ),
        (
            Box::new(move |rig: &Rig| {
                std::fs::write(rig.path("snapshot.bin"), &unsupported).unwrap()
            }),
            "does not verify under the root key",
        ),
    ];
    for (change, want) in cases {
        let rig = Rig::new();
        let root = rig.root_pub();
        run_join(
            &rig,
            &block(&root, &rig.plain_snapshot(), ""),
            Some(&fp(&root)),
            None,
        )
        .result
        .unwrap();
        change(&rig);
        let before = tree(&rig.state_dir);
        let err = format!("{:#}", leave(&rig.state_dir, &mut Vec::new()).unwrap_err());
        assert!(err.contains(want), "want {want:?}, got {err}");
        // The by-hand text names what is proved the join's, never the
        // file this case disowns.
        assert!(
            err.contains("To remove what is proved to be this join's"),
            "{err}"
        );
        let disowned = if want.contains("is not the root key") {
            "root-pub.sec1"
        } else {
            "snapshot.bin"
        };
        let listed = err.split_once(" delete ").unwrap().1;
        let listed = listed.split(". Then").next().unwrap();
        assert!(
            !listed
                .split(", ")
                .any(|p| p == format!("{:?}", rig.path(disowned))),
            "told to delete the disowned {disowned}: {err}"
        );
        assert_eq!(tree(&rig.state_dir), before, "{want}");
    }
}

/// A join under `allow-dev-software` whose `[mesh]` table is then removed
/// still leaves cleanly (rr-856-fix6-declined-1). It holds because a cert the
/// current policy rejects drops from the set rather than refusing the
/// snapshot, and leave's check reads only whether the snapshot verifies under
/// the root this join recorded, never who is in the set.
#[test]
fn leave_removes_a_software_rooted_join_after_the_mesh_table_is_removed() {
    let rig = Rig::new();
    let root = rig.root_pub();
    run_join(
        &rig,
        &block(&root, &rig.plain_snapshot(), ""),
        Some(&fp(&root)),
        None,
    )
    .result
    .unwrap();
    assert!(rig.path("snapshot.bin").exists());
    assert!(rig.path("root-pub.sec1").exists());
    std::fs::write(rig.state_dir.join("config.toml"), "").unwrap();
    let left = leave(&rig.state_dir, &mut Vec::new());
    assert!(left.is_ok(), "{:#}", left.unwrap_err());
    assert!(!rig.path("snapshot.bin").exists());
    assert!(!rig.path("root-pub.sec1").exists());
}

/// The printed lines (Q6): a coordinator entry only when the verified
/// snapshot confirms it; each unconfirmed case says why and prints none.
#[test]
fn the_printed_coordinator_entry_follows_the_signed_relays() {
    let prod = "https://eu1.relay.proxenos.systems";
    let own = "https://relay.example.org";
    let other = Member::other(1);
    let other_hex = proxenos_types::hex(&other.endpoint_id);
    let coord = |id: &str, url: &str| format!("coordinator {id} {url}\n");
    struct Case {
        relays: Vec<proxenos_mesh_cert::RelayEntry>,
        selection: &'static str,
        hint: String,
        want: Result<&'static str, &'static str>,
    }
    let cases = vec![
        Case {
            relays: vec![relay("eu1", prod)],
            selection: "",
            hint: coord(&other_hex, &format!("{prod}/")),
            want: Ok("relay_url = \"https://eu1.relay.proxenos.systems\""),
        },
        Case {
            relays: vec![relay("own", own)],
            selection: "",
            hint: coord(&other_hex, own),
            want: Ok("for the beta\n# relays, the tester notice"),
        },
        Case {
            relays: vec![relay("eu1", prod)],
            selection: "",
            hint: String::new(),
            want: Err("no coordinator was given"),
        },
        Case {
            relays: vec![relay("eu1", prod)],
            selection: "",
            hint: coord(&other_hex[..63], prod),
            want: Err("not 64 hex"),
        },
        Case {
            relays: vec![relay("eu1", prod)],
            selection: "",
            hint: coord(&proxenos_types::hex(&Member::other(7).endpoint_id), prod),
            want: Err("not a member"),
        },
        Case {
            relays: vec![relay("eu1", prod)],
            selection: "",
            hint: coord(&other_hex, "https://unsigned.example.org"),
            want: Err("not one the snapshot signs"),
        },
        Case {
            relays: vec![relay("eu1", prod), relay("own", own)],
            selection: "relay_selection = [\"own\"]",
            hint: coord(&other_hex, prod),
            want: Err("not selected"),
        },
        Case {
            relays: vec![relay("eu1", prod), relay("own", own)],
            selection: "",
            hint: coord(&other_hex, own),
            want: Err("mix relays under this machine's relay-subscription settings"),
        },
        // The mix either way round (rr-join-q1b-1): a production coordinator
        // with an own relay also selected is two rings too.
        Case {
            relays: vec![relay("eu1", prod), relay("own", own)],
            selection: "",
            hint: coord(&other_hex, prod),
            want: Err("mix relays under this machine's relay-subscription settings"),
        },
        // Both rings signed, one selected: relay_selection settles the mix, so
        // the check reads the selected relays, not the signed ones. Each row
        // catches the signed set read on one side of the check.
        Case {
            relays: vec![relay("eu1", prod), relay("own", own)],
            selection: "relay_selection = [\"eu1\"]",
            hint: coord(&other_hex, prod),
            want: Ok("relay_url = \"https://eu1.relay.proxenos.systems\""),
        },
        Case {
            relays: vec![relay("eu1", prod), relay("own", own)],
            selection: "relay_selection = [\"own\"]",
            hint: coord(&other_hex, own),
            want: Ok("for the beta\n# relays, the tester notice"),
        },
    ];
    for case in cases {
        let rig = Rig::new();
        rig.config(case.selection);
        let root = rig.root_pub();
        let me_hex = proxenos_types::hex(&rig.me.endpoint_id);
        let snapshot = rig.snapshot(&[rig.me.clone(), other.clone()], &case.relays);
        let run = run_join(
            &rig,
            &block(&root, &snapshot, &case.hint),
            Some(&fp(&root)),
            None,
        );
        run.result.as_ref().unwrap();
        let out = &run.all_output;
        // Every case signs a relay, so no hint is ever reported as ignored,
        // whether its coordinator entry printed or was refused.
        assert!(!out.contains(config_lines::IGNORED_HINT), "{out}");
        match case.want {
            Ok(want) => {
                assert!(out.contains("[[mesh.coordinators]]"), "{out}");
                assert!(
                    out.contains(&format!("endpoint_id = \"{other_hex}\"")),
                    "{out}"
                );
                assert!(out.contains(want), "want {want:?}:\n{out}");
            }
            Err(want) => {
                assert!(!out.contains("[[mesh.coordinators]]"), "{out}");
                assert!(out.contains(want), "want {want:?}:\n{out}");
            }
        }
        assert!(
            !out.contains("[mesh.entitlement]\n"),
            "no entitlement table: {out}"
        );
        assert!(!out.contains(&format!("coordinator {me_hex}")));
        // Every case here signs a relay: no LAN line.
        assert!(!out.contains("lan_discovery"), "{out}");
    }

    // The coordinator may not be this machine.
    let rig = Rig::new();
    let root = rig.root_pub();
    let snapshot = rig.snapshot(&[rig.me.clone(), other.clone()], &[relay("eu1", prod)]);
    let me_hex = proxenos_types::hex(&rig.me.endpoint_id);
    let run = run_join(
        &rig,
        &block(&root, &snapshot, &coord(&me_hex, prod)),
        Some(&fp(&root)),
        None,
    );
    assert!(
        run.all_output.contains("is this machine"),
        "{}",
        run.all_output
    );
}

/// The join sorts relays by this machine's own `[mesh.entitlement]`, as the
/// daemon will (finding 10): with suffixes that cover an own relay, that relay
/// gets no notice comment, and beside production's relay it is no mix.
#[test]
fn the_printed_lines_sort_relays_by_this_machines_entitlement_settings() {
    let prod = "https://eu1.relay.proxenos.systems";
    let own = "https://relay.example.org";
    let other = Member::other(1);
    let other_hex = proxenos_types::hex(&other.endpoint_id);
    let covered = "[mesh.entitlement]\n\
                   managed_suffixes = [\"relay.proxenos.systems\", \"relay.example.org\"]\n";
    for relays in [
        vec![relay("own", own)],
        vec![relay("eu1", prod), relay("own", own)],
    ] {
        let rig = Rig::new();
        rig.config(covered);
        let root = rig.root_pub();
        let snapshot = rig.snapshot(&[rig.me.clone(), other.clone()], &relays);
        let hint = format!("coordinator {other_hex} {own}\n");
        let run = run_join(
            &rig,
            &block(&root, &snapshot, &hint),
            Some(&fp(&root)),
            None,
        );
        run.result.as_ref().unwrap();
        let out = &run.all_output;
        assert!(!out.contains("relay-subscription settings"), "{out}");
        assert!(out.contains("[[mesh.coordinators]]"), "{out}");
        assert!(out.contains(&format!("relay_url = \"{own}\"")), "{out}");
        assert!(!out.contains("No coordinator entry is printed"), "{out}");
    }
}

/// The signed record decides (rr-join-j2-strings-3): a snapshot that signs no
/// relay gets the no-relay lines even when the join block names a coordinator,
/// and the hint is reported as ignored, after the lines and before "Joined.".
#[test]
fn a_hint_on_a_mesh_with_no_signed_relay_is_ignored_and_the_no_relay_lines_print() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let other = Member::other(1);
    let other_hex = proxenos_types::hex(&other.endpoint_id);
    let snapshot = rig.snapshot(&[rig.me.clone(), other], &[]);
    let hint = format!("coordinator {other_hex} https://relay.example.org\n");
    let run = run_join(
        &rig,
        &block(&root, &snapshot, &hint),
        Some(&fp(&root)),
        None,
    );
    run.result.as_ref().unwrap();
    let out = &run.all_output;
    assert!(out.contains("[mesh]\n"), "{out}");
    assert!(
        out.contains("\nlan_discovery = true\n"),
        "the no-relay lines: {out}"
    );
    assert!(
        out.contains(&format!("[[mesh.peers]]\nendpoint_id = \"{other_hex}\"")),
        "{out}"
    );
    assert!(!out.contains("[[mesh.coordinators]]"), "{out}");
    assert!(!out.contains("No coordinator entry is printed"), "{out}");
    // The words the operator approved (rr-join-j2-strings-3), as a literal:
    // a changed constant fails here and returns to the operator as a delta.
    let approved = "The coordinator named in the join block was ignored: this mesh's snapshot \
                    signs no relay, so the lines above find its machines on the local network \
                    instead.";
    let said = out.find(approved).expect("the hint is reported as ignored");
    let lines_end = out.rfind("# endpoint_id = ").expect("the printed lines");
    let joined = out.find("Joined.").expect("joined");
    assert!(
        lines_end < said && said < joined,
        "after the lines, before Joined: {out}"
    );
}
