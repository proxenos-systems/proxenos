// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

use std::io::{Error, ErrorKind};

use super::*;

const URL: &str = "https://entitlement.join.example";
const SUFFIX: &str = "relay.join.example";
const RELAY: &str = "https://one.relay.join.example/";

fn id(digit: &str) -> String {
    digit.repeat(64)
}

/// A whole file, as a join on a mesh with a hosted relay writes it.
fn full() -> String {
    format!(
        "root_sha256 = \"{}\"\n\n[coordinator]\nendpoint_id = \"{}\"\nrelay_url = \"{RELAY}\"\n\n\
         [entitlement]\nurl = \"{URL}\"\nmanaged_suffixes = [\"{SUFFIX}\"]\n",
        id("a"),
        id("b"),
    )
}

fn read(text: &str) -> anyhow::Result<Option<JoinFile>> {
    judge(Path::new("join.toml"), Ok(text.as_bytes().to_vec()))
}

fn file() -> JoinFile {
    read(&full()).unwrap().expect("a file that is there")
}

/// A `[mesh]` table, by the config layer's own reading of it.
fn typed(text: &str) -> MeshFileConfig {
    toml::from_str(text).unwrap()
}

#[test]
fn a_file_with_both_items_one_or_none_is_read() {
    let whole = file();
    assert_eq!(whole.root_sha256(), Some([0xaa; 32]));
    let coordinator = whole.coordinator.expect("a coordinator");
    assert_eq!(coordinator.endpoint_id, id("b"));
    assert_eq!(coordinator.relay_url, RELAY);
    let pair = whole.entitlement.expect("a pair");
    assert_eq!(pair.url, URL);
    assert_eq!(pair.managed_suffixes, [SUFFIX]);

    // A mesh with no relay: the file names its root alone, and is still a file.
    let bare = read(&format!("root_sha256 = \"{}\"\n", id("a")))
        .unwrap()
        .expect("a file that is there");
    assert_eq!((bare.coordinator, bare.entitlement), (None, None));
}

/// Dropping a file that cannot be used would turn the mesh off, or change where the
/// root's public key is sent, without a word.
#[test]
fn a_file_that_cannot_be_used_is_refused_and_never_dropped() {
    let whole = full();
    let cases = [
        ("no TOML", "this is [not toml".to_string()),
        ("no root", whole.replacen("root_sha256", "# root_sha256", 1)),
        ("a root that is no hash", whole.replace(&id("a"), "aa")),
        (
            "a root with a sign in it",
            whole.replace(&id("a"), &"+1".repeat(32)),
        ),
        (
            "an id that is no id",
            whole.replace(&id("b"), &"+1".repeat(32)),
        ),
        ("a key of [mesh]", format!("serve_ssh = true\n{whole}")),
        (
            "a key beside the coordinator's",
            whole.replace("[coordinator]\n", "[coordinator]\nname = \"x\"\n"),
        ),
        (
            "the cadence, which only config.toml has",
            whole.replace("[entitlement]\n", "[entitlement]\nrefresh_secs = 60\n"),
        ),
        (
            "a pair without its suffixes",
            whole.replace("managed_suffixes", "# managed_suffixes"),
        ),
        (
            "a pair without its address",
            whole.replace("url = \"https://ent", "# url = \"https://ent"),
        ),
        (
            "a coordinator without its relay",
            whole.replace("relay_url", "# relay_url"),
        ),
    ];
    for (what, text) in cases {
        assert!(read(&text).is_err(), "{what} was accepted:\n{text}");
    }
    let not_text = judge(Path::new("join.toml"), Ok(vec![0xff, 0xfe]));
    assert!(not_text.is_err(), "bytes that are no text were accepted");
}

/// The judgment of the read, on every platform: a custody refusal is a failed read.
#[test]
fn only_a_file_that_is_not_there_is_absent() {
    let judged = |kind| judge(Path::new("join.toml"), Err(Error::from(kind)));
    assert_eq!(judged(ErrorKind::NotFound).unwrap(), None);
    for kind in [
        ErrorKind::PermissionDenied,
        ErrorKind::InvalidData,
        ErrorKind::IsADirectory,
        ErrorKind::Other,
    ] {
        assert!(judged(kind).is_err(), "{kind:?} was taken for absent");
    }
}

#[test]
fn load_reads_the_file_beside_config_toml_and_a_refusal_names_it_and_the_way_on() {
    let dir = tempfile::TempDir::new().unwrap();
    // The temporary folder's own entries would refuse the file there.
    #[cfg(windows)]
    proxenos_ipc::adopt_owner_only_dir(
        dir.path(),
        &proxenos_ipc::current_process_user_sid().unwrap(),
    )
    .unwrap();
    assert_eq!(load(dir.path()).unwrap(), None);
    let path = dir.path().join("join.toml");
    std::fs::write(&path, full()).unwrap();
    assert_eq!(load(dir.path()).unwrap(), Some(file()));

    std::fs::write(&path, "nothing = \"a-value-not-to-show\"\n").unwrap();
    let shown = format!("{:#}", load(dir.path()).unwrap_err());
    assert!(shown.contains(&path.display().to_string()), "{shown}");
    assert!(shown.contains("proxd leave"), "{shown}");
    assert!(!shown.contains("a-value-not-to-show"), "{shown}");
}

/// Each row of the start's table for a file that can be read.
#[test]
fn the_mesh_is_on_when_either_file_turns_it_on() {
    assert_eq!(merge(None, None).mesh, None, "neither");

    // No join file: the typed table, field by field, whatever it holds.
    let text = format!(
        "serve_ssh = true\nrelay_selection = [\"r1\"]\ncoordinators = []\n\
         [[peers]]\nendpoint_id = \"{}\"\n[entitlement]\nrefresh_secs = 600\n",
        id("c")
    );
    for text in ["", text.as_str()] {
        assert_eq!(merge(Some(typed(text)), None).mesh, Some(typed(text)));
    }

    // The join file alone: its items, and every other setting its default.
    let alone = merge(None, Some(file()));
    let expect = format!(
        "[[coordinators]]\nendpoint_id = \"{}\"\nrelay_url = \"{RELAY}\"\n\
         [entitlement]\nurl = \"{URL}\"\nmanaged_suffixes = [\"{SUFFIX}\"]\n",
        id("b")
    );
    assert_eq!(alone.mesh, Some(typed(&expect)));

    // Neither item in it: the mesh is on all the same.
    let bare = JoinFile {
        coordinator: None,
        entitlement: None,
        ..file()
    };
    assert_eq!(merge(None, Some(bare)).mesh, Some(typed("")));

    // Both: every other key is the typed table's.
    let both = merge(Some(typed("serve_ssh = true\n")), Some(file()));
    let expect = format!("serve_ssh = true\n{expect}");
    assert_eq!(both.mesh, Some(typed(&expect)));
}

/// The pair is one item: a typed half supplies both, the other half by its default.
#[test]
fn the_entitlement_pair_is_never_split_across_the_files() {
    let pair = |text: &str| {
        let merged = merge(Some(typed(text)), Some(file()));
        let table = merged.mesh.unwrap().entitlement.unwrap();
        (
            table.url,
            table.managed_suffixes,
            table.refresh_secs,
            merged.entitlement_from,
        )
    };
    let theirs = || Some("https://typed.example".to_string());
    let join = || (Some(URL.to_string()), Some(vec![SUFFIX.to_string()]));

    assert_eq!(
        pair("[entitlement]\nurl = \"https://typed.example\"\n"),
        (theirs(), None, None, Source::Config)
    );
    assert_eq!(
        pair("[entitlement]\nmanaged_suffixes = []\n"),
        (None, Some(vec![]), None, Source::Config)
    );
    // The cadence alone is no half of the pair, and stays the typed one.
    assert_eq!(
        pair("[entitlement]\nrefresh_secs = 600\n"),
        (join().0, join().1, Some(600), Source::JoinFile)
    );
    assert_eq!(
        pair("[entitlement]\n"),
        (join().0, join().1, None, Source::JoinFile)
    );
}

#[test]
fn a_typed_coordinator_wins_for_its_own_id_and_the_others_stand_beside_the_joins() {
    let merged = |text: &str| {
        let merged = merge(Some(typed(text)), Some(file()));
        let list = merged.mesh.unwrap().coordinators.unwrap();
        let list: Vec<_> = list
            .into_iter()
            .map(|c| (c.endpoint_id, c.relay_url))
            .collect();
        (list, merged.coordinators_from)
    };
    let join = || (id("b"), Some(RELAY.to_string()));
    let entry = |id: &str| format!("[[coordinators]]\nendpoint_id = \"{id}\"\n");

    assert_eq!(merged(""), (vec![join()], Source::JoinFile));
    assert_eq!(
        merged("coordinators = []\n"),
        (vec![join()], Source::JoinFile)
    );
    // Another id: the typed entries keep their places, the join's comes after.
    assert_eq!(
        merged(&entry(&id("c"))),
        (vec![(id("c"), None), join()], Source::Both)
    );
    // The same id, also when it is spelled in capitals: the typed entry as it is.
    for same in [id("b"), id("B")] {
        assert_eq!(
            merged(&entry(&same)),
            (vec![(same.clone(), None)], Source::Config)
        );
    }
    // A typed id that is none matches nothing: the start refuses it by name later.
    assert_eq!(
        merged(&entry("not-an-id")),
        (vec![("not-an-id".into(), None), join()], Source::Both)
    );
}

#[test]
fn the_source_of_each_item_is_named_and_no_value() {
    let sources = |typed: Option<MeshFileConfig>, join: Option<JoinFile>| {
        let merged = merge(typed, join);
        (
            merged.coordinators_from.as_str(),
            merged.entitlement_from.as_str(),
        )
    };
    let default = "the default";
    let both = format!("[[coordinators]]\nendpoint_id = \"{}\"\n", id("c"));
    let only_root = || JoinFile {
        coordinator: None,
        entitlement: None,
        ..file()
    };
    assert_eq!(sources(None, None), (default, default));
    assert_eq!(sources(None, Some(file())), ("join.toml", "join.toml"));
    assert_eq!(sources(None, Some(only_root())), (default, default));
    assert_eq!(sources(Some(typed(&both)), None), ("config.toml", default));
    assert_eq!(
        sources(Some(typed(&both)), Some(file())),
        ("config.toml and join.toml", "join.toml")
    );
}

/// What the join writes, the daemon reads: the same shape both ways.
#[test]
fn a_written_file_reads_back_the_same() {
    let only_root = JoinFile {
        coordinator: None,
        entitlement: None,
        ..file()
    };
    for file in [file(), only_root] {
        let text = toml::to_string(&file).unwrap();
        assert_eq!(read(&text).unwrap(), Some(file), "{text}");
    }
}

/// The lane that builds without the mesh picks this one by `mesh_refusal`.
#[cfg(not(feature = "mesh"))]
#[test]
fn mesh_refusal_names_the_file_in_a_build_without_the_mesh() {
    let dir = Path::new("a-state-dir");
    refuse_if_unbuilt(dir, None).unwrap();
    let shown = refuse_if_unbuilt(dir, Some(&file()))
        .unwrap_err()
        .to_string();
    assert!(
        shown.contains("join.toml") && shown.contains("--no-default-features"),
        "{shown}"
    );
}

/// Windows: a settings file that another account can open refuses the start twice,
/// by the read and by the store's open, each naming the file. The store knows it by
/// its name, so this also holds the two names together.
#[cfg(windows)]
#[tokio::test]
async fn a_settings_file_granting_another_principal_is_refused_by_the_read_and_the_store() {
    let account = proxenos_ipc::current_process_user_sid().unwrap();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("state");
    proxenos_ipc::create_owner_only_dir(&dir, &account).unwrap();
    let path = dir.join(JOIN_FILE);
    std::fs::write(&path, full()).unwrap();
    assert!(load(&dir).unwrap().is_some(), "INSTRUMENT: in custody");
    let status = std::process::Command::new("icacls")
        .arg(&path)
        .args(["/grant", "*S-1-1-0:(R)"])
        .stdout(std::process::Stdio::null())
        .status()
        .expect("INSTRUMENT: icacls runs");
    assert!(status.success(), "INSTRUMENT: icacls /grant");
    let read = format!("{:#}", load(&dir).unwrap_err());
    let store = match proxenos_store::Store::open(&dir).await {
        Ok(_) => panic!("the store opened beside it"),
        Err(e) => e.to_string(),
    };
    for refused in [read, store] {
        assert!(
            refused.contains("is not in this daemon's custody")
                && refused.contains("(S-1-1-0)")
                && refused.contains(&path.display().to_string()),
            "{refused}"
        );
    }
}
