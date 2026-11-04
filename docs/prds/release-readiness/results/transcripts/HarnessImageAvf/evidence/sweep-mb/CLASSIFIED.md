# M-b sweep: "the no-mode initializer's default is `.full`", assumed → measured

- Run 2026-11-03 at 21:4x PST, at head 8814fd2c, over `crates/ docs/`.
- Terms, one `scripts/prose-grep.sh '<term>' crates/ docs/` each: `.full`, `synchronization mode`,
  `sync mode`, `cachingMode`, `initWithURL:readOnly:error:`, `initializer's default`,
  `synchronizationMode`. Raw hits: the `*.txt` files beside this one.

| Hit | Class |
|---|---|
| `.full` in panes.html (CSS), grant_vector_reference.rs (`stem.full`), the M8.5/HCS ps1 scripts (`.FullName`) | not this fact (a token collision) |
| crates/proxenos-avf/{config.rs,pins.rs,README.md,lib.rs}, native_macos_vm.rs:57/635/636 | true as written: this branch's text |
| owed t4/09:10 "Today's attach uses `.full` (`F_FULLFSYNC`)" | true as written, now for this branch's explicit attach (no longer only the old branch's default) |
| owed t4/09:13, :30–31 (the gate: "no mode other than `.full`…", "today's `.full`" is the old branch's attach) | true as written, but the subject moves to this branch: CORRECTED by a dated note on t4/09 citing this PR |
| owed t4/09:14–15 "`proxenos-avf`'s only disk attachment is the read-only root disk and names no mode (`initWithURL:readOnly:error:`)" | made WRONG by this branch (`proxenos-avf` attaches the image too, and names both modes): CORRECTED by the same dated note (an owed item: a dated note, not an in-place edit) |
| owed t4/09:22 "its comment calls that the default `.full` … and the SDK header states no default" | true as written about the old branch; the default is now MEASURED (`Full`/`Automatic` read back): CORRECTED by the same dated note |
| T13i/evidence/s3-commit5-sweep-classified.md:204–205, :407–409 | true as of its head (a closed record's transcript); not edited |
| HarnessImage/method/METHOD.md:52 "default sync mode = what the pinned initializer gives" | true as written (R2 arm D ran on `arcbox-vz`'s default); a closed record's method; not edited |
| HarnessImage.jsonl:1 (sync mode in the record's text) | a closed record; true as of its head; not edited |
| release-readiness README:2721 (lists t4/09) | true as written |

Nothing is filed: the only corrections are t4/09's, done by the dated note.
