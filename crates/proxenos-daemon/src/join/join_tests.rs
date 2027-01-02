// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxd join` and `proxd leave`, in process: every refusal, the
//! confirmation's silence before a match, the root refusals, G1, the
//! exclusion, and leave's ownership checks.

use super::rig::{Member, Rig, relay, snapshot_at, snapshot_under, tree};
use super::*;

use base64::Engine as _;

pub(super) fn block(root: &[u8], snapshot: &[u8], extra: &str) -> String {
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
    let given = Given {
        root_fingerprint: typed,
        ..Given::default()
    };
    run_given(rig, text, &given, answer)
}

/// [`run_join`] with every argument.
fn run_given(rig: &Rig, text: &str, given: &Given<'_>, answer: Option<&str>) -> Run {
    run_inputs(rig, &[Input::Stdin], text, given, answer)
}

/// [`run_given`] with the inputs named, such as the two files.
fn run_inputs(
    rig: &Rig,
    inputs: &[Input<'_>],
    text: &str,
    given: &Given<'_>,
    answer: Option<&str>,
) -> Run {
    let mut out = Vec::new();
    let mut prompts = Vec::new();
    let mut prompt = |shown: &str| -> Result<Option<String>> {
        prompts.push(shown.to_string());
        Ok(answer.map(str::to_string))
    };
    let result = join(
        &rig.state_dir,
        inputs,
        given,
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

pub(super) fn fp(root: &[u8]) -> String {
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
    // The settings file holds neither item, and turns the mesh on.
    let file = written(&rig).expect("a settings file");
    assert_eq!((file.coordinator, file.entitlement), (None, None));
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

/// rr-join-rebuild-1: another mesh's root refuses a join. The same root with the
/// same list is a repair, which here has nothing to change.
#[test]
fn an_installed_root_refuses_another_and_takes_its_own_again() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let snapshot = rig.plain_snapshot();
    run_join(&rig, &block(&root, &snapshot, ""), Some(&fp(&root)), None)
        .result
        .unwrap();
    let before = tree(&rig.state_dir);

    run_join(&rig, &block(&root, &snapshot, ""), Some(&fp(&root)), None)
        .result
        .expect("the same root and list");
    assert_eq!(tree(&rig.state_dir), before);
    let other_root = proxenos_mesh_cert::MeshRoot::generate();
    let other_pub = other_root.root_public_sec1();
    let other_snapshot = snapshot_under(&other_root, std::slice::from_ref(&rig.me), &[]);
    let different = run_join(
        &rig,
        &block(&other_pub, &other_snapshot, ""),
        Some(&fp(&other_pub)),
        None,
    );
    assert!(matches!(
        different.result.as_ref().unwrap_err().downcast_ref(),
        Some(install::RootRefusal::DifferentRoot(_))
    ));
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
        .contains("no join record says")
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
        &Given::default(),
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
        &Given::default(),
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

/// With the mesh off, the daemon refuses to start on a setting that needs it:
/// leave names the ones that config.toml still has.
#[test]
fn leave_names_the_settings_in_config_toml_that_need_the_mesh() {
    let seat = "ssh_agent_forward_seat = \"00000000-0000-4000-8000-0000000000a7\"\n";
    let grants = |enforce: &str| format!("[grants]\nenforce = \"{enforce}\"\n");
    let cases = [
        (String::new(), None),
        (grants("off"), None),
        (
            seat.to_string(),
            Some(
                "ssh_agent_forward_seat, which needs the mesh: the daemon will not start until \
                 you remove it (or join a mesh again).",
            ),
        ),
        (
            grants("audit"),
            Some(
                "[grants] enforce = \"audit\", which needs the mesh: the daemon will not start \
                 until you set it to \"off\" (or join a mesh again).",
            ),
        ),
        (
            format!("{seat}{}", grants("on")),
            Some(
                "ssh_agent_forward_seat and [grants] enforce = \"on\", which need the mesh: the \
                 daemon will not start until you remove the first and set the second to \"off\" \
                 (or join a mesh again).",
            ),
        ),
    ];
    for (config, want) in cases {
        for table in ["", "[mesh]\n"] {
            let rig = Rig::new();
            let root = rig.root_pub();
            let text = block(&root, &rig.plain_snapshot(), "");
            run_join(&rig, &text, Some(&fp(&root)), None)
                .result
                .unwrap();
            let path = rig.state_dir.join("config.toml");
            std::fs::write(&path, format!("{config}{table}")).unwrap();
            let file = crate::config::load(&rig.state_dir).unwrap();
            let armed =
                crate::grants::Settings::resolve(file.grants.as_ref(), &rig.state_dir, false);
            assert_eq!(
                armed.is_err(),
                want.is_some_and(|w| w.contains("[grants]")),
                "INSTRUMENT: the start's own rule on {config:?}"
            );
            let seat = file
                .ssh_agent_forward_seat
                .map(|device_uuid| crate::config::ForwardSeat {
                    device_uuid,
                    source: crate::config::ForwardSeatSource::File,
                });
            let refused = crate::config::refuse_forward_seat_if_unsatisfiable(seat.as_ref(), false);
            assert_eq!(
                refused.is_err(),
                want.is_some_and(|w| w.contains("ssh_agent_forward_seat")),
                "INSTRUMENT: the start's own rule on {config:?}"
            );

            let mut out = Vec::new();
            leave(&rig.state_dir, &mut out).unwrap();
            let out = String::from_utf8(out).unwrap();
            let said: Vec<&str> = out
                .lines()
                .filter(|l| l.contains("will not start"))
                .collect();
            let mut wanted = Vec::new();
            if !table.is_empty() {
                wanted.push(format!(
                    "{} still has a [mesh] table: the daemon will not start until you remove it \
                     (or join a mesh again). This machine's keys are kept.",
                    path.display()
                ));
            }
            wanted.extend(want.map(|w| format!("{} still sets {w}", path.display())));
            assert_eq!(said, wanted, "{config}{table}");
        }
    }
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
    assert!(!settings_path(&rig).exists(), "no settings file: {out}");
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

const PROD: &str = "https://eu1.relay.proxenos.systems/";
const BETA: &str = "https://usw1-1.relay.beta.proxenos.systems/";
pub(super) const OWN: &str = "https://one.relay.example.org/";

fn settings_path(rig: &Rig) -> PathBuf {
    rig.state_dir.join("join.toml")
}

fn written(rig: &Rig) -> Option<crate::join_file::JoinFile> {
    crate::join_file::load(&rig.state_dir).unwrap()
}

/// A list of version `epoch` with this machine and the members 1 and 2.
fn list(rig: &Rig, epoch: u64, relays: &[proxenos_mesh_cert::RelayEntry]) -> Vec<u8> {
    let members = [rig.me.clone(), Member::other(1), Member::other(2)];
    snapshot_at(epoch, &rig.root, &members, relays)
}

pub(super) fn coordinator(n: u8, relay_url: &str) -> String {
    let id = proxenos_types::hex(&Member::other(n).endpoint_id);
    format!("coordinator {id} {relay_url}\n")
}

/// The two files that the phone gives, in `dir`. They name no coordinator.
fn phone_files(dir: &Path, root: &[u8], list: &[u8]) -> [PathBuf; 2] {
    let files = ["root-pub.sec1", "snapshot-1.bin"].map(|name| dir.join(name));
    std::fs::write(&files[0], root).unwrap();
    std::fs::write(&files[1], list).unwrap();
    files
}

/// Join with the fingerprint as an argument.
fn join_list(rig: &Rig, list: &[u8], hint: &str) -> Run {
    let root = rig.root_pub();
    run_join(rig, &block(&root, list, hint), Some(&fp(&root)), None)
}

/// [`join_list`] with the real writes, and `after` called at each of their points.
fn join_with_after(
    rig: &Rig,
    list: &[u8],
    hint: &str,
    mut after: impl FnMut(install::Point) -> std::io::Result<()>,
) -> Result<()> {
    let root = rig.root_pub();
    let text = block(&root, list, hint);
    let shown = fp(&root);
    let given = Given {
        root_fingerprint: Some(&shown),
        ..Given::default()
    };
    install::Seams::real(|seams| {
        let mut seams = install::Seams {
            link: &mut *seams.link,
            write: &mut *seams.write,
            after: &mut after,
        };
        join_with(
            &rig.state_dir,
            &[Input::Stdin],
            &given,
            &mut text.as_bytes(),
            &mut |_| Ok(None),
            &mut Vec::new(),
            &mut seams,
        )
    })
}

/// The whole of a join on a hosted relay: the file holds the checked settings and
/// its root, says whose it is, and nothing is left for the person to paste.
#[test]
fn a_join_writes_its_settings_file_and_leaves_config_toml_alone() {
    let rig = Rig::new();
    let config = std::fs::read(rig.state_dir.join("config.toml")).unwrap();
    let run = join_list(
        &rig,
        &list(&rig, 1, &[relay("eu1", PROD)]),
        &coordinator(1, PROD),
    );
    run.result.as_ref().unwrap();
    let file = written(&rig).expect("a settings file");
    let root = proxenos_mesh_cert::SnapshotHashes::root_of(&rig.root_pub());
    assert_eq!(file.root_sha256(), Some(root));
    let got = file.coordinator.expect("a coordinator");
    assert_eq!(
        got.endpoint_id,
        proxenos_types::hex(&Member::other(1).endpoint_id)
    );
    assert_eq!(got.relay_url, PROD);
    let [production, _] = crate::entitlement::built_in_pairs();
    assert_eq!(file.entitlement, Some(production));

    let text = std::fs::read_to_string(settings_path(&rig)).unwrap();
    for words in ["`proxd join`", "`proxd leave`", "config.toml"] {
        assert!(
            text.starts_with('#') && text.contains(words),
            "{words}: {text}"
        );
    }
    let out = &run.all_output;
    assert!(
        out.contains(&settings_path(&rig).display().to_string()),
        "{out}"
    );
    assert!(!out.contains("[mesh"), "nothing to paste: {out}");
    assert!(out.contains("Joined."), "{out}");

    let mut left = Vec::new();
    leave(&rig.state_dir, &mut left).unwrap();
    assert!(!settings_path(&rig).exists());
    assert!(String::from_utf8(left).unwrap().contains("join.toml"));
    let after = std::fs::read(rig.state_dir.join("config.toml")).unwrap();
    assert_eq!(after, config, "config.toml is the person's");
}

/// The beta relays bring their pair with them, as production's do: with the pair as
/// arguments or without, nobody is asked for a host, and the file holds the beta one.
#[test]
fn a_join_on_a_beta_relay_asks_for_no_host_and_saves_the_beta_pair() {
    let beta = (
        "https://entitlement.beta.proxenos.systems",
        "relay.beta.proxenos.systems",
    );
    for given_too in [false, true] {
        let rig = Rig::new();
        let root = rig.root_pub();
        let list = list(&rig, 1, &[relay("usw1-1", BETA)]);
        let fingerprint = fp(&root);
        let given = Given {
            root_fingerprint: Some(&fingerprint),
            entitlement_url: given_too.then_some(beta.0),
            managed_suffix: given_too.then_some(beta.1),
            confirm_entitlement_host: None,
        };
        let run = run_given(
            &rig,
            &block(&root, &list, &coordinator(1, BETA)),
            &given,
            None,
        );
        run.result
            .as_ref()
            .unwrap_or_else(|e| panic!("arguments {given_too}: {e:#}"));
        assert!(run.prompts.is_empty(), "{:?}", run.prompts);
        let pair = written(&rig).expect("a settings file").entitlement;
        let pair = pair.expect("the beta pair");
        assert_eq!(
            (pair.url.as_str(), pair.managed_suffixes),
            (beta.0, vec![beta.1.into()])
        );
        assert!(
            !run.all_output.contains("[mesh"),
            "nothing to paste: {}",
            run.all_output
        );
    }
}

/// The service that the daemon would ask for this relay's voucher, by the two files as they are.
fn voucher_service(rig: &Rig, relay: &str) -> Option<String> {
    let mesh = crate::config::load(&rig.state_dir).unwrap().mesh;
    let merged = crate::join_file::merge(mesh, written(rig)).mesh.unwrap();
    let used = crate::entitlement::Settings::resolve(merged.entitlement.as_ref());
    proxenos_mesh::relay_url_is_managed(relay, &used.managed_suffixes).then_some(used.url)
}

/// What config.toml can have of its own for the pair, and whether that wins over the pair that
/// a join saves: either line alone does, a table with neither does not.
const TYPED_PAIRS: [(&str, bool); 5] = [
    ("", false),
    ("[mesh.entitlement]\nrefresh_secs = 7200\n", false),
    (
        "[mesh.entitlement]\nmanaged_suffixes = [\"relay.other.example\"]\n",
        true,
    ),
    (
        "[mesh.entitlement]\nurl = \"https://entitlement.other.example\"\n",
        true,
    ),
    ("[mesh.entitlement]\nmanaged_suffixes = []\n", true),
];

/// Before every step on a pair that hangs on something. None may stand beside a pair in
/// config.toml that wins.
const CONDITION: &str = "Do the next step only if";

/// The words before a ring's lines, beside a pair in config.toml that wins.
fn ring_beside_typed(rig: &Rig, typed: &str, ring: &str) -> String {
    let config = rig.state_dir.join("config.toml").display().to_string();
    if typed.contains("managed_suffixes = []") {
        format!(
            "In {config}, managed_suffixes = [] under [mesh.entitlement] turns relay vouchers off. \
             That setting wins over the ones that a join saves. The lines below are for managed \
             {ring} relays. If you set them there, relay vouchers are on again. To set them, make \
             them the url and managed_suffixes lines of that table:\n\n"
        )
    } else {
        format!(
            "{config} has entitlement settings of its own, under [mesh.entitlement]. They win over \
             the ones that a join saves, and a machine can have only one entitlement address at a \
             time. The lines below are for managed {ring} relays. If you set them there, they take \
             the place of the old ones: relays that only the old ones served then get no \
             vouchers. To set them, make them the url and managed_suffixes lines of that \
             table:\n\n"
        )
    }
}

/// All that a join says of the pair that the person gave, beside one in config.toml that wins.
fn given_beside_typed(rig: &Rig, typed: &str) -> String {
    const STEP: &str = "To set it, make these the url and managed_suffixes lines of that table: \
                        url = \"<the address>\" and managed_suffixes = [\"<the suffix>\"].";
    let config = rig.state_dir.join("config.toml").display().to_string();
    if typed.contains("managed_suffixes = []") {
        format!(
            "are not saved. In {config}, managed_suffixes = [] under [mesh.entitlement] turns relay \
             vouchers off. That setting wins over the ones that a join saves. The address given is \
             for relays that the suffix covers. If you set it there, relay vouchers are on again. \
             {STEP} The address receives the root public key of this mesh and the network address \
             of this machine.\n"
        )
    } else {
        format!(
            "are not saved. {config} has entitlement settings of its own, under \
             [mesh.entitlement]. They win over the ones that a join saves, and a machine can have \
             only one entitlement address at a time. The address given is for relays that the \
             suffix covers. If you set it there, it and the suffix take the place of the old \
             settings: relays that only the old settings served then get no vouchers. {STEP}\n"
        )
    }
}

/// The daemon's start and the words of a join go by one rule on which pair wins.
#[test]
fn a_typed_pair_wins_for_the_start_and_for_the_words_of_a_join_alike() {
    use config_lines::TypedPair;
    for (typed, wins) in TYPED_PAIRS {
        let rig = Rig::new();
        rig.config(typed);
        let mesh = crate::config::load(&rig.state_dir).unwrap().mesh;
        let pair = TypedPair::of(mesh.as_ref());
        assert_eq!(
            matches!(pair, TypedPair::Table | TypedPair::Off),
            wins,
            "{typed:?}: {pair:?}"
        );
        let merged = crate::join_file::merge(mesh, None);
        assert_eq!(
            merged.entitlement_from == crate::join_file::Source::Config,
            wins,
            "{typed:?}"
        );
    }
}

/// Without settings of the join's, a daemon uses the pair that config.toml or an earlier
/// join gives, else production's. So a join that writes none prints the pair of the one
/// ring of Proxenos's in use, where the daemon's covers no relay in use. Followed as
/// printed, the lines make it ask for that ring's vouchers.
#[test]
fn a_join_without_new_settings_prints_the_pair_that_the_relays_in_use_lack() {
    /// The service, its suffix, a relay, and what the join calls that relay.
    type Ring = (&'static str, &'static str, &'static str, &'static str);
    const PRODUCTION: Ring = (
        "https://entitlement.proxenos.systems",
        "relay.proxenos.systems",
        PROD,
        "This machine uses a managed relay. ",
    );
    const BETAS: Ring = (
        "https://entitlement.beta.proxenos.systems",
        "relay.beta.proxenos.systems",
        BETA,
        "This machine uses a managed beta relay. ",
    );
    #[derive(Clone, Copy, Debug)]
    enum Printed {
        ATable(Ring),
        TheTwoLines(Ring),
        Nothing,
    }
    use Printed::{ATable, Nothing, TheTwoLines};
    const HEADER: &str = "[mesh.entitlement]\n";
    const OWN_SELECTED: &str = "relay_selection = [\"own\"]\n";
    const OTHER_SUFFIX: &str = "managed_suffixes = [\"relay.example.org\"]\n";
    const BETA_SUFFIX: &str = "managed_suffixes = [\"relay.beta.proxenos.systems\"]\n";
    const OTHER_URL: &str = "url = \"https://entitlement.example.org\"\n";
    const OFF: &str = "managed_suffixes = []\n";
    let pair = |ring: Ring| {
        format!(
            "url = \"{}\"\nmanaged_suffixes = [\"{}\"]\n",
            ring.0, ring.1
        )
    };
    let beta = || relay("usw1-1", BETA);
    let prod = || relay("eu1", PROD);
    let own = || relay("own", OWN);
    let table = |lines: &str| format!("{HEADER}{lines}");
    let select = |name: &str| format!("relay_selection = [\"{name}\"]\n");
    let none = String::new;
    // The config file, the relays, whether an earlier join's settings with a pair for the
    // own relay are there, whether the block names this machine as the coordinator (else:
    // the two files), and what is printed.
    #[rustfmt::skip]
    let rows = [
        (none(), vec![beta()], false, false, ATable(BETAS)),
        (none(), vec![beta()], false, true, ATable(BETAS)),
        (none(), vec![beta(), own()], false, false, ATable(BETAS)),
        (select("usw1-1"), vec![beta(), own()], true, false, ATable(BETAS)),
        (select("usw1-1"), vec![beta(), own()], true, true, ATable(BETAS)),
        (select("eu1"), vec![prod(), own()], true, false, ATable(PRODUCTION)),
        (select("eu1"), vec![prod(), own()], true, true, ATable(PRODUCTION)),
        (table("refresh_secs = 7200\n"), vec![beta()], false, false, TheTwoLines(BETAS)),
        (table(OTHER_SUFFIX), vec![beta()], false, true, TheTwoLines(BETAS)),
        (table(OTHER_SUFFIX), vec![prod()], false, false, TheTwoLines(PRODUCTION)),
        // One of the two alone: the daemon would ask the wrong service for this relay.
        (table(BETA_SUFFIX), vec![beta()], false, false, TheTwoLines(BETAS)),
        (table(OTHER_URL), vec![prod()], false, true, TheTwoLines(PRODUCTION)),
        (table(OFF), vec![beta()], false, false, TheTwoLines(BETAS)),
        (table(OFF), vec![prod()], false, true, TheTwoLines(PRODUCTION)),
        (table(&pair(BETAS)), vec![beta()], false, false, Nothing),
        // The pair in force is right for the own relay: it is not to be replaced.
        (table(OTHER_SUFFIX), vec![beta(), own()], false, false, Nothing),
        (table(OTHER_SUFFIX), vec![prod(), own()], false, true, Nothing),
        (none(), vec![beta(), own()], true, false, Nothing),
        (none(), vec![beta(), prod()], false, false, Nothing),
        (none(), vec![prod()], false, false, Nothing),
        (OWN_SELECTED.into(), vec![beta(), own()], false, false, Nothing),
    ];
    for (config, relays, beside, itself, want) in rows {
        let rig = Rig::new();
        let root = rig.root_pub();
        let list = list(&rig, 1, &relays);
        let case = format!("{config:?}, {} relays, {beside}, {itself}", relays.len());
        let fingerprint = fp(&root);
        let given = Given {
            root_fingerprint: Some(&fingerprint),
            ..Given::default()
        };
        if beside {
            rig.config(OWN_SELECTED);
            let with_pair = Given {
                entitlement_url: Some("https://entitlement.example.org"),
                managed_suffix: Some("relay.example.org"),
                confirm_entitlement_host: Some("entitlement.example.org"),
                ..given
            };
            let text = block(&root, &list, &coordinator(1, OWN));
            run_given(&rig, &text, &with_pair, None).result.unwrap();
        }
        rig.config(&config);
        let files = tempfile::TempDir::new().unwrap();
        let [root_file, list_file] = phone_files(files.path(), &root, &list);
        let run = if itself {
            let me = proxenos_types::hex(&rig.me.endpoint_id);
            let hint = format!("coordinator {me} {}\n", relays[0].url);
            run_given(&rig, &block(&root, &list, &hint), &given, None)
        } else {
            let two_files = [Input::File(&root_file), Input::File(&list_file)];
            run_inputs(&rig, &two_files, "", &given, None)
        };
        run.result
            .as_ref()
            .unwrap_or_else(|e| panic!("{case}: {e:#}"));
        let out = &run.all_output;
        assert_eq!(settings_path(&rig).exists(), beside, "{case}: {out}");
        let (ring, whole) = match want {
            ATable(ring) => (ring, true),
            TheTwoLines(ring) => (ring, false),
            Nothing => {
                for words in [
                    HEADER,
                    "url = \"https://entitlement",
                    "This machine uses a managed",
                ] {
                    assert!(!out.contains(words), "{case}, {words}: {out}");
                }
                continue;
            }
        };
        let lines = pair(ring);
        assert!(out.contains(&format!("\n{lines}")), "{case}: {out}");
        assert_eq!(
            out.contains(&format!("\n{HEADER}{lines}")),
            whole,
            "{case}: {out}"
        );
        assert!(out.contains(ring.3), "{case}: {out}");
        // Vouchers that the person turned off are theirs to turn on.
        let off = format!(
            " relay. In {}, managed_suffixes = [] under [mesh.entitlement] turns relay vouchers \
             off. That setting wins over ",
            rig.state_dir.join("config.toml").display()
        );
        assert_eq!(out.contains(&off), config.contains(OFF), "{case}: {out}");

        let asked = || voucher_service(&rig, ring.2);
        let service = Some(ring.0.to_string());
        assert_ne!(asked(), service, "{case}: before the lines");
        rig.config(&if whole {
            format!("{config}\n{HEADER}{lines}")
        } else {
            let typed = [OTHER_SUFFIX, BETA_SUFFIX, OTHER_URL, OFF];
            typed
                .iter()
                .fold(config, |rest, line| rest.replace(line, ""))
                + &lines
        });
        assert_eq!(asked(), service, "{case}: with the lines");
    }
}

/// The pair of a ring wins over the next join's once it is typed. So where the join also
/// names relay_selection, for its own reason or for the pair given, its lines are only for
/// a person who does not change it. Where config.toml has a pair that wins already, the join
/// gives facts and no condition.
#[test]
fn a_rings_pair_is_conditional_where_the_join_names_relay_selection() {
    const ONLY_IF: &str = "Do the next step only if you do not change relay_selection. ";
    let none = String::new;
    let own_pair = Some("relay.example.org");
    let mistyped = Some("realy.example.org");
    let beta_selected = "relay_selection = [\"usw1-1\"]\n";
    let off = "[mesh.entitlement]\nmanaged_suffixes = []\n";
    let rig = Rig::new();
    let me = proxenos_types::hex(&rig.me.endpoint_id);
    let itself = format!("coordinator {me} {OWN}\n");
    for (config, hint, suffix, conditional) in [
        ("", none(), None, false),
        ("", coordinator(1, OWN), None, true),
        ("", none(), own_pair, true),
        ("", itself.clone(), own_pair, true),
        ("", itself.clone(), None, false),
        ("", none(), mistyped, false),
        (beta_selected, none(), own_pair, true),
        (beta_selected, itself, own_pair, true),
        (off, coordinator(1, OWN), None, true),
        (off, none(), None, false),
        (off, none(), own_pair, true),
    ] {
        rig.config(config);
        let root = rig.root_pub();
        let list = list(&rig, 1, &[relay("usw1-1", BETA), relay("own", OWN)]);
        let fingerprint = fp(&root);
        let given = Given {
            root_fingerprint: Some(&fingerprint),
            entitlement_url: suffix.map(|_| "https://entitlement.example.org"),
            managed_suffix: suffix,
            confirm_entitlement_host: None,
        };
        let run = run_given(&rig, &block(&root, &list, &hint), &given, None);
        let case = format!("{config:?}, {hint:?}, {suffix:?}");
        run.result
            .as_ref()
            .unwrap_or_else(|e| panic!("{case}: {e:#}"));
        assert!(!settings_path(&rig).exists(), "{case}");
        let out = &run.all_output;
        assert!(
            out.contains("entitlement.beta.proxenos.systems"),
            "{case}: {out}"
        );
        assert_eq!(
            out.contains("relay_selection in ")
                || out.contains("relay_selection, under [mesh] in "),
            conditional,
            "{case}: {out}"
        );
        let wins = config == off;
        assert_eq!(out.contains(ONLY_IF), conditional && !wins, "{case}: {out}");
        if wins {
            let facts = ring_beside_typed(&rig, config, "beta");
            assert_eq!(out.matches(&facts).count(), 1, "{case}: {out}");
            assert!(!out.contains(CONDITION), "{case}: {out}");
        }
        leave(&rig.state_dir, &mut Vec::new()).unwrap();
    }
}

/// Something in the block or the arguments is wrong, and the join says to put it right and
/// join again. That join saves the ring's pair by itself; typed as well, the pair would win
/// over later joins and outlive `proxd leave`. So it is only for a person who does not join
/// again. Where config.toml has a pair that wins already, that join does not cure it, and the
/// join gives facts and no condition.
#[test]
fn a_rings_pair_is_conditional_where_the_next_join_would_save_it() {
    const JOIN: &str = "Do the next step only if you do not join again. ";
    const BOTH: &str = "Do the next step only if you do not join again and do not change \
                        relay_selection. ";
    const LINES: &str = "url = \"https://entitlement.beta.proxenos.systems\"\n\
                         managed_suffixes = [\"relay.beta.proxenos.systems\"]\n";
    let own_pair = Some("relay.example.org");
    let beta = || vec![relay("usw1-1", BETA)];
    let beside_own = || vec![relay("usw1-1", BETA), relay("own", OWN)];
    let itself = |rig: &Rig| {
        let me = proxenos_types::hex(&rig.me.endpoint_id);
        format!("coordinator {me} {BETA}\n")
    };
    let gone = "https://gone.relay.beta.proxenos.systems/";
    // The relays, the block's coordinator (none: this machine), the suffix given and the
    // condition.
    let rows = [
        (
            beta(),
            Some(format!("coordinator abcd {BETA}\n")),
            None,
            JOIN,
        ),
        (beta(), Some(coordinator(7, BETA)), None, JOIN),
        (beta(), Some(coordinator(1, gone)), None, JOIN),
        // The arguments are what is wrong.
        (beta(), Some(coordinator(1, BETA)), own_pair, JOIN),
        (beside_own(), Some(coordinator(7, BETA)), own_pair, BOTH),
        // Nothing to put right: the two files name no coordinator.
        (beta(), Some(String::new()), None, ""),
        // This machine itself: no join saves the pair.
        (beta(), None, None, ""),
    ];
    for (relays, hint, suffix, only_if) in rows {
        for ((typed, wins), beside) in TYPED_PAIRS
            .into_iter()
            .flat_map(|typed| [(typed, false), (typed, true)])
        {
            let rig = Rig::new();
            let root = rig.root_pub();
            let list = list(&rig, 1, &relays);
            if beside {
                rig.config("relay_selection = [\"none\"]\n");
                join_list(&rig, &list, "").result.unwrap();
            }
            rig.config(typed);
            let hint = hint.clone().unwrap_or_else(|| itself(&rig));
            let fingerprint = fp(&root);
            let given = Given {
                root_fingerprint: Some(&fingerprint),
                entitlement_url: suffix.map(|_| "https://entitlement.example.org"),
                managed_suffix: suffix,
                confirm_entitlement_host: None,
            };
            let run = run_given(&rig, &block(&root, &list, &hint), &given, None);
            run.result.as_ref().unwrap();
            let out = &run.all_output;
            let case = format!("{typed:?}, {hint:?}, {suffix:?}, {beside}");
            assert_eq!(out.contains("stays as it was"), beside, "{case}: {out}");
            let config = rig.state_dir.join("config.toml").display().to_string();
            let what = if wins {
                format!("{}{LINES}", ring_beside_typed(&rig, typed, "beta"))
            } else if typed.is_empty() {
                format!("{only_if}Add these lines to {config}:\n\n[mesh.entitlement]\n{LINES}")
            } else {
                format!(
                    "{only_if}In {config}, make these the url and managed_suffixes lines of the \
                     [mesh.entitlement] table:\n\n{LINES}"
                )
            };
            let step = format!("This machine uses a managed beta relay. {what}");
            assert_eq!(out.matches(&step).count(), 1, "{case}: {out}");
            assert_eq!(
                out.contains(CONDITION),
                !wins && !only_if.is_empty(),
                "{case}: {out}"
            );
            if only_if.is_empty() {
                continue;
            }

            // Put right, the next join saves the pair. It is the one in use, unless a typed one
            // wins: then the printed lines are needed too.
            join_list(&rig, &list, &coordinator(1, BETA))
                .result
                .unwrap();
            let service = Some("https://entitlement.beta.proxenos.systems".to_string());
            let saved = written(&rig).unwrap().entitlement.expect("the pair");
            assert_eq!(Some(saved.url), service, "{case}");
            assert_eq!(voucher_service(&rig, BETA) == service, !wins, "{case}");
            if wins {
                rig.config(&format!("[mesh.entitlement]\n{LINES}"));
                assert_eq!(voucher_service(&rig, BETA), service, "{case}: the lines");
            }
        }
    }
}

/// As for a ring's pair: the one that the person gave, which the corrected join saves.
#[test]
fn a_given_pair_to_set_is_conditional_where_the_next_join_would_save_it() {
    const LINES: &str = "url = \"https://entitlement.example.org\"\n\
                         managed_suffixes = [\"relay.example.org\"]\n";
    let gone = "https://gone.relay.example.org/";
    for hint in [
        format!("coordinator abcd {OWN}\n"),
        coordinator(7, OWN),
        coordinator(1, gone),
    ] {
        for ((typed, wins), beside) in TYPED_PAIRS
            .into_iter()
            .flat_map(|typed| [(typed, false), (typed, true)])
        {
            let rig = Rig::new();
            let root = rig.root_pub();
            let list = list(&rig, 1, &[relay("own", OWN)]);
            if beside {
                join_list(&rig, &list, &coordinator(1, OWN)).result.unwrap();
            }
            rig.config(typed);
            let fingerprint = fp(&root);
            let given = Given {
                root_fingerprint: Some(&fingerprint),
                entitlement_url: Some("https://entitlement.example.org"),
                managed_suffix: Some("relay.example.org"),
                confirm_entitlement_host: Some("entitlement.example.org"),
            };
            let run = run_given(&rig, &block(&root, &list, &hint), &given, None);
            run.result.as_ref().unwrap();
            let out = &run.all_output;
            let case = format!("{typed:?}, {hint:?}, {beside}");
            assert_eq!(out.contains("stays as it was"), beside, "{case}: {out}");
            let step = if wins {
                given_beside_typed(&rig, typed)
            } else {
                "are not saved. Do the next step only if you do not join again. If this mesh's \
                 relays need them, set them under [mesh.entitlement] in "
                    .to_string()
            };
            assert_eq!(out.matches(&step).count(), 1, "{case}: {out}");
            assert_eq!(out.contains(CONDITION), !wins, "{case}: {out}");

            let right = block(&root, &list, &coordinator(1, OWN));
            run_given(&rig, &right, &given, None).result.unwrap();
            let service = Some("https://entitlement.example.org".to_string());
            let saved = written(&rig).unwrap().entitlement.expect("the pair");
            assert_eq!(Some(saved.url), service, "{case}");
            assert_eq!(voucher_service(&rig, OWN) == service, !wins, "{case}");
            if wins {
                rig.config(&format!("[mesh.entitlement]\n{LINES}"));
                assert_eq!(voucher_service(&rig, OWN), service, "{case}: the lines");
            }
        }
    }
}

/// The coordinator's relay is not selected. A person who selects it and joins again needs no
/// lines, since that join saves the pair, unless config.toml has one that wins: then they need
/// them as well, and are not told to leave them out.
#[test]
fn a_pair_to_set_is_right_too_for_a_person_who_changes_relay_selection() {
    const ONLY_IF: &str = "Do the next step only if you do not change relay_selection. ";
    const OWN_2: &str = "https://two.relay.example.org/";
    const BETA_2: &str = "https://usw1-2.relay.beta.proxenos.systems/";
    let beta = [relay("one", BETA), relay("two", BETA_2)];
    let own = [relay("one", OWN), relay("two", OWN_2)];
    // The relays, the service and the suffix of the pair, whether the person gives it, and the
    // words before the condition.
    let rows = [
        (
            beta,
            "https://entitlement.beta.proxenos.systems",
            "relay.beta.proxenos.systems",
            false,
            "This machine uses a managed beta relay. ",
        ),
        (
            own,
            "https://entitlement.example.org",
            "relay.example.org",
            true,
            "are not saved. ",
        ),
    ];
    for (relays, url, suffix, give, before) in rows {
        for ((typed, wins), beside) in TYPED_PAIRS
            .into_iter()
            .flat_map(|typed| [(typed, false), (typed, true)])
        {
            let rig = Rig::new();
            let root = rig.root_pub();
            let list = list(&rig, 1, &relays);
            if beside {
                rig.config("relay_selection = [\"none\"]\n");
                join_list(&rig, &list, "").result.unwrap();
            }
            rig.config(&format!("relay_selection = [\"one\"]\n{typed}"));
            let fingerprint = fp(&root);
            let given = Given {
                root_fingerprint: Some(&fingerprint),
                entitlement_url: give.then_some(url),
                managed_suffix: give.then_some(suffix),
                confirm_entitlement_host: give.then_some("entitlement.example.org"),
            };
            let text = block(&root, &list, &coordinator(1, &relays[1].url));
            let run = run_given(&rig, &text, &given, None);
            run.result.as_ref().unwrap();
            let out = &run.all_output;
            let case = format!("{url}, {typed:?}, {beside}");
            assert!(out.contains("relay is not selected"), "{case}: {out}");
            assert_eq!(out.contains("stays as it was"), beside, "{case}: {out}");
            let step = match (wins, give) {
                (true, true) => given_beside_typed(&rig, typed),
                (true, false) => format!("{before}{}", ring_beside_typed(&rig, typed, "beta")),
                (false, true) => {
                    format!("{before}{ONLY_IF}If this mesh's relays need them, set them under ")
                }
                (false, false) => format!("{before}{ONLY_IF}"),
            };
            assert_eq!(out.matches(&step).count(), 1, "{case}: {out}");
            assert_eq!(out.contains(CONDITION), !wins, "{case}: {out}");
            assert_eq!(out.contains(ONLY_IF), !wins, "{case}: {out}");

            let both = "relay_selection = [\"one\", \"two\"]\n";
            rig.config(&format!("{both}{typed}"));
            run_given(&rig, &text, &given, None).result.unwrap();
            let service = Some(url.to_string());
            let saved = written(&rig).unwrap().entitlement.expect("the pair");
            assert_eq!(Some(saved.url), service, "{case}");
            let asked = || voucher_service(&rig, &relays[1].url);
            assert_eq!(asked() == service, !wins, "{case}");
            if wins {
                rig.config(&format!(
                    "{both}[mesh.entitlement]\nurl = \"{url}\"\nmanaged_suffixes = [\"{suffix}\"]\n"
                ));
                assert_eq!(asked(), service, "{case}: the lines");
            }
        }
    }
}

/// config.toml has a pair for the coordinator's relay, or none for any, and only the other
/// relay is selected. What the join says of the lines holds whichever relays the person then
/// selects, the one, the other or both: the relays that the lines are for get their vouchers
/// from the new address, and those that only the old one served get none.
#[test]
fn beside_a_typed_pair_that_wins_the_join_says_what_the_lines_change() {
    const OFF: &str = "[mesh.entitlement]\nmanaged_suffixes = []\n";
    let table = |(url, suffix): (&str, &str)| {
        format!("[mesh.entitlement]\nurl = \"{url}\"\nmanaged_suffixes = [\"{suffix}\"]\n")
    };
    let production = (
        "https://entitlement.proxenos.systems",
        "relay.proxenos.systems",
    );
    let beta = (
        "https://entitlement.beta.proxenos.systems",
        "relay.beta.proxenos.systems",
    );
    let own = ("https://entitlement.example.org", "relay.example.org");
    // The relay in use and its pair, which the join prints or the person gives; the
    // coordinator's relay and its pair; the ring whose lines are printed.
    for (in_use, new, coordinators, old, ring) in [
        (PROD, production, BETA, beta, Some("production")),
        (BETA, beta, OWN, own, Some("beta")),
        (OWN, own, BETA, beta, None),
    ] {
        for (typed, old_service) in [(table(old), Some(old.0)), (OFF.to_string(), None)] {
            for selected in [&["one"][..], &["two"], &["one", "two"]] {
                let rig = Rig::new();
                let root = rig.root_pub();
                let list = list(&rig, 1, &[relay("one", in_use), relay("two", coordinators)]);
                rig.config(&format!("relay_selection = [\"one\"]\n{typed}"));
                let fingerprint = fp(&root);
                let given = Given {
                    root_fingerprint: Some(&fingerprint),
                    entitlement_url: ring.is_none().then_some(new.0),
                    managed_suffix: ring.is_none().then_some(new.1),
                    confirm_entitlement_host: None,
                };
                let hint = coordinator(1, coordinators);
                let run = run_given(&rig, &block(&root, &list, &hint), &given, None);
                run.result.as_ref().unwrap();
                let out = &run.all_output;
                let case = format!("{in_use}, {typed:?}, {selected:?}");
                assert!(out.contains("relay is not selected"), "{case}: {out}");
                let facts = match ring {
                    Some(ring) => ring_beside_typed(&rig, &typed, ring),
                    None => given_beside_typed(&rig, &typed),
                };
                assert_eq!(out.matches(&facts).count(), 1, "{case}: {out}");
                assert!(!out.contains(CONDITION), "{case}: {out}");

                // The person selects, joins again without a pair and then sets the lines.
                let selection = format!("relay_selection = {selected:?}\n");
                rig.config(&format!("{selection}{typed}"));
                join_list(&rig, &list, &hint).result.unwrap();
                let asked = || {
                    let services = [("one", in_use), ("two", coordinators)]
                        .into_iter()
                        .filter(|(name, _)| selected.contains(name));
                    services
                        .map(|(name, relay)| (name, voucher_service(&rig, relay)))
                        .collect::<Vec<_>>()
                };
                let served = |by_name: [Option<&str>; 2]| {
                    ["one", "two"]
                        .into_iter()
                        .zip(by_name.map(|service| service.map(str::to_string)))
                        .filter(|(name, _)| selected.contains(name))
                        .collect::<Vec<_>>()
                };
                assert_eq!(asked(), served([None, old_service]), "{case}: before");
                rig.config(&format!("{selection}{}", table(new)));
                assert_eq!(asked(), served([Some(new.0), None]), "{case}: the lines");
            }
        }
    }
}

/// With relays of both rings in use, a coordinator set by hand would leave one ring
/// without vouchers. So the join shows no form for one, whatever the block names, and says
/// what to change first. The coordinator's own machine has its own line to add.
#[test]
fn a_join_over_both_rings_shows_no_form_for_a_coordinator() {
    let both = "relay_selection = [\"eu1\", \"usw1-1\"]\n";
    for (config, hint) in [
        ("", coordinator(1, PROD)),
        ("", coordinator(1, BETA)),
        ("", String::new()),
        ("", format!("coordinator abcd {PROD}\n")),
        ("", coordinator(7, PROD)),
        ("", coordinator(1, "https://gone.relay.example.net/")),
        ("", coordinator(1, OWN)),
        (both, coordinator(1, OWN)),
    ] {
        let rig = Rig::new();
        rig.config(config);
        let relays = [relay("eu1", PROD), relay("usw1-1", BETA), relay("own", OWN)];
        let run = join_list(&rig, &list(&rig, 1, &relays), &hint);
        run.result.as_ref().unwrap();
        let (out, case) = (&run.all_output, format!("{config:?}, {hint:?}"));
        assert!(
            out.contains("only one entitlement address"),
            "{case}: {out}"
        );
        assert!(out.contains("oin again"), "{case}: {out}");
        for form in [
            "[[mesh.coordinators]]",
            "add these lines",
            "Without a",
            "leave that entry out",
        ] {
            assert!(!out.contains(form), "{case}, {form}: {out}");
        }
    }
    let rig = Rig::new();
    let me = proxenos_types::hex(&rig.me.endpoint_id);
    let list = list(&rig, 1, &[relay("eu1", PROD), relay("usw1-1", BETA)]);
    let run = join_list(&rig, &list, &format!("coordinator {me} {PROD}\n"));
    run.result.as_ref().unwrap();
    let out = &run.all_output;
    assert!(out.contains("serve_coordinator = true"), "{out}");
    assert!(!out.contains("[[mesh.coordinators]]"), "{out}");
}

/// On the coordinator's own machine too, no one pair is right for relays of both rings: the
/// join says so after the line that serves the coordinator. Followed as printed, the next
/// join says it no more, and prints the pair that the beta relays need.
#[test]
fn the_coordinators_own_machine_is_told_that_it_uses_relays_of_both_rings() {
    let rig = Rig::new();
    let me = proxenos_types::hex(&rig.me.endpoint_id);
    let hint = format!("coordinator {me} {PROD}\n");
    let list = list(&rig, 1, &[relay("eu1", PROD), relay("usw1-1", BETA)]);
    let mix = format!(
        "\nAlso, this machine uses managed beta relays and managed production relays, and it can \
         have only one entitlement address. relay_selection, under [mesh] in {}, sets which \
         relays this machine uses; if it is not there, the machine uses all of them. Set it and \
         join again.\n",
        rig.state_dir.join("config.toml").display()
    );
    for (config, mixed, beta_pair) in [
        ("", true, false),
        ("relay_selection = [\"usw1-1\"]\n", false, true),
        ("relay_selection = [\"eu1\"]\n", false, false),
    ] {
        rig.config(config);
        let run = join_list(&rig, &list, &hint);
        run.result.as_ref().unwrap();
        let out = &run.all_output;
        let served = out.find("the line serve_coordinator = true").expect(out);
        assert_eq!(out.matches(&mix).count(), usize::from(mixed), "{out}");
        assert_eq!(out.contains("Also, "), mixed, "{out}");
        assert!(!mixed || out.find(&mix) > Some(served), "{out}");
        assert_eq!(
            out.contains("url = \"https://entitlement.beta.proxenos.systems\"\n"),
            beta_pair,
            "{config:?}: {out}"
        );
        assert!(!settings_path(&rig).exists(), "{out}");
    }
}

/// Refused settings write no file and say why; the trust files are installed, and
/// the same list with a good coordinator then writes the file.
#[test]
fn refused_settings_write_no_file_and_the_next_join_can_repair_them() {
    let rig = Rig::new();
    let relays = [relay("eu1", PROD), relay("own", OWN)];
    let list = list(&rig, 1, &relays);
    for (hint, reason) in [
        (String::new(), "no coordinator was given."),
        (coordinator(1, OWN), "another selected relay is"),
        (coordinator(7, PROD), "not a member"),
    ] {
        let run = join_list(&rig, &list, &hint);
        run.result
            .as_ref()
            .unwrap_or_else(|e| panic!("{reason}: {e:#}"));
        assert!(run.all_output.contains(reason), "{}", run.all_output);
        assert!(run.all_output.contains("Joined."), "{}", run.all_output);
        // This machine's config.toml has a [mesh] table, so the mesh is on by it.
        assert!(
            run.all_output.contains("runs on what") && !run.all_output.contains("\n[mesh]\n"),
            "{}",
            run.all_output
        );
        assert!(!settings_path(&rig).exists(), "{reason}");
        assert_eq!(std::fs::read(rig.path("snapshot.bin")).unwrap(), list);
    }
    // An own relay beside the built-in ring's is no reason to refuse.
    join_list(&rig, &list, &coordinator(1, PROD))
        .result
        .unwrap();
    let first = std::fs::read(settings_path(&rig)).unwrap();
    let mesh = tree(&rig.mesh());

    // The same list again: another coordinator replaces the file, and only it.
    join_list(&rig, &list, &coordinator(2, PROD))
        .result
        .unwrap();
    assert_ne!(std::fs::read(settings_path(&rig)).unwrap(), first);
    assert_eq!(tree(&rig.mesh()), mesh, "a repair changes no trust file");

    // Refused with a file there: the earlier one stays, and the person is told.
    let before = tree(&rig.state_dir);
    let run = join_list(&rig, &list, &coordinator(7, PROD));
    run.result.as_ref().unwrap();
    assert!(
        run.all_output.contains("stays as it was"),
        "{}",
        run.all_output
    );
    assert_eq!(tree(&rig.state_dir), before);
}

/// A newer list goes in on a re-join only where no settings file is there; an older
/// one never does; and the list that proxd kept counts.
#[test]
fn a_re_join_installs_a_newer_list_only_without_a_settings_file() {
    let relays = [relay("eu1", PROD)];
    let rig = Rig::new();
    let [v1, v2, v3] = [1, 2, 3].map(|epoch| list(&rig, epoch, &relays));
    join_list(&rig, &v1, "").result.unwrap();
    join_list(&rig, &v2, "")
        .result
        .expect("a newer list, no settings file");
    assert_eq!(std::fs::read(rig.path("snapshot.bin")).unwrap(), v2);
    let refused = |list: &[u8], words: &str| {
        let before = tree(&rig.state_dir);
        let run = join_list(&rig, list, &coordinator(1, PROD));
        assert!(err_text(&run).contains(words), "{}", err_text(&run));
        assert_eq!(tree(&rig.state_dir), before, "{words}");
    };
    refused(&v1, "older than the one on this machine");

    join_list(&rig, &v2, &coordinator(1, PROD)).result.unwrap();
    refused(&v3, "newer than the one on this machine");

    // proxd has received version 3 since: that one repairs, version 2 is old.
    std::fs::write(rig.path("snapshot.kept.bin"), &v3).unwrap();
    refused(&v2, "older than the one on this machine");
    join_list(&rig, &v3, &coordinator(2, PROD)).result.unwrap();
    assert_eq!(std::fs::read(rig.path("snapshot.bin")).unwrap(), v2);
    leave(&rig.state_dir, &mut Vec::new()).unwrap();
    assert!(!settings_path(&rig).exists());
}

/// A re-join works only over this machine's own finished join: anything left by a
/// stopped one sends to leave, and a file of the settings' names that no record
/// names is for the person to move.
#[test]
fn a_re_join_over_an_unfinished_or_foreign_state_refuses() {
    let names = [
        ("mesh/join-install.json.tmp", "run `proxd leave` first"),
        ("mesh/root-pub.sec1.join-tmp", "run `proxd leave` first"),
        ("mesh/snapshot.bin.join-tmp", "run `proxd leave` first"),
        ("join.toml.join-tmp", "move it away"),
        ("join.toml", "move it away"),
    ];
    for (name, way_on) in names {
        let rig = Rig::new();
        let list = list(&rig, 1, &[relay("eu1", PROD)]);
        join_list(&rig, &list, "").result.unwrap();
        std::fs::write(rig.state_dir.join(name), b"left here").unwrap();
        let before = tree(&rig.state_dir);
        let run = join_list(&rig, &list, &coordinator(1, PROD));
        let file = name.rsplit('/').next().unwrap();
        let err = err_text(&run);
        assert!(err.contains(file) && err.contains(way_on), "{name}: {err}");
        assert_eq!(tree(&rig.state_dir), before, "{name}");
    }
}

/// A re-join that stops leaves the earlier list and settings whole. The next join
/// goes on from there, or sends to leave and changes nothing.
#[test]
fn a_re_join_stopped_at_any_point_is_repaired_or_sent_to_leave() {
    use install::Point::*;
    let relays = [relay("eu1", PROD)];
    // Whether a settings file was there, the stop, and whether a join goes on.
    for (had_settings, stop, goes_on) in [
        (false, SnapshotTempWritten, false),
        (false, SettingsMarkTempWritten, false),
        (false, SettingsMarked, true),
        (false, SettingsTempWritten, true),
        (false, SettingsPlaced, true),
        (true, SettingsTempWritten, true),
        (true, SettingsPlaced, true),
    ] {
        let case = format!("settings before: {had_settings}, stopped at {stop:?}");
        let rig = Rig::new();
        let [v1, v2] = [1, 2].map(|epoch| list(&rig, epoch, &relays));
        let (hint, newest) = if had_settings {
            (coordinator(1, PROD), &v1)
        } else {
            (String::new(), &v2)
        };
        join_list(&rig, &v1, &hint).result.unwrap();
        let settings = || std::fs::read(settings_path(&rig)).ok();
        let first = settings();
        assert_eq!(first.is_some(), had_settings, "{case}");

        let stopped = join_with_after(&rig, newest, &coordinator(2, PROD), |point| {
            if point == stop {
                return Err(std::io::Error::other("stopped here by the test"));
            }
            Ok(())
        });
        let err = format!("{:#}", stopped.expect_err("a stop at each point"));
        assert!(err.contains("stopped here"), "{case}: {err}");
        if stop != SnapshotTempWritten {
            assert!(err.contains("run `proxd join` again"), "{case}: {err}");
        }
        let list_now = std::fs::read(rig.path("snapshot.bin")).unwrap();
        let list_left = if stop == SnapshotTempWritten {
            &v1
        } else {
            newest
        };
        assert_eq!(&list_now, list_left, "{case}: a whole list");
        if stop != SettingsPlaced {
            assert_eq!(settings(), first, "{case}: the earlier settings");
        }

        let before = tree(&rig.state_dir);
        let next = join_list(&rig, newest, &coordinator(2, PROD));
        if goes_on {
            next.result.unwrap_or_else(|e| panic!("{case}: {e:#}"));
            let got = written(&rig).expect("a settings file").coordinator;
            let id = proxenos_types::hex(&Member::other(2).endpoint_id);
            assert_eq!(got.expect("a coordinator").endpoint_id, id, "{case}");
        } else {
            let err = err_text(&next);
            assert!(err.contains("proxd leave"), "{case}: {err}");
            assert_eq!(tree(&rig.state_dir), before, "{case}");
        }
        leave(&rig.state_dir, &mut Vec::new()).unwrap_or_else(|e| panic!("{case}: {e:#}"));
        for (path, _) in tree(&rig.state_dir) {
            let name = path.file_name().unwrap().to_string_lossy();
            assert!(!name.contains("join"), "{case}: {name} is left");
        }
    }
}

/// A re-join that cannot put one of its files in place fails, and leaves no
/// temporary file and nothing that stops the next one. A folder in the file's place
/// fails the rename on every platform.
#[test]
fn a_re_join_whose_rename_fails_does_not_stop_the_next_one() {
    use install::Point::*;
    for (point, name) in [
        (SnapshotTempWritten, "snapshot.bin"),
        (SettingsMarkTempWritten, "join-install.json"),
        (SettingsTempWritten, "join.toml"),
    ] {
        let rig = Rig::new();
        let [v1, v2] = [1, 2].map(|epoch| list(&rig, epoch, &[relay("eu1", PROD)]));
        join_list(&rig, &v1, "").result.unwrap();
        let file = match point {
            SettingsTempWritten => settings_path(&rig),
            _ => rig.path(name),
        };
        let temps = || {
            let files = tree(&rig.state_dir).into_iter().map(|(path, _)| path);
            files
                .filter(|path| path.to_string_lossy().ends_with("tmp"))
                .count()
        };
        // The first join wrote no join.toml.
        let was_there = file.exists();
        let aside = rig.state_dir.with_extension("aside");
        let hint = coordinator(1, PROD);
        let failed = join_with_after(&rig, &v2, &hint, |at| {
            if at == point {
                assert_eq!(temps(), 1, "INSTRUMENT: {name}");
                if was_there {
                    std::fs::rename(&file, &aside)?;
                }
                std::fs::create_dir(&file)?;
                std::fs::write(file.join("in the way"), b"")?;
            }
            Ok(())
        });
        let err = format!("{:#}", failed.expect_err("a folder is in the way"));
        assert!(
            err.contains(&format!("rename to {}", file.display())),
            "INSTRUMENT: {name}: {err}"
        );
        assert_eq!(temps(), 0, "{name}: a temporary file is left");

        std::fs::remove_dir_all(&file).unwrap();
        if was_there {
            std::fs::rename(&aside, &file).unwrap();
        }
        join_list(&rig, &v2, &hint)
            .result
            .unwrap_or_else(|e| panic!("{name}: the next join: {e:#}"));
        assert_eq!(std::fs::read(rig.path("snapshot.bin")).unwrap(), v2);
        assert!(written(&rig).is_some(), "{name}: a settings file");
    }
}

/// The coordinator's own machine: no form that it could only fill in with itself.
#[test]
fn a_join_on_the_coordinators_own_machine_names_the_line_it_needs() {
    let rig = Rig::new();
    let id = proxenos_types::hex(&rig.me.endpoint_id);
    let hint = format!("coordinator {id} {PROD}\n");
    let run = join_list(&rig, &list(&rig, 1, &[relay("eu1", PROD)]), &hint);
    run.result.as_ref().unwrap();
    let out = &run.all_output;
    assert!(
        out.contains("the coordinator given is this machine"),
        "{out}"
    );
    assert!(out.contains("the line serve_coordinator = true"), "{out}");
    assert!(!out.contains("[[mesh.coordinators]]"), "{out}");
    assert!(!settings_path(&rig).exists(), "{out}");
}

/// A pair that the person gave is not saved when no settings file is written. The
/// join says so, asks for no host, and repeats neither value: from a block on the
/// coordinator's own machine, from the two files, which name no coordinator, and
/// beside the settings of an earlier join.
#[test]
fn a_join_that_writes_no_settings_says_that_the_pair_given_is_not_saved() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let list = list(&rig, 1, &[relay("own", OWN)]);
    let fingerprint = fp(&root);
    let given = Given {
        root_fingerprint: Some(&fingerprint),
        entitlement_url: Some("https://entitlement.example.org"),
        managed_suffix: Some("relay.example.org"),
        confirm_entitlement_host: None,
    };
    let unsaved = format!(
        "The entitlement address and suffix given are not saved. If this mesh's relays need them, \
         set them under [mesh.entitlement] in {}, as url = \"<the address>\" and managed_suffixes = \
         [\"<the suffix>\"].",
        rig.state_dir.join("config.toml").display()
    );
    let me = proxenos_types::hex(&rig.me.endpoint_id);
    let named = block(&root, &list, &format!("coordinator {me} {OWN}\n"));

    let files = tempfile::TempDir::new().unwrap();
    let [root_file, list_file] = phone_files(files.path(), &root, &list);
    let two_files = [Input::File(&root_file), Input::File(&list_file)];

    for (inputs, text, line) in [
        (
            &[Input::Stdin][..],
            named.as_str(),
            "the line serve_coordinator = true, directly under a line [mesh];",
        ),
        (
            &two_files[..],
            "",
            "leave that entry out: its line is serve_coordinator = true, under [mesh].",
        ),
    ] {
        let run = run_inputs(&rig, inputs, text, &given, None);
        run.result.as_ref().unwrap();
        let out = &run.all_output;
        assert!(out.contains(&unsaved), "{out}");
        assert!(out.contains(line), "{out}");
        assert!(!out.contains("example.org"), "a value is repeated: {out}");
        assert!(run.prompts.is_empty(), "{:?}", run.prompts);
        assert!(!settings_path(&rig).exists(), "{out}");
    }

    let another = coordinator(1, OWN);
    join_list(&rig, &list, &another).result.unwrap();
    let earlier = std::fs::read(settings_path(&rig)).unwrap();
    let run = run_given(&rig, &named, &given, None);
    run.result.as_ref().unwrap();
    let out = &run.all_output;
    assert!(out.contains("stays as it was"), "{out}");
    assert!(out.contains(&unsaved), "{out}");
    assert!(!out.contains("example.org"), "a value is repeated: {out}");
    assert!(run.prompts.is_empty(), "{:?}", run.prompts);
    assert_eq!(std::fs::read(settings_path(&rig)).unwrap(), earlier);
}

/// The coordinator's role moves to a machine that joined with another coordinator:
/// what the join says to do ends without the old settings and with the line, from a
/// block that names this machine and from the two files.
#[test]
fn a_joined_machine_that_becomes_the_coordinator_is_led_to_its_line() {
    for (from_files, line) in [
        (false, "the line serve_coordinator = true"),
        (true, "its line is serve_coordinator = true"),
    ] {
        let rig = Rig::new();
        let root = rig.root_pub();
        let list = list(&rig, 1, &[relay("eu1", PROD)]);
        join_list(&rig, &list, &coordinator(1, PROD))
            .result
            .unwrap();
        let earlier = std::fs::read(settings_path(&rig)).unwrap();

        let id = proxenos_types::hex(&rig.me.endpoint_id);
        let itself = block(&root, &list, &format!("coordinator {id} {PROD}\n"));
        let files = tempfile::TempDir::new().unwrap();
        let [root_file, list_file] = phone_files(files.path(), &root, &list);
        let two_files = [Input::File(&root_file), Input::File(&list_file)];
        let fingerprint = fp(&root);
        let given = Given {
            root_fingerprint: Some(&fingerprint),
            ..Given::default()
        };
        let again = || {
            let run = if from_files {
                run_inputs(&rig, &two_files, "", &given, None)
            } else {
                run_given(&rig, &itself, &given, None)
            };
            run.result.as_ref().unwrap();
            run.all_output
        };

        let out = again();
        assert!(
            out.contains("run `proxd leave` and join again: the join then names the line"),
            "{out}"
        );
        assert_eq!(std::fs::read(settings_path(&rig)).unwrap(), earlier);

        leave(&rig.state_dir, &mut Vec::new()).unwrap();
        let out = again();
        assert!(out.contains(line), "{out}");
        assert!(!settings_path(&rig).exists(), "{out}");
    }
}

/// A pair that this machine's relays cannot use, or do not need: the join says so, and
/// never how to set it. On a mesh with no relay too, and beside earlier settings.
#[test]
fn a_join_never_tells_the_person_to_set_a_pair_that_its_relays_cannot_use() {
    const COVERS_NONE: &str = "given are not saved: that suffix covers none of the relays that \
                               this machine uses.";
    const NO_RELAY: &str = "given are not saved: this machine uses no relay.";
    const NOT_NEEDED: &str = "given are not saved: this machine uses managed relays, which \
                              need no entitlement address of your own.";
    const ONLY_ONE: &str = "given are not saved: this machine also uses managed relays, and \
                            it can have only one entitlement address at a time. Which relays it \
                            uses is set by relay_selection in ";
    let own_service = ("https://entitlement.example.org", "relay.example.org");
    let [built_in, _] = crate::entitlement::built_in_pairs();
    let built_in = (built_in.url.as_str(), built_in.managed_suffixes[0].as_str());
    for (relays, mine, (url, suffix), reason, said) in [
        (
            vec![relay("eu1", PROD)],
            false,
            own_service,
            "leave the two arguments out",
            COVERS_NONE,
        ),
        (
            vec![relay("eu1", PROD)],
            true,
            built_in,
            "is this machine",
            NOT_NEEDED,
        ),
        (
            vec![relay("eu1", PROD), relay("own", OWN)],
            false,
            own_service,
            "leave the two arguments out",
            ONLY_ONE,
        ),
        (
            vec![],
            false,
            own_service,
            config_lines::IGNORED_HINT,
            NO_RELAY,
        ),
    ] {
        let rig = Rig::new();
        let root = rig.root_pub();
        let list = list(&rig, 1, &relays);
        let hint = if mine {
            let id = proxenos_types::hex(&rig.me.endpoint_id);
            format!("coordinator {id} {PROD}\n")
        } else {
            coordinator(1, PROD)
        };
        let fingerprint = fp(&root);
        let given = Given {
            root_fingerprint: Some(&fingerprint),
            entitlement_url: Some(url),
            managed_suffix: Some(suffix),
            confirm_entitlement_host: None,
        };
        let text = block(&root, &list, &hint);
        for beside in [false, true] {
            if beside {
                // An earlier join's settings: with the coordinator, or without a relay.
                let first = if relays.is_empty() {
                    String::new()
                } else {
                    coordinator(1, PROD)
                };
                join_list(&rig, &list, &first).result.unwrap();
            }
            let earlier = std::fs::read(settings_path(&rig)).ok();
            assert_eq!(earlier.is_some(), beside);
            let run = run_given(&rig, &text, &given, None);
            run.result.as_ref().unwrap();
            let out = &run.all_output;
            // Beside earlier settings, a mesh with no relay has words of its own.
            let reason = if beside && relays.is_empty() {
                "Join again without the coordinator line."
            } else {
                reason
            };
            assert!(out.contains(reason), "{out}");
            assert!(out.contains(said), "{reason}, beside {beside}: {out}");
            assert!(!out.contains("set them under"), "{out}");
            assert!(!out.contains(url), "a value is repeated: {out}");
            assert!(run.prompts.is_empty(), "{:?}", run.prompts);
            assert_eq!(std::fs::read(settings_path(&rig)).ok(), earlier);
        }
    }
}

/// A form for a coordinator, and the sentence that this machine learns of no change,
/// are for a config file that names none.
#[test]
fn a_join_shows_no_form_where_the_config_file_has_a_coordinator() {
    let id = proxenos_types::hex(&Member::other(2).endpoint_id);
    let named = format!("[[mesh.coordinators]]\nendpoint_id = \"{id}\"\nrelay_url = \"{PROD}\"\n");
    let relays = [relay("eu1", PROD), relay("own", OWN)];
    for (config, hint, form, way_on) in [
        (
            String::new(),
            String::new(),
            true,
            "Join again once that is put right",
        ),
        (
            named.clone(),
            String::new(),
            false,
            "If that is right for this mesh, add no coordinator.",
        ),
        (
            "serve_coordinator = true\n".into(),
            String::new(),
            false,
            "If that is right for this mesh, add no coordinator.",
        ),
        (
            named,
            coordinator(7, PROD),
            false,
            "Join again once that is put right.",
        ),
    ] {
        let rig = Rig::new();
        rig.config(&config);
        let run = join_list(&rig, &list(&rig, 1, &relays), &hint);
        run.result.as_ref().unwrap();
        let out = &run.all_output;
        for words in [
            "[[mesh.coordinators]]",
            "will not learn of membership changes",
        ] {
            assert_eq!(out.contains(words), form, "{config:?}, {words}: {out}");
        }
        assert!(out.contains(way_on), "{config:?}: {out}");
        assert!(out.contains("No settings file is written"), "{out}");
    }
}

/// Where the relays in use are the reason, the join names the setting that decides
/// which they are, with an earlier settings file or without.
#[test]
fn a_join_refused_for_the_relays_in_use_names_relay_selection() {
    let selected = "relay_selection = [\"own\"]\n";
    for (config, relays, hint, reason) in [
        (
            selected,
            vec![relay("eu1", PROD), relay("own", OWN)],
            coordinator(1, PROD),
            "is not selected",
        ),
        (
            "",
            vec![relay("eu1", PROD), relay("own", OWN)],
            coordinator(1, OWN),
            "another selected relay is",
        ),
        (
            "",
            vec![relay("eu1", PROD), relay("usw1-1", BETA)],
            coordinator(1, PROD),
            "only one entitlement address",
        ),
    ] {
        for beside in [false, true] {
            let rig = Rig::new();
            let list = list(&rig, 1, &relays);
            if beside {
                rig.config("relay_selection = [\"eu1\"]\n");
                join_list(&rig, &list, &coordinator(1, PROD))
                    .result
                    .unwrap();
            }
            rig.config(config);
            let run = join_list(&rig, &list, &hint);
            run.result.as_ref().unwrap();
            let out = &run.all_output;
            assert!(out.contains(reason), "{out}");
            assert_eq!(out.contains("stays as it was"), beside, "{out}");
            let step = format!(
                "relay_selection, under [mesh] in {}, sets which relays this machine uses; if it is \
                 not there, the machine uses all of them. Set it and join again",
                rig.state_dir.join("config.toml").display()
            );
            assert_eq!(out.matches(&step).count(), 1, "{reason}, {beside}: {out}");
        }
    }
}

/// As for a ring's pair: the one that the person gave and is told how to set.
#[test]
fn a_given_pair_to_set_is_conditional_where_the_join_names_relay_selection() {
    let relays = [relay("eu1", PROD), relay("own", OWN)];
    for (hint, only_if) in [
        (
            coordinator(1, PROD),
            "Do the next step only if you do not change relay_selection. ",
        ),
        (String::new(), ""),
    ] {
        for beside in [false, true] {
            let rig = Rig::new();
            rig.config("relay_selection = [\"own\"]\n");
            let root = rig.root_pub();
            let list = list(&rig, 1, &relays);
            if beside {
                join_list(&rig, &list, &coordinator(1, OWN)).result.unwrap();
            }
            let fingerprint = fp(&root);
            let given = Given {
                root_fingerprint: Some(&fingerprint),
                entitlement_url: Some("https://entitlement.example.org"),
                managed_suffix: Some("relay.example.org"),
                confirm_entitlement_host: None,
            };
            let run = run_given(&rig, &block(&root, &list, &hint), &given, None);
            run.result.as_ref().unwrap();
            let out = &run.all_output;
            assert_eq!(out.contains("stays as it was"), beside, "{out}");
            assert_eq!(
                out.contains("relay_selection, under [mesh] in "),
                !only_if.is_empty(),
                "{out}"
            );
            let step = format!("are not saved. {only_if}If this mesh's relays need them, set them");
            assert!(out.contains(&step), "{beside}: {out}");
        }
    }
}

/// The earlier settings can name a coordinator on a relay that the list no longer signs.
/// The step that the join names then replaces them.
#[test]
fn a_join_without_the_coordinator_line_replaces_the_settings_of_a_relay_that_is_gone() {
    let rig = Rig::new();
    let first = list(&rig, 1, &[relay("eu1", PROD)]);
    join_list(&rig, &first, &coordinator(1, PROD))
        .result
        .unwrap();
    let earlier = written(&rig).unwrap();
    assert!(earlier.coordinator.is_some());
    // proxd has received a list with no relay since.
    let second = list(&rig, 2, &[]);
    std::fs::write(rig.path("snapshot.kept.bin"), &second).unwrap();

    let run = join_list(&rig, &second, &coordinator(1, PROD));
    run.result.as_ref().unwrap();
    let out = &run.all_output;
    assert!(
        out.contains("stays as it was.\nJoin again without the coordinator line.\n"),
        "{out}"
    );
    assert!(!out.contains("once that is put right"), "{out}");
    assert_eq!(written(&rig).unwrap(), earlier);

    let run = join_list(&rig, &second, "");
    run.result.as_ref().unwrap();
    let out = &run.all_output;
    assert!(out.contains("This mesh's settings are in "), "{out}");
    let now = written(&rig).unwrap();
    assert!(
        now.coordinator.is_none() && now.entitlement.is_none(),
        "{out}"
    );
}

/// Why a pair that was given does not fit: each cause by its own name, and never a step
/// to set the pair.
#[test]
fn a_join_names_the_cause_that_keeps_a_given_pair_from_fitting() {
    const TWO: &str = "https://two.relay.example.net/";
    let own = || relay("own", OWN);
    let two = || relay("two", TWO);
    for (config, relays, hint, cause) in [
        (
            "",
            vec![],
            coordinator(1, OWN),
            "this machine uses no relay.",
        ),
        (
            "relay_selection = [\"two\"]\n",
            vec![own(), two()],
            String::new(),
            "leaves out the relay that the suffix covers.",
        ),
        (
            "relay_selection = [\"none\"]\n",
            vec![own()],
            String::new(),
            "leaves out the relay that the suffix covers.",
        ),
        (
            "",
            vec![two()],
            String::new(),
            "that suffix covers none of the relays that this machine uses.",
        ),
        (
            "",
            vec![own(), two()],
            coordinator(1, TWO),
            "the suffix does not cover the relay of the coordinator.",
        ),
    ] {
        let rig = Rig::new();
        rig.config(config);
        let root = rig.root_pub();
        let list = list(&rig, 1, &relays);
        let fingerprint = fp(&root);
        let given = Given {
            root_fingerprint: Some(&fingerprint),
            entitlement_url: Some("https://entitlement.example.org"),
            managed_suffix: Some("relay.example.org"),
            confirm_entitlement_host: None,
        };
        let run = run_given(&rig, &block(&root, &list, &hint), &given, None);
        run.result.as_ref().unwrap();
        let out = &run.all_output;
        assert!(
            out.contains("The entitlement address and suffix given are not saved: "),
            "{cause}: {out}"
        );
        assert!(out.contains(cause), "{cause}: {out}");
        assert!(!out.contains("set them under"), "{cause}: {out}");
        assert!(run.prompts.is_empty(), "{:?}", run.prompts);
    }
}

/// Two mistakes at once: `relay_selection` names no signed relay, and the suffix given covers
/// none. The join names the setting, and shows no form for a coordinator, which would not
/// cure it. A person who wants no relay gives no pair: that join writes its settings, and
/// beside earlier ones it is told that they go. A list that signs no relay has nothing to
/// select.
#[test]
fn a_pair_given_where_no_relay_is_selected_names_relay_selection() {
    const REPLACES: &str = " That join replaces the earlier settings: a coordinator and an \
                            entitlement address in them are then gone.";
    let none = "relay_selection = [\"none\"]\n";
    let serves = "relay_selection = [\"none\"]\nserve_coordinator = true\n";
    let own = || vec![relay("own", OWN)];
    for (config, relays, named) in [
        (none, own(), true),
        ("relay_selection = []\n", own(), true),
        (serves, own(), true),
        (none, vec![], false),
    ] {
        for beside in [false, true] {
            let rig = Rig::new();
            let root = rig.root_pub();
            let list = list(&rig, 1, &relays);
            let fingerprint = fp(&root);
            let given = Given {
                root_fingerprint: Some(&fingerprint),
                entitlement_url: Some("https://entitlement.example.org"),
                managed_suffix: Some("realy.example.org"),
                confirm_entitlement_host: None,
            };
            if beside && relays.is_empty() {
                join_list(&rig, &list, "").result.unwrap();
            } else if beside {
                let right = Given {
                    managed_suffix: Some("relay.example.org"),
                    confirm_entitlement_host: Some("entitlement.example.org"),
                    ..given
                };
                let text = block(&root, &list, &coordinator(1, OWN));
                run_given(&rig, &text, &right, None).result.unwrap();
                let earlier = written(&rig).expect("a settings file");
                assert!(earlier.coordinator.is_some() && earlier.entitlement.is_some());
            }
            rig.config(config);
            let run = run_given(&rig, &block(&root, &list, ""), &given, None);
            run.result.as_ref().unwrap();
            let out = &run.all_output;
            let case = format!("{config:?}, {} relays, {beside}", relays.len());
            let reason = "an entitlement address was given, but this machine uses no relay";
            let why = if named {
                ": relay_selection names none of the relays that the snapshot signs. "
            } else {
                "."
            };
            assert!(out.contains(&format!("{reason}{why}")), "{case}: {out}");
            let step = format!(
                "relay_selection, under [mesh] in {}, sets which relays this machine uses; if it is \
                 not there, the machine uses all of them. Set it and join again. If this machine is \
                 to use no relay, join again without the entitlement address and suffix.{}\n",
                rig.state_dir.join("config.toml").display(),
                if beside { REPLACES } else { "" }
            );
            assert_eq!(
                out.matches(&step).count(),
                usize::from(named),
                "{case}: {out}"
            );
            for form in [
                "[[mesh.coordinators]]",
                "will not learn of membership changes",
            ] {
                assert!(!out.contains(form), "{case}, {form}: {out}");
            }
            assert_eq!(out.contains("stays as it was"), beside, "{case}: {out}");
            assert_eq!(out.contains(REPLACES), named && beside, "{case}: {out}");
            if named {
                join_list(&rig, &list, "").result.unwrap();
                let now = written(&rig).expect("a settings file");
                assert!(
                    now.coordinator.is_none() && now.entitlement.is_none(),
                    "{case}"
                );
            }
        }
    }
}

/// `proxd leave` removes the pair that an earlier join wrote. What the join says to do
/// about it, followed as printed, ends in the answer that is right for the relays in use
/// by then: `relay_selection` may have changed since the earlier join.
#[test]
fn a_pair_of_the_earlier_join_given_again_after_leave_gets_its_answer() {
    let own = "relay_selection = [\"own\"]\n";
    for (selection, answer) in [
        (own, "set them under [mesh.entitlement] in "),
        (
            "relay_selection = [\"eu1\"]\n",
            "leaves out the relay that the suffix covers.",
        ),
        ("", "it can have only one entitlement address at a time."),
    ] {
        let rig = Rig::new();
        rig.config(own);
        let root = rig.root_pub();
        let list = list(&rig, 1, &[relay("eu1", PROD), relay("own", OWN)]);
        let fingerprint = fp(&root);
        let with_pair = Given {
            root_fingerprint: Some(&fingerprint),
            entitlement_url: Some("https://entitlement.example.org"),
            managed_suffix: Some("relay.example.org"),
            confirm_entitlement_host: Some("entitlement.example.org"),
        };
        let text = block(&root, &list, &coordinator(1, OWN));
        run_given(&rig, &text, &with_pair, None).result.unwrap();
        assert!(written(&rig).unwrap().entitlement.is_some());

        rig.config(selection);
        let files = tempfile::TempDir::new().unwrap();
        let [root_file, list_file] = phone_files(files.path(), &root, &list);
        let two_files = [Input::File(&root_file), Input::File(&list_file)];
        let without = Given {
            root_fingerprint: Some(&fingerprint),
            ..Given::default()
        };
        let run = run_inputs(&rig, &two_files, "", &without, None);
        run.result.as_ref().unwrap();
        let out = &run.all_output;
        assert!(out.contains("run `proxd leave` and join again"), "{out}");
        assert!(out.contains("note them first and give them again"), "{out}");
        // Never the earlier pair to set by hand: only production's, where its relay alone
        // is in use and the earlier pair does not cover it.
        assert!(!out.contains("set them under"), "{out}");
        assert!(!out.contains("entitlement.example.org"), "{out}");
        assert_eq!(
            out.contains("[mesh.entitlement]\nurl = \"https://entitlement.proxenos.systems\"\n"),
            selection.contains("eu1"),
            "{selection:?}: {out}"
        );

        leave(&rig.state_dir, &mut Vec::new()).unwrap();
        let run = run_inputs(&rig, &two_files, "", &with_pair, None);
        run.result.as_ref().unwrap();
        let out = &run.all_output;
        assert!(out.contains(answer), "{selection:?}: {out}");
        assert!(!settings_path(&rig).exists(), "{out}");
    }
}

/// The step printed for a pair that may be needed, followed as printed: the start then
/// takes the pair, and a voucher is asked for the relay in use. Proxenos's relay is
/// signed too, but not selected.
#[test]
fn the_step_printed_for_a_pair_leads_to_a_voucher_for_the_relay_in_use() {
    let rig = Rig::new();
    rig.config("relay_selection = [\"own\"]\n");
    let root = rig.root_pub();
    let list = list(&rig, 1, &[relay("eu1", PROD), relay("own", OWN)]);
    let id = proxenos_types::hex(&rig.me.endpoint_id);
    let fingerprint = fp(&root);
    let given = Given {
        root_fingerprint: Some(&fingerprint),
        entitlement_url: Some("https://entitlement.example.org"),
        managed_suffix: Some("relay.example.org"),
        confirm_entitlement_host: None,
    };
    let text = block(&root, &list, &format!("coordinator {id} {OWN}\n"));
    let run = run_given(&rig, &text, &given, None);
    run.result.as_ref().unwrap();
    let out = &run.all_output;
    let (_, shown) = out
        .split_once("set them under [mesh.entitlement] in ")
        .expect(out);
    let (_, form) = shown.split_once(", as ").expect(out);
    let (form, _) = form.split_once(".\n").expect(out);
    let (url, suffixes) = form.split_once(" and ").expect(out);

    let asked = || {
        let mesh = crate::config::load(&rig.state_dir).unwrap().mesh.unwrap();
        let service = crate::entitlement::Settings::resolve(mesh.entitlement.as_ref()).url;
        let config = crate::mesh::config_from_file(mesh, &rig.state_dir).unwrap();
        let posture = crate::entitlement::Posture {
            bootstrap_active: false,
            effective: vec![OWN.to_string()],
            bootstrap_urls: Vec::new(),
        };
        let suffixes = &config.managed_relay_suffixes;
        crate::entitlement::should_fetch(&posture, suffixes).then_some(service)
    };
    assert_eq!(asked(), None, "before the step");
    let filled = format!(
        "relay_selection = [\"own\"]\nserve_coordinator = true\n\n\
         [mesh.entitlement]\n{url}\n{suffixes}\n"
    )
    .replace("<the address>", "https://entitlement.example.org")
    .replace("<the suffix>", "relay.example.org");
    rig.config(&filled);
    assert_eq!(asked().as_deref(), Some("https://entitlement.example.org"));
}

/// The settings are written before anything more is printed: an output that ends
/// after the confirmation leaves no installed root without them.
#[test]
fn an_output_that_ends_early_does_not_keep_the_settings_from_the_file() {
    struct Ends(Vec<u8>);
    impl Write for Ends {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let said = String::from_utf8_lossy(&self.0);
            if said.contains("Root key confirmed") && said.ends_with('\n') {
                return Err(std::io::ErrorKind::BrokenPipe.into());
            }
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let rig = Rig::new();
    let root = rig.root_pub();
    let list = list(&rig, 1, &[relay("eu1", PROD)]);
    let shown = fp(&root);
    join(
        &rig.state_dir,
        &[Input::Stdin],
        &Given {
            root_fingerprint: Some(&shown),
            ..Given::default()
        },
        &mut block(&root, &list, &coordinator(1, PROD)).as_bytes(),
        &mut |_| Ok(None),
        &mut Ends(Vec::new()),
    )
    .expect_err("the output ended");
    assert!(rig.path("root-pub.sec1").exists());
    assert!(written(&rig).is_some(), "installed without its settings");
}

/// A pair of the person's own: both arguments, and the address's host typed back,
/// before anything changes. Only then is the pair in the file.
#[test]
fn an_own_entitlement_address_is_shown_and_confirmed_by_its_host() {
    let rig = Rig::new();
    let root = rig.root_pub();
    let list = list(&rig, 1, &[relay("own", OWN)]);
    let text = block(&root, &list, &coordinator(1, OWN));
    let fingerprint = fp(&root);
    let given = |host: Option<&'static str>| Given {
        root_fingerprint: Some(&fingerprint),
        entitlement_url: Some("https://entitlement.example.org:8443"),
        managed_suffix: Some("relay.example.org"),
        confirm_entitlement_host: host,
    };
    let before = tree(&rig.state_dir);
    let half = Given {
        managed_suffix: None,
        ..given(None)
    };
    for (given, answer, words) in [
        (half, None, "together"),
        (given(None), None, "--confirm-entitlement-host"),
        (given(None), Some("elsewhere.example.org"), "not the host"),
        (given(None), Some(""), "not the host"),
        (given(Some("elsewhere.example.org")), None, "not the host"),
    ] {
        let run = run_given(&rig, &text, &given, answer);
        assert!(
            err_text(&run).contains(words),
            "{words}: {}",
            err_text(&run)
        );
        assert_eq!(tree(&rig.state_dir), before, "{words}");
    }

    let run = run_given(
        &rig,
        &text,
        &given(None),
        Some(" Entitlement.example.org\n"),
    );
    run.result.as_ref().unwrap();
    let shown = run.prompts.join("");
    for words in [
        "https://entitlement.example.org:8443",
        "relay.example.org",
        "public key",
    ] {
        assert!(shown.contains(words), "{words}: {shown}");
    }
    let pair = written(&rig).unwrap().entitlement.expect("the pair");
    assert_eq!(pair.url, "https://entitlement.example.org:8443");
    assert_eq!(pair.managed_suffixes, ["relay.example.org"]);

    let unattended = given(Some("entitlement.example.org"));
    let run = run_given(&rig, &text, &unattended, None);
    run.result.as_ref().unwrap();
    assert!(run.prompts.is_empty(), "the argument form asks nothing");
}

/// The host prompt says who receives the root key. Read as it stands, for each form of the
/// table in config.toml, it names the host that the daemon then asks: a table with neither line
/// does not keep the key from the address given.
#[test]
fn the_host_prompt_says_which_typed_settings_keep_the_key_from_that_host() {
    const GIVEN: &str = "https://entitlement.example.org";
    const WHO: &str = "Unless config.toml sets url or managed_suffixes under [mesh.entitlement], \
                       which then win, that host receives this mesh's root public key and this \
                       machine's network address.\n";
    for (typed, _) in TYPED_PAIRS {
        let rig = Rig::new();
        rig.config(typed);
        let root = rig.root_pub();
        let list = list(&rig, 1, &[relay("own", OWN)]);
        let fingerprint = fp(&root);
        let given = Given {
            root_fingerprint: Some(&fingerprint),
            entitlement_url: Some(GIVEN),
            managed_suffix: Some("relay.example.org"),
            confirm_entitlement_host: None,
        };
        let run = run_given(
            &rig,
            &block(&root, &list, &coordinator(1, OWN)),
            &given,
            Some("entitlement.example.org"),
        );
        run.result.as_ref().unwrap();
        let shown = run.prompts.join("");
        assert!(shown.contains(WHO), "{typed:?}: {shown}");
        // The sentence's own condition, held against the file as typed.
        let kept = typed.contains("url = ") || typed.contains("managed_suffixes = ");
        let asked = voucher_service(&rig, OWN);
        assert_eq!(
            asked.as_deref() == Some(GIVEN),
            !kept,
            "{typed:?}: {asked:?}"
        );
    }
}

/// The host prompt can wait as long as a person takes, and a courier can write a
/// newer list meanwhile: the list is chosen after the prompt, so that one stays. A
/// re-join whose host is wrong or missing changes nothing.
#[test]
fn a_re_join_chooses_the_list_after_the_host_is_confirmed() {
    let rig = Rig::new();
    let relays = [relay("own", OWN)];
    let [v1, v2, v3] = [1, 2, 3].map(|epoch| list(&rig, epoch, &relays));
    join_list(&rig, &v1, "").result.unwrap();
    let root = rig.root_pub();
    let text = block(&root, &v2, &coordinator(1, OWN));
    let fingerprint = fp(&root);
    let given = Given {
        root_fingerprint: Some(&fingerprint),
        entitlement_url: Some("https://entitlement.example.org"),
        managed_suffix: Some("relay.example.org"),
        confirm_entitlement_host: None,
    };
    let before = tree(&rig.state_dir);
    for (answer, words) in [
        (None, "--confirm-entitlement-host"),
        (Some("elsewhere.example.org"), "not the host"),
    ] {
        let run = run_given(&rig, &text, &given, answer);
        assert!(err_text(&run).contains(words), "{}", err_text(&run));
        assert_eq!(tree(&rig.state_dir), before, "{words}");
    }

    let mut prompt = |_: &str| -> Result<Option<String>> {
        std::fs::write(rig.path("snapshot.bin"), &v3).unwrap();
        Ok(Some("entitlement.example.org".into()))
    };
    let result = join(
        &rig.state_dir,
        &[Input::Stdin],
        &given,
        &mut text.as_bytes(),
        &mut prompt,
        &mut Vec::new(),
    );
    assert_eq!(std::fs::read(rig.path("snapshot.bin")).unwrap(), v3);
    let err = format!("{:#}", result.expect_err("an older list"));
    assert!(err.contains("older than the one on this machine"), "{err}");
    assert!(!settings_path(&rig).exists());
}

/// A typed `[mesh.entitlement]` that covers the ring's relays and an own one is no
/// exception from the join-ceremony PRD's paragraph "Mixed sets and missing
/// coordinates": an own coordinator beside a selected relay of the ring is refused.
/// With the ring's relay not selected, the same table and list are accepted.
#[test]
fn a_typed_entitlement_table_over_both_rings_does_not_admit_the_mix() {
    let covered = "[mesh.entitlement]\n\
                   managed_suffixes = [\"relay.proxenos.systems\", \"relay.example.org\"]\n";
    for (selection, refused) in [("", true), ("relay_selection = [\"own\"]\n", false)] {
        let rig = Rig::new();
        rig.config(&format!("{selection}{covered}"));
        let list = list(&rig, 1, &[relay("eu1", PROD), relay("own", OWN)]);
        let run = join_list(&rig, &list, &coordinator(1, OWN));
        run.result.as_ref().unwrap();
        let out = &run.all_output;
        assert_eq!(out.contains("another selected relay is"), refused, "{out}");
        assert_eq!(written(&rig).is_none(), refused, "{out}");
    }
}

/// What the file alone does not tell the person: no voucher will be asked for a
/// relay outside the settings in force, or the wrong service will be asked for it, or no
/// relay is in use at all.
#[test]
fn a_join_says_when_no_voucher_or_no_relay_will_be_used() {
    const NO_VOUCHER: &str = "No relay voucher will be asked for";
    const TYPED_WINS: &str = "win over this join's, and they do not cover that relay";
    const NO_RELAY: &str = "relay_selection selects none of them";
    const WRONG_ADDRESS: &str = "will be asked for at the wrong address: the [mesh.entitlement] \
                                 settings in ";
    const REMOVE: &str = "win over this join's, and url there is not the one for that relay, or is \
                          not set. Remove the url and managed_suffixes lines there to use this \
                          join's settings.\nStart the daemon.\n";
    let beta_suffix = "[mesh.entitlement]\nmanaged_suffixes = [\"relay.beta.proxenos.systems\"]\n";
    let own_address = "[mesh.entitlement]\nurl = \"https://entitlement.example.org\"\n";
    let beta = format!("{beta_suffix}url = \"https://entitlement.beta.proxenos.systems/\"\n");
    let elsewhere = "[mesh.entitlement]\nmanaged_suffixes = [\"relay.example.net\"]\n";
    let covered = "[mesh.entitlement]\nmanaged_suffixes = [\"relay.example.org\"]\n";
    for (config, url, hint, said) in [
        ("", OWN, coordinator(1, OWN), &[NO_VOUCHER][..]),
        (covered, OWN, coordinator(1, OWN), &[]),
        ("", PROD, coordinator(1, PROD), &[]),
        ("", BETA, coordinator(1, BETA), &[]),
        (beta.as_str(), BETA, coordinator(1, BETA), &[]),
        // One of the two alone, on the relay of a ring.
        (
            beta_suffix,
            BETA,
            coordinator(1, BETA),
            &[WRONG_ADDRESS, REMOVE],
        ),
        (
            own_address,
            PROD,
            coordinator(1, PROD),
            &[WRONG_ADDRESS, REMOVE],
        ),
        // The typed settings win, also over the pair that this join writes.
        (
            covered,
            PROD,
            coordinator(1, PROD),
            &[NO_VOUCHER, TYPED_WINS],
        ),
        (
            elsewhere,
            OWN,
            coordinator(1, OWN),
            &[NO_VOUCHER, TYPED_WINS],
        ),
        (
            "relay_selection = [\"none\"]\n",
            PROD,
            String::new(),
            &[NO_RELAY],
        ),
    ] {
        let rig = Rig::new();
        rig.config(config);
        let run = join_list(&rig, &list(&rig, 1, &[relay("one", url)]), &hint);
        run.result.as_ref().unwrap();
        assert!(written(&rig).is_some(), "{}", run.all_output);
        for words in [NO_VOUCHER, TYPED_WINS, NO_RELAY, WRONG_ADDRESS, REMOVE] {
            let want = said.contains(&words);
            assert_eq!(
                run.all_output.contains(words),
                want,
                "{words}: {}",
                run.all_output
            );
        }
        assert!(
            !run.all_output.contains("lan_discovery"),
            "{}",
            run.all_output
        );
    }
}
