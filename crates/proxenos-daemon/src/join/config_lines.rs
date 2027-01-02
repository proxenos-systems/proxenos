// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `config.toml` lines that a join PRINTS for the person to paste; the join writes
//! nothing to that file. On a mesh with no relay: local discovery and the peers, which
//! the join's own file may not hold (`join_file.rs`). On a mesh with a relay, when the
//! join writes no settings: the coordinator's entry and the entitlement pair of the
//! built-in ring in use, or why they are not needed.

use std::fmt::Write as _;
use std::path::Path;

use proxenos_mesh_cert::AuthorizedSet;

use super::settings::{self, UnsavedPair};
use crate::config::MeshFileConfig;
use crate::join_file::{self, Entitlement};

/// What `config.toml` has for the mesh already.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Typed {
    NoTable,
    /// A `[mesh]` table that names no coordinator and serves none.
    Table,
    /// A `[mesh]` table that does one of the two.
    Coordinator,
}

impl Typed {
    pub fn of(mesh: Option<&MeshFileConfig>) -> Typed {
        let Some(mesh) = mesh else {
            return Typed::NoTable;
        };
        let named = mesh.coordinators.as_ref().is_some_and(|c| !c.is_empty());
        if named || mesh.serve_coordinator == Some(true) {
            Typed::Coordinator
        } else {
            Typed::Table
        }
    }
}

/// What `config.toml` has in its own `[mesh.entitlement]` table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TypedPair {
    NoTable,
    /// A table that sets neither `url` nor `managed_suffixes`.
    Neither,
    /// A table that sets one of the two, or both.
    Table,
    /// A table with `managed_suffixes = []`, the person's word for no relay vouchers.
    Off,
}

impl TypedPair {
    pub fn of(mesh: Option<&MeshFileConfig>) -> TypedPair {
        let Some(table) = mesh.and_then(|mesh| mesh.entitlement.as_ref()) else {
            return TypedPair::NoTable;
        };
        if !join_file::typed_pair_wins(mesh) {
            TypedPair::Neither
        } else if table.managed_suffixes.as_ref().is_some_and(Vec::is_empty) {
            TypedPair::Off
        } else {
            TypedPair::Table
        }
    }

    /// Whether it wins over the pair that a join saves ([`join_file::typed_pair_wins`]).
    fn wins(self) -> bool {
        matches!(self, TypedPair::Table | TypedPair::Off)
    }
}

/// Whether the relays in use are the reason, which `relay_selection` decides.
fn by_relays(reason: &str) -> bool {
    [
        settings::NOT_SELECTED,
        settings::BOTH_RINGS,
        settings::RING_BESIDE_OWN,
        settings::NONE_SELECTED,
    ]
    .contains(&reason)
}

/// Whether something in the block or the arguments is wrong. Put right, the next join saves
/// the pair by itself. On the coordinator's own machine no join saves one, and where no
/// coordinator was given, the printed lines are the way.
fn by_input(reason: &str) -> bool {
    !by_relays(reason) && reason != settings::THIS_MACHINE && reason != settings::NO_COORDINATOR
}

/// Before a pair to set: when the step is not to be done. Typed, a pair wins over the one that
/// the next join saves, and it outlives `proxd leave`. Beside a typed pair that wins already,
/// [`beside_typed`] stands in its place. `selection_named`: the same text names
/// `relay_selection` for the pair that the person gave.
fn only_if(reason: &str, selection_named: bool) -> &'static str {
    match (by_input(reason), by_relays(reason) || selection_named) {
        (true, true) => {
            "Do the next step only if you do not join again and do not change relay_selection. "
        }
        (true, false) => "Do the next step only if you do not join again. ",
        (false, true) => "Do the next step only if you do not change relay_selection. ",
        (false, false) => "",
    }
}

/// Before a pair to set beside a typed one that wins: facts, and no word on whether to do the
/// step. The next join cures nothing there, and which pair is right hangs on the relays that
/// the person wants to use afterwards. With one of each kind it is their choice which gets
/// vouchers.
fn beside_typed(typed: TypedPair, config: &Path) -> String {
    let shown = config.display();
    if typed == TypedPair::Off {
        format!(
            "In {shown}, managed_suffixes = [] under [mesh.entitlement] turns relay vouchers off. \
             That setting wins over the ones that a join saves."
        )
    } else {
        format!(
            "{shown} has entitlement settings of its own, under [mesh.entitlement]. They win over \
             the ones that a join saves, and a machine can have only one entitlement address at a \
             time."
        )
    }
}

/// What puts a refusal right: for the relays in use, the setting that decides them; on a
/// mesh with no relay, a join that names no coordinator. With no relay selected, a join
/// without the pair is a way too.
fn way_on(reason: &str, config: &Path) -> String {
    if by_relays(reason) {
        let without_the_pair = if reason == settings::NONE_SELECTED {
            ". If this machine is to use no relay, join again without the entitlement address and \
             suffix"
        } else {
            ""
        };
        format!(
            "relay_selection, under [mesh] in {}, sets which relays this machine uses; if it is not \
             there, the machine uses all of them. Set it and join again{without_the_pair}",
            config.display()
        )
    } else if reason == settings::NO_SIGNED_RELAY {
        "Join again without the coordinator line".to_string()
    } else {
        "Join again once that is put right".to_string()
    }
}

/// What a join says when it refused the settings and no earlier settings file is
/// there. The values that it refused are not repeated: the entry is a form, which
/// the daemon's start refuses until it is filled in. The coordinator's own machine
/// gets the line that serves the coordinator instead. `typed`: a second `[mesh]` table
/// would be no TOML, and a coordinator that is there needs no form. With both rings in use
/// there is none either: it would go round the refusal. Nor with no relay selected: a
/// coordinator does not cure that. `both_rings`: the coordinator's own machine is told of
/// that too, after its line. `pair`: what to say of the entitlement address and suffix that
/// the person gave, beside `typed_pair`.
pub fn refused(
    reason: &str,
    config: &Path,
    typed: Typed,
    both_rings: bool,
    pair: Option<UnsavedPair>,
    typed_pair: TypedPair,
) -> String {
    let mesh_table = typed != Typed::NoTable;
    let shown = config.display();
    let (state, table) = if mesh_table {
        (
            format!(
                "No settings file is written: {reason}. The mesh runs on what {shown} says in its \
                 [mesh] table."
            ),
            "",
        )
    } else {
        (
            format!(
                "No settings file is written, so this join does not turn the mesh on: {reason}."
            ),
            "[mesh]\n\n",
        )
    };
    let mut text = if reason == settings::THIS_MACHINE {
        // Joining again would give the same line.
        if mesh_table {
            format!(
                "{state} For this machine to serve the coordinator, that table must have the line \
                 serve_coordinator = true, directly under a line [mesh]; add that line too if it is \
                 not there.\n"
            )
        } else {
            format!(
                "{state} A machine that serves the coordinator is set up by hand. Add these lines \
                 to {shown}:\n\n[mesh]\nserve_coordinator = true\n"
            )
        }
    } else if typed == Typed::Coordinator
        || reason == settings::BOTH_RINGS
        || reason == settings::NONE_SELECTED
    {
        if reason == settings::NO_COORDINATOR {
            format!(
                "{state} That table names a coordinator already, or this machine serves it. If \
                 that is right for this mesh, add no coordinator.\n"
            )
        } else {
            format!("{state} {}.\n", way_on(reason, config))
        }
    } else {
        let way = way_on(reason, config);
        format!(
            "{state} {way}, or add these lines to {shown} yourself, with the two values filled \
             in:\n\n\
             {table}[[mesh.coordinators]]\n\
             endpoint_id = \"<the coordinator's id, 64 hex characters>\"\n\
             relay_url = \"<the address of that coordinator's relay>\"\n\n\
             Without a coordinator, this machine will not learn of membership changes from one.\n"
        )
    };
    if reason == settings::NO_COORDINATOR && typed != Typed::Coordinator {
        text.push_str(
            "If this machine itself serves the coordinator, leave that entry out: its line is \
             serve_coordinator = true, under [mesh].\n",
        );
    }
    if reason == settings::THIS_MACHINE && both_rings {
        // Here the next join is of use: with relays of one ring, it prints the pair that
        // they need.
        let _ = write!(
            text,
            "\nAlso, {}. {}.\n",
            settings::BOTH_RINGS,
            way_on(settings::BOTH_RINGS, config)
        );
    }
    if let Some(pair) = pair {
        text.push_str(&pair_not_saved(reason, pair, config, typed_pair));
    }
    text
}

/// [`refused`] where an earlier join's settings file is there: that file stays.
pub fn refused_beside(
    reason: &str,
    earlier: &Path,
    config: &Path,
    pair: Option<UnsavedPair>,
    typed_pair: TypedPair,
) -> String {
    let mut text = format!(
        "No new settings are written: {reason}. The earlier join's settings file, {}, stays as it \
         was.\n",
        earlier.display()
    );
    if reason == settings::THIS_MACHINE || reason == settings::NO_COORDINATOR {
        // The earlier file alone may hold a pair, and leaving removes that file.
        text.push_str(
            "If this machine is to serve the coordinator, run `proxd leave` and join again: the join \
             then names the line that config.toml needs. If you gave an entitlement address and \
             suffix of your own at the earlier join, `proxd leave` removes them too: note them \
             first and give them again, and the join then says what becomes of them.\n",
        );
    } else {
        text.push_str(&way_on(reason, config));
        text.push('.');
        if reason == settings::NONE_SELECTED {
            text.push_str(
                " That join replaces the earlier settings: a coordinator and an entitlement \
                 address in them are then gone.",
            );
        }
        text.push('\n');
    }
    if let Some(pair) = pair {
        text.push_str(&pair_not_saved(reason, pair, config, typed_pair));
        if pair == UnsavedPair::MayBeNeeded && !typed_pair.wins() {
            text.push_str(
                "If you set them there, they take the place of any entitlement address that the \
                 earlier join saved.\n",
            );
        }
    }
    text
}

/// The pair's values are not repeated: nobody has confirmed the address's host. `reason` and
/// `typed`: as in [`ring_pair`]. A person who turned vouchers off is told what the address
/// receives once they are on again.
pub fn pair_not_saved(reason: &str, pair: UnsavedPair, config: &Path, typed: TypedPair) -> String {
    let what = match pair {
        UnsavedPair::NoRelay => ": this machine uses no relay.".to_string(),
        UnsavedPair::NotSelected => format!(
            ": relay_selection in {} leaves out the relay that the suffix covers.",
            config.display()
        ),
        UnsavedPair::NotCoordinators => {
            ": the suffix does not cover the relay of the coordinator.".to_string()
        }
        UnsavedPair::CoversNone => {
            ": that suffix covers none of the relays that this machine uses.".to_string()
        }
        UnsavedPair::NotNeeded => {
            ": this machine uses managed relays, which need no entitlement address of your \
             own."
                .to_string()
        }
        UnsavedPair::Printed => ".".to_string(),
        UnsavedPair::OnlyOne => format!(
            ": this machine also uses managed relays, and it can have only one entitlement \
             address at a time. Which relays it uses is set by relay_selection in {}.",
            config.display()
        ),
        UnsavedPair::MayBeNeeded if typed.wins() => {
            let (effect, received) = if typed == TypedPair::Off {
                (
                    "relay vouchers are on again",
                    " The address receives the root public key of this mesh and the network \
                     address of this machine.",
                )
            } else {
                // Not "the old address": the same one may stand there with more suffixes, and the
                // relays under those lose their vouchers too.
                (
                    "it and the suffix take the place of the old settings: relays that only the \
                     old settings served then get no vouchers",
                    "",
                )
            };
            format!(
                ". {} The address given is for relays that the suffix covers. If you set it there, \
                 {effect}. To set it, make these the url and managed_suffixes lines of that table: \
                 url = \"<the address>\" and managed_suffixes = [\"<the suffix>\"].{received}",
                beside_typed(typed, config)
            )
        }
        UnsavedPair::MayBeNeeded => format!(
            ". {}If this mesh's relays need them, set them under [mesh.entitlement] in {}, as url = \
             \"<the address>\" and managed_suffixes = [\"<the suffix>\"].",
            only_if(reason, false),
            config.display()
        ),
    };
    format!("\nThe entitlement address and suffix given are not saved{what}\n")
}

/// After the join wrote its settings: what is typed in `config` wins over them, and would
/// ask another service for the vouchers of the coordinator's relay.
pub fn wrong_address(relay: &str, config: &Path) -> String {
    format!(
        "The relay vouchers for {relay} will be asked for at the wrong address: the \
         [mesh.entitlement] settings in {} win over this join's, and url there is not the one for \
         that relay, or is not set. Remove the url and managed_suffixes lines there to use this \
         join's settings.\n",
        config.display()
    )
}

/// The pair of the built-in ring in use, filled in, where the daemon would not use it as
/// things stand. `typed`: a second `[mesh.entitlement]` table would be no TOML, and beside a
/// pair in it that wins, the text gives facts ([`beside_typed`]). Elsewhere `reason` and `given`,
/// the answer on the pair that the person gave, say when the step is not to be done
/// ([`only_if`]).
pub fn ring_pair(
    reason: &str,
    given: Option<UnsavedPair>,
    pair: &Entitlement,
    config: &Path,
    typed: TypedPair,
) -> String {
    let shown = config.display();
    let [production, _] = crate::entitlement::built_in_pairs();
    // Where the lines' relays are named, in full: a beta relay is a managed relay too.
    let (relay, ring) = if *pair == production {
        ("a managed relay", "production")
    } else {
        ("a managed beta relay", "beta")
    };
    let by_given = matches!(given, Some(UnsavedPair::OnlyOne | UnsavedPair::NotSelected));
    let (step, header) = if typed.wins() {
        let effect = if typed == TypedPair::Off {
            "relay vouchers are on again"
        } else {
            "they take the place of the old ones: relays that only the old ones served then get no \
             vouchers"
        };
        (
            format!(
                "{} The lines below are for managed {ring} relays. If you set them there, {effect}. \
                 To set them, make them the url and managed_suffixes lines of that table:",
                beside_typed(typed, config)
            ),
            "",
        )
    } else if typed == TypedPair::Neither {
        (
            format!(
                "{}In {shown}, make these the url and managed_suffixes lines of the \
                 [mesh.entitlement] table:",
                only_if(reason, by_given)
            ),
            "",
        )
    } else {
        (
            format!("{}Add these lines to {shown}:", only_if(reason, by_given)),
            "[mesh.entitlement]\n",
        )
    };
    let suffixes: Vec<String> = pair
        .managed_suffixes
        .iter()
        .map(|suffix| format!("\"{suffix}\""))
        .collect();
    format!(
        "\nThis machine uses {relay}. {step}\n\n\
         {header}url = \"{}\"\nmanaged_suffixes = [{}]\n\n\
         The daemon then gets its relay vouchers from that address. The address receives the root \
         public key of this mesh and the network address of this machine.\n",
        pair.url,
        suffixes.join(", ")
    )
}

/// What `proxd join` says, on its own line after the printed lines, when it
/// ignored a coordinator hint because the snapshot signs no relay
/// (rr-join-j2-strings-3).
pub const IGNORED_HINT: &str = "The coordinator named in the join block was ignored: this mesh's \
                                snapshot signs no relay, so the lines above find its machines on \
                                the local network instead.";

/// A mesh with no relay: LAN discovery on (rr-join-j2-lan-1), one
/// `[[mesh.peers]]` entry per other member for this machine, and this
/// machine's entry for each of them. With no relay a peer's address comes only
/// from LAN discovery or a `direct_hints` entry, and the printed entries carry
/// no hints (proxd binds no fixed port), so the line is printed on every
/// platform: on Linux and Windows it is already the default; on a Mac
/// (`is_mac`) it is off by default for its cost to the Mac's own discovery
/// (`future/0054`), which the comment names where the line is pasted, with
/// the Local Network permission macOS asks for.
pub fn no_relay_lines(
    set: &AuthorizedSet,
    this_machine: &[u8; 32],
    mut text: String,
    is_mac: bool,
) -> String {
    if is_mac {
        text.push_str(
            "# On a Mac this turns on LAN discovery, which a mesh with no relay needs to find \
             its peers.\n# While proxd runs, it can disrupt the Mac's own discovery (AirPrint, \
             AirPlay, .local names).\n# macOS will ask whether proxd may find devices on the \
             local network: choose Allow.\n# If it was refused: System Settings > Privacy & \
             Security > Local Network.\n",
        );
    }
    text.push_str("lan_discovery = true\n");
    let mut others: Vec<String> = set
        .member_ids()
        .filter(|id| *id != this_machine)
        .map(|id| proxenos_types::hex(id))
        .collect();
    others.sort();
    for id in &others {
        let _ = write!(text, "\n[[mesh.peers]]\nendpoint_id = \"{id}\"\n");
    }
    let _ = write!(
        text,
        "\n# This mesh has no relay. On EACH other machine, add this machine to its \
         config.toml (and\n# `lan_discovery = true` under [mesh] if that machine is a Mac), \
         and let this machine's address\n# through that machine's firewall:\n#\n\
         # [[mesh.peers]]\n# endpoint_id = \"{}\"\n#\n\
         # Then restart the Proxenos daemon on that machine. It reads config.toml only when\n\
         # it starts.\n",
        proxenos_types::hex(this_machine)
    );
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::join::rig::{Member, Rig};

    /// The form fits the config file that is there, with a `[mesh]` table or
    /// without; unfilled it refuses the daemon's start, filled in it is taken.
    #[test]
    fn a_refusals_form_fits_the_config_file_and_refuses_a_start_until_filled_in() {
        let rig = Rig::new();
        let path = rig.state_dir.join("config.toml");
        let id = Member::other(1).endpoint_id;
        let start = |text: String| {
            std::fs::write(&path, &text).unwrap();
            let file = crate::config::load(&rig.state_dir)
                .unwrap_or_else(|e| panic!("no config file: {e:#}\n{text}"));
            let mesh = file.mesh.unwrap_or_else(|| panic!("no [mesh]:\n{text}"));
            crate::mesh::config_from_file(mesh, &rig.state_dir)
        };
        for (there, table) in [
            ("log_level = \"info\"\n", false),
            ("[mesh]\nrelay_selection = [\"own\"]\n", true),
        ] {
            let typed = if table { Typed::Table } else { Typed::NoTable };
            let text = refused("the reason", &path, typed, false, None, TypedPair::NoTable);
            assert!(text.contains("the reason"), "{text}");
            assert_eq!(text.contains("does not turn the mesh on"), !table, "{text}");
            assert_eq!(text.contains("runs on what"), table, "{text}");
            let form: Vec<&str> = text
                .lines()
                .filter(|l| {
                    ["[", "endpoint_id", "relay_url"]
                        .iter()
                        .any(|s| l.starts_with(s))
                })
                .collect();
            let form = format!("{there}{}\n", form.join("\n"));

            let refusal = start(form.clone()).err().expect("an unfilled form started");
            assert!(format!("{refusal:#}").contains("64 hex"), "{refusal:#}");

            let filled = form
                .replace(
                    "<the coordinator's id, 64 hex characters>",
                    &proxenos_types::hex(&id),
                )
                .replace(
                    "<the address of that coordinator's relay>",
                    "https://one.relay.example.org/",
                );
            assert!(!filled.contains('<'), "{filled}");
            let config = start(filled).unwrap();
            assert_eq!(config.coordinators[0].id, id);
            let selection = table.then(|| vec!["own".to_string()]);
            assert_eq!(config.relay_selection, selection, "the table there stays");
        }
    }

    /// The coordinator's own machine: the lines printed turn on the mesh and the
    /// coordinator; a `[mesh]` table that is there needs only the one line.
    #[test]
    fn the_coordinators_own_machine_gets_the_line_that_serves_it() {
        let rig = Rig::new();
        let path = rig.state_dir.join("config.toml");
        let reason = "the coordinator given is this machine";
        for table in [false, true] {
            let typed = if table { Typed::Table } else { Typed::NoTable };
            let text = refused(reason, &path, typed, false, None, TypedPair::NoTable);
            assert!(text.contains(reason), "{text}");
            // With relays of both rings in use, the same lines and then the mix.
            let mixed = refused(reason, &path, typed, true, None, TypedPair::NoTable);
            let added = mixed.strip_prefix(&text).expect("the same lines first");
            assert!(
                added.starts_with("\nAlso, this machine uses managed beta relays and"),
                "{mixed}"
            );
            let other = |both_rings| {
                let no_pair = TypedPair::NoTable;
                refused("the reason", &path, typed, both_rings, None, no_pair)
            };
            assert_eq!(
                other(true),
                other(false),
                "said by its own reason elsewhere"
            );
            for form in ["Join again", "[[mesh.coordinators]]", "<"] {
                assert!(!text.contains(form), "{form}: {text}");
            }
            if table {
                assert!(
                    text.contains(
                        "that table must have the line serve_coordinator = true, directly under \
                         a line [mesh]; add that line too if it is not there."
                    ),
                    "{text}"
                );
                continue;
            }
            let (_, lines) = text.split_once(":\n\n").expect("lines to add");
            std::fs::write(&path, lines).unwrap();
            let mesh = crate::config::load(&rig.state_dir).unwrap().mesh;
            let config = crate::mesh::config_from_file(mesh.unwrap(), &rig.state_dir).unwrap();
            assert!(config.serve_coordinator, "{text}");
            assert!(config.coordinators.is_empty(), "{text}");
        }
    }

    /// What a join without new settings adds: each sentence stands exactly where its
    /// own condition holds, whatever else is true.
    #[test]
    fn each_added_sentence_stands_only_where_its_condition_holds() {
        use crate::join::settings::{NO_COORDINATOR, THIS_MACHINE};
        const COVERS_NONE: &str = "The entitlement address and suffix given are not saved: that \
                                   suffix covers none of the relays that this machine uses.\n";
        const NOT_NEEDED: &str = "The entitlement address and suffix given are not saved: this \
                                  machine uses managed relays, which need no entitlement \
                                  address of your own.\n";
        const ONLY_ONE: &str = "The entitlement address and suffix given are not saved: this \
                                machine also uses managed relays, and it can have only one \
                                entitlement address at a time. Which relays it uses is set by \
                                relay_selection in /state/config.toml.\n";
        const MAY_BE_NEEDED: &str = "The entitlement address and suffix given are not saved. If \
                                     this mesh's relays need them, set them under \
                                     [mesh.entitlement] in /state/config.toml, as url = \"<the \
                                     address>\" and managed_suffixes = [\"<the suffix>\"].\n";
        const CONDITIONAL: &str = "The entitlement address and suffix given are not saved. Do \
                                  the next step only if you do not join again. If this mesh's \
                                  relays need them, set them under [mesh.entitlement] in \
                                  /state/config.toml, as url = \"<the address>\" and \
                                  managed_suffixes = [\"<the suffix>\"].\n";
        const BESIDE_TABLE: &str = "The entitlement address and suffix given are not saved. \
                                    /state/config.toml has entitlement settings of its own, under \
                                    [mesh.entitlement]. They win over the ones that a join saves, \
                                    and a machine can have only one entitlement address at a time. ";
        const BESIDE_OFF: &str = "The entitlement address and suffix given are not saved. In \
                                  /state/config.toml, managed_suffixes = [] under \
                                  [mesh.entitlement] turns relay vouchers off. That setting wins \
                                  over the ones that a join saves. ";
        const REPLACES: &str = "managed_suffixes = [\"<the suffix>\"].\nIf you set them there, they \
                                take the place of any entitlement address that the earlier join \
                                saved.\n";
        const SERVES: &str = "If this machine itself serves the coordinator, leave that entry out: \
                              its line is serve_coordinator = true, under [mesh].\n";
        const LEAVE: &str = "If this machine is to serve the coordinator, run `proxd leave` and \
                             join again: the join then names the line that config.toml needs. If you \
                             gave an entitlement address and suffix of your own at the earlier \
                             join, `proxd leave` removes them too: note them first and give them \
                             again, and the join then says what becomes of them.\n";
        let config = Path::new("/state/config.toml");
        let earlier = Path::new("/state/join.toml");
        // The reason, what config.toml has for the pair, and whether something is to be put
        // right first.
        for (reason, typed, cured) in [
            (THIS_MACHINE, TypedPair::NoTable, false),
            (NO_COORDINATOR, TypedPair::NoTable, false),
            ("another reason", TypedPair::NoTable, true),
            ("another reason", TypedPair::Neither, true),
            (THIS_MACHINE, TypedPair::Table, false),
            ("another reason", TypedPair::Table, true),
            ("another reason", TypedPair::Off, true),
        ] {
            for pair in [
                None,
                Some(UnsavedPair::CoversNone),
                Some(UnsavedPair::NotNeeded),
                Some(UnsavedPair::OnlyOne),
                Some(UnsavedPair::MayBeNeeded),
            ] {
                let step = pair == Some(UnsavedPair::MayBeNeeded);
                let refused = |mesh| refused(reason, config, mesh, false, pair, typed);
                for (file, text) in [
                    (false, refused(Typed::NoTable)),
                    (false, refused(Typed::Table)),
                    (true, refused_beside(reason, earlier, config, pair, typed)),
                ] {
                    for (sentence, due) in [
                        (COVERS_NONE, pair == Some(UnsavedPair::CoversNone)),
                        (NOT_NEEDED, pair == Some(UnsavedPair::NotNeeded)),
                        (ONLY_ONE, pair == Some(UnsavedPair::OnlyOne)),
                        (MAY_BE_NEEDED, step && !typed.wins() && !cured),
                        (CONDITIONAL, step && !typed.wins() && cured),
                        (REPLACES, step && !typed.wins() && file),
                        (BESIDE_TABLE, step && typed == TypedPair::Table),
                        (BESIDE_OFF, step && typed == TypedPair::Off),
                        (SERVES, reason == NO_COORDINATOR && !file),
                        (LEAVE, reason != "another reason" && file),
                    ] {
                        assert_eq!(
                            text.matches(sentence).count(),
                            usize::from(due),
                            "{reason}, {typed:?}, pair {pair:?}, earlier file {file}: {sentence}\n{text}"
                        );
                    }
                }
            }
        }
    }

    /// The printed steps, followed from a config file with no `[mesh]` header: the
    /// pair in the form that the join shows, then the header and the coordinator's
    /// line below it, load as one file that sets both.
    #[test]
    fn the_pair_as_shown_and_the_coordinators_line_load_as_one_config_file() {
        let rig = Rig::new();
        let path = rig.state_dir.join("config.toml");
        let pair = Some(UnsavedPair::MayBeNeeded);
        let (reason, no_pair) = (settings::THIS_MACHINE, TypedPair::NoTable);
        let text = refused(reason, &path, Typed::Table, false, pair, no_pair);
        let (url, suffixes) = (
            "url = \"<the address>\"",
            "managed_suffixes = [\"<the suffix>\"]",
        );
        assert!(text.contains(&format!("{url} and {suffixes}")), "{text}");
        assert!(text.contains("directly under a line [mesh]"), "{text}");
        let pair = format!("[mesh.entitlement]\n{url}\n{suffixes}\n")
            .replace("<the address>", "https://entitlement.example.org")
            .replace("<the suffix>", "relay.example.org");
        std::fs::write(&path, &pair).unwrap();
        let alone = crate::config::load(&rig.state_dir).unwrap().mesh;
        assert!(alone.is_some(), "the pair alone counts as a [mesh] table");

        std::fs::write(&path, format!("{pair}\n[mesh]\nserve_coordinator = true\n")).unwrap();
        let mesh = crate::config::load(&rig.state_dir).unwrap().mesh.unwrap();
        assert_eq!(mesh.serve_coordinator, Some(true));
        let set = mesh.entitlement.expect("the pair");
        assert_eq!(set.url.as_deref(), Some("https://entitlement.example.org"));
        assert_eq!(
            set.managed_suffixes,
            Some(vec!["relay.example.org".to_string()])
        );
    }

    /// rr-join-j2-lan-1 on every lane, both platforms' forms: the line under
    /// `[mesh]` before any peer entry, the Mac comment only for a Mac, and the
    /// other machines told a Mac among them needs the line too.
    #[test]
    fn the_no_relay_lines_turn_on_lan_discovery_with_the_mac_comment_only_on_a_mac() {
        use prost::Message as _;
        let rig = Rig::new();
        let bytes = rig.plain_snapshot();
        let set = AuthorizedSet::from_snapshot(
            &proxenos_mesh_cert::SignedSnapshot::decode(bytes.as_slice()).unwrap(),
            &rig.root_pub(),
            crate::join::now_unix(),
            proxenos_mesh_cert::VerifierPolicy::AllowDevSoftware,
        )
        .unwrap();
        let mac_comment = "# On a Mac this turns on LAN discovery, which a mesh with no relay \
                           needs to find its peers.\n# While proxd runs, it can disrupt the \
                           Mac's own discovery (AirPrint, AirPlay, .local names).\n# macOS \
                           will ask whether proxd may find devices on the local network: \
                           choose Allow.\n# If it was refused: System Settings > Privacy & \
                           Security > Local Network.\n";
        for is_mac in [true, false] {
            let text = no_relay_lines(&set, &rig.me.endpoint_id, "[mesh]\n".into(), is_mac);
            let head = if is_mac {
                format!("[mesh]\n{mac_comment}lan_discovery = true\n\n[[mesh.peers]]\n")
            } else {
                "[mesh]\nlan_discovery = true\n\n[[mesh.peers]]\n".to_string()
            };
            assert!(text.starts_with(&head), "is_mac={is_mac}:\n{text}");
            assert_eq!(text.matches("lan_discovery = true\n").count(), 1, "{text}");
            // Last, and a comment: the lines are pasted whole.
            assert!(
                text.ends_with(
                    "\"\n#\n# Then restart the Proxenos daemon on that machine. It reads \
                     config.toml only when\n# it starts.\n"
                ),
                "{text}"
            );
            assert!(
                text.contains(&format!(
                    "endpoint_id = \"{}\"",
                    proxenos_types::hex(&Member::other(1).endpoint_id)
                )),
                "{text}"
            );
            assert!(
                text.contains(
                    "(and\n# `lan_discovery = true` under [mesh] if that machine is a Mac)"
                ),
                "{text}"
            );
        }
    }
}
