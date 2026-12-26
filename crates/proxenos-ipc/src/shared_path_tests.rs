// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The walk over folders that exist only here, so that root can own some of
//! them, and the texts. Unix paths; the walk over real folders is
//! `tests/shared_path_table.rs`.

use super::*;

/// A folder of root's that this account may not read is judged all the same.
#[cfg(target_os = "linux")]
#[test]
fn a_folder_is_judged_without_being_opened() {
    let Ok(home) = std::fs::canonicalize("/root") else {
        return;
    };
    if std::fs::File::open(&home).is_ok() {
        eprintln!("SKIP a_folder_is_judged_without_being_opened: /root can be read");
        return;
    }
    assert!(only_root_writes(&home).unwrap());
}

#[cfg(unix)]
mod walked {
    use super::*;
    use std::collections::HashMap;

    /// What there is at a path.
    #[derive(Clone)]
    enum At {
        /// A folder in which only root writes.
        Roots,
        /// Any other folder.
        Users,
        File,
        RootsLink(&'static str),
        UsersLink(&'static str),
        Closed,
    }
    use At::*;

    /// `/` is root's; everything else is as listed, or missing.
    fn walk_over(tree: &[(&str, At)], path: &str) -> Result<PathBuf, SharedPathError> {
        let mut at: HashMap<PathBuf, At> = tree
            .iter()
            .map(|(p, a)| (PathBuf::from(p), a.clone()))
            .collect();
        at.insert("/".into(), Roots);
        let link = |target: &str, roots| {
            Found::Link(Link {
                target: target.into(),
                roots,
            })
        };
        walk(
            Path::new(path),
            Path::new(path),
            |p| match at.get(p) {
                None => Err(io::ErrorKind::NotFound.into()),
                Some(Closed) => Err(io::ErrorKind::PermissionDenied.into()),
                Some(Roots | Users) => Ok(Found::Folder),
                Some(File) => Ok(Found::File),
                Some(RootsLink(to)) => Ok(link(to, true)),
                Some(UsersLink(to)) => Ok(link(to, false)),
            },
            |p| Ok(matches!(at.get(p), Some(Roots))),
        )
    }

    /// `Ok(resolved)`, or `Err((link, target))`.
    type Want = Result<&'static str, (&'static str, &'static str)>;

    #[test]
    fn a_link_is_followed_only_where_root_alone_can_move_it() {
        let tree = [
            ("/real", Roots),
            ("/real/tmp", Users),
            ("/real/tmp/p", Users),
            ("/tmp", RootsLink("real/tmp")),
            ("/h", Roots),
            ("/h/u", Users),
            ("/h/u/app", Users),
            ("/h/u/notes", File),
            ("/h/u/to-app", UsersLink("app")),
            ("/h/u/up", UsersLink("../../real/./x/../y")),
            ("/h/u/far", UsersLink("/real/tmp")),
            ("/h/u/gone", UsersLink("nowhere")),
            // Root's link, moved into a folder in which somebody else writes.
            ("/h/u/moved", RootsLink("/real/tmp")),
            // The same with its folder: root's, but somebody else writes above it.
            ("/h/u/old", Roots),
            ("/h/u/old/current", RootsLink("/real/tmp")),
            ("/h/u/old/deep", Roots),
            ("/h/u/old/deep/current", RootsLink("/real/tmp")),
            // The user's link in a folder of root's.
            ("/h/theirs", UsersLink("/real")),
            // Root's link to a user's link.
            ("/h/both", RootsLink("u/to-app")),
            ("/abs", RootsLink("/h/u")),
            ("/twice", RootsLink("tmp")),
            ("/h/in", RootsLink("/real/tmp")),
        ];
        let rows: &[(&str, Want)] = &[
            ("/", Ok("/")),
            ("/h/u/app", Ok("/h/u/app")),
            ("/h/u/app/", Ok("/h/u/app")),
            ("/h/./u//app/.", Ok("/h/u/app")),
            ("/h/u/../u/app", Ok("/h/u/app")),
            ("/../h/u", Ok("/h/u")),
            ("/h/u/notes", Ok("/h/u/notes")),
            // The system's links.
            ("/tmp", Ok("/real/tmp")),
            ("/tmp/p", Ok("/real/tmp/p")),
            ("/twice/p", Ok("/real/tmp/p")),
            ("/h/in/p", Ok("/real/tmp/p")),
            ("/abs/app", Ok("/h/u/app")),
            // `..` steps up from where the link leads, not from its name.
            ("/tmp/../tmp/p", Ok("/real/tmp/p")),
            // The user's: the last part, with a slash, an earlier part, before `..`.
            ("/h/u/to-app", Err(("/h/u/to-app", "/h/u/app"))),
            ("/h/u/to-app/", Err(("/h/u/to-app", "/h/u/app"))),
            ("/h/u/to-app/src", Err(("/h/u/to-app", "/h/u/app"))),
            ("/h/u/to-app/../app", Err(("/h/u/to-app", "/h/u/app"))),
            ("/abs/to-app", Err(("/h/u/to-app", "/h/u/app"))),
            ("/h/both", Err(("/h/u/to-app", "/h/u/app"))),
            ("/h/u/up", Err(("/h/u/up", "/real/x/../y"))),
            ("/h/u/far/p", Err(("/h/u/far", "/real/tmp"))),
            ("/h/u/gone", Err(("/h/u/gone", "/h/u/nowhere"))),
            ("/h/u/moved", Err(("/h/u/moved", "/real/tmp"))),
            ("/h/u/old/current", Err(("/h/u/old/current", "/real/tmp"))),
            (
                "/h/u/old/deep/current/p",
                Err(("/h/u/old/deep/current", "/real/tmp")),
            ),
            ("/abs/old/current", Err(("/h/u/old/current", "/real/tmp"))),
            ("/h/theirs", Err(("/h/theirs", "/real"))),
            // A missing end is kept as given.
            ("/h/u/new/one", Ok("/h/u/new/one")),
            ("/tmp/new", Ok("/real/tmp/new")),
        ];
        for (path, want) in rows {
            let got = walk_over(&tree, path);
            let got = match &got {
                Ok(p) => Ok(p.to_str().unwrap()),
                Err(SharedPathError::Link { link, target, .. }) => {
                    Err((link.to_str().unwrap(), target.to_str().unwrap()))
                }
                Err(e) => panic!("{path}: {e}"),
            };
            assert_eq!(got, *want, "{path}");
        }
    }

    #[test]
    fn a_part_that_cannot_be_looked_at_is_refused_with_the_reason() {
        let tree = [
            ("/h", Roots),
            ("/h/closed", Closed),
            ("/h/notes", File),
            ("/to-notes", RootsLink("h/notes")),
            ("/loop", RootsLink("loop")),
            ("/a", RootsLink("b")),
            ("/b", RootsLink("a/x")),
        ];
        for (path, want) in [
            ("/h/closed", "/h/closed"),
            ("/h/closed/in", "/h/closed"),
            // No folder, so nothing is above it by `..`.
            ("/h/notes/..", "/h/notes"),
            ("/h/notes/../closed", "/h/notes"),
            ("/to-notes/..", "/h/notes"),
            ("/loop", "/loop"),
            // A `..` behind a missing part names no file.
            ("/h/missing/../closed", "/h/missing"),
        ] {
            match walk_over(&tree, path) {
                Err(SharedPathError::Unreadable { part, .. }) => {
                    assert_eq!(part, Path::new(want), "{path}");
                }
                got => panic!("{path}: {got:?}"),
            }
        }
        // Two links that lead to each other end too.
        assert!(matches!(
            walk_over(&tree, "/a"),
            Err(SharedPathError::Unreadable { .. })
        ));
    }
}

#[test]
fn the_refusal_names_the_link_and_its_target() {
    let refusal = |path: &str, link: &str, target: &str| {
        SharedPathError::Link {
            path: path.into(),
            link: link.into(),
            target: target.into(),
        }
        .to_string()
    };
    let rest = "Proxenos does not follow this link. If you made the link, share the folder or file \
                it points to. If you did not, check what put it there.";
    assert_eq!(
        refusal("/h/u/app/", "/h/u/app", "/h/u/other"),
        format!(
            "cannot share \"/h/u/app/\" with the sandbox: it is a link to \"/h/u/other\". {rest}"
        )
    );
    assert_eq!(
        refusal("/h/u/app/src", "/h/u/app", "/h/u/other"),
        format!(
            "cannot share \"/h/u/app/src\" with the sandbox: \"/h/u/app\" in it is a link to \
             \"/h/u/other\". {rest}"
        )
    );
    // A target is any text: nothing in it ends the quote, starts a line, drives
    // a terminal or turns the reading direction.
    let odd = refusal("/p", "/p", "/x\"\n\u{1b}[2J\u{202e}y\\z'");
    assert!(
        odd.contains(r#"a link to "/x\"\n\u{1b}[2J\u{202e}y\z'". "#),
        "{odd}"
    );
}
